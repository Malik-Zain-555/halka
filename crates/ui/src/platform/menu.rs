//! The right-click menu on a tab.

use crate::{ChromeState, TabView, UiEvent};
use browser_core::commands::Command;
use windows::{
    Win32::{
        Foundation::*,
        UI::WindowsAndMessaging::*,
    },
    core::HSTRING,
};

const AWAKE: &str = "Keep running in background";

/// Shows the menu at a screen position and returns what was chosen.
pub fn show(hwnd: HWND, at: POINT, tab: &TabView, state: &ChromeState) -> Option<UiEvent> {
    let id = tab.id;
    let others = state.tabs.iter().any(|t| t.id != id && !t.pinned);
    let active = state.active_tab().is_some_and(|t| t.id == id);
    let items = [
        Some(("New tab\tCtrl+T", true, UiEvent::Command(Command::NewTab))),
        Some(("Reopen closed tab\tCtrl+Shift+T", state.can_reopen, UiEvent::Command(Command::ReopenTab))),
        None,
        Some(("Reload", true, UiEvent::TabReload(id))),
        Some((if tab.pinned { "Unpin tab" } else { "Pin tab" }, true, UiEvent::TabPinned(id, !tab.pinned))),
        Some((if tab.muted { "Unmute tab" } else { "Mute tab" }, true, UiEvent::TabMuted(id, !tab.muted))),
        Some((AWAKE, !tab.pinned, UiEvent::TabAwake(id, !tab.awake))),
        Some(("Unload from memory", tab.loaded && !active, UiEvent::TabUnloaded(id))),
        Some(("Resource monitor\tShift+Esc", true, UiEvent::Command(Command::Monitor))),
        None,
        Some(("Close tab\tCtrl+W", true, UiEvent::TabClosed(id))),
        Some(("Close other tabs", others, UiEvent::CloseOthers(id))),
    ];
    let chosen = unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (i, item) in items.iter().enumerate() {
            let _ = match item {
                Some((text, enabled, _)) => {
                    let mut flags = if *enabled { MF_STRING } else { MF_STRING | MF_GRAYED };
                    if *text == AWAKE && (tab.awake || tab.pinned) {
                        flags |= MF_CHECKED;
                    }
                    AppendMenuW(menu, flags, i + 1, &HSTRING::from(*text))
                }
                None => AppendMenuW(menu, MF_SEPARATOR, 0, None),
            };
        }
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, None, hwnd, None).0;
        let _ = DestroyMenu(menu);
        chosen
    };
    let index = usize::try_from(chosen).ok()?.checked_sub(1)?;
    items.into_iter().nth(index)?.map(|(_, _, event)| event)
}
