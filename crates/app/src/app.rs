//! All state and every state change. Events change the tab model; [`App::sync`] then pushes the
//! model to the window, the page views and the store.

mod asks;
mod blocker;
mod data;
mod memory;

use crate::trace;
use browser_core::{
    commands::{self, Command, Keymap},
    history::Step,
    input,
    bar::Settings,
    popups::may_open,
    sites::{self, Look, Permission, SiteChoice},
    layout::Mode,
    library::Shelf,
    memory::{Governor, Parking, Report},
    session::Session,
    tabs::{Place, Tab, TabId, Tabs},
    visits::How,
};
use browser_engine::{Downloads, Engine, EngineEvent, NewWindow, Sink, View, ViewEvent};
use browser_store::{Answer, Loaded, Store};
use browser_ui::{ChromeState, DownloadsView, RemoteWaker, SettingsState, SiteView, TabView, UiEvent, Window};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    rc::Rc,
    sync::mpsc::Sender,
    time::{Duration, Instant},
};

pub enum Event {
    Ui(UiEvent),
    Engine(EngineEvent),
    View(ViewKey, ViewEvent),
    Background(Background),
}

/// What other threads send back.
pub enum Background {
    Store(Answer),
    Blocker(blocker::Prepared),
    /// Searches and websites the search engine suggested for this text.
    Searches { text: String, found: browser_core::suggest::Found },
}

/// Carries results from other threads to the window's thread and wakes it.
#[derive(Clone)]
pub struct Courier {
    pub send: Sender<Background>,
    pub wake: RemoteWaker,
}

impl Courier {
    pub fn deliver(&self, b: Background) {
        if self.send.send(b).is_ok() {
            self.wake.wake();
        }
    }
}

/// Names one particular view of a tab. A tab gets a new number each time its page is created,
/// so late events from a closed or crashed view can be recognised and dropped.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ViewKey {
    tab: TabId,
    number: u64,
}

pub type Push = Rc<dyn Fn(Event)>;

enum EngineState {
    Starting,
    Ready(Engine),
    Failed,
}

/// The live side of a tab. Tabs without one are simply not loaded.
struct Live {
    number: u64,
    /// `None` while the engine is still making it.
    view: Option<View>,
    /// The page has drawn something, so showing it won't flash an empty view.
    has_content: bool,
    /// The page that asked for this view is waiting for it.
    opener: Option<NewWindow>,
    parking: Parking,
    hidden_since: Option<Instant>,
    asked_at: Instant,
    /// When the engine last refused to suspend it.
    refused_at: Option<Instant>,
    downloading: bool,
    /// Can still talk to the page that opened it. `None` until that page has been asked.
    has_opener: Option<bool>,
    restore_scroll: Option<u32>,
    page_color: Option<u32>,
    /// How the page was last told to look.
    look: Option<Look>,
    save_wanted: bool,
    saving: bool,
    /// When its page finished loading, and how often it has been looked at for objections to ad blocking since.
    loaded_at: Option<(Instant, usize)>,
    /// In percent.
    zoom: u32,
    /// When a click in another page opened it.
    opened_at: Option<Instant>,
    /// And not because that click was on a link.
    by_script: bool,
}

/// Something that would lose text typed into a page, so the page is asked first.
enum Leaving {
    ActiveTab,
    Tabs(Vec<TabId>),
    Unload(TabId),
    Window,
}

/// After this many quick crashes in a row, start without loading a page.
const TOO_MANY_CRASHES: u32 = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Keep,
    Address,
    Page,
}

pub struct App {
    window: Rc<Window>,
    push: Push,
    user_data: PathBuf,
    /// `None` when saved data can't be used; then nothing is written either.
    store: Option<Store>,
    saved: Session,
    engine: EngineState,
    tabs: Tabs,
    live: HashMap<TabId, Live>,
    next_number: u64,
    /// The tab whose page is on screen.
    visible: Option<TabId>,
    focus: Focus,
    minimized: bool,
    layout: Mode,
    /// Which kind of sidebar Ctrl+B brings back.
    last_sidebar: Mode,
    /// F11, as opposed to a page that asked for it.
    window_fullscreen: bool,
    closing: bool,
    quick_crashes: u32,
    started: Instant,
    marked_well: bool,
    governor: Governor,
    report: Report,
    measured_at: Option<Instant>,
    monitor_open: bool,
    /// What is being left, the pages still to answer, and when to stop waiting for them.
    leaving: Option<(Leaving, Vec<TabId>, Instant)>,
    leave_next: VecDeque<Leaving>,
    data: data::Data,
    settings: Settings,
    /// Choices made for particular sites.
    sites: HashMap<String, SiteChoice>,
    courier: Courier,
    blocker: blocker::Blocker,
    /// The ad blocker the engine is being given, by folder name.
    blocker_now: Option<String>,
    asks: Vec<asks::Waiting>,
    next_ask: u64,
    /// Sites that objected to ad blocking, where the user closed the question.
    ads_stay_blocked: HashSet<String>,
    /// How often a permission was put off with the cross, by site and permission.
    put_off: HashMap<(String, u32), u32>,
    /// `None` until the first download.
    downloads: Option<Downloads>,
    /// When two fingers last moved sideways.
    swiped_at: Option<Instant>,
    settings_open: bool,
}

