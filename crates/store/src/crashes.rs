//! Counts starts that ended badly, so a page that kills the browser can't do it forever.

use rusqlite::{Connection, OptionalExtension, Result};

pub fn count(db: &Connection) -> u32 {
    let stored = db.query_row("SELECT value FROM meta WHERE key = 'quick_crashes'", [], |r| r.get(0));
    stored.optional().ok().flatten().unwrap_or(0)
}

pub fn starting(db: &Connection) -> Result<()> {
    set(db, count(db) + 1)
}

pub fn clear(db: &Connection) -> Result<()> {
    set(db, 0)
}

fn set(db: &Connection, n: u32) -> Result<()> {
    db.execute("INSERT OR REPLACE INTO meta(key, value) VALUES ('quick_crashes', ?1)", [n]).map(|_| ())
}
