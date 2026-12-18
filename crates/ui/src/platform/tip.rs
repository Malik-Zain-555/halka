//! Hover text: full tab titles, and what each button does.

use super::Inner;
use crate::keys_of;
use browser_core::{
    commands::Command,
    layout::{Hit, Mode},
};
use std::cell::{Cell, RefCell};
use windows::{
    Win32::{
        Foundation::*,
        UI::{Controls::*, WindowsAndMessaging::*},
    },
    core::{PWSTR, w},
};

#[derive(Default)]
pub struct Tip {
    hwnd: Cell<HWND>,
    /// Windows reads the text after we return, so it has to live somewhere.
    text: RefCell<Vec<u16>>,
}

impl Tip {
    /// Covers both windows; the text is looked up each time it is about to be shown.
    pub fn create(&self, owner: &Inner) {
        unsafe {
            let parent = owner.hwnd.get();
            let style = WS_POPUP | WINDOW_STYLE(TTS_NOPREFIX | TTS_ALWAYSTIP);
            let Ok(tip) = CreateWindowExW(WINDOW_EX_STYLE(0), TOOLTIPS_CLASSW, None, style, 0, 0, 0, 0, Some(parent), None, None, None) else {
                return;
            };
            self.hwnd.set(tip);
            for window in [parent, owner.sidebar.hwnd.get()] {
                let tool = TTTOOLINFOW {
                    cbSize: size_of::<TTTOOLINFOW>() as u32,
                    uFlags: TTF_IDISHWND | TTF_SUBCLASS,
                    hwnd: parent,
                    uId: window.0 as usize,
                    // -1 means "ask me for the text".
                    lpszText: PWSTR(-1isize as *mut u16),
                    ..Default::default()
                };
                SendMessageW(tip, TTM_ADDTOOLW, None, Some(LPARAM(&tool as *const _ as isize)));
            }
            let _ = SendMessageW(tip, TTM_SETMAXTIPWIDTH, None, Some(LPARAM(owner.px(420.0) as isize)));
        }
    }

    pub fn apply_theme(&self, dark: bool) {
        let look = if dark { w!("DarkMode_Explorer") } else { w!("Explorer") };
        let _ = unsafe { SetWindowTheme(self.hwnd.get(), look, None) };
    }

    /// The mouse moved to something else: hide, and start waiting again.
    pub fn restart(&self) {
        unsafe { SendMessageW(self.hwnd.get(), TTM_POP, None, None) };
    }

    /// Answers the tooltip's question. Leaving the text empty shows nothing.
    pub fn fill(&self, owner: &Inner, lp: LPARAM) {
        let text = describe(owner);
        let mut wide: Vec<u16> = text.encode_utf16().take(300).collect();
        wide.push(0);
        self.text.replace(wide);
        unsafe { (*(lp.0 as *mut NMTTDISPINFOW)).lpszText = PWSTR(self.text.borrow_mut().as_mut_ptr()) };
    }
}

/// The text with the command's shortcut, if it has one.
fn keyed(text: &str, command: Command) -> String {
    keys_of(command).map_or_else(|| text.to_owned(), |keys| format!("{text} ({keys})"))
}

fn describe(owner: &Inner) -> String {
    let state = owner.state.borrow();
    if owner.drag.get().is_some_and(|d| d.moving) {
        return String::new();
    }
    let text = match owner.hover.get() {
        Hit::Tab(i) => return state.tabs.get(i).map(|t| t.shown_title().to_owned()).unwrap_or_default(),
        Hit::TabClose(_) => return keyed("Close tab", Command::CloseTab),
        Hit::TabAudio(i) if state.tabs.get(i).is_some_and(|t| t.muted) => "Unmute tab",
        Hit::TabAudio(_) => "Mute tab",
        Hit::NewTab => return keyed("New tab", Command::NewTab),
        Hit::ToggleLayout if state.layout.is_sidebar() => return keyed("Show tabs on top", Command::ToggleLayout),
        Hit::ToggleLayout => return keyed("Show tabs on the side", Command::ToggleLayout),
        Hit::ToggleSidebar if state.layout == Mode::SidebarNarrow => return keyed("Show titles", Command::ToggleSidebar),
        Hit::ToggleSidebar => return keyed("Show only icons", Command::ToggleSidebar),
        Hit::Back => return keyed("Back", Command::Back),
        Hit::Forward => return keyed("Forward", Command::Forward),
        Hit::Reload if state.loading() => "Stop",
        Hit::Reload => return keyed("Reload", Command::Reload),
        Hit::Star if state.starred == Some(true) => return keyed("Remove bookmark", Command::BookmarkPage),
        Hit::Star => return keyed("Bookmark this page", Command::BookmarkPage),
        Hit::AiMode => return keyed("Ask Google AI Mode about what you typed", Command::AiMode),
        Hit::Menu => "Menu",
        Hit::Site => "Colours, ad blocking and permissions for this site",
        Hit::AdsAllowed => "Ads are allowed on this site. Click to block them again.",
        Hit::Zoom => return keyed("Back to the usual size", Command::ZoomReset),
        Hit::Downloads => {
            let text = match state.downloads {
                Some(d) if d.running > 0 => d.percent.map_or("Downloading".into(), |p| format!("Downloading: {p}%")),
                Some(d) if d.waiting > 0 => "A download asks whether to keep it".into(),
                _ => "Downloads".into(),
            };
            return keyed(&text, Command::Downloads);
        }
        Hit::BarMore => "More bookmarks",
        Hit::BarItem(i) => {
            return match state.bar.as_ref().and_then(|b| b.get(i)) {
                Some(browser_core::bar::BarItem::Page(p)) => format!("{}\n{}", p.title, p.url),
                Some(item) => item.label().to_owned(),
                None => String::new(),
            };
        }
        Hit::AskButton(_) => return keys_of(Command::Answer).map(|k| format!("From the keyboard: {k}")).unwrap_or_default(),
        Hit::AskClose => "Not now",
        Hit::BlockedPopup => "This page tried to open another site. Click for choices.",
        _ => "",
    };
    text.into()
}