impl App {
    pub fn new(window: Rc<Window>, push: Push, courier: Courier, user_data: PathBuf, store: Option<Store>, loaded: Loaded) -> App {
        let saved = loaded.session;
        commands::use_keymap(Keymap::from_saved(loaded.shortcuts));
        App {
            window,
            push,
            user_data,
            store,
            tabs: Tabs::restore(saved.clone()),
            saved,
            engine: EngineState::Starting,
            live: HashMap::new(),
            next_number: 0,
            visible: None,
            focus: Focus::Keep,
            minimized: false,
            layout: loaded.layout,
            last_sidebar: if loaded.layout.is_sidebar() { loaded.layout } else { Mode::Sidebar },
            window_fullscreen: false,
            closing: false,
            quick_crashes: loaded.quick_crashes,
            started: Instant::now(),
            marked_well: false,
            governor: Governor::default(),
            report: Report::default(),
            measured_at: None,
            monitor_open: false,
            leaving: None,
            leave_next: VecDeque::new(),
            data: Default::default(),
            settings: loaded.settings,
            sites: loaded.sites.into_iter().collect(),
            courier,
            blocker: Default::default(),
            blocker_now: None,
            asks: Vec::new(),
            next_ask: 0,
            ads_stay_blocked: HashSet::new(),
            put_off: HashMap::new(),
            downloads: None,
            swiped_at: None,
            settings_open: false,
        }
    }

    pub fn start(&mut self, url: Option<String>) {
        self.apply_search_settings();
        self.start_engine();
        self.ask_bar();
        self.update_blocker();
        match url {
            Some(url) => self.open_in_new_tab(&url),
            None if self.tabs.is_empty() => self.new_tab(),
            None => {
                if self.quick_crashes >= TOO_MANY_CRASHES
                    && let Some(tab) = self.tabs.active_mut()
                {
                    let detail = "Your tabs are here, but nothing was loaded. Press Reload to open this page, or pick another tab.";
                    tab.notice = Some(("The browser keeps closing unexpectedly".into(), detail.into()));
                }
                self.activated();
            }
        }
        self.sync();
    }

    pub fn handle(&mut self, e: Event) {
        match e {
            _ if self.closing => {}
            Event::Ui(e) => self.on_ui(e),
            Event::Engine(e) => self.on_engine(e),
            Event::Background(Background::Store(a)) => self.on_answer(a),
            Event::Background(Background::Blocker(p)) => self.blocker_prepared(p),
            Event::Background(Background::Searches { text, found }) => self.searched(&text, found),
            Event::View(key, e) => {
                if self.live.get(&key.tab).is_some_and(|l| l.number == key.number) {
                    self.on_view(key.tab, e);
                }
            }
        }
    }

    // ---- What the user did ----

    fn on_ui(&mut self, e: UiEvent) {
        match e {
            UiEvent::Command(c) => self.command(c),
            UiEvent::AddressEdited(text) => {
                if let Some(tab) = self.tabs.active_mut() {
                    let id = tab.id;
                    tab.address.edited(text.clone());
                    self.address_typed(id, &text);
                    // Typing is followed by a page load, so use the time to get the engine going.
                    self.ensure_view(id, None);
                }
            }
            UiEvent::AddressClicked => self.address_clicked(),
            UiEvent::AddressSubmitted(text) if let Some(row) = self.chosen_row(&text) => self.choose_suggestion(row),
            UiEvent::AddressSubmitted(text) => {
                // The address the browser filled in opens that very page, even one without encryption.
                let filled = self.filled_page(&text);
                if let Some(tab) = self.tabs.active_mut() {
                    let url = match filled {
                        Some(url) => {
                            tab.address.opening(&url);
                            Some(url)
                        }
                        None => tab.address.submit(&text),
                    };
                    if let Some(url) = url {
                        let id = tab.id;
                        self.open_typed(id, url);
                    }
                }
            }
            // The first Esc only closes the list; what was typed stays.
            UiEvent::AddressCancelled => {
                if !self.close_suggestions() {
                    if let Some(tab) = self.tabs.active_mut() {
                        tab.address.revert();
                    }
                    self.focus = Focus::Page;
                }
            }
            UiEvent::AddressLeft => {
                self.close_suggestions();
            }
            UiEvent::ListStep(by) => self.step_suggestions(by),
            UiEvent::ListChosen(row) => self.choose_suggestion(row),
            UiEvent::LibraryClosed => self.close_library(),
            UiEvent::LibraryShelf(shelf) => self.open_library(shelf),
            UiEvent::LibrarySearched(text) => self.search_library(text),
            UiEvent::LibraryMore => self.library_more(),
            UiEvent::LibraryOpen(url) => {
                self.open_in_new_tab(&url);
                self.window.raise();
            }
            UiEvent::LibraryRemove(url) => self.remove_from_library(&url),
            UiEvent::ImportBookmarks => self.import_bookmarks(),
            UiEvent::ExportBookmarks => self.export_bookmarks(),
            UiEvent::ClearData(what) => self.clear_data(what),
            UiEvent::BarOpen { url, new_tab } => self.open_bookmark(url, new_tab),
            UiEvent::BarRemove(url) => self.remove_bookmark(&url),
            UiEvent::SiteDark(on) => self.choose_for_site(|c| c.dark = Some(on)),
            UiEvent::SiteAds(on) => self.choose_for_site(|c| c.block_ads = Some(on)),
            UiEvent::SiteMay(p, may) => {
                self.choose_for_site(|c| c.set_may(p, may));
                if let Some((view, url)) = self.any_view().zip(self.tabs.active().map(|t| t.url())) {
                    view.change_permissions(sites::site_of(url), Some(p), may);
                    sites::origin_of(url).iter().for_each(|o| view.set_permission(o, p, may));
                }
            }
            UiEvent::SiteReset => {
                self.choose_for_site(|c| *c = SiteChoice::default());
                if let Some(host) = self.tabs.active().and_then(|t| sites::site_of(t.url()))
                    && let Some(view) = self.any_view()
                {
                    view.change_permissions(Some(host), None, None);
                }
            }
            UiEvent::ForgetSites => self.forget_sites(),
            UiEvent::AppearanceChosen(colors) => self.change_settings(Settings { colors, ..self.settings }),
            UiEvent::SettingsChanged(new) => self.change_settings(new),
            UiEvent::LayoutChosen(mode) => self.set_layout(mode),
            UiEvent::KeysChosen(command, keys) => self.change_keys(|k| k.set(command, keys)),
            UiEvent::KeysReset(command) => self.change_keys(|k| k.reset(command)),
            UiEvent::SettingsClosed => self.settings_open = false,
            UiEvent::ThemeChanged => self.restyle(),
            UiEvent::FocusPage => self.focus = Focus::Page,
            UiEvent::TabSelected(id) => {
                if self.tabs.active_id() != Some(id) {
                    self.tabs.activate(id);
                    self.activated();
                }
            }
            UiEvent::TabClosed(id) => self.leave(Leaving::Tabs(vec![id])),
            UiEvent::CloseOthers(id) => self.leave(Leaving::Tabs(self.tabs.others(id))),
            UiEvent::TabUnloaded(id) => {
                if self.tabs.active_id() != Some(id) {
                    self.leave(Leaving::Unload(id));
                }
            }
            UiEvent::MonitorClosed => self.monitor_open = false,
            UiEvent::Tick => self.tick(),
            UiEvent::TabMoved { id, index } => self.tabs.move_to(id, index),
            UiEvent::TabPinned(id, on) => self.tabs.set_pinned(id, on),
            UiEvent::TabMuted(id, on) => {
                if let Some(tab) = self.tabs.get_mut(id) {
                    tab.muted = on;
                }
                if let Some(view) = self.view(id) {
                    view.set_muted(on);
                }
            }
            UiEvent::TabAwake(id, on) => {
                if let Some(tab) = self.tabs.get_mut(id) {
                    tab.awake = on;
                }
            }
            UiEvent::TabReload(id) => self.reload(id, false),
            UiEvent::Answered { ask, button } => self.answered(ask, button),
            UiEvent::AllowPopup => {
                if let Some(tab) = self.tabs.active_mut()
                    && let Some(url) = tab.blocked_popup.take()
                    // Opened by us and not by the page, so the engine's own rules for pages don't apply: web pages only.
                    && sites::site_of(&url).is_some()
                {
                    let opener = tab.id;
                    let id = self.tabs.open(Place::ChildOf(opener));
                    self.tabs.activate(id);
                    self.load(id, url);
                    self.activated();
                }
            }
            UiEvent::OpenExternal(text) => {
                match input::parse(&text) {
                    Some(url) => self.open_in_new_tab(&url),
                    None => self.new_tab(),
                }
                self.window.raise();
            }
            UiEvent::Resized(r) => {
                if let Some(view) = self.visible.and_then(|id| self.view(id)) {
                    view.set_bounds(r);
                }
            }
            UiEvent::Moved => {
                if let Some(view) = self.visible.and_then(|id| self.view(id)) {
                    view.window_moved();
                }
            }
            UiEvent::Minimized(on) => self.minimized = on,
            UiEvent::CloseRequested => self.leave(Leaving::Window),
        }
    }

