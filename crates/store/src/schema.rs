use crate::meta;
use rusqlite::{Connection, ErrorCode};
use std::{fmt, path::Path, time::Duration};

/// Each entry upgrades the database by one version. Never edit a released entry; add a new one.
const MIGRATIONS: &[&str] = &[
    "CREATE TABLE session_tab(
    position INTEGER PRIMARY KEY,
    url TEXT NOT NULL,
    title TEXT NOT NULL,
    pinned INTEGER NOT NULL,
    muted INTEGER NOT NULL,
    active INTEGER NOT NULL,
    icon BLOB
);",
    "ALTER TABLE session_tab ADD COLUMN scroll INTEGER NOT NULL DEFAULT 0;
CREATE TABLE session_history(
    tab INTEGER NOT NULL,
    -- Negative: pages to go back to, -1 being the nearest. Positive: pages to go forward to.
    step INTEGER NOT NULL,
    url TEXT NOT NULL,
    title TEXT NOT NULL,
    PRIMARY KEY(tab, step)
) WITHOUT ROWID;
CREATE TABLE meta(key TEXT PRIMARY KEY, value INTEGER NOT NULL) WITHOUT ROWID;",
    "ALTER TABLE session_tab ADD COLUMN awake INTEGER NOT NULL DEFAULT 0;",
    "CREATE TABLE page(
    id INTEGER PRIMARY KEY,
    url TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    visits INTEGER NOT NULL,
    -- How many of the visits began in the address bar.
    typed INTEGER NOT NULL,
    -- Seconds since 1970, as in the tables below.
    last INTEGER NOT NULL
);
CREATE INDEX page_use ON page(visits + 4 * typed);
CREATE TABLE visit(id INTEGER PRIMARY KEY, page INTEGER NOT NULL, time INTEGER NOT NULL, typed INTEGER NOT NULL);
CREATE INDEX visit_page ON visit(page);
CREATE INDEX visit_time ON visit(time);
CREATE TABLE bookmark(
    id INTEGER PRIMARY KEY,
    url TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    folder TEXT NOT NULL,
    added INTEGER NOT NULL
);
CREATE VIRTUAL TABLE page_words USING fts5(
    url, title, content='page', content_rowid='id', prefix='1 2 3 4', tokenize='unicode61 remove_diacritics 2');
CREATE VIRTUAL TABLE bookmark_words USING fts5(
    url, title, content='bookmark', content_rowid='id', prefix='1 2 3', tokenize='unicode61 remove_diacritics 2');
INSERT INTO page_words(page_words, rank) VALUES ('secure-delete', 1);
INSERT INTO bookmark_words(bookmark_words, rank) VALUES ('secure-delete', 1);",
    "CREATE TABLE site(
    host TEXT PRIMARY KEY,
    -- NULL: as for other sites. 0 or 1: chosen for this one.
    dark INTEGER,
    block_ads INTEGER
) WITHOUT ROWID;",
    "ALTER TABLE site ADD COLUMN zoom INTEGER;
-- Permissions, one bit each; see core::sites::Permission.
ALTER TABLE site ADD COLUMN allowed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE site ADD COLUMN denied INTEGER NOT NULL DEFAULT 0;
-- Commands whose keys were changed. NULL: no keys.
CREATE TABLE shortcut(command TEXT PRIMARY KEY, keys INTEGER) WITHOUT ROWID;",
];

pub enum Error {
    Damaged(rusqlite::Error),
    Newer(i64),
    Other(rusqlite::Error),
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        match e.sqlite_error_code() {
            Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) => Error::Damaged(e),
            _ => Error::Other(e),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Damaged(e) | Error::Other(e) => e.fmt(f),
            Error::Newer(v) => write!(f, "the saved data is from a newer version of the browser (format {v})"),
        }
    }
}

