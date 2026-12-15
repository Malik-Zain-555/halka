//! The right-click menu on a tab.

use crate::{ChromeState, SiteView, TabView, UiEvent};
use browser_core::{bar::BarItem, commands::Command, sites::Colors};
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
    choose(hwnd, at, TPM_LEFTALIGN, &items.map(|i| i.map(|(text, on, event)| (text, on, text == AWAKE && (tab.awake || tab.pinned), event))))
}

/// The browser's own menu. `at` is its top right corner.
pub fn show_main(hwnd: HWND, at: POINT, state: &ChromeState) -> Option<UiEvent> {
    let item = |text, command| Some((text, true, false, UiEvent::Command(command)));
    let colors = |text, c: Colors| Some((text, true, state.settings.colors == c, UiEvent::Command(Command::SetColors(c))));
    let starred = state.starred == Some(true);
    let mark = if starred { "Remove bookmark\tCtrl+D" } else { "Bookmark this page\tCtrl+D" };
    let items = [
        item("New tab\tCtrl+T", Command::NewTab),
        Some(("Reopen closed tab\tCtrl+Shift+T", state.can_reopen, false, UiEvent::Command(Command::ReopenTab))),
        None,
        item("History\tCtrl+H", Command::History),
        item("Bookmarks\tCtrl+Shift+O", Command::Bookmarks),
        Some((mark, state.starred.is_some(), false, UiEvent::Command(Command::BookmarkPage))),
        None,
        Some(("Show bookmarks bar\tCtrl+Shift+D", true, state.settings.bar, UiEvent::Command(Command::ToggleBar))),
        None,
        colors("Websites: follow Windows (light or dark)", Colors::FollowWindows),
        colors("Websites: always dark", Colors::Dark),
        colors("Websites: always light", Colors::Light),
        None,
        Some(("Block ads", true, state.settings.block_ads, UiEvent::Command(Command::ToggleAds))),
        Some(("Search suggestions while typing", true, state.settings.search_suggestions, UiEvent::Command(Command::ToggleSearchSuggestions))),
        Some(("Offer to save passwords", true, state.settings.passwords, UiEvent::Command(Command::TogglePasswords))),
        None,
        item("Clear browsing data...\tCtrl+Shift+Del", Command::ClearData),
        item("Resource monitor\tShift+Esc", Command::Monitor),
    ];
    choose(hwnd, at, TPM_RIGHTALIGN, &items)
}

/// Bookmarks from the bar, with folders as submenus. Returns the address chosen.
pub fn show_pages(hwnd: HWND, at: POINT, items: &[BarItem]) -> Option<String> {
    let mut urls: Vec<&str> = Vec::new();
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for item in items {
            match item {
                BarItem::Page(p) => {
                    urls.push(&p.url);
                    let _ = AppendMenuW(menu, MF_STRING, urls.len(), &HSTRING::from(menu_text(item.label())));
                }
                BarItem::Folder { name, pages } => {
                    let Ok(inner) = CreatePopupMenu() else { continue };
                    for p in pages {
                        urls.push(&p.url);
                        let label = if p.title.is_empty() { &p.url } else { &p.title };
                        let _ = AppendMenuW(inner, MF_STRING, urls.len(), &HSTRING::from(menu_text(label)));
                    }
                    let _ = AppendMenuW(menu, MF_POPUP, inner.0 as usize, &HSTRING::from(menu_text(name)));
                }
            }
        }
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN, at.x, at.y, None, hwnd, None).0;
        // Destroys the submenus with it.
        let _ = DestroyMenu(menu);
        let index = usize::try_from(chosen).ok()?.checked_sub(1)?;
        urls.get(index).map(|u| u.to_string())
    }
}

/// Choices for the site of the page on screen.
pub fn show_site(hwnd: HWND, at: POINT, site: &SiteView, blocking: bool) -> Option<UiEvent> {
    let heading = menu_text(&site.host);
    let items = [
        Some((heading.as_str(), false, false, UiEvent::SiteReset)),
        None,
        Some(("Dark on this site", true, site.dark, UiEvent::SiteDark(!site.dark))),
        Some(("Block ads on this site", blocking, site.block_ads, UiEvent::SiteAds(!site.block_ads))),
        None,
        Some(("Use the usual settings here", site.custom, false, UiEvent::SiteReset)),
    ];
    choose_text(hwnd, at, TPM_LEFTALIGN, &items)
}

/// The right-click menu on a bookmark on the bar.
pub fn show_bookmark(hwnd: HWND, at: POINT, url: &str) -> Option<UiEvent> {
    let items = [
        Some(("Open in new tab", true, false, UiEvent::BarOpen { url: url.into(), new_tab: true })),
        None,
        Some(("Remove bookmark", true, false, UiEvent::BarRemove(url.into()))),
    ];
    choose(hwnd, at, TPM_LEFTALIGN, &items)
}

/// Long titles are cut, and "&" would otherwise underline the next letter.
fn menu_text(text: &str) -> String {
    let short: String = text.chars().take(60).collect();
    let short = if short.len() < text.len() { format!("{short}...") } else { short };
    short.replace('&', "&&")
}

/// Text, whether it can be chosen, whether it is ticked, and what it does. `None` is a line.
type Item = Option<(&'static str, bool, bool, UiEvent)>;

/// The same, with text made at run time.
fn choose_text(hwnd: HWND, at: POINT, align: TRACK_POPUP_MENU_FLAGS, items: &[Option<(&str, bool, bool, UiEvent)>]) -> Option<UiEvent> {
    let owned: Vec<Item> = items.iter().map(|i| i.as_ref().map(|(t, e, c, ev)| (&*Box::leak(t.to_string().into_boxed_str()), *e, *c, ev.clone()))).collect();
    choose(hwnd, at, align, &owned)
}

fn choose(hwnd: HWND, at: POINT, align: TRACK_POPUP_MENU_FLAGS, items: &[Item]) -> Option<UiEvent> {
    let chosen = unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (i, item) in items.iter().enumerate() {
            let _ = match item {
                Some((text, enabled, ticked, _)) => {
                    let mut flags = if *enabled { MF_STRING } else { MF_STRING | MF_GRAYED };
                    if *ticked {
                        flags |= MF_CHECKED;
                    }
                    AppendMenuW(menu, flags, i + 1, &HSTRING::from(*text))
                }
                None => AppendMenuW(menu, MF_SEPARATOR, 0, None),
            };
        }
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | align, at.x, at.y, None, hwnd, None).0;
        let _ = DestroyMenu(menu);
        chosen
    };
    let index = usize::try_from(chosen).ok()?.checked_sub(1)?;
    items.get(index)?.as_ref().map(|(.., event)| event.clone())
}
