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
    // FULL: a finished write survives power loss. The small cache keeps memory down.
    db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL; PRAGMA cache_size = -512;")?;
    let check: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(Error::Damaged(rusqlite::Error::InvalidQuery));
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
        let tx = db.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i as i64 + 1)?;
        tx.commit()?;
    }
    Ok(db)
}

/// What Milestone 2 wrote. Kept apart from `MIGRATIONS` so that changing those by mistake fails the test.
#[cfg(test)]
pub const FIRST_VERSION_WITH_ONE_TAB: &str = "
CREATE TABLE session_tab(position INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL,
    pinned INTEGER NOT NULL, muted INTEGER NOT NULL, active INTEGER NOT NULL, icon BLOB);
INSERT INTO session_tab VALUES (0, 'https://a/', 'A', 1, 0, 1, NULL);
PRAGMA user_version = 1;";