    fn command(&mut self, c: Command) {
        let Some(active) = self.tabs.active_id() else { return };
        let view = self.live.get(&active).and_then(|l| l.view.as_ref());
        match c {
            Command::FocusAddress => {
                self.window_fullscreen = false;
                self.focus = Focus::Address;
            }
            Command::Back => self.step(active, Step::Back),
            Command::Forward => self.step(active, Step::Forward),
            Command::Stop => view.into_iter().for_each(View::stop),
            Command::Reload => self.reload(active, false),
            Command::HardReload => self.reload(active, true),
            Command::NewTab => self.new_tab(),
            Command::AiMode => self.ai_mode(),
            Command::CloseTab => self.leave(Leaving::ActiveTab),
            Command::ToggleLayout => self.set_layout(if self.layout.is_sidebar() { Mode::Top } else { self.last_sidebar }),
            Command::ToggleSidebar => match self.layout {
                Mode::Top => {}
                Mode::Sidebar => self.set_layout(Mode::SidebarNarrow),
                Mode::SidebarNarrow => self.set_layout(Mode::Sidebar),
            },
            Command::Monitor => {
                self.monitor_open = !self.monitor_open;
                self.measure();
            }
            Command::History => self.open_library(Shelf::History),
            Command::Bookmarks => self.open_library(Shelf::Bookmarks),
            Command::BookmarkPage => self.toggle_bookmark(),
            Command::ClearData => self.window.ask_what_to_clear(),
            Command::ToggleBar => self.change_settings(Settings { bar: !self.settings.bar, ..self.settings }),
            Command::Settings => {
                if self.settings_open {
                    self.window.raise_settings();
                }
                self.settings_open = true;
                self.retry_blocker();
            }
            Command::Find => {
                if let Some(view) = self.visible.and_then(|id| self.view(id)) {
                    // The engine's bar takes the keyboard only if its page has it.
                    self.window.page_will_focus();
                    view.focus();
                    view.find();
                }
            }
            Command::Answer => self.window.answer_from_menu(),
            Command::ZoomIn => self.zoom(|now| sites::zoom_step(now, true)),
            Command::ZoomOut => self.zoom(|now| sites::zoom_step(now, false)),
            Command::ZoomReset => self.zoom(|_| 100),
            Command::Downloads => match self.visible.and_then(|id| self.view(id)) {
                Some(view) => view.toggle_downloads(),
                // The engine shows its list over a page, and here there is none.
                None => browser_ui::open_downloads_folder(),
            },
            Command::ReopenTab => {
                if self.tabs.reopen().is_some() {
                    self.activated();
                }
            }
            Command::NextTab => self.select(|t| t.step(1)),
            Command::PreviousTab => self.select(|t| t.step(-1)),
            Command::SelectTab(i) => self.select(|t| t.activate_index(i)),
            Command::LastTab => self.select(Tabs::activate_last),
            Command::Fullscreen => self.window_fullscreen = !self.window_fullscreen,
        }
    }

