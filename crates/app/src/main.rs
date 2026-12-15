#![windows_subsystem = "windows"]
//! Start-up, and the event queue between callbacks and the application.

mod app;
mod trace;

use app::{App, Background, Courier, Event, Push};
use browser_core::input;
use browser_engine::Engine;
use browser_store::{Loaded, Store};
use browser_ui::{ChromeState, Instance, Waker, Window, setup};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc::{Receiver, channel},
    time::Duration,
};

/// Callbacks push here and wake the loop; only [`Shared::drain`] takes events out.
struct Shared {
    queue: RefCell<VecDeque<Event>>,
    /// Sent by other threads, which wake the loop themselves.
    answers: Receiver<Background>,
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
        let queued = self.queue.borrow_mut().pop_front();
        queued.or_else(|| self.answers.try_recv().ok().map(Event::Background))
    }

    /// Handling an event can pump messages and land here again. The outer call picks up the new events.
    fn drain(&self) {
        if self.draining.replace(true) {
            return;
        }
        if let Some(app) = self.app.borrow_mut().as_mut() {
            while let Some(first) = self.next() {
                app.handle(first);
                while let Some(e) = self.next() {
                    app.handle(e);
                }
                app.sync();
            }
        }
        self.draining.set(false);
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

/// Data from before the browser had its name stays where it is: the engine remembers full paths inside it.
fn usual_dir(base: &Path) -> PathBuf {
    let old = base.join("RustBrowser");
    if old.join("browser.db").exists() { old } else { base.join("Halka") }
}

fn profile_dir(choice: Option<PathBuf>) -> Result<PathBuf, String> {
    let dir = match choice {
        Some(dir) => std::path::absolute(dir).map_err(|e| e.to_string())?,
        None => usual_dir(Path::new(&std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?)),
    };
    std::fs::create_dir_all(dir.join("Engine")).map_err(|e| format!("Can't create {}: {e}", dir.display()))?;
    Ok(dir)
}

fn start() -> Result<(), String> {
    trace::mark("main");
    let given: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    if let Some((task, quiet)) = setup::wanted(&std::env::current_exe().unwrap_or_default().into_os_string(), &given) {
        let done = setup::perform(task, quiet, env!("CARGO_PKG_VERSION"), Engine::is_installed());
        // Nobody is there to close a message.
        if quiet && done.is_err() {
            std::process::exit(1);
        }
        return done;
    }
    let args = args();
    let profile = profile_dir(args.profile)?;
    let Some(instance) = Instance::claim(&profile, args.url.as_deref())? else { return Ok(()) };
    // Read in the background while the window is being made.
    let (store, loading) = Store::open(profile.join("browser.db"));
    browser_engine::init_thread().map_err(|e| e.to_string())?;

    let waker = Waker::default();
    let (answer, answers) = channel();
    let shared = Rc::new(Shared {
        queue: RefCell::default(),
        answers,
        waker: waker.clone(),
        app: RefCell::new(None),
        draining: Cell::new(false),
    });
    let (for_push, for_wake) = (Rc::downgrade(&shared), Rc::downgrade(&shared));
    let push: Push = Rc::new(move |e| {
        if let Some(s) = for_push.upgrade() {
            s.push(e);
        }
    });
    let from_ui = push.clone();
    let window = Window::new(
        &instance,
        waker,
        Box::new(move |e| from_ui(Event::Ui(e))),
        Box::new(move || {
            if let Some(s) = for_wake.upgrade() {
                s.drain();
            }
        }),
    )
    .map_err(|e| format!("Can't create the window: {e}"))?;
    let window = Rc::new(window);
    // Almost always ready by now. Knowing the layout avoids showing one and switching to the other.
    let early = loading.wait_for(Duration::from_millis(60));
    if let Some(Ok(loaded)) = &early {
        window.set_appearance(loaded.settings.colors);
        window.set_state(ChromeState { layout: loaded.layout, ..Default::default() });
    }
    window.show();
    trace::mark("window_shown");

    let (store, loaded) = match early.unwrap_or_else(|| loading.wait()) {
        Ok(loaded) => (Some(store), loaded),
        Err(why) => {
            browser_ui::show_warning(&window, &format!("Your tabs can't be loaded or saved this time: {why}."));
            (None, Loaded::default())
        }
    };
    trace::mark("session_loaded");
    window.set_appearance(loaded.settings.colors);
    let courier = Courier { send: answer, wake: window.remote_waker() };
    if let Some(store) = &store {
        let courier = courier.clone();
        store.listen(Box::new(move |a| courier.deliver(Background::Store(a))));
    }
    let mut app = App::new(window.clone(), push, courier, profile.join("Engine"), store, loaded);
    app.start(args.url);
    *shared.app.borrow_mut() = Some(app);
    shared.drain();
    browser_ui::run(&window);
    drop(instance);
    Ok(())
}

fn main() {
    if let Err(e) = start() {
        browser_ui::show_fatal_error(&e);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::usual_dir;

    #[test]
    fn data_from_before_the_name_is_still_used() {
        let base = std::env::temp_dir().join(format!("halka-dir-{}", std::process::id()));
        let old = base.join("RustBrowser");
        std::fs::create_dir_all(&old).unwrap();
        let without = usual_dir(&base);
        std::fs::write(old.join("browser.db"), "").unwrap();
        let with = usual_dir(&base);
        std::fs::remove_dir_all(&base).unwrap();
        assert_eq!(without, base.join("Halka"));
        assert_eq!(with, old);
    }
}
