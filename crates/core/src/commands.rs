//! Keyboard shortcuts, shared by the window and the page so both behave the same, and changing them.

use std::sync::RwLock;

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
    Find,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Downloads,
    Settings,
    /// Answers what the bar above the page asks, from the keyboard.
    Answer,
    /// Asks Google's AI Mode about what is typed in the address bar, or opens it.
    AiMode,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// A key with what is held down with it. `key` is a Windows virtual-key code; letters and digits equal their ASCII capitals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub key: u32,
    pub mods: Mods,
}

mod key {
    pub const BACKSPACE: u32 = 0x08;
    pub const TAB: u32 = 0x09;
    pub const ENTER: u32 = 0x0D;
    pub const ESCAPE: u32 = 0x1B;
    pub const SPACE: u32 = 0x20;
    pub const PAGE_UP: u32 = 0x21;
    pub const PAGE_DOWN: u32 = 0x22;
    pub const END: u32 = 0x23;
    pub const HOME: u32 = 0x24;
    pub const LEFT: u32 = 0x25;
    pub const UP: u32 = 0x26;
    pub const RIGHT: u32 = 0x27;
    pub const DOWN: u32 = 0x28;
    pub const INSERT: u32 = 0x2D;
    pub const DELETE: u32 = 0x2E;
    pub const NUMPAD0: u32 = 0x60;
    pub const NUMPAD1: u32 = 0x61;
    pub const NUMPAD9: u32 = 0x69;
    pub const NUMPAD_PLUS: u32 = 0x6B;
    pub const NUMPAD_MINUS: u32 = 0x6D;
    pub const F1: u32 = 0x70;
    pub const F4: u32 = 0x73;
    pub const F5: u32 = 0x74;
    pub const F6: u32 = 0x75;
    pub const F11: u32 = 0x7A;
    pub const F24: u32 = 0x87;
    pub const PLUS: u32 = 0xBB;
    pub const COMMA: u32 = 0xBC;
    pub const MINUS: u32 = 0xBD;
    pub const PERIOD: u32 = 0xBE;
}

const fn ctrl(key: u32) -> Shortcut {
    Shortcut { key, mods: Mods { ctrl: true, shift: false, alt: false } }
}
const fn ctrl_shift(key: u32) -> Shortcut {
    Shortcut { key, mods: Mods { ctrl: true, shift: true, alt: false } }
}
const fn alt(key: u32) -> Shortcut {
    Shortcut { key, mods: Mods { ctrl: false, shift: false, alt: true } }
}
const fn alt_shift(key: u32) -> Shortcut {
    Shortcut { key, mods: Mods { ctrl: false, shift: true, alt: true } }
}
const fn shift(key: u32) -> Shortcut {
    Shortcut { key, mods: Mods { ctrl: false, shift: true, alt: false } }
}
const fn plain(key: u32) -> Shortcut {
    Shortcut { key, mods: Mods { ctrl: false, shift: false, alt: false } }
}

/// A command whose keys can be changed.
pub struct Action {
    pub command: Command,
    /// Names it in saved settings. Never change these.
    pub id: &'static str,
    pub label: &'static str,
    usual: &'static [Shortcut],
}

const fn action(command: Command, id: &'static str, label: &'static str, usual: &'static [Shortcut]) -> Action {
    Action { command, id, label, usual }
}

