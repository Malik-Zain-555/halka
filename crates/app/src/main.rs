#![windows_subsystem = "windows"]
//! Wires the window, the engine and the logic together. All state changes happen in [`App::handle`].

mod trace;

use browser_core::{address::AddressBar, commands::Command, input};
use browser_engine::{Engine, Event as EngineEvent, Sink, View};
use browser_ui::{ChromeState, UiEvent, Waker, Window};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    path::PathBuf,
    rc::Rc,
};

enum Event {
    Ui(UiEvent),
    Engine(EngineEvent),
}

/// Callbacks push here and wake the loop; only [`Shared::drain`] takes events out.
struct Shared {
    queue: RefCell<VecDeque<Event>>,
    waker: Waker,
    app: RefCell<Option<App>>,
    draining: Cell<bool>,
}

impl Shared {
    fn push(&self, e: Event) {
        self.queue.borrow_mut().push_back(e);
        self.waker.wake();
    }

    fn next(&self) -> Option<Event> {
        self.queue.borrow_mut().pop_front()
    }

    /// Handling an event can pump messages and land here again. The outer call picks up the new events.
    fn drain(&self) {
        if self.draining.replace(true) {
            return;
        }
        if let Some(app) = self.app.borrow_mut().as_mut() {
            while let Some(e) = self.next() {
                app.handle(e);
            }
        }
        self.draining.set(false);
    }
}

enum EngineState {
    Starting,
    Ready(Engine),
    Failed,
}

struct App {
    window: Rc<Window>,
    sink: Sink,
    user_data: PathBuf,
    engine: EngineState,
    view: Option<View>,
    /// A view was asked for and hasn't arrived yet.
    creating_view: bool,
    /// Something needs a view: typing has begun, or a page is waiting to open.
    want_view: bool,
    /// The latest URL asked for while there was no view.
    pending: Option<String>,
    /// Give the page the keyboard once it appears.
    focus_when_shown: bool,
    page_shown: bool,
    minimized: bool,
    address: AddressBar,
    chrome: ChromeState,
}

impl App {
    fn handle(&mut self, e: Event) {
        match e {
            Event::Ui(e) => self.on_ui(e),
            Event::Engine(e) => self.on_engine(e),
        }
        self.chrome.insecure = self.address.is_insecure();
        self.window.set_state(self.chrome.clone());
    }

    fn on_ui(&mut self, e: UiEvent) {
        match e {
            UiEvent::Command(c) => self.command(c),
            UiEvent::AddressEdited => {
                self.address.user_edited();
                // Typing is followed by a page load, so use the time to get the engine going.
                self.want_view = true;
                self.ensure_view();
            }
            UiEvent::AddressSubmitted(text) => {
                if let Some(url) = self.address.submit(&text) {
                    self.window.set_address(&url);
                    self.open(url);
                }
            }
            UiEvent::AddressCancelled => {
                let text = self.address.revert();
                self.window.set_address(&text);
                self.focus_page();
            }
            UiEvent::FocusPage => self.focus_page(),
            UiEvent::Resized(r) => {
                if let Some(v) = &self.view {
                    v.set_bounds(r);
                }
            }
            UiEvent::Moved => {
                if let Some(v) = &self.view {
                    v.window_moved();
                }
            }
            UiEvent::Minimized(on) => {
                if self.minimized != on {
                    self.minimized = on;
                    self.sync_visibility();
                }
            }
            UiEvent::CloseRequested => {
                self.view = None;
                self.window.close();
            }
        }
    }

    fn command(&mut self, c: Command) {
        if c == Command::FocusAddress {
            return self.window.focus_address();
        }
        let Some(view) = &self.view else {
            if matches!(c, Command::Reload | Command::HardReload) {
                self.reopen();
            }
            return;
        };
        match c {
            Command::Back => view.back(),
            Command::Forward => view.forward(),
            // The new-tab page has nothing to reload.
            Command::Reload | Command::HardReload if self.address.page_url().is_empty() => {}
            Command::Reload => view.reload(),
            Command::HardReload => view.hard_reload(),
            Command::Stop => view.stop(),
            Command::FocusAddress => {}
        }
    }

    /// Reload after the engine died or failed to start.
    fn reopen(&mut self) {
        if matches!(self.engine, EngineState::Failed) {
            self.chrome.notice = None;
            self.start_engine();
        }
        let url = self.pending.take().unwrap_or_else(|| self.address.page_url().to_owned());
        if !url.is_empty() {
            self.open(url);
        }
    }

