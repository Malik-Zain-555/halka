//! The native window around the page. Raw Win32 stays inside this crate.
mod platform;
mod render;

pub use platform::{RemoteWaker, Waker, Window, instance::Instance, open_downloads_folder, run, setup, show_fatal_error, show_warning};

fn keys_of(command: Command) -> Option<String> {
    commands::keymap().label(command)
}

/// Whether the browser is dark now: by choice, or because Windows is.
pub fn is_dark() -> bool {
    platform::theme::current().dark
}

use browser_core::{
    bar::{BarItem, Settings},
    commands::{self, Command, Keymap, Shortcut},
    layout::{Mode, Rect},
    library::{self, Clearing, Shelf},
    sites::{Colors, Permission},
    suggest,
    tabs::TabId,
};
use std::{rc::Rc, sync::Arc};

/// Things the user did. Delivered through a callback that must only queue them.
#[derive(Clone, Debug)]
pub enum UiEvent {
    Command(Command),
    AddressEdited(String),
    AddressSubmitted(String),
    AddressCancelled,
    /// The address bar lost the keyboard.
    AddressLeft,
    /// The empty address bar was clicked.
    AddressClicked,
    /// An arrow key: move this far through the suggestions.
    ListStep(isize),
    /// A suggestion was clicked.
    ListChosen(usize),
    TabSelected(TabId),
    TabClosed(TabId),
    CloseOthers(TabId),
    TabMoved { id: TabId, index: usize },
    TabPinned(TabId, bool),
    TabMuted(TabId, bool),
    /// Whether this tab should go on running in the background.
    TabAwake(TabId, bool),
    TabReload(TabId),
    /// Free this tab's memory now.
    TabUnloaded(TabId),
    MonitorClosed,
    LibraryClosed,
    LibraryShelf(Shelf),
    LibrarySearched(String),
    /// The end of the rows is in sight.
    LibraryMore,
    LibraryOpen(String),
    LibraryRemove(String),
    ImportBookmarks,
    ExportBookmarks,
    ClearData(Clearing),
    /// A bookmark on the bar was chosen.
    BarOpen { url: String, new_tab: bool },
    BarRemove(String),
    /// Choices for the site of the page on screen.
    SiteDark(bool),
    SiteAds(bool),
    /// `None`: ask again next time.
    SiteMay(Permission, Option<bool>),
    SiteReset,
    /// From the settings window.
    SettingsChanged(Settings),
    AppearanceChosen(Colors),
    LayoutChosen(Mode),
    /// Gives a command these keys, or none.
    KeysChosen(Command, Option<Shortcut>),
    KeysReset(Command),
    ForgetSites,
    SettingsClosed,
    /// Windows switched between light and dark.
    ThemeChanged,
    /// The time set with [`Window::set_timer`] has passed. Repeats.
    Tick,
    /// A button on the bar from [`ChromeState::ask`] was clicked, or with `None` its cross.
    Answered { ask: u64, button: Option<usize> },
    /// The "Pop-up blocked" label was clicked.
    AllowPopup,
    /// The program was started again, with this text as its argument (possibly empty).
    OpenExternal(String),
    /// Keyboard focus should go to the page.
    FocusPage,
    Resized(Rect),
    Moved,
    Minimized(bool),
    CloseRequested,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabView {
    pub id: TabId,
    pub title: String,
    /// PNG bytes.
    pub icon: Option<Arc<[u8]>>,
    pub pinned: bool,
    pub muted: bool,
    pub awake: bool,
    pub audible: bool,
    pub loading: bool,
    /// Has a page in memory. Others are drawn faded.
    pub loaded: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MonitorState {
    pub summary: String,
    pub rows: Vec<MonitorRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorRow {
    pub id: TabId,
    pub title: String,
    pub state: String,
    pub memory: String,
    pub can_unload: bool,
}

/// The history and bookmarks window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LibraryState {
    pub shelf: Shelf,
    /// What is being searched for.
    pub text: String,
    /// The rows known so far. Shared, so handing them over costs nothing.
    pub rows: Rc<Vec<library::Row>>,
    pub loading: bool,
}

/// What the menu for a site shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SiteView {
    pub host: String,
    pub dark: bool,
    pub block_ads: bool,
    /// Something was chosen for this site in particular.
    pub custom: bool,
    /// What it may do, for the permissions worth showing. `None`: it has to ask.
    pub may: Vec<(Permission, Option<bool>)>,
}

/// What the settings window shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SettingsState {
    pub settings: Settings,
    pub layout: Mode,
    pub keys: Keymap,
    /// How ad blocking is doing.
    pub blocking: String,
    /// How many sites have choices of their own.
    pub sites: usize,
}

/// What the downloads button shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DownloadsView {
    pub running: u32,
    pub percent: Option<u32>,
    /// Finished, but the engine asks whether to keep them.
    pub waiting: u32,
}

/// A question or remark about the page, on a bar above it. Pages can't draw there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ask {
    /// Given back with the answer, so a click can't answer a question that took this one's place.
    pub id: u64,
    pub text: String,
    pub buttons: Vec<String>,
    /// The last button stands out. Not for questions where the browser shouldn't take sides.
    pub suggest: bool,
}

/// Everything the top bar shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChromeState {
    pub layout: Mode,
    pub tabs: Vec<TabView>,
    pub active: usize,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub can_reopen: bool,
    pub insecure: bool,
    /// The site a page tried to open by itself.
    pub blocked_popup: Option<String>,
    /// Ads are blocked in general, but allowed on this site.
    pub ads_allowed: bool,
    /// Whether the page is bookmarked. `None` when there is no page to bookmark.
    pub starred: Option<bool>,
    /// Suggestions under the address bar. Empty hides the list.
    pub list: Vec<suggest::Row>,
    pub list_selected: usize,
    /// The bookmarks bar, or `None` when it is hidden.
    pub bar: Option<Vec<BarItem>>,
    pub ask: Option<Ask>,
    /// In percent, when it isn't the usual size.
    pub zoom: Option<u32>,
    /// `None` until something is downloaded.
    pub downloads: Option<DownloadsView>,
    pub settings: Settings,
    /// The site of the page on screen, if it is on the web.
    pub site: Option<SiteView>,
    /// The background of the page on screen, as 0xRRGGBB.
    pub page_color: Option<u32>,
    /// Heading and detail drawn where the page would be.
    pub notice: Option<(String, String)>,
}

impl ChromeState {
    fn active_tab(&self) -> Option<&TabView> {
        self.tabs.get(self.active)
    }
    fn loading(&self) -> bool {
        self.active_tab().is_some_and(|t| t.loading)
    }
    fn window_title(&self) -> &str {
        self.active_tab().map_or("New tab", TabView::shown_title)
    }
}

impl TabView {
    fn shown_title(&self) -> &str {
        if self.title.is_empty() { "New tab" } else { &self.title }
    }
}
