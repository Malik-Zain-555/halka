use windows::{
    Win32::{Foundation::ERROR_SUCCESS, System::Registry::*},
    core::w,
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

/// Follows the Windows "app mode" setting.
pub fn current() -> Theme {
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