    /// Uses the engine's own list when it can, because that restores the page as it was.
    fn step(&mut self, id: TabId, step: Step) {
        let Some(tab) = self.tabs.get_mut(id) else { return };
        if tab.engine_can(step) {
            if let Some(view) = self.view(id) {
                match step {
                    Step::Back => view.back(),
                    Step::Forward => view.forward(),
                }
            }
        } else if let Some(url) = tab.jump(step) {
            tab.visits.opening(How::Again);
            self.load(id, url);
        }
    }

    /// The engine goes back and forward by itself when swiping, but only to pages it has loaded. The others are ours.
    fn swiped(&mut self, id: TabId, step: Step) {
        // Windows lets a swipe roll on for a moment, which the next page would take for another one.
        let rolling = self.swiped_at.replace(Instant::now()).is_some_and(|t| t.elapsed() < Duration::from_secs(1));
        if !rolling && self.visible == Some(id) && self.tabs.get(id).is_some_and(|t| !t.engine_can(step)) {
            self.step(id, step);
        }
    }

    fn set_layout(&mut self, layout: Mode) {
        self.layout = layout;
        if layout.is_sidebar() {
            self.last_sidebar = layout;
        }
        if let Some(store) = &self.store {
            store.save_layout(layout);
        }
    }

    fn select(&mut self, change: impl FnOnce(&mut Tabs)) {
        let before = self.tabs.active_id();
        change(&mut self.tabs);
        if self.tabs.active_id() != before {
            self.activated();
        }
    }

    fn new_tab(&mut self) {
        let id = self.tabs.open(Place::End);
        self.tabs.activate(id);
        self.activated();
    }

    /// Asks AI Mode about what is typed in the address bar. With nothing typed, opens AI Mode, in a new tab unless
    /// this one is empty.
    fn ai_mode(&mut self) {
        let Some(tab) = self.tabs.active() else { return };
        let typed = tab.address.is_editing().then(|| tab.address.text().trim().to_owned()).filter(|t| !t.is_empty());
        let (id, empty) = (tab.id, tab.url().is_empty());
        match typed {
            Some(text) => self.open_typed(id, input::ai_mode(&text)),
            None if empty => self.open_typed(id, input::ai_mode("")),
            None => self.open_in_new_tab(&input::ai_mode("")),
        }
    }

    fn open_in_new_tab(&mut self, url: &str) {
        let id = self.tabs.open(Place::End);
        self.tabs.activate(id);
        self.load(id, url.to_owned());
        self.activated();
    }

    /// A different tab was selected: load it if needed and decide who gets the keyboard.
    fn activated(&mut self) {
        self.close_suggestions();
        let Some(tab) = self.tabs.active_mut() else { return };
        let (id, url) = (tab.id, tab.url().to_owned());
        self.window_fullscreen &= !url.is_empty();
        self.focus = if url.is_empty() || tab.address.is_editing() { Focus::Address } else { Focus::Page };
        if !url.is_empty() && !self.live.contains_key(&id) && tab.notice.is_none() {
            // Otherwise it was opened a moment ago and is waiting for the engine.
            if tab.pending.is_none() {
                tab.visits.opening(How::Again);
            }
            self.load(id, url);
        }
    }

    fn close_tab(&mut self, id: TabId) {
        let was_active = self.tabs.active_id() == Some(id);
        self.tabs.close(id);
        self.drop_view(id);
        if self.tabs.is_empty() {
            self.close_window();
        } else if was_active {
            self.activated();
        }
    }

    fn close_window(&mut self) {
        self.save_session();
        self.closing = true;
        self.live.clear();
        // Written to disk before the window goes, so a shutdown can't cut it short.
        self.store = None;
        self.window.close();
    }

    // ---- Pages ----

    fn view(&self, id: TabId) -> Option<&View> {
        self.live.get(&id)?.view.as_ref()
    }

    fn drop_view(&mut self, id: TabId) {
        self.forget_asks(id);
        self.live.remove(&id);
        if self.visible == Some(id) {
            self.visible = None;
        }
    }

    fn load(&mut self, id: TabId, url: String) {
        let Some(tab) = self.tabs.get_mut(id) else { return };
        tab.address.opening(&url);
        tab.notice = None;
        tab.blocked_popup = None;
        let Some(view) = self.live.get(&id).and_then(|l| l.view.as_ref()) else {
            tab.pending = Some(url);
            tab.loading = !matches!(self.engine, EngineState::Failed);
            return self.ensure_view(id, None);
        };
        // From here the engine reports loading itself. A jump within the same page reports none.
        if !view.navigate(&url) {
            tab.loading = false;
            tab.notice = Some(("That address can't be opened".into(), url));
        }
    }

    fn reload(&mut self, id: TabId, skip_cache: bool) {
        if matches!(self.engine, EngineState::Failed) {
            self.start_engine();
        }
        let Some(tab) = self.tabs.get(id) else { return };
        let url = tab.url().to_owned();
        if url.is_empty() {
            return;
        }
        match self.view(id) {
            Some(view) if skip_cache => view.hard_reload(),
            Some(view) => view.reload(),
            None => {
                if let Some(tab) = self.tabs.get_mut(id).filter(|t| t.pending.is_none()) {
                    tab.visits.opening(How::Again);
                }
                self.load(id, url);
            }
        }
    }

