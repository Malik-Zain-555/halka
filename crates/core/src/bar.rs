//! The bookmarks bar under the address bar, and the settings that go with the menu.

use crate::{bookmarks::Bookmark, input::Engine, sites::Colors};

/// What other browsers call the folder shown in their bar. Its contents come first, without the folder.
const BAR_FOLDERS: &[&str] = &["Bookmarks bar", "Favorites bar", "Favourites bar", "Bookmarks Toolbar", "Bookmarks toolbar"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub url: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BarItem {
    Page(Page),
    /// Opens a list of everything in the folder, folders inside it included.
    Folder { name: String, pages: Vec<Page> },
}

impl BarItem {
    pub fn label(&self) -> &str {
        match self {
            BarItem::Page(p) if p.title.is_empty() => &p.url,
            BarItem::Page(p) => &p.title,
            BarItem::Folder { name, .. } => name,
        }
    }
}

/// Bookmarks in no folder, and those in another browser's bar folder, in their order. Other folders become one
/// button each, in the place of their first bookmark.
pub fn bar_items(all: &[Bookmark]) -> Vec<BarItem> {
    let mut out: Vec<BarItem> = Vec::new();
    for b in all {
        let path = match b.folder.split_first() {
            Some((top, rest)) if BAR_FOLDERS.contains(&top.as_str()) => rest,
            _ => &b.folder[..],
        };
        let page = Page { url: b.url.clone(), title: b.title.clone() };
        let Some(name) = path.first() else {
            out.push(BarItem::Page(page));
            continue;
        };
        match out.iter_mut().find(|i| matches!(i, BarItem::Folder { name: n, .. } if n == name)) {
            Some(BarItem::Folder { pages, .. }) => pages.push(page),
            _ => out.push(BarItem::Folder { name: name.clone(), pages: vec![page] }),
        }
    }
    out
}

/// Choices kept between runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub bar: bool,
    pub colors: Colors,
    /// The engine offers to save passwords, and fills them in.
    pub passwords: bool,
    pub block_ads: bool,
    /// What is typed in the address bar is sent to the search engine for suggestions, unless it is an address.
    pub search_suggestions: bool,
    pub engine: Engine,
    /// The AI Mode button in the address bar, and the row that asks AI Mode.
    pub ai_mode: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            bar: true,
            colors: Colors::FollowWindows,
            passwords: true,
            block_ads: true,
            search_suggestions: true,
            engine: Engine::Google,
            ai_mode: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(url: &str, folder: &[&str]) -> Bookmark {
        Bookmark { url: url.into(), title: url.to_uppercase(), folder: folder.iter().map(|f| f.to_string()).collect(), added: 0 }
    }
    fn page(url: &str) -> Page {
        Page { url: url.into(), title: url.to_uppercase() }
    }

    #[test]
    fn other_browsers_bar_folders_are_opened_up_and_other_folders_become_buttons() {
        let all = [
            b("a", &["Bookmarks bar"]),
            b("b", &["Study"]),
            b("c", &[]),
            b("d", &["Favorites bar", "Study", "Deeper"]),
            b("e", &["Other bookmarks", "x"]),
        ];
        assert_eq!(bar_items(&all), [
            BarItem::Page(page("a")),
            BarItem::Folder { name: "Study".into(), pages: vec![page("b"), page("d")] },
            BarItem::Page(page("c")),
            BarItem::Folder { name: "Other bookmarks".into(), pages: vec![page("e")] },
        ]);
        assert!(bar_items(&[]).is_empty());
        assert_eq!(BarItem::Page(Page { url: "u".into(), title: String::new() }).label(), "u");
    }
}
