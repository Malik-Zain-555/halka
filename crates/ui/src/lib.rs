//! The native window around the page. Raw Win32 stays inside this crate.
mod platform;
mod render;

pub use platform::{Waker, Window, run, show_fatal_error};

use browser_core::{commands::Command, layout::Rect};

/// Things the user did. Delivered through a callback that must only queue them.
#[derive(Debug)]
pub enum UiEvent {
    Command(Command),
    AddressEdited,
    AddressSubmitted(String),
    AddressCancelled,
    /// Keyboard focus should go to the page.
    FocusPage,
    Resized(Rect),
    Moved,
    Minimized(bool),
    CloseRequested,
}

/// Everything the top bar shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChromeState {
    pub title: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub insecure: bool,
    /// Heading and detail drawn where the page would be.
    pub notice: Option<(String, String)>,
}