    /// Starts making a view unless the tab has one. If the engine isn't ready, `on_engine` comes back to it.
    fn ensure_view(&mut self, id: TabId, opener: Option<NewWindow>) {
        if self.live.contains_key(&id) {
            return;
        }
        let EngineState::Ready(engine) = &self.engine else { return };
        self.next_number += 1;
        // Only a page coming back to the same address goes back to where it was scrolled.
        let same_page = self.tabs.get(id).filter(|t| t.scroll > 0 && t.url() == t.address.page_url());
        let has_opener = if opener.is_some() { None } else { Some(false) };
        let mut live = Live::new(self.next_number, has_opener, same_page.map(|t| t.scroll));
        live.opener = opener;
        self.live.insert(id, live);
        if let Some(sink) = self.view_sink(id) {
            engine.create_view(self.window.handle(), sink);
        }
    }

    /// Where the current view of a tab reports to.
    fn view_sink(&self, id: TabId) -> Option<Sink<ViewEvent>> {
        let key = ViewKey { tab: id, number: self.live.get(&id)?.number };
        let push = self.push.clone();
        Some(Rc::new(move |e| push(Event::View(key, e))))
    }

    fn engine_sink(&self) -> Sink<EngineEvent> {
        let push = self.push.clone();
        Rc::new(move |e| push(Event::Engine(e)))
    }

    fn start_engine(&mut self) {
        self.engine = EngineState::Starting;
        Engine::start(&self.user_data, self.engine_sink());
    }

    fn on_engine(&mut self, e: EngineEvent) {
        match e {
            EngineEvent::Ready(engine) => {
                trace::mark("engine_ready");
                self.engine = EngineState::Ready(engine);
                if let Some(tab) = self.tabs.active_mut().filter(|t| t.url().is_empty()) {
                    tab.notice = None;
                }
                let active = self.tabs.active_id();
                let waiting: Vec<TabId> = self
                    .tabs
                    .iter()
                    .filter(|t| t.pending.is_some() || (Some(t.id) == active && t.address.is_editing()))
                    .map(|t| t.id)
                    .collect();
                for id in waiting {
                    self.ensure_view(id, None);
                }
                // Chats marked to keep running should do so after a restart, without being clicked first.
                if self.quick_crashes < TOO_MANY_CRASHES {
                    let awake: Vec<(TabId, String)> = self
                        .tabs
                        .iter()
                        .filter(|t| t.awake && !t.url().is_empty() && !self.live.contains_key(&t.id))
                        .map(|t| (t.id, t.url().to_owned()))
                        .collect();
                    for (id, url) in awake {
                        self.tabs.get_mut(id).into_iter().for_each(|t| t.visits.opening(How::Again));
                        self.load(id, url);
                    }
                }
            }
            EngineEvent::Memory(report) => self.measured(report),
            EngineEvent::DataCleared(ok) => self.cleared(ok),
            e @ EngineEvent::BlockerSet(_) => self.on_blocker_event(e),
            EngineEvent::Unavailable(why) => {
                self.engine = EngineState::Failed;
                let waiting: Vec<TabId> = self.tabs.iter().filter(|t| t.pending.is_some()).map(|t| t.id).collect();
                for id in waiting.into_iter().chain(self.tabs.active_id()) {
                    self.engine_trouble(id, &why);
                }
            }
        }
    }

    fn engine_trouble(&mut self, id: TabId, why: &str) {
        if let Some(tab) = self.tabs.get_mut(id) {
            tab.loading = false;
            tab.notice = Some((
                "Web pages can't be shown".into(),
                format!("The Microsoft Edge WebView2 Runtime didn't start: {why}. Install or repair it, then press Reload."),
            ));
        }
    }

