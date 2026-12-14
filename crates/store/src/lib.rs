//! Saved data. One thread owns the database, so the window never waits for the disk.

mod crashes;
mod meta;
mod schema;
mod session;

use browser_core::{layout::Mode, session::Session};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// Changes are collected for this long, then written once.
const BATCH: Duration = Duration::from_millis(500);

enum Change {
    Session(Session),
    RunningWell,
    Layout(Mode),
}

const LAYOUT: &str = "layout";

/// What was found on disk at start-up.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    pub session: Session,
    /// How many times in a row the browser has died soon after starting.
    pub quick_crashes: u32,
    pub layout: Mode,
}

/// Dropping it writes anything outstanding, records a clean exit and waits for the disk.
pub struct Store {
    sender: Option<Sender<Change>>,
    thread: Option<JoinHandle<()>>,
}

/// The data saved last time, once the database thread has read it.
pub struct Loading(Receiver<Result<Loaded, String>>);

impl Loading {
    /// Waits only briefly, for use before the window is shown.
    pub fn wait_for(&self, time: Duration) -> Option<Result<Loaded, String>> {
        self.0.recv_timeout(time).ok()
    }

    /// `Err` explains why nothing can be loaded or saved this time.
    pub fn wait(self) -> Result<Loaded, String> {
        self.0.recv().unwrap_or_else(|_| Err("the storage thread stopped".into()))
    }
}

impl Store {
    pub fn open(path: PathBuf) -> (Store, Loading) {
        let (sender, changes) = channel();
        let (loaded, loading) = channel();
        let thread = std::thread::spawn(move || {
            let mut db = match open_or_replace(&path) {
                Ok(db) => db,
                Err(e) => {
                    let _ = loaded.send(Err(e));
                    return;
                }
            };
            let found = session::load(&db).map(|session| Loaded { session, quick_crashes: crashes::count(&db), layout: load_layout(&db) });
            let _ = loaded.send(found.map_err(|e| e.to_string()));
            // Counts as a crash until shown otherwise.
            let _ = crashes::starting(&db);
            // A failed write (full disk, for example) is retried by the next change.
            write_changes(&changes, &mut |change| {
                let _ = match change {
                    Change::Session(s) => session::save(&mut db, s),
                    Change::RunningWell => crashes::clear(&db),
                    Change::Layout(mode) => meta::set(&db, LAYOUT, *mode as u32),
                };
            });
            let _ = crashes::clear(&db);
        });
        (Store { sender: Some(sender), thread: Some(thread) }, Loading(loading))
    }

    pub fn save(&self, session: Session) {
        if let Some(s) = &self.sender {
            let _ = s.send(Change::Session(session));
        }
    }

    pub fn save_layout(&self, mode: Mode) {
        if let Some(s) = &self.sender {
            let _ = s.send(Change::Layout(mode));
        }
    }

