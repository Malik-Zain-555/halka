//! All the menus.

use crate::{Ask, ChromeState, SiteView, TabView, UiEvent, keys_of};
use browser_core::{bar::BarItem, commands::Command, sites::{Colors, Permission}};
use windows::{
    Win32::{
        Foundation::*,
        UI::WindowsAndMessaging::*,
    },
    core::HSTRING,
};

/// Text with the command's shortcut at the right end of the menu.
fn keyed(text: &str, command: Command) -> String {
    keys_of(command).map_or_else(|| text.to_owned(), |keys| format!("{text}\t{keys}"))
}

fn command(text: &str, c: Command, enabled: bool) -> Item {
    choice(&keyed(text, c), enabled, false, UiEvent::Command(c))
}

fn choice(text: &str, enabled: bool, ticked: bool, event: UiEvent) -> Item {
    Item::Choice { text: text.into(), enabled, ticked, event }
}

/// Shows the menu at a screen position and returns what was chosen.
pub fn show(hwnd: HWND, at: POINT, tab: &TabView, state: &ChromeState) -> Option<UiEvent> {
    let id = tab.id;
    let others = state.tabs.iter().any(|t| t.id != id && !t.pinned);
    let active = state.active_tab().is_some_and(|t| t.id == id);
    let items = [
        command("New tab", Command::NewTab, true),
        command("Reopen closed tab", Command::ReopenTab, state.can_reopen),
        Item::Line,
        choice("Reload", true, false, UiEvent::TabReload(id)),
        choice(if tab.pinned { "Unpin tab" } else { "Pin tab" }, true, false, UiEvent::TabPinned(id, !tab.pinned)),
        choice(if tab.muted { "Unmute tab" } else { "Mute tab" }, true, false, UiEvent::TabMuted(id, !tab.muted)),
        choice("Keep running in background", !tab.pinned, tab.awake || tab.pinned, UiEvent::TabAwake(id, !tab.awake)),
        choice("Unload from memory", tab.loaded && !active, false, UiEvent::TabUnloaded(id)),
        command("Resource monitor", Command::Monitor, true),
        Item::Line,
        choice(&keyed("Close tab", Command::CloseTab), true, false, UiEvent::TabClosed(id)),
        choice("Close other tabs", others, false, UiEvent::CloseOthers(id)),
    ];
    choose(hwnd, at, TPM_LEFTALIGN, &items)
}

const APPEARANCES: [(&str, Colors); 3] = [("&System", Colors::FollowWindows), ("&Light", Colors::Light), ("&Dark", Colors::Dark)];

