//! Keyboard shortcuts, shared by the window and the page so both behave the same.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    FocusAddress,
    Back,
    Forward,
    Reload,
    HardReload,
    Stop,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// `key` is a Windows virtual-key code; letters and digits equal their ASCII capitals.
pub fn command_for(key: u32, m: Mods) -> Option<Command> {
    const F5: u32 = 0x74;
    const F6: u32 = 0x75;
    const LEFT: u32 = 0x25;
    const RIGHT: u32 = 0x27;
    const L: u32 = b'L' as u32;
    const R: u32 = b'R' as u32;
    const D: u32 = b'D' as u32;
    Some(match (m.ctrl, m.shift, m.alt, key) {
        (true, false, false, L) | (false, false, true, D) | (false, false, false, F6) => Command::FocusAddress,
        (false, false, true, LEFT) => Command::Back,
        (false, false, true, RIGHT) => Command::Forward,
        (true, false, false, R) | (false, false, false, F5) => Command::Reload,
        (true, true, false, R) | (true, false, false, F5) | (false, true, false, F5) => Command::HardReload,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn m(ctrl: bool, shift: bool, alt: bool) -> Mods {
        Mods { ctrl, shift, alt }
    }

    #[test]
    fn shortcuts() {
        assert_eq!(command_for(b'L' as u32, m(true, false, false)), Some(Command::FocusAddress));
        assert_eq!(command_for(0x25, m(false, false, true)), Some(Command::Back));
        assert_eq!(command_for(b'R' as u32, m(true, true, false)), Some(Command::HardReload));
        assert_eq!(command_for(0x74, m(false, false, false)), Some(Command::Reload));
    }

    #[test]
    fn altgr_and_plain_typing_are_left_alone() {
        // AltGr arrives as Ctrl+Alt and types characters on many keyboard layouts.
        assert_eq!(command_for(b'L' as u32, m(true, false, true)), None);
        assert_eq!(command_for(b'D' as u32, m(true, false, true)), None);
        assert_eq!(command_for(b'L' as u32, m(false, false, false)), None);
        assert_eq!(command_for(0x25, m(false, false, false)), None);
    }
}