pub fn open(path: &Path) -> Result<Connection, Error> {
    let mut db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(2))?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > MIGRATIONS.len() as i64 {
        return Err(Error::Newer(version));
    }
    // FULL: a finished write survives power loss. The small cache keeps memory down. Deleted history is
    // overwritten, not just marked as free.
    db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL; PRAGMA cache_size = -512; PRAGMA secure_delete = ON;")?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
        let tx = db.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i as i64 + 1)?;
        tx.commit()?;
    }
    // Reading through a long history takes most of a second. So that is done only after something in it
    // turned out to be damaged; the tables needed for starting are small and always checked.
    let suspect = meta::get(&db, SUSPECT).is_some();
    let checks: &[&str] = if suspect { &["1"] } else { &["session_tab", "session_history", "meta"] };
    for what in checks {
        let check: String = db.query_row(&format!("PRAGMA quick_check({what})"), [], |r| r.get(0))?;
        if check != "ok" {
            return Err(Error::Damaged(rusqlite::Error::InvalidQuery));
        }
    }
    if suspect {
        db.execute("DELETE FROM meta WHERE key = ?1", [SUSPECT])?;
    }
    Ok(db)
}

const SUSPECT: &str = "suspect";

/// Has everything checked at the next start if `result` says that the file is damaged.
pub fn watch<T>(db: &Connection, result: rusqlite::Result<T>) -> rusqlite::Result<T> {
    if let Err(e) = &result
        && e.sqlite_error_code() == Some(ErrorCode::DatabaseCorrupt)
    {
        let _ = meta::set(db, SUSPECT, 1);
    }
    result
}

/// What Milestone 2 wrote. Kept apart from `MIGRATIONS` so that changing those by mistake fails the test.
#[cfg(test)]
pub const FIRST_VERSION_WITH_ONE_TAB: &str = "
CREATE TABLE session_tab(position INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL,
    pinned INTEGER NOT NULL, muted INTEGER NOT NULL, active INTEGER NOT NULL, icon BLOB);
INSERT INTO session_tab VALUES (0, 'https://a/', 'A', 1, 0, 1, NULL);
PRAGMA user_version = 1;";

/// The choices for sites as the version before Milestone 6 kept them. The other tables are left out.
#[cfg(test)]
pub const VERSION_BEFORE_PERMISSIONS: &str = "
CREATE TABLE session_tab(position INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL,
    pinned INTEGER NOT NULL, muted INTEGER NOT NULL, active INTEGER NOT NULL, icon BLOB,
    scroll INTEGER NOT NULL DEFAULT 0, awake INTEGER NOT NULL DEFAULT 0);
CREATE TABLE session_history(tab INTEGER NOT NULL, step INTEGER NOT NULL, url TEXT NOT NULL, title TEXT NOT NULL,
    PRIMARY KEY(tab, step)) WITHOUT ROWID;
CREATE TABLE meta(key TEXT PRIMARY KEY, value INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE site(host TEXT PRIMARY KEY, dark INTEGER, block_ads INTEGER) WITHOUT ROWID;
INSERT INTO site VALUES ('a.example', 0, NULL), ('b.example', NULL, 0);
PRAGMA user_version = 5;";

/// What Milestone 4 wrote.
#[cfg(test)]
pub const VERSION_BEFORE_HISTORY: &str = "
CREATE TABLE session_tab(position INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL,
    pinned INTEGER NOT NULL, muted INTEGER NOT NULL, active INTEGER NOT NULL, icon BLOB,
    scroll INTEGER NOT NULL DEFAULT 0, awake INTEGER NOT NULL DEFAULT 0);
CREATE TABLE session_history(tab INTEGER NOT NULL, step INTEGER NOT NULL, url TEXT NOT NULL, title TEXT NOT NULL,
    PRIMARY KEY(tab, step)) WITHOUT ROWID;
CREATE TABLE meta(key TEXT PRIMARY KEY, value INTEGER NOT NULL) WITHOUT ROWID;
INSERT INTO session_tab VALUES (0, 'https://a/', 'A', 1, 0, 1, NULL, 77, 1);
INSERT INTO session_history VALUES (0, -1, 'https://before/', 'Before');
INSERT INTO meta VALUES ('layout', 2);
PRAGMA user_version = 3;";