/// In the order of the list in the settings.
pub const ACTIONS: [Action; 30] = [
    action(Command::NewTab, "new-tab", "New tab", &[ctrl(b'T' as u32)]),
    action(Command::CloseTab, "close-tab", "Close tab", &[ctrl(b'W' as u32), ctrl(key::F4)]),
    action(Command::ReopenTab, "reopen-tab", "Reopen closed tab", &[ctrl_shift(b'T' as u32)]),
    action(Command::NextTab, "next-tab", "Next tab", &[ctrl(key::TAB), ctrl(key::PAGE_DOWN)]),
    action(Command::PreviousTab, "previous-tab", "Previous tab", &[ctrl_shift(key::TAB), ctrl(key::PAGE_UP)]),
    action(Command::FocusAddress, "address", "Go to the address bar", &[ctrl(b'L' as u32), alt(b'D' as u32), plain(key::F6)]),
    action(Command::Back, "back", "Back", &[alt(key::LEFT)]),
    action(Command::Forward, "forward", "Forward", &[alt(key::RIGHT)]),
    action(Command::Reload, "reload", "Reload", &[plain(key::F5), ctrl(b'R' as u32)]),
    action(Command::HardReload, "hard-reload", "Reload everything, skipping saved files", &[ctrl_shift(b'R' as u32), ctrl(key::F5), shift(key::F5)]),
    action(Command::Find, "find", "Find in page", &[ctrl(b'F' as u32)]),
    action(Command::ZoomIn, "zoom-in", "Zoom in", &[ctrl(key::PLUS), ctrl_shift(key::PLUS), ctrl(key::NUMPAD_PLUS)]),
    action(Command::ZoomOut, "zoom-out", "Zoom out", &[ctrl(key::MINUS), ctrl_shift(key::MINUS), ctrl(key::NUMPAD_MINUS)]),
    action(Command::ZoomReset, "zoom-reset", "Usual size", &[ctrl(b'0' as u32), ctrl(key::NUMPAD0)]),
    action(Command::ToggleLayout, "layout", "Tabs on top or at the side", &[ctrl(b'B' as u32)]),
    action(Command::ToggleSidebar, "sidebar", "Show or hide titles in the sidebar", &[ctrl_shift(b'B' as u32)]),
    action(Command::BookmarkPage, "bookmark", "Bookmark this page", &[ctrl(b'D' as u32)]),
    action(Command::Bookmarks, "bookmarks", "Bookmarks", &[ctrl_shift(b'O' as u32)]),
    action(Command::ToggleBar, "bookmarks-bar", "Show or hide the bookmarks bar", &[ctrl_shift(b'D' as u32)]),
    action(Command::History, "history", "History", &[ctrl(b'H' as u32)]),
    action(Command::Downloads, "downloads", "Downloads", &[ctrl(b'J' as u32)]),
    action(Command::ClearData, "clear-data", "Clear browsing data", &[ctrl_shift(key::DELETE)]),
    action(Command::Monitor, "monitor", "Resource monitor", &[shift(key::ESCAPE)]),
    action(Command::Fullscreen, "fullscreen", "Full screen", &[plain(key::F11)]),
    action(Command::Settings, "settings", "Settings", &[ctrl(key::COMMA)]),
    action(Command::AiMode, "ai-mode", "Ask Google AI Mode", &[ctrl_shift(b'K' as u32)]),
    action(Command::Answer, "answer", "Answer the bar above the page", &[alt_shift(b'A' as u32)]),
    action(Command::LastTab, "last-tab", "Last tab", &[ctrl(b'9' as u32), ctrl(key::NUMPAD9)]),
    action(Command::Stop, "stop", "Stop loading", &[]),
    action(Command::SelectTab(0), "first-tab", "First tab", &[ctrl(b'1' as u32), ctrl(key::NUMPAD1)]),
];

impl Shortcut {
    /// As one number, for saving.
    pub fn code(self) -> u32 {
        let m = self.mods;
        self.key & 0xFFFF | (m.ctrl as u32) << 16 | (m.shift as u32) << 17 | (m.alt as u32) << 18
    }
    pub fn from_code(code: u32) -> Shortcut {
        let on = |bit: u32| code & (1 << bit) != 0;
        Shortcut { key: code & 0xFFFF, mods: Mods { ctrl: on(16), shift: on(17), alt: on(18) } }
    }

    /// For people, such as "Ctrl+Shift+T". `None` for keys that have no name here.
    pub fn label(self) -> Option<String> {
        let name = match self.key {
            k @ (0x30..=0x39 | 0x41..=0x5A) => char::from_u32(k)?.to_string(),
            k @ key::F1..=key::F24 => format!("F{}", k - key::F1 + 1),
            k @ key::NUMPAD0..=key::NUMPAD9 => format!("Num {}", k - key::NUMPAD0),
            k => match k {
                key::BACKSPACE => "Backspace",
                key::TAB => "Tab",
                key::ENTER => "Enter",
                key::ESCAPE => "Esc",
                key::SPACE => "Space",
                key::PAGE_UP => "Page Up",
                key::PAGE_DOWN => "Page Down",
                key::END => "End",
                key::HOME => "Home",
                key::LEFT => "Left",
                key::UP => "Up",
                key::RIGHT => "Right",
                key::DOWN => "Down",
                key::INSERT => "Ins",
                key::DELETE => "Del",
                key::NUMPAD_PLUS => "Num +",
                key::NUMPAD_MINUS => "Num -",
                key::PLUS => "+",
                key::COMMA => ",",
                key::MINUS => "-",
                key::PERIOD => ".",
                _ => return None,
            }
            .into(),
        };
        let m = self.mods;
        let held = [(m.ctrl, "Ctrl+"), (m.alt, "Alt+"), (m.shift, "Shift+")];
        Some(held.into_iter().filter(|(on, _)| *on).map(|(_, t)| t).collect::<String>() + &name)
    }

