//! Saved data. One thread owns the database, so the window never waits for the disk.

mod schema;
mod session;

use browser_core::session::Session;
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// Changes are collected for this long, then written once.
const BATCH: Duration = Duration::from_millis(500);

/// Dropping it writes anything outstanding and waits for the disk.
pub struct Store {
    sender: Option<Sender<Session>>,
    thread: Option<JoinHandle<()>>,
}

/// The session saved last time, once the database thread has read it.
pub struct Loading(Receiver<Result<Session, String>>);

impl Loading {
    /// `Err` explains why nothing can be loaded or saved this time.
    pub fn wait(self) -> Result<Session, String> {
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
            let _ = loaded.send(session::load(&db).map_err(|e| e.to_string()));
            write_changes(&changes, &mut |s| {
                // A failed write (full disk, for example) is retried by the next change.
                let _ = session::save(&mut db, s);
            });
        });
        (Store { sender: Some(sender), thread: Some(thread) }, Loading(loading))
    }

    pub fn save(&self, session: Session) {
        if let Some(s) = &self.sender {
            let _ = s.send(session);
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

/// Sleeps until something changes, then writes the newest state after [`BATCH`]. Returns when the sender is gone.
fn write_changes(changes: &Receiver<Session>, write: &mut dyn FnMut(&Session)) {
    while let Ok(mut newest) = changes.recv() {
        let due = Instant::now() + BATCH;
        let ended = loop {
            match changes.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Ok(s) => newest = s,
                Err(RecvTimeoutError::Timeout) => break false,
                Err(RecvTimeoutError::Disconnected) => break true,
            }
        };
        write(&newest);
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
    use browser_core::session::SavedTab;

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

    fn session(urls: &[&str]) -> Session {
        let tab = |u: &&str| SavedTab {
            url: u.to_string(),
            title: format!("عنوان {u}"),
            pinned: *u == "a",
            muted: *u == "b",
            icon: (*u == "a").then(|| vec![1, 2, 3].into()),
        };
        Session { tabs: urls.iter().map(tab).collect(), active: urls.len() - 1 }
    }
    fn load(d: &Dir) -> Result<Session, String> {
        Store::open(d.db()).1.wait()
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
                tx.send(session(&["a"])).unwrap();
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let mut writes = 0;
        write_changes(&rx, &mut |_| writes += 1);
        sender.join().unwrap();
        assert!((2..=5).contains(&writes), "{writes}");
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