    fn on_view(&mut self, id: TabId, e: ViewEvent) {
        // Worked out before the tab is borrowed for changing.
        let look = self.look_for_tab(id);
        let video_ads = self.blocks_video_ads();
        let Some(tab) = self.tabs.get_mut(id) else { return };
        match e {
            ViewEvent::Created(view) => {
                trace::mark("view_created");
                view.set_muted(tab.muted);
                view.set_passwords(self.settings.passwords);
                view.set_video_ads_blocked(video_ads);
                // Before the first page loads, so it never shows in the wrong colours.
                view.set_look(look);
                let Some(live) = self.live.get_mut(&id) else { return };
                let opener = live.opener.take();
                live.view = Some(view);
                live.look = Some(look);
                let pending = tab.pending.take();
                match (opener, &live.view) {
                    // The engine itself then loads the page that was asked for.
                    (Some(request), Some(view)) => {
                        let url = request.url.clone();
                        // Some pages open a blank window and write into it, which loads nothing we'd hear about.
                        live.has_content = true;
                        if !request.attach(view) {
                            self.load(id, url);
                        }
                    }
                    _ => {
                        if let Some(url) = pending {
                            self.load(id, url);
                        }
                    }
                }
                self.clear_engine_data();
                self.apply_blocker();
            }
            ViewEvent::CreateFailed(why) => {
                self.drop_view(id);
                self.engine_trouble(id, &why);
            }
            ViewEvent::Source { url, loaded } => {
                tab.address.page_changed(&url);
                tab.pending = None;
                if !loaded {
                    self.page_moved(id, &url);
                }
            }
            ViewEvent::Title(t) => tab.title = t,
            ViewEvent::Icon(icon) => tab.icon = icon,
            ViewEvent::LoadStarted { url, again, redirected } => {
                self.forget_asks(id);
                // A tab opened by a click often goes through other addresses before it gets to the advertisement.
                if let Some(opener) = self.just_opened_by(id)
                    && (self.is_ad_tab(opener, &url) || self.strays(id, opener, &url))
                {
                    trace::mark(&format!("closed tab {url}"));
                    self.close_tab(id);
                    if let Some(tab) = self.tabs.get_mut(opener) {
                        tab.blocked_popup = Some(url);
                    }
                    return;
                }
                let Some(tab) = self.tabs.get_mut(id) else { return };
                if !redirected {
                    tab.visits.started(again);
                }
                // Before the new page draws anything, so it doesn't flash in the wrong colours.
                let look = self.look_for(&url);
                if let Some(live) = self.live.get_mut(&id).filter(|l| l.look != Some(look)) {
                    live.look = Some(look);
                    live.view.iter().for_each(|v| v.set_look(look));
                }
                let Some(tab) = self.tabs.get_mut(id) else { return };
                tab.loading = true;
                tab.blocked_popup = None;
            }
            ViewEvent::ContentArrived { error } => {
                trace::mark("content_arrived");
                tab.notice = None;
                let jumping = tab.is_jumping();
                let sink = self.view_sink(id);
                if let Some(live) = self.live.get_mut(&id) {
                    live.has_content = true;
                    let restore = live.restore_scroll.take();
                    if let Some(tab) = self.tabs.get_mut(id) {
                        tab.scroll = restore.unwrap_or(0);
                        tab.unsaved = false;
                    }
                    if let (Some(view), Some(sink)) = (&live.view, sink) {
                        restore.into_iter().for_each(|y| view.scroll_to(y));
                        if jumping {
                            view.clear_history(sink);
                        }
                    }
                }
                self.page_arrived(id, error);
                // Now and not earlier, or the old page would change its size.
                self.fit_zoom(id);
                self.set_strictness();
                if !error {
                    self.hide_on_site(id);
                }
            }
            ViewEvent::HistoryCleared => {
                tab.clear_engine_history();
                self.want_save(id);
            }
            ViewEvent::Snapshot(s) => self.snapshot(id, s),
            ViewEvent::Objects => self.page_objects(id),
            ViewEvent::Suspended(ok) => self.suspend_answer(id, ok),
            ViewEvent::Swiped(step) => self.swiped(id, step),
            ViewEvent::Zoomed(percent) => self.zoomed(id, percent),
            ViewEvent::Permission(request) => self.permission_wanted(id, request),
            ViewEvent::Downloading(on) => {
                self.follow_downloads();
                if let Some(live) = self.live.get_mut(&id) {
                    live.downloading = on;
                }
            }
            ViewEvent::LoadFinished => {
                trace::mark("load_finished");
                tab.loading = false;
                tab.address.finished();
                self.page_finished(id);
                self.want_save(id);
                self.look_for_objections(id);
                if let Some(live) = self.live.get(&id).filter(|l| l.look.is_some_and(|l| l.darken)) {
                    live.view.iter().for_each(View::darken_if_light);
                }
            }
            ViewEvent::History { back, forward } => {
                tab.engine_history_changed(back, forward);
                self.want_save(id);
            }
            ViewEvent::Audible(on) => tab.audible = on,
            ViewEvent::Fullscreen(on) => tab.fullscreen = on,
            ViewEvent::NewWindow(request) => {
                let ad = self.is_ad_tab(id, &request.url);
                let strict = self.is_strict(id);
                let Some(tab) = self.tabs.get_mut(id) else { return };
                let page = tab.address.page_url();
                let wanted = may_open(page, &request.pointed_at, &request.url);
                // Opened by the page's own script, so where it goes next has to be watched too.
                let by_script = !may_open("", &request.pointed_at, &request.url) || sites::site_of(&request.url).is_none();
                if !request.user_initiated || ad || (strict && !wanted) {
                    trace::mark(&format!("blocked tab {} by user {} pointing at {:?}", request.url, request.user_initiated, request.pointed_at));
                    tab.blocked_popup = Some(request.url.clone());
                    return;
                }
                let (background, url) = (request.background, request.url.clone());
                let child = self.tabs.open(Place::ChildOf(id));
                if let Some(tab) = self.tabs.get_mut(child) {
                    tab.loading = true;
                    tab.address.opening(&url);
                    tab.pending = Some(url);
                }
                self.ensure_view(child, Some(request));
                if let Some(live) = self.live.get_mut(&child) {
                    live.opened_at = Some(Instant::now());
                    live.by_script = by_script && strict;
                }
                if !background {
                    self.tabs.activate(child);
                    self.activated();
                }
            }
            ViewEvent::Diverted(url) => tab.blocked_popup = Some(url),
            ViewEvent::CloseRequested => self.close_tab(id),
            ViewEvent::Command(c) => self.command(c),
            ViewEvent::FocusLeft => self.focus = Focus::Address,
            ViewEvent::PageCrashed => {
                tab.stopped();
                tab.notice = Some(("This page stopped working".into(), "Press Reload to open it again.".into()));
                if let Some(live) = self.live.get_mut(&id) {
                    live.has_content = false;
                }
            }
            ViewEvent::EngineCrashed => {
                let dead: Vec<TabId> = self.live.drain().map(|(id, _)| id).collect();
                self.asks.clear();
                self.visible = None;
                for id in dead {
                    if let Some(tab) = self.tabs.get_mut(id) {
                        tab.stopped();
                    }
                }
                // Other tabs reload by themselves when selected.
                if let Some(tab) = self.tabs.active_mut()
                    && !tab.url().is_empty()
                {
                    let text = ("The page engine stopped working", "Press Reload to start it again.");
                    tab.notice = Some((text.0.into(), text.1.into()));
                }
                self.start_engine();
            }
        }
    }

    /// Whether clicks on this tab's page may only open what was clicked.
    fn is_strict(&self, id: TabId) -> bool {
        let host = self.tabs.get(id).and_then(|t| sites::site_of(t.address.page_url()));
        host.is_some_and(|h| self.blocks_ads_on(&h) && self.sites.get(&h).and_then(|c| c.may(Permission::Popups)) != Some(true))
    }

    /// A tab that a page opened empty, or on its own site, goes on to another site.
    fn strays(&self, id: TabId, opener: TabId, url: &str) -> bool {
        let page = self.tabs.get(opener).map_or("", |t| t.address.page_url());
        self.live.get(&id).is_some_and(|l| l.by_script) && !may_open(page, "", url)
    }