    /// Why this can't be used for a command, if it can't: it would get in the way of typing, or Windows needs it.
    pub fn trouble(self) -> Option<&'static str> {
        let m = self.mods;
        let function = (key::F1..=key::F24).contains(&self.key);
        if self.label().is_none() {
            Some("That key can't be used.")
        } else if m.ctrl && m.alt {
            Some("Ctrl+Alt types letters on many keyboards, so it can't be used.")
        } else if !m.ctrl && !m.alt && !function && !(m.shift && self.key == key::ESCAPE) {
            Some("Hold Ctrl or Alt with the key, or use a key such as F8.")
        } else if m.ctrl && !m.shift && matches!(self.key as u8, b'A' | b'C' | b'V' | b'X' | b'Y' | b'Z') && self.key < 0x60 {
            Some("Ctrl+A, C, V, X, Y and Z are needed for editing text.")
        } else if m.ctrl && !m.shift && matches!(self.key, 0x31..=0x39 | key::NUMPAD1..=key::NUMPAD9) {
            Some("Ctrl+1 to Ctrl+9 always pick a tab.")
        } else if m.alt && matches!(self.key, key::F4 | key::TAB | key::ESCAPE | key::SPACE) || matches!(self.key, key::ENTER | key::SPACE | key::BACKSPACE) {
            Some("Windows or the page needs that one.")
        } else {
            None
        }
    }
}

/// Which keys do what: the usual ones, and the user's own changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keymap {
    /// The command has only this shortcut, or with `None` no shortcut at all.
    own: Vec<(Command, Option<Shortcut>)>,
}

impl Keymap {
    pub const fn new() -> Keymap {
        Keymap { own: Vec::new() }
    }

    /// Unknown names, from a newer version for example, are left out.
    pub fn from_saved(saved: impl IntoIterator<Item = (String, Option<u32>)>) -> Keymap {
        let own = saved.into_iter().filter_map(|(id, code)| {
            let shortcut = code.map(Shortcut::from_code);
            let command = ACTIONS.iter().find(|a| a.id == id)?.command;
            shortcut.is_none_or(|s| s.trouble().is_none()).then_some((command, shortcut))
        });
        Keymap { own: own.collect() }
    }

    pub fn to_save(&self) -> Vec<(String, Option<u32>)> {
        let id = |c: &Command| ACTIONS.iter().find(|a| a.command == *c).map(|a| a.id.to_owned());
        self.own.iter().filter_map(|(c, s)| Some((id(c)?, s.map(Shortcut::code)))).collect()
    }

    pub fn find(&self, s: Shortcut) -> Option<Command> {
        if let Some((command, _)) = self.own.iter().find(|(_, own)| *own == Some(s)) {
            return Some(*command);
        }
        if s.mods == ctrl(0).mods && let Some(i) = [b'1' as u32, key::NUMPAD1].into_iter().find_map(|first| s.key.checked_sub(first).filter(|i| *i < 8)) {
            return Some(Command::SelectTab(i as usize));
        }
        let changed = |c: Command| self.own.iter().any(|(own, _)| *own == c);
        ACTIONS.iter().find(|a| a.usual.contains(&s) && !changed(a.command)).map(|a| a.command)
    }

    /// Every shortcut that leads to this command now, the main one first.
    pub fn keys(&self, command: Command) -> Vec<Shortcut> {
        if let Some((_, own)) = self.own.iter().find(|(c, _)| *c == command) {
            return own.iter().copied().collect();
        }
        let usual = ACTIONS.iter().find(|a| a.command == command).map_or(&[][..], |a| a.usual);
        usual.iter().copied().filter(|s| self.find(*s) == Some(command)).collect()
    }

    /// The main shortcut, for menus and hover texts.
    pub fn label(&self, command: Command) -> Option<String> {
        self.keys(command).first().and_then(|s| s.label())
    }

