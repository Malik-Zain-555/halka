//! Counts starts that ended badly, so a page that kills the browser can't do it forever.

use crate::meta;
use rusqlite::{Connection, Result};

const KEY: &str = "quick_crashes";

pub fn count(db: &Connection) -> u32 {
    meta::get(db, KEY).unwrap_or(0)
}

pub fn starting(db: &Connection) -> Result<()> {
    meta::set(db, KEY, count(db) + 1)
}

pub fn clear(db: &Connection) -> Result<()> {
    meta::set(db, KEY, 0)
}
