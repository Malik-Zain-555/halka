//! A tab's back/forward list. The engine forgets its own when a tab is unloaded, so a copy is kept.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub url: String,
    pub title: String,
}

/// Pages before and after the current one, both in visiting order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    pub back: Vec<Entry>,
    pub forward: Vec<Entry>,
}

/// The engine's own list, including the current page at `index`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EngineList {
    pub entries: Vec<Entry>,
    pub index: usize,
}

const LIMIT: usize = 50;
/// Some pages put megabytes into an address.
const MAX_URL: usize = 8 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Back,
    Forward,
}

impl History {
    /// The complete list: what came before the page was last reloaded, plus what the engine knows since.
    pub fn joined(&self, engine: &EngineList) -> History {
        let at = engine.index.min(engine.entries.len());
        let mut back = self.back.clone();
        back.extend_from_slice(&engine.entries[..at]);
        let mut forward: Vec<Entry> = engine.entries.iter().skip(at + 1).cloned().collect();
        forward.extend_from_slice(&self.forward);
        let mut out = History { back, forward };
        out.trim();
        out
    }

    fn trim(&mut self) {
        let usable = |e: &Entry| !e.url.is_empty() && e.url != "about:blank" && e.url.len() <= MAX_URL;
        self.back.retain(usable);
        self.forward.retain(usable);
        let extra = self.back.len().saturating_sub(LIMIT);
        self.back.drain(..extra);
        self.forward.truncate(LIMIT);
    }

    /// Moves one page back or forward from `current` and returns the page to open.
    pub fn step(&mut self, step: Step, current: Entry) -> Option<Entry> {
        match step {
            Step::Back => {
                let target = self.back.pop()?;
                self.forward.insert(0, current);
                Some(target)
            }
            Step::Forward => {
                if self.forward.is_empty() {
                    return None;
                }
                let target = self.forward.remove(0);
                self.back.push(current);
                Some(target)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(s: &str) -> Vec<Entry> {
        s.chars().map(e).collect()
    }
    fn e(c: char) -> Entry {
        Entry { url: c.to_string(), title: String::new() }
    }
    fn history(back: &str, forward: &str) -> History {
        History { back: list(back), forward: list(forward) }
    }
    fn engine(s: &str, index: usize) -> EngineList {
        EngineList { entries: list(s), index }
    }

    #[test]
    fn old_and_new_pages_join_in_order() {
        assert_eq!(history("ab", "xy").joined(&engine("cde", 1)), history("abc", "exy"));
        assert_eq!(history("ab", "x").joined(&engine("c", 0)), history("ab", "x"));
        assert_eq!(history("a", "").joined(&EngineList::default()), history("a", ""));
        assert_eq!(history("", "").joined(&engine("ab", 9)), history("ab", ""));
    }

    #[test]
    fn stepping_back_and_forward_returns_to_the_start() {
        let mut h = history("ab", "d");
        assert_eq!(h.step(Step::Back, e('c')), Some(e('b')));
        assert_eq!(h, history("a", "cd"));
        assert_eq!(h.step(Step::Forward, e('b')), Some(e('c')));
        assert_eq!(h, history("ab", "d"));
        assert_eq!(history("", "a").step(Step::Back, e('c')), None);
        assert_eq!(history("a", "").step(Step::Forward, e('c')), None);
    }

    #[test]
    fn blank_and_enormous_addresses_are_dropped_and_length_is_limited() {
        let mut entries = vec![Entry { url: "about:blank".into(), ..Default::default() }, Entry { url: "d".repeat(9000), ..Default::default() }];
        entries.extend((0..60).map(|i| Entry { url: i.to_string(), ..Default::default() }));
        let index = entries.len();
        let h = History::default().joined(&EngineList { entries, index });
        assert_eq!(h.back.len(), 50);
        assert_eq!(h.back.last().unwrap().url, "59");
    }
}