/// The browser's own menu. `at` is its top right corner.
pub fn show_main(hwnd: HWND, at: POINT, state: &ChromeState) -> Option<UiEvent> {
    let starred = state.starred == Some(true);
    let page = state.starred.is_some();
    let usual = state.zoom.map_or("Usual size".to_owned(), |z| format!("Usual size (now {z}%)"));
    let items = [
        command("New tab", Command::NewTab, true),
        command("Reopen closed tab", Command::ReopenTab, state.can_reopen),
        Item::Line,
        command("History", Command::History, true),
        command("Bookmarks", Command::Bookmarks, true),
        command("Downloads", Command::Downloads, true),
        command(if starred { "Remove bookmark" } else { "Bookmark this page" }, Command::BookmarkPage, page),
        Item::Line,
        command("Find in page", Command::Find, page),
        command("Zoom in", Command::ZoomIn, page),
        command("Zoom out", Command::ZoomOut, page),
        command(&usual, Command::ZoomReset, state.zoom.is_some()),
        Item::Line,
        choice(&keyed("Show bookmarks bar", Command::ToggleBar), true, state.settings.bar, UiEvent::Command(Command::ToggleBar)),
        Item::More("Appearance".into(), APPEARANCES.map(|(text, c)| choice(text, true, state.settings.colors == c, UiEvent::AppearanceChosen(c))).into()),
        command("Clear browsing data...", Command::ClearData, true),
        command("Resource monitor", Command::Monitor, true),
        command("Settings...", Command::Settings, true),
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
    let mut items = vec![
        choice(&menu_text(&site.host), false, false, UiEvent::SiteReset),
        Item::Line,
        choice("Dark on this site", true, site.dark, UiEvent::SiteDark(!site.dark)),
        choice("Block ads on this site", blocking, site.block_ads, UiEvent::SiteAds(!site.block_ads)),
        Item::Line,
    ];
    items.extend(site.may.iter().map(|(p, now)| {
        let option = |text: &str, may: Option<bool>| choice(text, true, *now == may, UiEvent::SiteMay(*p, may));
        let state = match now {
            None => "ask",
            Some(true) => "allowed",
            Some(false) => "blocked",
        };
        let options = vec![option("&Ask first", None), option("A&llow", Some(true)), option("&Block", Some(false))];
        Item::More(format!("{}: {state}", p.label()), options)
    }));
    items.extend([Item::Line, choice("Use the usual settings here", site.custom, false, UiEvent::SiteReset)]);
    choose(hwnd, at, TPM_LEFTALIGN, &items)
}

/// What to do about a tab that a page wasn't allowed to open.
pub fn show_blocked(hwnd: HWND, at: POINT, site: &str) -> Option<UiEvent> {
    let items = [
        choice(&format!("&Open {} this time", menu_text(site)), true, false, UiEvent::AllowPopup),
        choice("&Always let this site open other sites", true, false, UiEvent::SiteMay(Permission::Popups, Some(true))),
    ];
    choose(hwnd, at, TPM_LEFTALIGN, &items)
}

/// The bar above the page, for the keyboard.
pub fn show_ask(hwnd: HWND, at: POINT, ask: &Ask) -> Option<UiEvent> {
    let mut items = vec![choice(&ask.text.replace('&', "&&"), false, false, UiEvent::Answered { ask: ask.id, button: None }), Item::Line];
    let answers = ask.buttons.iter().enumerate();
    items.extend(answers.map(|(i, text)| choice(&format!("&{text}"), true, false, UiEvent::Answered { ask: ask.id, button: Some(i) })));
    items.push(choice("&Not now", true, false, UiEvent::Answered { ask: ask.id, button: None }));
    choose(hwnd, at, TPM_LEFTALIGN, &items)
}

/// The right-click menu on a bookmark on the bar.
pub fn show_bookmark(hwnd: HWND, at: POINT, url: &str) -> Option<UiEvent> {
    let items = [
        choice("Open in new tab", true, false, UiEvent::BarOpen { url: url.into(), new_tab: true }),
        Item::Line,
        choice("Remove bookmark", true, false, UiEvent::BarRemove(url.into())),
    ];
    choose(hwnd, at, TPM_LEFTALIGN, &items)
}

/// Long titles are cut, and "&" would otherwise underline the next letter.
fn menu_text(text: &str) -> String {
    let short: String = text.chars().take(60).collect();
    let short = if short.len() < text.len() { format!("{short}...") } else { short };
    short.replace('&', "&&")
}

enum Item {
    Choice { text: String, enabled: bool, ticked: bool, event: UiEvent },
    /// Opens a menu of its own.
    More(String, Vec<Item>),
    Line,
}

/// Adds the items to a menu. Each choice gets the number of its event, counted from one.
fn fill<'a>(menu: HMENU, items: &'a [Item], events: &mut Vec<&'a UiEvent>) {
    for item in items {
        let _ = match item {
            Item::Choice { text, enabled, ticked, event } => {
                events.push(event);
                let mut flags = if *enabled { MF_STRING } else { MF_STRING | MF_GRAYED };
                if *ticked {
                    flags |= MF_CHECKED;
                }
                unsafe { AppendMenuW(menu, flags, events.len(), &HSTRING::from(text)) }
            }
            Item::More(text, inside) => unsafe { CreatePopupMenu() }.and_then(|inner| {
                fill(inner, inside, events);
                unsafe { AppendMenuW(menu, MF_POPUP, inner.0 as usize, &HSTRING::from(text)) }
            }),
            Item::Line => unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, None) },
        };
    }
}

fn choose(hwnd: HWND, at: POINT, align: TRACK_POPUP_MENU_FLAGS, items: &[Item]) -> Option<UiEvent> {
    let mut events = Vec::new();
    let chosen = unsafe {
        let menu = CreatePopupMenu().ok()?;
        fill(menu, items, &mut events);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | align, at.x, at.y, None, hwnd, None).0;
        // Destroys the menus inside it too.
        let _ = DestroyMenu(menu);
        chosen
    };
    let index = usize::try_from(chosen).ok()?.checked_sub(1)?;
    events.get(index).map(|e| (*e).clone())
}
