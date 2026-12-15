//! Installing, updating and removing the program, for the current user and without administrator rights.
//! The installer is the browser itself: under a name with "setup" in it, it installs.

use std::{
    ffi::OsStr,
    fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};
use windows::{
    Win32::{
        Foundation::*,
        System::{
            Com::*,
            Diagnostics::ToolHelp::*,
            Registry::*,
            Threading::{CREATE_NO_WINDOW, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
        },
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{GUID, HSTRING, Interface, PCWSTR, PWSTR, w},
};

const ENTRY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Halka");
const ENGINE_PAGE: PCWSTR = w!("https://developer.microsoft.com/microsoft-edge/webview2/");

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Task {
    Install,
    Uninstall,
}

/// What to do instead of browsing, and whether to do it without asking or telling.
pub fn wanted(program: &OsStr, args: &[String]) -> Option<(Task, bool)> {
    let has = |a: &str| args.iter().any(|b| b == a);
    let named_setup = Path::new(program).file_stem().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("setup"));
    let task = if has("--uninstall") {
        Task::Uninstall
    } else if has("--install") || named_setup {
        Task::Install
    } else {
        return None;
    };
    Some((task, has("--quiet")))
}

/// `has_engine`: whether this PC has what draws the pages.
pub fn perform(task: Task, quiet: bool, version: &str, has_engine: bool) -> Result<(), String> {
    match task {
        Task::Install => install(quiet, version, has_engine),
        Task::Uninstall => uninstall(quiet),
    }
}

fn install(quiet: bool, version: &str, has_engine: bool) -> Result<(), String> {
    let home = home()?;
    let program = home.join("Halka.exe");
    let update = program.exists();
    if !quiet {
        let question = if update {
            format!("Update Halka to version {version}?\n\nYour tabs, history and settings stay.")
        } else {
            format!("Install Halka {version}?\n\nIt is installed for you only, in\n{}", home.display())
        };
        if !say(&question, MB_OKCANCEL) {
            return Ok(());
        }
    }
    let this = std::env::current_exe().map_err(|e| e.to_string())?;
    let was_running = update && is_running(&program);
    // Read and written rather than copied, so that the mark of a downloaded file doesn't come along.
    let bytes = fs::read(&this).map_err(|e| format!("Can't read {}: {e}", this.display()))?;
    put(&home, &bytes).map_err(|e| format!("Can't write to {}: {e}", home.display()))?;
    make_shortcut(&program).map_err(|e| format!("Can't add Halka to the Start menu: {e}"))?;
    register(&home, &program, version, bytes.len()).map_err(|e| format!("Can't add Halka to the installed apps: {e}"))?;
    if quiet {
        return Ok(());
    }
    if !has_engine {
        let text = "Halka is installed, but this PC doesn't have the Microsoft Edge WebView2 Runtime, which shows the pages.\n\n\
            Open Microsoft's page to get it?";
        if say(text, MB_YESNO) {
            unsafe { ShellExecuteW(None, w!("open"), ENGINE_PAGE, None, None, SW_SHOWNORMAL) };
        }
    } else if was_running {
        say(&format!("Halka {version} is installed. Close Halka and open it again to use it."), MB_OK);
    } else if say("Halka is installed. You'll find it in the Start menu.\n\nOpen it now?", MB_YESNO) {
        Command::new(&program).spawn().map_err(|e| format!("Can't open Halka: {e}"))?;
    }
    Ok(())
}

fn uninstall(quiet: bool) -> Result<(), String> {
    let home = home()?;
    let program = home.join("Halka.exe");
    if !quiet && !say("Remove Halka from this PC?\n\nYour tabs, history, bookmarks and saved passwords are kept.", MB_OKCANCEL) {
        return Ok(());
    }
    if is_running(&program) {
        return Err("Halka is open. Close it, then remove it again.".into());
    }
    let cant = |e: io::Error| format!("Can't remove {}: {e}", home.display());
    if program.exists() {
        take_away(&program).map_err(cant)?;
    }
    clean(&home);
    // Only if empty: whatever else is in there isn't ours.
    let _ = fs::remove_dir(&home);
    let _ = fs::remove_file(shortcut()?);
    let gone = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, ENTRY) };
    if gone != ERROR_SUCCESS && gone != ERROR_FILE_NOT_FOUND {
        return Err(format!("Can't remove Halka from the installed apps: {}", windows::core::Error::from(gone.to_hresult())));
    }
    if !quiet {
        say("Halka is removed.", MB_OK);
    }
    Ok(())
}

/// Puts the program in place. Windows lets a running program be renamed but not overwritten, so an open Halka keeps going.
fn put(home: &Path, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(home)?;
    clean(home);
    let (program, new) = (home.join("Halka.exe"), home.join("Halka.new"));
    fs::write(&new, bytes)?;
    let old = home.join(format!("Halka-{}.old", std::process::id()));
    let had = program.exists();
    if had {
        fs::rename(&program, &old)?;
    }
    if let Err(e) = fs::rename(&new, &program) {
        if had {
            let _ = fs::rename(&old, &program);
        }
        return Err(e);
    }
    let _ = fs::remove_file(&old);
    Ok(())
}

/// Removes what earlier updates had to leave because it was running.
fn clean(home: &Path) {
    for file in fs::read_dir(home).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        if name == "Halka.new" || (name.starts_with("Halka-") && name.ends_with(".old")) {
            let _ = fs::remove_file(file.path());
        }
    }
}

