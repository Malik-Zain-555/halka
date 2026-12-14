//! What is written to disk so tabs survive a restart or a crash.

use crate::history::History;
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedTab {
    pub url: String,
    pub title: String,
    pub pinned: bool,
    pub muted: bool,
    /// The user asked for this tab to go on running in the background.
    pub awake: bool,
    /// PNG bytes.
    pub icon: Option<Arc<[u8]>>,
    pub history: History,
    /// How far down the page was scrolled, in CSS pixels.
    pub scroll: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    pub tabs: Vec<SavedTab>,
    pub active: usize,
}
