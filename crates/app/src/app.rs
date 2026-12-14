//! All state and every state change. Events change the tab model; [`App::sync`] then pushes the
//! model to the window, the page views and the store.

use crate::trace;
use browser_core::{
    commands::Command,
    input,
    session::Session,
    tabs::{Place, Tab, TabId, Tabs},
};
use browser_engine::{Engine, EngineEvent, NewWindow, Sink, View, ViewEvent};
use browser_store::Store;
use browser_ui::{ChromeState, TabView, UiEvent, Window};
use std::{collections::HashMap, path::PathBuf, rc::Rc};

pub enum Event {
    Ui(UiEvent),
    Engine(EngineEvent),
    View(ViewKey, ViewEvent),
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
}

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
    /// F11, as opposed to a page that asked for it.
    window_fullscreen: bool,
    closing: bool,
}

impl App {
    pub fn new(window: Rc<Window>, push: Push, user_data: PathBuf, store: Option<Store>, saved: Session) -> App {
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
            window_fullscreen: false,
            closing: false,
        }
    }

    pub fn start(&mut self, url: Option<String>) {
        self.start_engine();
        match url {
            Some(url) => self.open_in_new_tab(&url),
            None if self.tabs.is_empty() => self.new_tab(),
            None => self.activated(),
        }
        self.sync();
    }

    pub fn handle(&mut self, e: Event) {
        match e {
            _ if self.closing => {}
            Event::Ui(e) => self.on_ui(e),
            Event::Engine(e) => self.on_engine(e),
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
                    tab.address.edited(text);
                    let id = tab.id;
                    // Typing is followed by a page load, so use the time to get the engine going.
                    self.ensure_view(id, None);
                }
            }
            UiEvent::AddressSubmitted(text) => {
                if let Some(tab) = self.tabs.active_mut()
                    && let Some(url) = tab.address.submit(&text)
                {
                    let id = tab.id;
                    self.load(id, url);
                    self.focus = Focus::Page;
                }
            }
            UiEvent::AddressCancelled => {
                if let Some(tab) = self.tabs.active_mut() {
                    tab.address.revert();
                }
                self.focus = Focus::Page;
            }
            UiEvent::FocusPage => self.focus = Focus::Page,
            UiEvent::TabSelected(id) => {
                if self.tabs.active_id() != Some(id) {
                    self.tabs.activate(id);
                    self.activated();
                }
            }
            UiEvent::TabClosed(id) => self.close_tab(id),
            UiEvent::CloseOthers(id) => {
                for other in self.tabs.others(id) {
                    self.close_tab(other);
                }
            }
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
            UiEvent::TabReload(id) => self.reload(id, false),
            UiEvent::AllowPopup => {
                if let Some(tab) = self.tabs.active_mut()
                    && let Some(url) = tab.blocked_popup.take()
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
            UiEvent::CloseRequested => self.close_window(),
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
            Command::Back => view.into_iter().for_each(View::back),
            Command::Forward => view.into_iter().for_each(View::forward),
            Command::Stop => view.into_iter().for_each(View::stop),
            Command::Reload => self.reload(active, false),
            Command::HardReload => self.reload(active, true),
            Command::NewTab => self.new_tab(),
            Command::CloseTab => self.close_tab(active),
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

    fn open_in_new_tab(&mut self, url: &str) {
        let id = self.tabs.open(Place::End);
        self.tabs.activate(id);
        self.load(id, url.to_owned());
        self.activated();
    }

    /// A different tab was selected: load it if needed and decide who gets the keyboard.
    fn activated(&mut self) {
        let Some(tab) = self.tabs.active() else { return };
        let (id, url) = (tab.id, tab.url().to_owned());
        self.window_fullscreen &= !url.is_empty();
        self.focus = if url.is_empty() || tab.address.is_editing() { Focus::Address } else { Focus::Page };
        if !url.is_empty() && !self.live.contains_key(&id) && tab.notice.is_none() {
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
            None => self.load(id, url),
        }
    }

    /// Starts making a view unless the tab has one. If the engine isn't ready, `on_engine` comes back to it.
    fn ensure_view(&mut self, id: TabId, opener: Option<NewWindow>) {
        if self.live.contains_key(&id) {
            return;
        }
        let EngineState::Ready(engine) = &self.engine else { return };
        self.next_number += 1;
        let key = ViewKey { tab: id, number: self.next_number };
        self.live.insert(id, Live { number: key.number, view: None, has_content: false, opener });
        let push = self.push.clone();
        let sink: Sink<ViewEvent> = Rc::new(move |e| push(Event::View(key, e)));
        engine.create_view(self.window.handle(), sink);
    }

    fn start_engine(&mut self) {
        self.engine = EngineState::Starting;
        let push = self.push.clone();
        Engine::start(&self.user_data, Rc::new(move |e| push(Event::Engine(e))));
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
            }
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
        let Some(tab) = self.tabs.get_mut(id) else { return };
        match e {
            ViewEvent::Created(view) => {
                trace::mark("view_created");
                view.set_muted(tab.muted);
                let Some(live) = self.live.get_mut(&id) else { return };
                let opener = live.opener.take();
                live.view = Some(view);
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
            }
            ViewEvent::CreateFailed(why) => {
                self.drop_view(id);
                self.engine_trouble(id, &why);
            }
            ViewEvent::Source(url) => {
                tab.address.page_changed(&url);
                tab.pending = None;
            }
            ViewEvent::Title(t) => tab.title = t,
            ViewEvent::Icon(icon) => tab.icon = icon,
            ViewEvent::LoadStarted => {
                tab.loading = true;
                tab.blocked_popup = None;
            }
            ViewEvent::ContentArrived => {
                trace::mark("content_arrived");
                tab.notice = None;
                if let Some(live) = self.live.get_mut(&id) {
                    live.has_content = true;
                }
            }
            ViewEvent::LoadFinished => {
                trace::mark("load_finished");
                tab.loading = false;
                tab.address.finished();
            }
            ViewEvent::History { back, forward } => {
                tab.can_go_back = back;
                tab.can_go_forward = forward;
            }
            ViewEvent::Audible(on) => tab.audible = on,
            ViewEvent::Fullscreen(on) => tab.fullscreen = on,
            ViewEvent::NewWindow(request) => {
                if !request.user_initiated {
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
                if !background {
                    self.tabs.activate(child);
                    self.activated();
                }
            }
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
                self.visible = None;
                for id in dead {
                    if let Some(tab) = self.tabs.get_mut(id) {
                        tab.stopped();
                        tab.can_go_back = false;
                        tab.can_go_forward = false;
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

    // ---- Showing the result ----

    /// Runs once the event queue is empty, so nothing typed in the meantime can be overwritten.
    pub fn sync(&mut self) {
        if self.closing {
            return;
        }
        let Some(tab) = self.tabs.active() else { return };
        let active = tab.id;
        self.window.set_fullscreen(self.window_fullscreen || tab.fullscreen);
        self.window.set_state(ChromeState {
            tabs: self.tabs.iter().map(tab_view).collect(),
            active: self.tabs.active_index(),
            can_go_back: tab.can_go_back,
            can_go_forward: tab.can_go_forward,
            can_reopen: self.tabs.can_reopen(),
            insecure: tab.address.is_insecure(),
            blocked_popup: tab.blocked_popup.is_some(),
            notice: tab.notice.clone(),
        });
        self.window.set_address(tab.address.text());

        let showable = !self.minimized
            && tab.notice.is_none()
            && self.live.get(&active).is_some_and(|l| l.has_content && l.view.is_some());
        self.show(showable.then_some(active));
        self.give_focus(active);
        self.save_session();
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

fn tab_view(t: &Tab) -> TabView {
    TabView {
        id: t.id,
        title: if t.title.is_empty() { t.url().to_owned() } else { t.title.clone() },
        icon: t.icon.clone(),
        pinned: t.pinned,
        muted: t.muted,
        audible: t.audible,
        loading: t.loading,
    }
}