/// Deletes the program, also when it is this very one: that is moved away and deleted once it has ended.
fn take_away(program: &Path) -> io::Result<()> {
    if fs::remove_file(program).is_ok() {
        return Ok(());
    }
    let aside = std::env::temp_dir().join(format!("Halka-{}.old", std::process::id()));
    fs::rename(program, &aside)?;
    let later = format!("/d /c ping -n 4 127.0.0.1 >nul & del /f /q \"{}\"", aside.display());
    // The folder is not ours to hold on to while waiting.
    Command::new("cmd").raw_arg(later).current_dir(std::env::temp_dir()).creation_flags(CREATE_NO_WINDOW.0).spawn().map(|_| ())
}

fn is_running(program: &Path) -> bool {
    let wanted = program.to_string_lossy().to_lowercase();
    let me = std::process::id();
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut more = Process32FirstW(list, &mut one).is_ok();
        while more && !found {
            found = one.th32ProcessID != me && path_of(one.th32ProcessID).is_some_and(|p| p.to_lowercase() == wanted);
            more = Process32NextW(list, &mut one).is_ok();
        }
        let _ = CloseHandle(list);
        found
    }
}

fn path_of(process: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let mut text = [0u16; 1024];
        let mut len = text.len() as u32;
        let got = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(text.as_mut_ptr()), &mut len);
        let _ = CloseHandle(handle);
        got.ok().map(|()| String::from_utf16_lossy(&text[..len as usize]))
    }
}

fn folder(id: &GUID) -> Result<PathBuf, String> {
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map_err(|e| e.to_string())?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0 as _));
        text.map(PathBuf::from).map_err(|e| e.to_string())
    }
}

/// Not the "user program files" folder, which doesn't exist on every PC.
fn home() -> Result<PathBuf, String> {
    Ok(folder(&FOLDERID_LocalAppData)?.join("Programs").join("Halka"))
}

fn shortcut() -> Result<PathBuf, String> {
    Ok(folder(&FOLDERID_Programs)?.join("Halka.lnk"))
}

fn make_shortcut(program: &Path) -> Result<(), String> {
    let at = shortcut()?;
    let make = || unsafe {
        // Harmless if it was done before.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(program))?;
        link.SetDescription(w!("A light web browser"))?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(at.as_path()), true)
    };
    make().map_err(|e: windows::core::Error| e.to_string())
}

/// The entry under Settings, Apps, Installed apps.
fn register(home: &Path, program: &Path, version: &str, size: usize) -> windows::core::Result<()> {
    let program = program.display();
    for (name, value) in [
        (w!("DisplayName"), "Halka".to_string()),
        (w!("DisplayVersion"), version.to_string()),
        (w!("DisplayIcon"), program.to_string()),
        (w!("InstallLocation"), home.display().to_string()),
        (w!("UninstallString"), format!("\"{program}\" --uninstall")),
        (w!("QuietUninstallString"), format!("\"{program}\" --uninstall --quiet")),
    ] {
        let text: Vec<u16> = value.encode_utf16().chain([0]).collect();
        let bytes = (text.len() * 2) as u32;
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, ENTRY, name, REG_SZ.0, Some(text.as_ptr() as _), bytes) }.ok()?;
    }
    for (name, value) in [(w!("EstimatedSize"), size as u32 / 1024), (w!("NoModify"), 1), (w!("NoRepair"), 1)] {
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, ENTRY, name, REG_DWORD.0, Some(&raw const value as _), 4) }.ok()?;
    }
    Ok(())
}

/// A message with the program's own picture. True for OK and Yes.
fn say(text: &str, buttons: MESSAGEBOX_STYLE) -> bool {
    let text = HSTRING::from(text);
    let answer = unsafe {
        let Ok(instance) = windows::Win32::System::LibraryLoader::GetModuleHandleW(None) else { return false };
        MessageBoxIndirectW(&MSGBOXPARAMSW {
            cbSize: size_of::<MSGBOXPARAMSW>() as u32,
            hInstance: instance.into(),
            lpszText: PCWSTR(text.as_ptr()),
            lpszCaption: w!("Halka"),
            dwStyle: buttons | MB_USERICON | MB_SETFOREGROUND,
            lpszIcon: PCWSTR(1 as _),
            ..Default::default()
        })
    };
    answer == IDOK || answer == IDYES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_or_an_option_decides() {
        let ask = |name: &str, args: &[&str]| wanted(OsStr::new(name), &args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        assert_eq!(ask(r"C:\setup\Halka.exe", &["https://example.com"]), None);
        assert_eq!(ask(r"C:\x\Halka-Setup (1).exe", &[]), Some((Task::Install, false)));
        assert_eq!(ask("Halka.exe", &["--install", "--quiet"]), Some((Task::Install, true)));
        assert_eq!(ask("Halka-Setup.exe", &["--uninstall"]), Some((Task::Uninstall, false)));
    }

    #[test]
    fn an_update_replaces_the_program_and_clears_leftovers() {
        let home = std::env::temp_dir().join(format!("halka-setup-{}", std::process::id()));
        put(&home, b"one").unwrap();
        fs::write(home.join("Halka-1.old"), "").unwrap();
        fs::write(home.join("mine.txt"), "").unwrap();
        put(&home, b"two").unwrap();
        let program = fs::read(home.join("Halka.exe")).unwrap();
        let mut files: Vec<_> = fs::read_dir(&home).unwrap().map(|f| f.unwrap().file_name()).collect();
        files.sort();
        fs::remove_dir_all(&home).unwrap();
        assert_eq!(program, b"two");
        assert_eq!(files, ["Halka.exe", "mine.txt"]);
    }
}
