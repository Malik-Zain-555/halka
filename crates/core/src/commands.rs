//! Keyboard shortcuts, shared by the window and the page so both behave the same.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    FocusAddress,
    Back,
    Forward,
    Reload,
    HardReload,
    Stop,
    NewTab,
    CloseTab,
    ReopenTab,
    NextTab,
    PreviousTab,
    /// Counted from zero.
    SelectTab(usize),
    LastTab,
    Fullscreen,
    Monitor,
    ToggleLayout,
    ToggleSidebar,
    History,
    Bookmarks,
    BookmarkPage,
    ClearData,
    ToggleBar,
    // No keys: from the menu only.
    SetColors(crate::sites::Colors),
    TogglePasswords,
    ToggleAds,
    ToggleSearchSuggestions,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// `key` is a Windows virtual-key code; letters and digits equal their ASCII capitals.
pub fn command_for(key: u32, m: Mods) -> Option<Command> {
    const TAB: u32 = 0x09;
    const ESCAPE: u32 = 0x1B;
    const PAGE_UP: u32 = 0x21;
    const PAGE_DOWN: u32 = 0x22;
    const LEFT: u32 = 0x25;
    const RIGHT: u32 = 0x27;
    const NUMPAD1: u32 = 0x61;
    const NUMPAD8: u32 = 0x68;
    const NUMPAD9: u32 = 0x69;
    const DELETE: u32 = 0x2E;
    const F4: u32 = 0x73;
    const F5: u32 = 0x74;
    const F6: u32 = 0x75;
    const F11: u32 = 0x7A;
    const B: u32 = b'B' as u32;
    const D: u32 = b'D' as u32;
    const H: u32 = b'H' as u32;
    const L: u32 = b'L' as u32;
    const O: u32 = b'O' as u32;
    const R: u32 = b'R' as u32;
    const T: u32 = b'T' as u32;
    const W: u32 = b'W' as u32;
    const N1: u32 = b'1' as u32;
    const N8: u32 = b'8' as u32;
    const N9: u32 = b'9' as u32;
    Some(match (m.ctrl, m.shift, m.alt, key) {
        (true, false, false, L) | (false, false, true, D) | (false, false, false, F6) => Command::FocusAddress,
        (false, false, true, LEFT) => Command::Back,
        (false, false, true, RIGHT) => Command::Forward,
        (true, false, false, R) | (false, false, false, F5) => Command::Reload,
        (true, true, false, R) | (true, false, false, F5) | (false, true, false, F5) => Command::HardReload,
        (true, false, false, T) => Command::NewTab,
        (true, false, false, W | F4) => Command::CloseTab,
        (true, true, false, T) => Command::ReopenTab,
        (true, false, false, TAB | PAGE_DOWN) => Command::NextTab,
        (true, true, false, TAB) | (true, false, false, PAGE_UP) => Command::PreviousTab,
        (true, false, false, N1..=N8) => Command::SelectTab((key - N1) as usize),
        (true, false, false, NUMPAD1..=NUMPAD8) => Command::SelectTab((key - NUMPAD1) as usize),
        (true, false, false, N9 | NUMPAD9) => Command::LastTab,
        (false, false, false, F11) => Command::Fullscreen,
        (true, false, false, B) => Command::ToggleLayout,
        (true, true, false, B) => Command::ToggleSidebar,
        (true, false, false, H) => Command::History,
        (true, true, false, O) => Command::Bookmarks,
        (true, false, false, D) => Command::BookmarkPage,
        (true, true, false, D) => Command::ToggleBar,
        (true, true, false, DELETE) => Command::ClearData,
        (false, true, false, ESCAPE) => Command::Monitor,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn m(ctrl: bool, shift: bool, alt: bool) -> Mods {
        Mods { ctrl, shift, alt }
    }
    const CTRL: Mods = m(true, false, false);

    #[test]
    fn shortcuts() {
        assert_eq!(command_for(b'L' as u32, CTRL), Some(Command::FocusAddress));
        assert_eq!(command_for(0x25, m(false, false, true)), Some(Command::Back));
        assert_eq!(command_for(b'R' as u32, m(true, true, false)), Some(Command::HardReload));
        assert_eq!(command_for(0x74, Mods::default()), Some(Command::Reload));
        assert_eq!(command_for(b'B' as u32, CTRL), Some(Command::ToggleLayout));
        assert_eq!(command_for(b'T' as u32, CTRL), Some(Command::NewTab));
        assert_eq!(command_for(b'T' as u32, m(true, true, false)), Some(Command::ReopenTab));
        assert_eq!(command_for(0x09, m(true, true, false)), Some(Command::PreviousTab));
        assert_eq!(command_for(b'1' as u32, CTRL), Some(Command::SelectTab(0)));
        assert_eq!(command_for(b'8' as u32, CTRL), Some(Command::SelectTab(7)));
        assert_eq!(command_for(b'9' as u32, CTRL), Some(Command::LastTab));
        assert_eq!(command_for(b'H' as u32, CTRL), Some(Command::History));
        assert_eq!(command_for(b'D' as u32, CTRL), Some(Command::BookmarkPage));
        assert_eq!(command_for(b'D' as u32, m(false, false, true)), Some(Command::FocusAddress));
    }

    #[test]
    fn altgr_and_plain_typing_are_left_alone() {
        // AltGr arrives as Ctrl+Alt and types characters on many keyboard layouts.
        for key in *b"LDTWBHO19" {
            assert_eq!(command_for(key as u32, m(true, false, true)), None);
            assert_eq!(command_for(key as u32, Mods::default()), None);
        }
        assert_eq!(command_for(0x09, Mods::default()), None);
        assert_eq!(command_for(0x25, Mods::default()), None);
    }
}