    fn on_engine(&mut self, e: EngineEvent) {
        match e {
            EngineEvent::Ready(engine) => {
                trace::mark("engine_ready");
                self.engine = EngineState::Ready(engine);
                if self.want_view {
                    self.ensure_view();
                }
            }
            EngineEvent::ViewCreated(view) => {
                trace::mark("view_created");
                self.creating_view = false;
                view.set_bounds(self.window.page_rect());
                self.view = Some(view);
                if let Some(url) = self.pending.take() {
                    self.open(url);
                }
            }
            EngineEvent::Unavailable(why) => {
                self.engine = EngineState::Failed;
                self.creating_view = false;
                self.chrome.loading = false;
                let detail = format!(
                    "The Microsoft Edge WebView2 Runtime didn't start: {why}. Install or repair it, then press Reload."
                );
                self.show_notice("Web pages can't be shown", &detail);
            }
            EngineEvent::Source(url) => {
                if let Some(text) = self.address.page_changed(&url) {
                    self.window.set_address(&text);
                }
            }
            EngineEvent::Title(t) => self.chrome.title = t,
            EngineEvent::LoadStarted => self.chrome.loading = true,
            EngineEvent::ContentArrived => {
                trace::mark("content_arrived");
                self.chrome.notice = None;
                if !self.page_shown {
                    self.page_shown = true;
                    self.sync_visibility();
                }
                if std::mem::take(&mut self.focus_when_shown) && !self.address.is_editing() {
                    self.focus_page();
                }
            }
            EngineEvent::LoadFinished => {
                trace::mark("load_finished");
                self.chrome.loading = false;
                if let Some(text) = self.address.navigation_finished() {
                    self.window.set_address(&text);
                }
            }
            EngineEvent::History { back, forward } => {
                self.chrome.can_go_back = back;
                self.chrome.can_go_forward = forward;
            }
            EngineEvent::Command(c) => self.command(c),
            EngineEvent::FocusLeft => self.window.focus_address(),
            EngineEvent::PageCrashed => {
                self.chrome.loading = false;
                self.show_notice("This page stopped working", "Press Reload to open it again.");
            }
            EngineEvent::EngineCrashed => {
                self.view = None;
                self.creating_view = false;
                self.want_view = false;
                self.chrome.loading = false;
                self.chrome.can_go_back = false;
                self.chrome.can_go_forward = false;
                self.show_notice("The page engine stopped working", "Press Reload to start it again.");
                self.start_engine();
            }
        }
    }

    fn start_engine(&mut self) {
        self.engine = EngineState::Starting;
        Engine::start(&self.user_data, self.sink.clone());
    }

    fn ensure_view(&mut self) {
        if self.view.is_some() || self.creating_view {
            return;
        }
        if let EngineState::Ready(engine) = &self.engine {
            self.creating_view = true;
            engine.create_view(self.window.handle(), self.sink.clone());
        }
    }

    fn open(&mut self, url: String) {
        let Some(view) = &self.view else {
            self.pending = Some(url);
            self.want_view = true;
            self.focus_when_shown = true;
            self.chrome.loading = !matches!(self.engine, EngineState::Failed);
            return self.ensure_view();
        };
        if view.navigate(&url) {
            self.focus_when_shown = true;
            self.chrome.loading = true;
            if self.page_shown {
                self.focus_page();
            }
        } else {
            self.chrome.loading = false;
            self.show_notice("That address can't be opened", &url);
        }
    }

    fn focus_page(&mut self) {
        match &self.view {
            Some(view) if self.page_shown && !self.minimized => {
                self.window.page_will_focus();
                view.focus();
            }
            // With no page, the address bar is the only useful place for the keyboard.
            _ if !self.window.address_has_focus() => self.window.focus_address(),
            _ => {}
        }
    }

    fn show_notice(&mut self, heading: &str, detail: &str) {
        self.chrome.notice = Some((heading.into(), detail.into()));
        self.page_shown = false;
        self.sync_visibility();
    }

    fn sync_visibility(&self) {
        if let Some(view) = &self.view {
            view.set_visible(self.page_shown && !self.minimized);
        }
    }
}

#[derive(Default)]
struct Args {
    profile: Option<PathBuf>,
    url: Option<String>,
}

fn args() -> Args {
    let mut out = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == "--profile" {
            out.profile = it.next().map(PathBuf::from);
        } else {
            out.url = input::parse(&a);
        }
    }
    out
}

fn user_data(choice: Option<PathBuf>) -> Result<PathBuf, String> {
    let dir = match choice {
        Some(dir) => std::path::absolute(dir).map_err(|e| e.to_string())?,
        None => PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?).join("RustBrowser"),
    };
    let dir = dir.join("Engine");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Can't create {}: {e}", dir.display()))?;
    Ok(dir)
}

fn start() -> Result<(), String> {
    trace::mark("main");
    browser_engine::init_thread().map_err(|e| e.to_string())?;
    let args = args();
    let user_data = user_data(args.profile)?;

    let waker = Waker::default();
    let shared = Rc::new(Shared {
        queue: RefCell::default(),
        waker: waker.clone(),
        app: RefCell::new(None),
        draining: Cell::new(false),
    });
    let (for_ui, for_wake, for_engine) = (Rc::downgrade(&shared), Rc::downgrade(&shared), Rc::downgrade(&shared));
    let window = Window::new(
        waker,
        Box::new(move |e| {
            if let Some(s) = for_ui.upgrade() {
                s.push(Event::Ui(e));
            }
        }),
        Box::new(move || {
            if let Some(s) = for_wake.upgrade() {
                s.drain();
            }
        }),
    )
    .map_err(|e| format!("Can't create the window: {e}"))?;
    let window = Rc::new(window);
    window.show();
    trace::mark("window_shown");

    let sink: Sink = Rc::new(move |e| {
        if let Some(s) = for_engine.upgrade() {
            s.push(Event::Engine(e));
        }
    });
    let mut app = App {
        window: window.clone(),
        sink,
        user_data,
        engine: EngineState::Starting,
        view: None,
        creating_view: false,
        want_view: false,
        pending: None,
        focus_when_shown: false,
        page_shown: false,
        minimized: false,
        address: AddressBar::default(),
        chrome: ChromeState::default(),
    };
    app.start_engine();
    if let Some(url) = args.url {
        window.set_address(&url);
        app.open(url);
        window.set_state(app.chrome.clone());
    }
    *shared.app.borrow_mut() = Some(app);
    shared.drain();
    browser_ui::run(&window);
    Ok(())
}

fn main() {
    if let Err(e) = start() {
        browser_ui::show_fatal_error(&e);
        std::process::exit(1);
    }
}