    /// Gives a command this shortcut instead of the ones it had, or with `None` takes them away.
    /// Another command that had it loses it.
    pub fn set(&mut self, command: Command, shortcut: Option<Shortcut>) {
        self.own.retain(|(c, _)| *c != command);
        for (_, other) in self.own.iter_mut().filter(|(_, s)| s.is_some() && *s == shortcut) {
            *other = None;
        }
        self.own.push((command, shortcut));
    }

    pub fn reset(&mut self, command: Command) {
        self.own.retain(|(c, _)| *c != command);
    }

    pub fn is_changed(&self, command: Command) -> bool {
        self.own.iter().any(|(c, _)| *c == command)
    }
}

/// The one in use. The window and the pages ask it in the middle of a key press, so it can't be passed along as an event.
static IN_USE: RwLock<Keymap> = RwLock::new(Keymap::new());

pub fn use_keymap(map: Keymap) {
    *IN_USE.write().unwrap_or_else(|e| e.into_inner()) = map;
}

pub fn keymap() -> Keymap {
    IN_USE.read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn command_for(key: u32, mods: Mods) -> Option<Command> {
    IN_USE.read().unwrap_or_else(|e| e.into_inner()).find(Shortcut { key, mods })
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

    #[test]
    fn every_action_has_its_own_name_and_usable_keys() {
        let map = Keymap::new();
        for (i, a) in ACTIONS.iter().enumerate() {
            assert!(ACTIONS[..i].iter().all(|b| b.id != a.id && b.command != a.command), "{}", a.id);
            for s in a.usual {
                assert_eq!(map.find(*s), Some(a.command), "{} {:?}", a.id, s.label());
                let picks_a_tab = matches!(a.command, Command::LastTab | Command::SelectTab(_));
                assert_eq!(s.trouble().is_some(), picks_a_tab, "{}", a.id);
                assert_eq!(Shortcut::from_code(s.code()), *s);
            }
            assert_eq!(map.keys(a.command), a.usual);
        }
        assert_eq!(map.label(Command::ReopenTab).as_deref(), Some("Ctrl+Shift+T"));
        assert_eq!(map.label(Command::Stop), None);
    }

    #[test]
    fn keys_can_be_changed_taken_over_and_put_back() {
        let mut map = Keymap::new();
        // Ctrl+B goes back to web editors.
        map.set(Command::ToggleLayout, Some(plain(0x77)));
        assert_eq!((map.find(ctrl(b'B' as u32)), map.find(plain(0x77))), (None, Some(Command::ToggleLayout)));
        // Taking a usual shortcut of another command leaves that one its others.
        map.set(Command::Find, Some(ctrl(b'R' as u32)));
        assert_eq!(map.find(ctrl(b'R' as u32)), Some(Command::Find));
        assert_eq!(map.keys(Command::Reload), [plain(key::F5)]);
        // Taking a changed one leaves the other command without.
        map.set(Command::History, Some(plain(0x77)));
        assert_eq!((map.find(plain(0x77)), map.keys(Command::ToggleLayout).len()), (Some(Command::History), 0));
        map.set(Command::Downloads, None);
        assert_eq!(map.find(ctrl(b'J' as u32)), None);
        assert_eq!(Keymap::from_saved(map.to_save()), map);
        for a in &ACTIONS {
            map.reset(a.command);
        }
        assert_eq!(map, Keymap::new());
    }

    #[test]
    fn keys_needed_for_typing_are_refused() {
        for bad in [plain(b'K' as u32), shift(b'K' as u32), ctrl(b'C' as u32), ctrl(b'5' as u32), alt(key::F4), ctrl(key::ENTER), plain(key::ESCAPE), plain(0x11)] {
            assert!(bad.trouble().is_some(), "{bad:?}");
        }
        assert!(Shortcut { key: b'K' as u32, mods: m(true, false, true) }.trouble().is_some());
        for good in [plain(0x77), ctrl(b'K' as u32), ctrl_shift(b'C' as u32), alt(b'X' as u32)] {
            assert_eq!(good.trouble(), None, "{good:?}");
        }
        let saved = [("find".to_owned(), Some(b'K' as u32)), ("no-such".to_owned(), None)];
        assert_eq!(Keymap::from_saved(saved), Keymap::new());
    }
}
