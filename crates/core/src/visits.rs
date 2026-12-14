//! Decides which page loads count as visits worth remembering. One per tab.

use std::time::Duration;

/// How a page came to be opened, as far as history is concerned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum How {
    #[default]
    Link,
    /// Typed or chosen in the address bar.
    Typed,
    /// The same page once more: a reload, a step back, or a tab that had been unloaded.
    Again,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    Visit { url: String, typed: bool },
    /// The title on show now belongs to this visited page.
    Title { url: String },
}

/// Many sites change their address without loading anything, some on every mouse movement.
/// Only an address that stays this long counts. Titles also often arrive late.
pub const SETTLE: Duration = Duration::from_secs(2);
const MAX_URL: usize = 8 * 1024;

#[derive(Default)]
pub struct Visits {
    next: How,
    current: How,
    /// The last page recorded or deliberately skipped, so that staying on it isn't another visit.
    last: String,
    waiting: Option<(Duration, Note)>,
}

impl Visits {
    /// The browser itself is about to open a page.
    pub fn opening(&mut self, how: How) {
        self.next = how;
    }

    /// A load began. `again` is what the engine says about reloads and steps back or forward.
    pub fn started(&mut self, again: bool) {
        let next = std::mem::take(&mut self.next);
        self.current = if again { How::Again } else { next };
    }

    /// New content replaced the old page. `error` means the engine is showing its own error page.
    pub fn arrived(&mut self, url: &str, error: bool) -> Option<Note> {
        self.waiting = None;
        let how = std::mem::take(&mut self.current);
        if error {
            self.last.clear();
            return None;
        }
        self.last = url.to_owned();
        if !worth_keeping(url) {
            return None;
        }
        (how != How::Again).then(|| Note::Visit { url: url.to_owned(), typed: how == How::Typed })
    }

    /// The page finished loading. Its title is saved now, and once more a little later because many pages
    /// set it themselves.
    pub fn finished(&mut self, now: Duration) -> Option<Note> {
        if self.waiting.is_some() || !worth_keeping(&self.last) {
            return None;
        }
        let note = Note::Title { url: self.last.clone() };
        self.waiting = Some((now + SETTLE, note.clone()));
        Some(note)
    }

    /// The address changed without a page load.
    pub fn moved(&mut self, url: &str, now: Duration) {
        let typed = std::mem::take(&mut self.next) == How::Typed;
        if without_fragment(url) == without_fragment(&self.last) {
            // Moved away and back before it counted.
            self.waiting.take_if(|(_, n)| matches!(n, Note::Visit { .. }));
        } else if worth_keeping(url) {
            self.waiting = Some((now + SETTLE, Note::Visit { url: url.to_owned(), typed }));
        }
    }

    pub fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    pub fn settled(&mut self, now: Duration) -> Option<Note> {
        let (_, note) = self.waiting.take_if(|(due, _)| now >= *due)?;
        if let Note::Visit { url, .. } = &note {
            self.last = url.clone();
        }
        Some(note)
    }
}

fn without_fragment(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}

/// Real pages only, and never an address with a name and password in it.
fn worth_keeping(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    matches!(scheme, "http" | "https" | "file") && url.len() <= MAX_URL && !host.contains('@')
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "https://a.example/";
    const B: &str = "https://a.example/b";
    fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }
    fn visit(url: &str, typed: bool) -> Option<Note> {
        Some(Note::Visit { url: url.into(), typed })
    }
    fn load(v: &mut Visits, how: How, again: bool, url: &str) -> Option<Note> {
        v.opening(how);
        v.started(again);
        v.arrived(url, false)
    }

    #[test]
    fn new_pages_count_and_repeats_do_not() {
        let mut v = Visits::default();
        assert_eq!(load(&mut v, How::Typed, false, A), visit(A, true));
        assert_eq!(load(&mut v, How::Link, false, B), visit(B, false));
        assert_eq!(load(&mut v, How::Link, true, B), None, "reload");
        assert_eq!(load(&mut v, How::Again, false, A), None, "coming back to an unloaded tab");
        assert_eq!(load(&mut v, How::Link, false, A), visit(A, false), "following a link to the same page is a visit");
        // How it was opened belongs to one load only.
        v.started(false);
        assert_eq!(v.arrived(B, false), visit(B, false));
    }

    #[test]
    fn errors_blank_pages_and_passwords_are_never_kept() {
        let mut v = Visits::default();
        v.started(false);
        assert_eq!(v.arrived(A, true), None);
        v.finished(s(0));
        assert!(!v.is_waiting(), "the title of an error page is not the page's title");
        for url in ["about:blank", "edge://version/", "data:text/html,x", "blob:https://a/1", "https://me:secret@a.example/", ""] {
            assert_eq!(load(&mut v, How::Typed, false, url), None, "{url}");
        }
        assert!(load(&mut v, How::Link, false, &format!("https://a/{}", "x".repeat(9000))).is_none());
    }

    #[test]
    fn address_changes_count_once_they_settle() {
        let mut v = Visits::default();
        load(&mut v, How::Link, false, A);
        v.moved("https://a.example/#part", s(1));
        assert!(!v.is_waiting(), "a jump within the page");
        v.moved("https://a.example/@1,2", s(1));
        v.moved("https://a.example/@1,3", s(2));
        assert_eq!(v.settled(s(3)), None);
        assert_eq!(v.settled(s(4)), visit("https://a.example/@1,3", false));
        assert!(!v.is_waiting());
        v.moved(B, s(5));
        v.moved("https://a.example/@1,3", s(6));
        assert_eq!(v.settled(s(99)), None, "there and back");
    }

    #[test]
    fn the_title_is_saved_when_loaded_and_once_more() {
        let mut v = Visits::default();
        load(&mut v, How::Link, false, A);
        assert_eq!(v.finished(s(1)), Some(Note::Title { url: A.into() }));
        assert_eq!(v.settled(s(2)), None);
        assert_eq!(v.settled(s(3)), Some(Note::Title { url: A.into() }));
        // A new page in the meantime cancels it: the title would be the wrong one.
        v.finished(s(4));
        load(&mut v, How::Link, false, B);
        assert!(!v.is_waiting());
    }
}