    /// The browser has run long enough that an end from now on isn't a start-up crash.
    pub fn running_well(&self) {
        if let Some(s) = &self.sender {
            let _ = s.send(Change::RunningWell);
        }
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        self.sender = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn load_layout(db: &rusqlite::Connection) -> Mode {
    let stored = meta::get(db, LAYOUT);
    [Mode::Sidebar, Mode::SidebarNarrow].into_iter().find(|m| Some(*m as u32) == stored).unwrap_or_default()
}

/// Sleeps until something changes, then writes the newest state after [`BATCH`]. Returns when the sender is gone.
fn write_changes(changes: &Receiver<Change>, write: &mut dyn FnMut(&Change)) {
    while let Ok(first) = changes.recv() {
        let Change::Session(mut newest) = first else {
            write(&first);
            continue;
        };
        let due = Instant::now() + BATCH;
        let ended = loop {
            match changes.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Ok(Change::Session(s)) => newest = s,
                Ok(other) => write(&other),
                Err(RecvTimeoutError::Timeout) => break false,
                Err(RecvTimeoutError::Disconnected) => break true,
            }
        };
        write(&Change::Session(newest));
        if ended {
            return;
        }
    }
}

/// A damaged file is renamed and a new one started: losing a session is better than not starting.
fn open_or_replace(path: &Path) -> Result<rusqlite::Connection, String> {
    match schema::open(path) {
        Err(schema::Error::Damaged(_)) => {
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            for suffix in ["", "-wal", "-shm"] {
                let from = with_suffix(path, suffix);
                if from.exists() {
                    std::fs::rename(&from, with_suffix(path, &format!(".damaged-{stamp}{suffix}"))).map_err(|e| e.to_string())?;
                }
            }
            schema::open(path).map_err(|e| e.to_string())
        }
        other => other.map_err(|e| e.to_string()),
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    s.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::{
        history::{Entry, History},
        session::SavedTab,
    };

    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Dir {
            let d = std::env::temp_dir().join(format!("browser-store-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
        fn db(&self) -> PathBuf {
            self.0.join("browser.db")
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn pages(urls: &[&str]) -> Vec<Entry> {
        urls.iter().map(|u| Entry { url: u.to_string(), title: format!("t{u}") }).collect()
    }
    fn session(urls: &[&str]) -> Session {
        let tab = |u: &&str| SavedTab {
            url: u.to_string(),
            title: format!("عنوان {u}"),
            pinned: *u == "a",
            muted: *u == "b",
            awake: *u == "c",
            icon: (*u == "a").then(|| vec![1, 2, 3].into()),
            history: History { back: pages(&["1", "2", "3"]), forward: pages(&["8", "9"]) },
            scroll: 1234,
        };
        Session { tabs: urls.iter().map(tab).collect(), active: urls.len() - 1 }
    }
    fn load(d: &Dir) -> Result<Session, String> {
        Store::open(d.db()).1.wait().map(|l| l.session)
    }

    #[test]
    fn saved_tabs_come_back() {
        let d = Dir::new("round");
        assert_eq!(load(&d), Ok(Session::default()));
        let (s, _l) = Store::open(d.db());
        s.save(session(&["x"]));
        s.save(session(&["a", "b", "c"]));
        drop(s);
        assert_eq!(load(&d), Ok(session(&["a", "b", "c"])));
        let (s, _l) = Store::open(d.db());
        s.save(Session::default());
        drop(s);
        assert_eq!(load(&d), Ok(Session::default()));
    }

    #[test]
    fn saved_within_a_second_without_a_clean_exit() {
        let d = Dir::new("kill");
        let (s, l) = Store::open(d.db());
        l.wait().unwrap();
        s.save(session(&["a"]));
        std::thread::sleep(Duration::from_millis(1000));
        std::mem::forget(s);
        assert_eq!(load(&d), Ok(session(&["a"])));
    }

    #[test]
    fn a_steady_stream_of_changes_is_still_written() {
        let (tx, rx) = channel();
        let sender = std::thread::spawn(move || {
            for _ in 0..30 {
                tx.send(Change::Session(session(&["a"]))).unwrap();
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let mut writes = 0;
        write_changes(&rx, &mut |_| writes += 1);
        sender.join().unwrap();
        assert!((2..=5).contains(&writes), "{writes}");
    }

    #[test]
    fn quick_crashes_are_counted_until_a_good_run() {
        let d = Dir::new("crashes");
        let crash = |well: bool| {
            let (s, l) = Store::open(d.db());
            let n = l.wait().unwrap().quick_crashes;
            if well {
                s.running_well();
            }
            std::thread::sleep(Duration::from_millis(700));
            std::mem::forget(s);
            n
        };
        assert_eq!([crash(false), crash(false), crash(false)], [0, 1, 2]);
        assert_eq!([crash(true), crash(false)], [3, 0]);
        let (s, l) = Store::open(d.db());
        assert_eq!(l.wait().unwrap().quick_crashes, 1);
        drop(s);
        assert_eq!(Store::open(d.db()).1.wait().unwrap().quick_crashes, 0);
    }

    #[test]
    fn the_layout_is_remembered() {
        let d = Dir::new("layout");
        for mode in [Mode::Top, Mode::Sidebar, Mode::SidebarNarrow, Mode::Top] {
            let (s, _l) = Store::open(d.db());
            s.save_layout(mode);
            drop(s);
            assert_eq!(Store::open(d.db()).1.wait().unwrap().layout, mode);
        }
    }

    #[test]
    fn data_from_the_previous_version_is_kept() {
        let d = Dir::new("upgrade");
        let db = rusqlite::Connection::open(d.db()).unwrap();
        db.execute_batch(schema::FIRST_VERSION_WITH_ONE_TAB).unwrap();
        drop(db);
        let s = load(&d).unwrap();
        assert_eq!((s.tabs[0].url.as_str(), s.tabs[0].pinned), ("https://a/", true));
    }

    #[test]
    fn damaged_files_are_set_aside() {
        let d = Dir::new("damaged");
        std::fs::write(d.db(), vec![7u8; 5000]).unwrap();
        assert_eq!(load(&d), Ok(Session::default()));
        let kept = std::fs::read_dir(&d.0).unwrap().filter(|f| f.as_ref().unwrap().file_name().to_string_lossy().contains("damaged"));
        assert_eq!(kept.count(), 1);
    }

    #[test]
    fn a_newer_database_is_left_untouched() {
        let d = Dir::new("newer");
        let db = rusqlite::Connection::open(d.db()).unwrap();
        db.execute_batch("PRAGMA user_version = 999; CREATE TABLE future(x);").unwrap();
        drop(db);
        assert!(load(&d).is_err());
        let db = rusqlite::Connection::open(d.db()).unwrap();
        assert_eq!(db.query_row("SELECT count(*) FROM future", [], |r| r.get::<_, i64>(0)), Ok(0));
    }
}
