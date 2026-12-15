//! One browser process per profile. Two would overwrite each other's saved tabs.

use std::{
    path::Path,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        System::{DataExchange::COPYDATASTRUCT, Threading::CreateMutexW},
        UI::WindowsAndMessaging::*,
    },
    core::{HSTRING, PCWSTR, w},
};

const OPEN_URL: usize = 0x4252_4F57;
const MAX_URL: usize = 32 * 1024;
const PATIENCE: Duration = Duration::from_secs(5);

/// Held for as long as this process owns the profile.
pub struct Instance {
    mutex: HANDLE,
    pub(super) name: HSTRING,
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.mutex) };
    }
}

impl Instance {
    /// `Ok(None)` means a running browser took over and opened `url` (or a new tab).
    pub fn claim(profile: &Path, url: Option<&str>) -> Result<Option<Instance>, String> {
        let name = name_for(profile);
        let deadline = Instant::now() + PATIENCE;
        loop {
            unsafe {
                let mutex = CreateMutexW(None, false, &HSTRING::from(format!("Local\\{name}")));
                let exists = GetLastError() == ERROR_ALREADY_EXISTS;
                let mutex = mutex.map_err(|e| e.to_string())?;
                if !exists {
                    return Ok(Some(Instance { mutex, name }));
                }
                let _ = CloseHandle(mutex);
            }
            if hand_over(&name, url.unwrap_or("")) {
                return Ok(None);
            }
            // The other one is still starting, or is closing and about to let go.
            if Instant::now() > deadline {
                return Err("Halka is already running but isn't responding.".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn name_for(profile: &Path) -> HSTRING {
    // FNV-1a: must give the same answer in every version of the program.
    let hash = profile
        .to_string_lossy()
        .to_lowercase()
        .bytes()
        .fold(0xCBF2_9CE4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01B3));
    // That includes the name from before the browser was called Halka.
    HSTRING::from(format!("RustBrowser-{hash:016x}"))
}

fn hand_over(name: &HSTRING, url: &str) -> bool {
    let text: Vec<u16> = url.encode_utf16().take(MAX_URL).collect();
    let data = COPYDATASTRUCT { dwData: OPEN_URL, cbData: (text.len() * 2) as u32, lpData: text.as_ptr() as _ };
    let mut previous = None;
    unsafe {
        while let Ok(window) = FindWindowExW(None, previous, w!("BrowserWindow"), PCWSTR::null()) {
            previous = Some(window);
            if GetPropW(window, name).is_invalid() {
                continue;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(window, Some(&mut pid));
            let _ = AllowSetForegroundWindow(pid);
            let mut answer = 0usize;
            let data = LPARAM(&data as *const _ as isize);
            SendMessageTimeoutW(window, WM_COPYDATA, WPARAM(0), data, SMTO_ABORTIFHUNG, 3000, Some(&mut answer));
            if answer == 1 {
                return true;
            }
        }
    }
    false
}

/// The URL handed over by another launch; empty means "just open a new tab".
pub fn received(lp: LPARAM) -> Option<String> {
    unsafe {
        let data = (lp.0 as *const COPYDATASTRUCT).as_ref()?;
        let len = data.cbData as usize / 2;
        if data.dwData != OPEN_URL || len > MAX_URL {
            return None;
        }
        if len == 0 {
            return Some(String::new());
        }
        // Copied byte by byte because nothing guarantees the sender aligned it.
        let bytes = std::slice::from_raw_parts(data.lpData as *const u8, len * 2);
        let text: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        Some(String::from_utf16_lossy(&text))
    }
}