    fn set_strictness(&self) {
        for (id, live) in &self.live {
            live.view.iter().for_each(|v| v.set_strict(self.is_strict(*id)));
        }
    }

    /// The page that opened this tab, for the first seconds.
    fn just_opened_by(&self, id: TabId) -> Option<TabId> {
        self.live.get(&id)?.opened_at.filter(|t| t.elapsed() < Duration::from_secs(4))?;
        self.tabs.get(id)?.opener()
    }

    fn want_save(&mut self, id: TabId) {
        if let Some(live) = self.live.get_mut(&id) {
            live.save_wanted = true;
        }
    }

    // ---- Showing the result ----

    /// Runs once the event queue is empty, so nothing typed in the meantime can be overwritten.
    pub fn sync(&mut self) {
        if self.closing {
            return;
        }
        self.check_star();
        let (list, list_selected) = self.suggestions();
        let Some(tab) = self.tabs.active() else { return };
        let active = tab.id;
        let live = self.live.get(&active);
        let showable = !self.minimized && tab.notice.is_none() && live.is_some_and(|l| l.has_content && l.view.is_some());
        self.window.set_fullscreen((self.window_fullscreen || tab.fullscreen) && !self.needs_the_bar());
        self.window.set_state(ChromeState {
            layout: self.layout,
            page_color: showable.then(|| live.and_then(|l| l.page_color).unwrap_or(0xFF_FFFF)),
            tabs: self.tabs.iter().map(|t| self.tab_view(t)).collect(),
            active: self.tabs.active_index(),
            can_go_back: tab.can_go_back(),
            can_go_forward: tab.can_go_forward(),
            can_reopen: self.tabs.can_reopen(),
            insecure: tab.address.is_insecure(),
            blocked_popup: tab.blocked_popup.as_ref().map(|u| sites::short_name(&sites::site_of(u).unwrap_or_else(|| "an empty page".into()))),
            ads_allowed: self.settings.block_ads && sites::site_of(tab.url()).is_some_and(|h| !self.blocks_ads_on(&h)),
            starred: self.starred(),
            list,
            list_selected,
            bar: self.settings.bar.then(|| self.bar()),
            ask: self.ask(),
            zoom: live.map(|l| l.zoom).filter(|z| *z != 100 && showable),
            downloads: self.downloads.map(|d| DownloadsView { running: d.running, percent: d.percent, waiting: d.waiting }),
            settings: self.settings,
            site: self.site_view(),
            notice: tab.notice.clone(),
        });
        let filled = self.filled(tab.id, tab.address.text());
        match filled {
            Some((text, from)) => self.window.set_address(&text, true, Some(from)),
            None => self.window.set_address(tab.address.text(), tab.address.is_editing(), None),
        }

        self.show(showable.then_some(active));
        self.note_visibility();
        self.give_focus(active);
        self.ask_pages();
        self.window.set_timer(self.timer());
        self.window.set_monitor(self.monitor());
        self.window.set_library(self.library());
        self.window.set_settings(self.settings_open.then(|| SettingsState {
            settings: self.settings,
            layout: self.layout,
            keys: commands::keymap(),
            blocking: self.blocking_status(),
            sites: self.sites.len(),
        }));
        self.save_session();
    }

    fn tab_view(&self, t: &Tab) -> TabView {
        TabView {
            id: t.id,
            title: title(t),
            icon: t.icon.clone(),
            pinned: t.pinned,
            muted: t.muted,
            awake: t.awake,
            audible: t.audible,
            loading: t.loading,
            loaded: self.live.contains_key(&t.id) || t.url().is_empty(),
        }
    }

    fn show(&mut self, target: Option<TabId>) {
        if target == self.visible {
            return;
        }
        // New page first, then hide the old one, so nothing shows through in between.
        if let Some(view) = target.and_then(|id| self.view(id)) {
            view.set_bounds(self.window.page_rect());
            view.set_visible(true);
        }
        if let Some(view) = self.visible.and_then(|id| self.view(id)) {
            view.set_visible(false);
        }
        self.visible = target;
    }

    fn give_focus(&mut self, active: TabId) {
        match self.focus {
            Focus::Keep => {}
            Focus::Address => {
                self.window.focus_address();
                self.focus = Focus::Keep;
            }
            Focus::Page => {
                let editing = self.tabs.active().is_some_and(|t| t.address.is_editing());
                if let Some(view) = self.view(active).filter(|_| self.visible == Some(active) && !editing) {
                    self.window.page_will_focus();
                    view.focus();
                    self.focus = Focus::Keep;
                } else {
                    // The page gets it when it appears. Until then keep the keyboard in this window.
                    if !self.window.address_has_focus() {
                        self.window.focus_address();
                    }
                    if editing || !self.live.contains_key(&active) && !matches!(self.engine, EngineState::Starting) {
                        self.focus = Focus::Keep;
                    }
                }
            }
        }
    }

    fn save_session(&mut self) {
        let Some(store) = &self.store else { return };
        let now = self.tabs.session();
        if now != self.saved {
            store.save(now.clone());
            self.saved = now;
        }
    }
}

impl App {
    fn save_settings(&self) {
        if let Some(store) = &self.store {
            store.save_settings(self.settings);
        }
    }

    fn look_for(&self, url: &str) -> Look {
        let choice = sites::site_of(url).and_then(|s| self.sites.get(&s).copied()).unwrap_or_default();
        sites::look(browser_ui::is_dark(), choice)
    }

    fn look_for_tab(&self, id: TabId) -> Look {
        self.look_for(self.tabs.get(id).map_or("", |t| t.url()))
    }

