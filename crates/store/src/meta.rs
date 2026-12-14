//! Single numbers kept between runs.

use rusqlite::{Connection, OptionalExtension, Result, params};

pub fn get(db: &Connection, key: &str) -> Option<u32> {
    db.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten()
}

pub fn set(db: &Connection, key: &str, value: u32) -> Result<()> {
    db.execute("INSERT OR REPLACE INTO meta(key, value) VALUES (?1, ?2)", params![key, value]).map(|_| ())
}
