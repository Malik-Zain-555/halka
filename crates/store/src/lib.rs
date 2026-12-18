//! Saved data. One thread owns the database, so the window never waits for the disk.

mod crashes;
mod meta;
mod pages;
mod schema;
mod session;

use browser_core::{
    bookmarks::{self, Bookmark},
    bar::{BarItem, Settings, bar_items},
    input::Engine,
    sites::{Colors, Permissions, SiteChoice},
    layout::Mode,
    library::{Row, Shelf},
    session::Session,
    suggest::Suggestion,
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Changes are collected for this long, then written once.
const BATCH: Duration = Duration::from_millis(500);

enum Change {
    Session(Session),
    Note(Note),
    RunningWell,
    Layout(Mode),
    Settings(Settings),
    Site(String, SiteChoice),
    Shortcuts(Vec<(String, Option<u32>)>),
    Bookmark(Bookmark),
    Unbookmark(String),
    Forget(String),
    ClearHistory(Option<i64>),
    Import(PathBuf),
    Export(PathBuf),
    Ask(Question),
    Listen(Box<dyn Fn(Answer) + Send>),
}

/// Something to remember about a page that was opened. Times are in seconds since 1970.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    Visit { url: String, title: String, typed: bool, time: i64 },
    Title { url: String, title: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    Suggest(String),
    /// The most used sites, for the empty address bar.
    Top,
    /// Is this address bookmarked?
    Starred(String),
    /// What the bookmarks bar shows.
    Bar,
    /// `before` continues after the last row already known.
    List { shelf: Shelf, text: String, before: Option<i64> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Suggestions { text: String, pages: Vec<Suggestion> },
    Top(Vec<Suggestion>),
    Starred { url: String, on: bool },
    Bar(Vec<BarItem>),
    /// Repeats the question, because the window may have moved on since.
    List { shelf: Shelf, text: String, before: Option<i64>, rows: Vec<Row> },
    /// Something was added or cleared, so an open list is out of date. Not sent for single rows being removed.
    Changed,
    HistoryCleared(Result<(), String>),
    Imported(Result<Imported, String>),
    /// How many were written.
    Exported(Result<usize, String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Imported {
    pub added: usize,
    pub already_there: usize,
}

/// Seconds since 1970.
pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

const LAYOUT: &str = "layout";

/// What was found on disk at start-up.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    pub session: Session,
    /// How many times in a row the browser has died soon after starting.
    pub quick_crashes: u32,
    pub layout: Mode,
    pub settings: Settings,
    /// Choices made for particular sites.
    pub sites: Vec<(String, SiteChoice)>,
    /// Commands whose keys were changed, by name.
    pub shortcuts: Vec<(String, Option<u32>)>,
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
            let found = session::load(&db).map(|session| Loaded {
                session,
                quick_crashes: crashes::count(&db),
                layout: load_layout(&db),
                settings: load_settings(&db),
                sites: load_sites(&db).unwrap_or_default(),
                shortcuts: load_shortcuts(&db).unwrap_or_default(),
            });
            let _ = loaded.send(found.map_err(|e| e.to_string()));
            // Counts as a crash until shown otherwise.
            let _ = crashes::starting(&db);
            let mut worker = Worker { db: &mut db, answer: Box::new(|_| {}) };
            run(&changes, &mut |job| worker.work(job));
            let _ = crashes::clear(&db);
        });
        (Store { sender: Some(sender), thread: Some(thread) }, Loading(loading))
    }

    fn send(&self, change: Change) {
        if let Some(s) = &self.sender {
            let _ = s.send(change);
        }
    }

    pub fn save(&self, session: Session) {
        self.send(Change::Session(session));
    }
    pub fn save_layout(&self, mode: Mode) {
        self.send(Change::Layout(mode));
    }
    /// The browser has run long enough that an end from now on isn't a start-up crash.
    pub fn running_well(&self) {
        self.send(Change::RunningWell);
    }
    pub fn save_settings(&self, settings: Settings) {
        self.send(Change::Settings(settings));
    }
    /// Keeps a choice for one site; the default for both forgets the site.
    pub fn save_site(&self, host: String, choice: SiteChoice) {
        self.send(Change::Site(host, choice));
    }
    /// Replaces all the changed shortcuts.
    pub fn save_shortcuts(&self, changed: Vec<(String, Option<u32>)>) {
        self.send(Change::Shortcuts(changed));
    }
    pub fn note(&self, note: Note) {
        self.send(Change::Note(note));
    }
    pub fn bookmark(&self, b: Bookmark) {
        self.send(Change::Bookmark(b));
    }
    pub fn unbookmark(&self, url: String) {
        self.send(Change::Unbookmark(url));
    }
    /// Removes every visit to one address.
    pub fn forget(&self, url: String) {
        self.send(Change::Forget(url));
    }
    /// Removes visits since this time, or all. Ends in [`Answer::HistoryCleared`].
    pub fn clear_history(&self, since: Option<i64>) {
        self.send(Change::ClearHistory(since));
    }
    /// Adds the bookmarks in a file written by any browser. Ends in [`Answer::Imported`].
    pub fn import(&self, file: PathBuf) {
        self.send(Change::Import(file));
    }
    /// Ends in [`Answer::Exported`].
    pub fn export(&self, file: PathBuf) {
        self.send(Change::Export(file));
    }
    pub fn ask(&self, question: Question) {
        self.send(Change::Ask(question));
    }
    /// Where answers go. Called on the database thread.
    pub fn listen(&self, answer: Box<dyn Fn(Answer) + Send>) {
        self.send(Change::Listen(answer));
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

const BAR: &str = "bar";
const COLORS: &str = "colors";
const PASSWORDS: &str = "passwords";
const BLOCK_ADS: &str = "block_ads";
const SEARCHES: &str = "search_suggestions";
const ENGINE: &str = "engine";
const AI_MODE: &str = "ai_mode";

fn load_settings(db: &rusqlite::Connection) -> Settings {
    let default = Settings::default();
    let get = |key, default: bool| meta::get(db, key).map_or(default, |v| v != 0);
    Settings {
        bar: get(BAR, default.bar),
        colors: meta::get(db, COLORS).map_or(default.colors, Colors::from_code),
        passwords: get(PASSWORDS, default.passwords),
        block_ads: get(BLOCK_ADS, default.block_ads),
        search_suggestions: get(SEARCHES, default.search_suggestions),
        engine: meta::get(db, ENGINE).map_or(default.engine, Engine::from_code),
        ai_mode: get(AI_MODE, default.ai_mode),
    }
}

fn load_sites(db: &rusqlite::Connection) -> rusqlite::Result<Vec<(String, SiteChoice)>> {
    db.prepare("SELECT host, dark, block_ads, zoom, allowed, denied FROM site")?
        .query_map([], |r| {
            let choice = SiteChoice {
                dark: r.get(1)?,
                block_ads: r.get(2)?,
                zoom: r.get(3)?,
                allowed: Permissions(r.get(4)?),
                denied: Permissions(r.get(5)?),
            };
            Ok((r.get(0)?, choice))
        })?
        .collect()
}

fn load_shortcuts(db: &rusqlite::Connection) -> rusqlite::Result<Vec<(String, Option<u32>)>> {
    db.prepare("SELECT command, keys FROM shortcut")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

fn load_layout(db: &rusqlite::Connection) -> Mode {
    let stored = meta::get(db, LAYOUT);
    [Mode::Sidebar, Mode::SidebarNarrow].into_iter().find(|m| Some(*m as u32) == stored).unwrap_or_default()
}

/// What was collected over [`BATCH`], written to disk in one go.
#[derive(Default)]
struct Batch {
    session: Option<Session>,
    notes: Vec<Note>,
}

enum Job {
    Write(Batch),
    Do(Change),
}

/// Sleeps until something is sent. Returns when the sender is gone and everything is written.
fn run(changes: &Receiver<Change>, work: &mut dyn FnMut(Job)) {
    let mut inbox: VecDeque<Change> = VecDeque::new();
    let mut batch = Batch::default();
    let mut due: Option<Instant> = None;
    loop {
        if inbox.is_empty() {
            let next = match due {
                None => changes.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(due) => changes.recv_timeout(due.saturating_duration_since(Instant::now())),
            };
            match next {
                Ok(change) => inbox.push_back(change),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    if due.is_some() {
                        work(Job::Write(batch));
                    }
                    return;
                }
            }
        }
        inbox.extend(changes.try_iter());
        // Someone is typing: only the newest question matters, and it goes before any writing.
        let is_suggest = |c: &Change| matches!(c, Change::Ask(Question::Suggest(_)));
        if let Some(newest) = inbox.iter().rposition(is_suggest) {
            let question = inbox.remove(newest);
            inbox.retain(|c| !is_suggest(c));
            question.into_iter().for_each(|q| work(Job::Do(q)));
            continue;
        }
        if due.is_some_and(|d| Instant::now() >= d) {
            due = None;
            work(Job::Write(std::mem::take(&mut batch)));
        }
        match inbox.pop_front() {
            None => {}
            Some(Change::Session(s)) => {
                batch.session = Some(s);
                due.get_or_insert_with(|| Instant::now() + BATCH);
            }
            Some(Change::Note(n)) => {
                batch.notes.push(n);
                due.get_or_insert_with(|| Instant::now() + BATCH);
            }
            Some(other) => {
                // Lists must include the page opened a moment ago, and clearing must not miss it.
                if !batch.notes.is_empty() {
                    due = None;
                    work(Job::Write(std::mem::take(&mut batch)));
                }
                work(Job::Do(other));
            }
        }
    }
}

struct Worker<'a> {
    db: &'a mut rusqlite::Connection,
    answer: Box<dyn Fn(Answer) + Send>,
}

impl Worker<'_> {
    fn work(&mut self, job: Job) {
        // A failed write (full disk, for example) loses only that write. The session is sent again when it changes.
        let done = match job {
            Job::Write(batch) => self.write(&batch).or_else(|e| match batch.session {
                // Trouble with the history must not keep the tabs from being saved.
                Some(_) if !batch.notes.is_empty() => {
                    schema::watch(self.db, Err(e)).or_else(|_: rusqlite::Error| self.write(&Batch { notes: Vec::new(), ..batch }))
                }
                _ => Err(e),
            }),
            Job::Do(change) => self.act(change),
        };
        let _ = schema::watch(self.db, done);
    }

    fn write(&mut self, batch: &Batch) -> rusqlite::Result<()> {
        let tx = self.db.transaction()?;
        if let Some(s) = &batch.session {
            session::save(&tx, s)?;
        }
        for n in &batch.notes {
            pages::note(&tx, n)?;
        }
        tx.commit()
    }

    fn act(&mut self, change: Change) -> rusqlite::Result<()> {
        let db = &mut *self.db;
        match change {
            Change::RunningWell => crashes::clear(db)?,
            Change::Layout(mode) => meta::set(db, LAYOUT, mode as u32)?,
            Change::Settings(s) => {
                for (key, on) in [(BAR, s.bar), (PASSWORDS, s.passwords), (BLOCK_ADS, s.block_ads), (SEARCHES, s.search_suggestions), (AI_MODE, s.ai_mode)] {
                    meta::set(db, key, on as u32)?;
                }
                meta::set(db, COLORS, s.colors.code())?;
                meta::set(db, ENGINE, s.engine.code())?;
            }
            Change::Site(host, choice) => {
                if choice.is_default() {
                    db.execute("DELETE FROM site WHERE host = ?1", [&host])?;
                } else {
                    db.execute(
                        "INSERT OR REPLACE INTO site(host, dark, block_ads, zoom, allowed, denied) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        rusqlite::params![host, choice.dark, choice.block_ads, choice.zoom, choice.allowed.0, choice.denied.0],
                    )?;
                }
            }
            Change::Shortcuts(changed) => {
                let tx = db.transaction()?;
                tx.execute("DELETE FROM shortcut", [])?;
                for (command, keys) in changed {
                    tx.execute("INSERT OR REPLACE INTO shortcut(command, keys) VALUES (?1, ?2)", rusqlite::params![command, keys])?;
                }
                tx.commit()?;
            }
            Change::Bookmark(b) => {
                pages::add_bookmarks(db, &[b])?;
                (self.answer)(Answer::Changed);
            }
            Change::Unbookmark(url) => {
                pages::remove_bookmark(db, &url)?;
            }
            Change::Forget(url) => {
                pages::forget(db, &url)?;
            }
            Change::ClearHistory(since) => {
                let done = pages::clear(db, since);
                let done = schema::watch(db, done).map_err(|e| e.to_string());
                (self.answer)(Answer::HistoryCleared(done));
                (self.answer)(Answer::Changed);
            }
            Change::Import(file) => {
                let done = import(db, &file);
                (self.answer)(Answer::Imported(done));
                (self.answer)(Answer::Changed);
            }
            Change::Export(file) => {
                let written = pages::all_bookmarks(db)
                    .map_err(|e| e.to_string())
                    .and_then(|all| std::fs::write(&file, bookmarks::to_html(&all)).map(|()| all.len()).map_err(|e| e.to_string()));
                (self.answer)(Answer::Exported(written));
            }
            Change::Ask(question) => self.answer_to(question),
            Change::Listen(answer) => self.answer = answer,
            // Collected into batches by `run`.
            Change::Session(_) | Change::Note(_) => {}
        }
        Ok(())
    }

    fn answer_to(&self, question: Question) {
        let db = &*self.db;
        (self.answer)(match question {
            Question::Suggest(text) => {
                let pages = schema::watch(db, pages::suggest(db, &text, now())).unwrap_or_default();
                Answer::Suggestions { text, pages }
            }
            Question::Top => Answer::Top(schema::watch(db, pages::top(db)).unwrap_or_default()),
            Question::Starred(url) => {
                let on = pages::is_bookmarked(db, &url).unwrap_or(false);
                Answer::Starred { url, on }
            }
            Question::Bar => Answer::Bar(schema::watch(db, pages::all_bookmarks(db)).map(|all| bar_items(&all)).unwrap_or_default()),
            Question::List { shelf, text, before } => {
                let rows = match shelf {
                    Shelf::History => pages::list_history(db, &text, before),
                    Shelf::Bookmarks => pages::list_bookmarks(db, &text, before),
                };
                Answer::List { shelf, text, before, rows: schema::watch(db, rows).unwrap_or_default() }
            }
        });
    }
}