    /// The colours were changed, for all sites or one, or Windows switched between light and dark.
    fn restyle(&mut self) {
        let ids: Vec<TabId> = self.live.keys().copied().collect();
        for id in ids {
            let look = self.look_for_tab(id);
            if let Some(live) = self.live.get_mut(&id).filter(|l| l.look != Some(look)) {
                live.look = Some(look);
                live.view.iter().for_each(|v| v.set_look(look));
            }
        }
    }

    fn blocks_ads_on(&self, host: &str) -> bool {
        self.settings.block_ads && self.sites.get(host).is_none_or(|c| c.block_ads != Some(false))
    }

    fn site_view(&self) -> Option<SiteView> {
        let tab = self.tabs.active()?;
        let host = sites::site_of(tab.url())?;
        let choice = self.sites.get(&host).copied().unwrap_or_default();
        Some(SiteView {
            dark: self.look_for(tab.url()).darken,
            block_ads: self.blocks_ads_on(&host),
            custom: !choice.is_default(),
            may: self.permissions_of(&host),
            host,
        })
    }

    /// Changes the choices for the site of the page on screen.
    fn choose_for_site(&mut self, change: impl FnOnce(&mut SiteChoice)) {
        let Some(tab) = self.tabs.active() else { return };
        let (id, Some(host)) = (tab.id, sites::site_of(tab.url())) else { return };
        let (before, after) = self.change_site(&host, change);
        self.set_strictness();
        self.restyle();
        self.live.keys().copied().collect::<Vec<_>>().into_iter().for_each(|id| self.fit_zoom(id));
        if after.block_ads != before.block_ads && self.settings.block_ads {
            self.reload_when_blocker_set(id);
            self.update_blocker();
        }
    }

    /// Changes what is remembered for a site. Returns the choices before and after.
    fn change_site(&mut self, host: &str, change: impl FnOnce(&mut SiteChoice)) -> (SiteChoice, SiteChoice) {
        let before = self.sites.get(host).copied().unwrap_or_default();
        let mut choice = before;
        change(&mut choice);
        if choice != before {
            if choice.is_default() {
                self.sites.remove(host);
            } else {
                self.sites.insert(host.to_owned(), choice);
            }
            if let Some(store) = &self.store {
                store.save_site(host.to_owned(), choice);
            }
        }
        (before, choice)
    }

    fn forget_sites(&mut self) {
        let question = "Forget the colours, ad blocking, size and permissions chosen for particular sites? All of them will use the usual settings.";
        if self.window.confirm(question) {
            self.drop_site_choices();
        }
    }

    fn drop_site_choices(&mut self) {
        let hosts: Vec<String> = self.sites.keys().cloned().collect();
        let ads = self.sites.values().any(|c| c.block_ads.is_some());
        for host in hosts {
            self.change_site(&host, |c| *c = SiteChoice::default());
        }
        if let Some(view) = self.any_view() {
            view.change_permissions(None, None, None);
        }
        self.restyle();
        self.live.keys().copied().collect::<Vec<_>>().into_iter().for_each(|id| self.fit_zoom(id));
        if ads {
            self.update_blocker();
        }
    }

    /// For changes the engine makes for all pages, which it takes through any of them.
    fn any_view(&self) -> Option<&View> {
        self.live.values().find_map(|l| l.view.as_ref())
    }

    fn change_settings(&mut self, new: Settings) {
        let old = std::mem::replace(&mut self.settings, new);
        self.save_settings();
        self.apply_search_settings();
        if old.colors != new.colors {
            self.window.set_appearance(new.colors);
            self.restyle();
        }
        if old.passwords != new.passwords {
            self.live.values().filter_map(|l| l.view.as_ref()).for_each(|v| v.set_passwords(new.passwords));
        }
        if old.block_ads != new.block_ads {
            self.update_blocker();
        }
    }

    fn change_keys(&mut self, change: impl FnOnce(&mut Keymap)) {
        let mut keys = commands::keymap();
        change(&mut keys);
        if let Some(store) = &self.store {
            store.save_shortcuts(keys.to_save());
        }
        commands::use_keymap(keys);
    }

    fn follow_downloads(&mut self) {
        self.downloads = Some(browser_engine::downloads());
        trace::mark(&format!("{:?}", self.downloads));
    }

    // ---- Page size ----

    fn zoom(&mut self, change: impl FnOnce(u32) -> u32) {
        let Some((id, now)) = self.visible.and_then(|id| Some((id, self.live.get(&id)?.zoom))) else { return };
        let percent = change(now);
        if let Some(view) = self.view(id) {
            view.set_zoom(percent);
        }
        self.zoomed(id, percent);
    }

    /// The page on screen has a new size: by a command, or with the mouse wheel inside the page.
    fn zoomed(&mut self, id: TabId, percent: u32) {
        let Some(live) = self.live.get_mut(&id).filter(|l| l.zoom != percent) else { return };
        live.zoom = percent;
        // Files and the like have no site; there it lasts as long as the page.
        if let Some(host) = self.tabs.get(id).and_then(|t| sites::site_of(t.url())) {
            self.change_site(&host, |c| c.zoom = (percent != 100).then_some(percent));
            self.live.keys().copied().collect::<Vec<_>>().into_iter().for_each(|id| self.fit_zoom(id));
        }
    }

    /// Gives a page the size chosen for its site.
    fn fit_zoom(&mut self, id: TabId) {
        let Some(host) = self.tabs.get(id).and_then(|t| sites::site_of(t.address.page_url())) else { return };
        let wanted = self.sites.get(&host).and_then(|c| c.zoom).unwrap_or(100);
        if let Some(live) = self.live.get_mut(&id).filter(|l| l.zoom != wanted) {
            live.zoom = wanted;
            live.view.iter().for_each(|v| v.set_zoom(wanted));
        }
    }
}

fn title(t: &Tab) -> String {
    if t.title.is_empty() { t.url().to_owned() } else { t.title.clone() }
}
