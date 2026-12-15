//! What the history and bookmarks window shows.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shelf {
    #[default]
    History,
    Bookmarks,
}

/// One line in the list of history or bookmarks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    /// For continuing a list after this row.
    pub id: i64,
    pub url: String,
    pub title: String,
    /// When it was visited or bookmarked, in seconds since 1970.
    pub time: i64,
    pub folder: String,
}

/// What to delete with "Clear browsing data".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clearing {
    /// Only what happened in this many past seconds. `None` means everything.
    pub past: Option<i64>,
    pub history: bool,
    /// Cookies and anything else sites have stored, which includes being signed in.
    pub cookies: bool,
    pub cache: bool,
    pub passwords: bool,
    /// Colours, ad blocking, size and permissions chosen for particular sites. These have no date, so it is all or nothing.
    pub sites: bool,
}
