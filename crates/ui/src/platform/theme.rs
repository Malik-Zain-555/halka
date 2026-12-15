use browser_core::sites::Colors;
use std::sync::{
    OnceLock,
    atomic::{AtomicU32, Ordering},
};
use windows::{
    Win32::{
        Foundation::{ERROR_SUCCESS, HWND},
        System::{
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            Registry::*,
            SystemInformation::OSVERSIONINFOW,
        },
        UI::HiDpi::GetDpiForWindow,
    },
    Wdk::System::SystemServices::RtlGetVersion,
    core::{PCSTR, w},
};

/// Colours as 0xRRGGBB.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub dark: bool,
    pub strip: u32,
    pub tab_hover: u32,
    pub bar: u32,
    pub field: u32,
    pub text: u32,
    pub muted: u32,
    pub hover: u32,
    pub pressed: u32,
    pub accent: u32,
    pub warning: u32,
}

const LIGHT: Theme = Theme {
    dark: false, strip: 0xDDE1E6, tab_hover: 0xCDD3DA, bar: 0xF7F8FA, field: 0xE9ECF0, text: 0x1B1F24, muted: 0x5B636E,
    hover: 0xE2E6EB, pressed: 0xD3D8DF, accent: 0x2F6FDE, warning: 0xA34300,
};
const DARK: Theme = Theme {
    dark: true, strip: 0x17191D, tab_hover: 0x2B2F36, bar: 0x25282E, field: 0x32363E, text: 0xECEEF1, muted: 0xA2A9B4,
    hover: 0x363A43, pressed: 0x444953, accent: 0x7AA7FF, warning: 0xFFB27A,
};

/// Only for checks, which can't change Windows' own settings: a file that says "light" or "dark", and a screen scale.
const TEST_LOOK: &str = "BROWSER_TEST_LOOK";
const TEST_DPI: &str = "BROWSER_TEST_DPI";

/// The scale of the screen a window is on: 96 is 100%.
pub fn dpi(hwnd: HWND) -> u32 {
    static TEST: OnceLock<Option<u32>> = OnceLock::new();
    let test = TEST.get_or_init(|| std::env::var(TEST_DPI).ok()?.parse().ok());
    test.unwrap_or_else(|| unsafe { GetDpiForWindow(hwnd) })
}

/// Gives menus the look of the window. Windows has no public call for this; many programs use this one, which has kept
/// its number since 2019. Where it is missing, menus simply stay light.
pub fn set_menus(dark: bool) {
    const SET_PREFERRED_APP_MODE: usize = 135;
    const FLUSH_MENU_THEMES: usize = 136;
    const FIRST_BUILD: u32 = 18362;
    const FORCE_DARK: i32 = 2;
    const FORCE_LIGHT: i32 = 3;
    unsafe {
        let mut version = OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
        // Before that build, the first number was a different function.
        if RtlGetVersion(&mut version).is_err() || version.dwBuildNumber < FIRST_BUILD {
            return;
        }
        let Ok(library) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        let by_number = |n: usize| GetProcAddress(library, PCSTR(n as *const u8));
        if let (Some(set), Some(flush)) = (by_number(SET_PREFERRED_APP_MODE), by_number(FLUSH_MENU_THEMES)) {
            let set: extern "system" fn(i32) -> i32 = std::mem::transmute(set);
            let flush: extern "system" fn() = std::mem::transmute(flush);
            set(if dark { FORCE_DARK } else { FORCE_LIGHT });
            flush();
        }
    }
}

static CHOSEN: AtomicU32 = AtomicU32::new(0);

pub fn choose(colors: Colors) {
    CHOSEN.store(colors.code(), Ordering::Relaxed);
}

/// What the user chose, or the Windows "app mode" setting.
pub fn current() -> Theme {
    match Colors::from_code(CHOSEN.load(Ordering::Relaxed)) {
        Colors::Dark => return DARK,
        Colors::Light => return LIGHT,
        Colors::FollowWindows => {}
    }
    static TEST: OnceLock<Option<std::ffi::OsString>> = OnceLock::new();
    let test = TEST.get_or_init(|| std::env::var_os(TEST_LOOK));
    if let Some(look) = test.as_ref().and_then(|f| std::fs::read_to_string(f).ok()) {
        return if look.trim() == "dark" { DARK } else { LIGHT };
    }
    let mut light = 1u32;
    let mut size = 4u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut light as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    if read == ERROR_SUCCESS && light == 0 { DARK } else { LIGHT }
}