const MAX_IMPORT: u64 = 100 * 1024 * 1024;

fn import(db: &mut rusqlite::Connection, file: &Path) -> Result<Imported, String> {
    let size = std::fs::metadata(file).map_err(|e| e.to_string())?.len();
    if size > MAX_IMPORT {
        return Err("the file is too large to be a list of bookmarks".into());
    }
    let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
    let found = bookmarks::from_html(&String::from_utf8_lossy(&bytes));
    if found.is_empty() {
        return Err("no bookmarks were found in that file".into());
    }
    let added = pages::add_bookmarks(db, &found).map_err(|e| e.to_string())?;
    Ok(Imported { added, already_there: found.len() - added })
}

/// A damaged file is renamed and a new one started with whatever tabs and bookmarks can still be read.
fn open_or_replace(path: &Path) -> Result<rusqlite::Connection, String> {
    match schema::open(path) {
        Err(schema::Error::Damaged(_)) => {
            let (tabs, marks) = match rusqlite::Connection::open(path) {
                Ok(old) => (session::load(&old).ok(), pages::all_bookmarks(&old).ok()),
                Err(_) => (None, None),
            };
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            for suffix in ["", "-wal", "-shm"] {
                let from = with_suffix(path, suffix);
                if from.exists() {
                    std::fs::rename(&from, with_suffix(path, &format!(".damaged-{stamp}{suffix}"))).map_err(|e| e.to_string())?;
                }
            }
            let mut db = schema::open(path).map_err(|e| e.to_string())?;
            if let Ok(tx) = db.transaction()
                && let Some(tabs) = tabs
                && session::save(&tx, &tabs).is_ok()
            {
                let _ = tx.commit();
            }
            let _ = pages::add_bookmarks(&mut db, &marks.unwrap_or_default());
            Ok(db)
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
        run(&rx, &mut |_| writes += 1);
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
    fn settings_are_remembered() {
        let d = Dir::new("settings");
        assert_eq!(Store::open(d.db()).1.wait().unwrap().settings, Settings::default());
        let changed = Settings {
            bar: false,
            colors: Colors::Light,
            passwords: false,
            block_ads: false,
            search_suggestions: false,
            engine: Engine::DuckDuckGo,
            ai_mode: false,
        };
        let (s, _l) = Store::open(d.db());
        s.save_settings(changed);
        drop(s);
        assert_eq!(Store::open(d.db()).1.wait().unwrap().settings, changed);
    }

    #[test]
    fn choices_for_sites_are_remembered_and_forgotten() {
        let d = Dir::new("sites");
        let (s, _l) = Store::open(d.db());
        let all = SiteChoice { dark: Some(false), block_ads: None, zoom: Some(125), allowed: Permissions(2), denied: Permissions(5) };
        s.save_site("a.example".into(), all);
        s.save_site("b.example".into(), SiteChoice { block_ads: Some(false), ..Default::default() });
        s.save_site("b.example".into(), SiteChoice::default());
        drop(s);
        let sites = Store::open(d.db()).1.wait().unwrap().sites;
        assert_eq!(sites, [("a.example".to_owned(), all)]);
    }

    #[test]
    fn changed_shortcuts_are_remembered() {
        let d = Dir::new("keys");
        let (s, _l) = Store::open(d.db());
        s.save_shortcuts(vec![("find".into(), Some(7)), ("old".into(), Some(8))]);
        let wanted = vec![("find".to_owned(), Some(9)), ("layout".to_owned(), None)];
        s.save_shortcuts(wanted.clone());
        drop(s);
        assert_eq!(Store::open(d.db()).1.wait().unwrap().shortcuts, wanted);
    }

    #[test]
    fn choices_for_sites_survive_the_upgrade_to_permissions() {
        let d = Dir::new("upgrade6");
        rusqlite::Connection::open(d.db()).unwrap().execute_batch(schema::VERSION_BEFORE_PERMISSIONS).unwrap();
        let sites = Store::open(d.db()).1.wait().unwrap().sites;
        let wanted = [("a.example", SiteChoice { dark: Some(false), ..Default::default() }), ("b.example", SiteChoice { block_ads: Some(false), ..Default::default() })];
        assert_eq!(sites, wanted.map(|(h, c)| (h.to_owned(), c)));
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
    fn upgrading_adds_history_and_loses_nothing() {
        let d = Dir::new("upgrade4");
        let db = rusqlite::Connection::open(d.db()).unwrap();
        db.execute_batch(schema::VERSION_BEFORE_HISTORY).unwrap();
        drop(db);
        let (s, l) = Store::open(d.db());
        let loaded = l.wait().unwrap();
        let tab = &loaded.session.tabs[0];
        assert_eq!((tab.url.as_str(), tab.scroll, tab.awake, tab.history.back.len()), ("https://a/", 77, true, 1));
        assert_eq!(loaded.layout, Mode::SidebarNarrow);
        s.note(Note::Visit { url: "https://new.example/".into(), title: "New".into(), typed: true, time: 5 });
        assert_eq!(ask(&s, Question::List { shelf: Shelf::History, text: String::new(), before: None }).len(), 1);
    }

    fn listen(s: &Store) -> Receiver<Answer> {
        let (tx, rx) = channel();
        s.listen(Box::new(move |a| drop(tx.send(a))));
        rx
    }
    fn ask(s: &Store, q: Question) -> Vec<Row> {
        let answers = listen(s);
        s.ask(q);
        match answers.recv_timeout(Duration::from_secs(5)) {
            Ok(Answer::List { rows, .. }) => rows,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn only_the_newest_suggestion_is_looked_up_and_it_goes_first() {
        let (tx, rx) = channel();
        tx.send(Change::Layout(Mode::Top)).unwrap();
        for t in ["a", "ab", "abc"] {
            tx.send(Change::Ask(Question::Suggest(t.into()))).unwrap();
        }
        drop(tx);
        let mut done = Vec::new();
        run(&rx, &mut |job| done.push(match job {
            Job::Do(Change::Ask(Question::Suggest(t))) => t,
            _ => "other".into(),
        }));
        assert_eq!(done, ["abc", "other"]);
    }

    #[test]
    fn a_page_just_opened_is_cleared_and_listed_like_any_other() {
        let d = Dir::new("order");
        let (s, _l) = Store::open(d.db());
        let all = || Question::List { shelf: Shelf::History, text: String::new(), before: None };
        let visit = |url: &str| Note::Visit { url: url.into(), title: String::new(), typed: false, time: now() };
        s.note(visit("https://a.example/"));
        assert_eq!(ask(&s, all()).len(), 1);
        s.note(visit("https://b.example/"));
        s.clear_history(None);
        assert_eq!(ask(&s, all()).len(), 0);
    }

    #[test]
    fn bookmarks_go_out_to_a_file_and_come_back() {
        let d = Dir::new("html");
        let (s, _l) = Store::open(d.db());
        let file = d.0.join("marks.html");
        let mark = |url: &str| Bookmark { url: url.into(), title: "T & t".into(), folder: vec!["F".into()], added: 9 };
        s.bookmark(mark("https://a.example/"));
        s.bookmark(mark("https://b.example/"));
        let answers = listen(&s);
        s.export(file.clone());
        s.unbookmark("https://a.example/".into());
        s.import(file);
        s.import(d.0.join("missing.html"));
        let got: Vec<Answer> = answers.iter().filter(|a| *a != Answer::Changed).take(3).collect();
        assert_eq!(got[..2], [Answer::Exported(Ok(2)), Answer::Imported(Ok(Imported { added: 1, already_there: 1 }))]);
        assert!(matches!(&got[2], Answer::Imported(Err(_))));
        let rows = ask(&s, Question::List { shelf: Shelf::Bookmarks, text: String::new(), before: None });
        assert_eq!((rows[0].title.as_str(), rows[0].folder.as_str(), rows[0].time), ("T & t", "F", 9));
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
    fn damaged_history_does_not_stop_tabs_from_being_saved() {
        let d = Dir::new("damaged-history");
        let visit = || Note::Visit { url: "https://a.example/".into(), title: "A".into(), typed: false, time: 1 };
        let (s, _l) = Store::open(d.db());
        s.note(visit());
        s.bookmark(Bookmark { url: "https://mark.example/".into(), title: "M".into(), ..Default::default() });
        drop(s);
        // Overwrite the pages that hold the history, leaving the rest alone.
        let db = rusqlite::Connection::open(d.db()).unwrap();
        let page = |name: &str| db.query_row("SELECT rootpage FROM sqlite_schema WHERE name = ?1", [name], |r| r.get::<_, u32>(0)).unwrap() as usize;
        let (pages, size) = ([page("page"), page("sqlite_autoindex_page_1")], db.query_row("PRAGMA page_size", [], |r| r.get::<_, u32>(0)).unwrap() as usize);
        db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).unwrap();
        drop(db);
        let mut bytes = std::fs::read(d.db()).unwrap();
        for p in pages {
            bytes[(p - 1) * size..p * size].fill(0x55);
        }
        std::fs::write(d.db(), bytes).unwrap();

        let (s, l) = Store::open(d.db());
        assert!(l.wait().is_ok());
        s.note(visit());
        s.save(session(&["a"]));
        drop(s);
        let db = rusqlite::Connection::open(d.db()).unwrap();
        assert_eq!(db.query_row("SELECT count(*) FROM session_tab", [], |r| r.get::<_, i64>(0)), Ok(1));
        drop(db);
        // Found to be damaged, so the next start puts it aside, keeps what it can and works again.
        let (s, l) = Store::open(d.db());
        assert_eq!(l.wait().unwrap().session, session(&["a"]));
        assert_eq!(ask(&s, Question::List { shelf: Shelf::Bookmarks, text: String::new(), before: None }).len(), 1);
        s.note(visit());
        assert_eq!(ask(&s, Question::List { shelf: Shelf::History, text: String::new(), before: None }).len(), 1);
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
