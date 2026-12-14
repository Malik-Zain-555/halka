//! The list of tabs: order, selection, and everything remembered about each one.

use crate::{
    address::AddressBar,
    history::{EngineList, Entry, History, Step},
    session::{SavedTab, Session},
    visits::Visits,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(pub u64);

pub struct Tab {
    pub id: TabId,
    pub title: String,
    pub address: AddressBar,
    /// PNG bytes.
    pub icon: Option<Arc<[u8]>>,
    pub pinned: bool,
    pub muted: bool,
    /// Never suspended or unloaded. Pinned tabs are treated the same way.
    pub awake: bool,
    pub audible: bool,
    pub loading: bool,
    /// The page asked to fill the screen.
    pub fullscreen: bool,
    /// Asked for, but there was no view to open it in yet.
    pub pending: Option<String>,
    /// Heading and detail shown instead of the page.
    pub notice: Option<(String, String)>,
    pub blocked_popup: Option<String>,
    /// Pages from before this tab was last unloaded. Newer ones are known to the engine.
    history: History,
    /// The engine's list as of the last time it was asked.
    engine_list: EngineList,
    engine_back: bool,
    engine_forward: bool,
    /// A saved page is being opened, so the engine's list is about to be wrong and then cleared.
    jumping: bool,
    pub scroll: u32,
    /// Holds text the user typed and hasn't sent, as of the last time the page was asked.
    pub unsaved: bool,
    pub visits: Visits,
    opener: Option<TabId>,
}

impl Tab {
    /// What to load if this tab has to be loaded again. Empty for the new-tab page.
    pub fn url(&self) -> &str {
        self.pending.as_deref().unwrap_or(match self.address.page_url() {
            "about:blank" => "",
            url => url,
        })
    }

    pub fn can_go_back(&self) -> bool {
        self.engine_back || !self.history.back.is_empty()
    }
    pub fn can_go_forward(&self) -> bool {
        self.engine_forward || !self.history.forward.is_empty()
    }

    /// The engine can take this step by itself.
    pub fn engine_can(&self, step: Step) -> bool {
        match step {
            Step::Back => self.engine_back,
            Step::Forward => self.engine_forward,
        }
    }

    pub fn engine_history_changed(&mut self, back: bool, forward: bool) {
        (self.engine_back, self.engine_forward) = (back, forward);
        // Something to go back to means a new page was opened since, which ends the old "forward" list.
        if back && !self.jumping {
            self.history.forward.clear();
        }
    }

    pub fn engine_history_listed(&mut self, list: EngineList) {
        if !self.jumping {
            self.engine_list = list;
        }
    }

    /// Takes a step the engine can't, using the saved list. Returns the page to open.
    pub fn jump(&mut self, step: Step) -> Option<String> {
        let mut all = self.history.joined(&self.engine_list);
        let current = Entry { url: self.address.page_url().to_owned(), title: self.title.clone() };
        let target = all.step(step, current)?;
        self.history = all;
        self.clear_engine_history();
        self.jumping = true;
        Some(target.url)
    }

    pub fn is_jumping(&self) -> bool {
        self.jumping
    }

    /// The engine's list holds only the current page again.
    pub fn clear_engine_history(&mut self) {
        self.engine_list = EngineList::default();
        self.engine_back = false;
        self.engine_forward = false;
        self.jumping = false;
    }

    pub fn opener(&self) -> Option<TabId> {
        self.opener
    }

    /// Its page is gone: whatever it was doing has ended.
    pub fn stopped(&mut self) {
        self.loading = false;
        self.audible = false;
        self.fullscreen = false;
        self.unsaved = false;
        self.history = self.history.joined(&self.engine_list);
        self.clear_engine_history();
        self.address.finished();
    }

    fn save(&self) -> SavedTab {
        SavedTab {
            url: self.url().to_owned(),
            title: self.title.clone(),
            pinned: self.pinned,
            muted: self.muted,
            awake: self.awake,
            icon: self.icon.clone(),
            history: self.history.joined(&self.engine_list),
            scroll: self.scroll,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// After every other tab.
    End,
    /// Next to the tab that opened it, after any others it already opened.
    ChildOf(TabId),
}

const CLOSED_LIMIT: usize = 25;

#[derive(Default)]
pub struct Tabs {
    list: Vec<Tab>,
    active: usize,
    closed: Vec<(usize, SavedTab)>,
    last_id: u64,
}

impl Tabs {
    pub fn iter(&self) -> impl Iterator<Item = &Tab> {
        self.list.iter()
    }
    pub fn len(&self) -> usize {
        self.list.len()
    }
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    pub fn active_index(&self) -> usize {
        self.active
    }
    pub fn active(&self) -> Option<&Tab> {
        self.list.get(self.active)
    }
    pub fn active_mut(&mut self) -> Option<&mut Tab> {
        self.list.get_mut(self.active)
    }
    pub fn active_id(&self) -> Option<TabId> {
        self.active().map(|t| t.id)
    }
    pub fn get(&self, id: TabId) -> Option<&Tab> {
        self.list.iter().find(|t| t.id == id)
    }
    pub fn get_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.list.iter_mut().find(|t| t.id == id)
    }
    fn index(&self, id: TabId) -> Option<usize> {
        self.list.iter().position(|t| t.id == id)
    }
    fn pinned_count(&self) -> usize {
        self.list.iter().take_while(|t| t.pinned).count()
    }

    fn make(&mut self, saved: SavedTab, opener: Option<TabId>) -> Tab {
        self.last_id += 1;
        let mut address = AddressBar::default();
        address.page_changed(&saved.url);
        Tab {
            id: TabId(self.last_id),
            title: saved.title,
            address,
            icon: saved.icon,
            pinned: saved.pinned,
            muted: saved.muted,
            awake: saved.awake,
            audible: false,
            loading: false,
            fullscreen: false,
            pending: None,
            notice: None,
            blocked_popup: None,
            history: saved.history,
            engine_list: EngineList::default(),
            engine_back: false,
            engine_forward: false,
            jumping: false,
            scroll: saved.scroll,
            unsaved: false,
            visits: Visits::default(),
            opener,
        }
    }

    fn insert(&mut self, index: usize, tab: Tab) -> TabId {
        let id = tab.id;
        let first = self.list.is_empty();
        self.list.insert(index, tab);
        if !first && index <= self.active {
            self.active += 1;
        }
        id
    }

    /// Adds an empty tab without selecting it.
    pub fn open(&mut self, place: Place) -> TabId {
        let (index, opener) = match place {
            Place::ChildOf(parent) if self.index(parent).is_some() => {
                let from = self.index(parent).unwrap_or(0) + 1;
                let siblings = self.list[from..].iter().take_while(|t| t.opener == Some(parent)).count();
                ((from + siblings).max(self.pinned_count()), Some(parent))
            }
            _ => (self.list.len(), None),
        };
        let tab = self.make(SavedTab::default(), opener);
        self.insert(index, tab)
    }

    pub fn activate(&mut self, id: TabId) {
        if let Some(i) = self.index(id) {
            self.active = i;
        }
    }

    /// Removes a tab and picks the next active one if needed.
    pub fn close(&mut self, id: TabId) {
        let Some(i) = self.index(id) else { return };
        let was_active = i == self.active;
        let tab = self.list.remove(i);
        if !tab.url().is_empty() {
            self.closed.push((i, tab.save()));
            if self.closed.len() > CLOSED_LIMIT {
                self.closed.remove(0);
            }
        }
        if was_active {
            let opener = tab.opener.and_then(|o| self.index(o));
            self.active = opener.unwrap_or(i.min(self.list.len().saturating_sub(1)));
        } else if i < self.active {
            self.active -= 1;
        }
    }

    pub fn others(&self, id: TabId) -> Vec<TabId> {
        self.list.iter().filter(|t| t.id != id && !t.pinned).map(|t| t.id).collect()
    }

    pub fn can_reopen(&self) -> bool {
        !self.closed.is_empty()
    }

    /// Drops closed tabs and every tab's list of earlier pages.
    pub fn forget_past(&mut self) {
        self.closed.clear();
        for tab in &mut self.list {
            tab.history = History::default();
            tab.engine_list = EngineList::default();
        }
    }

    /// Brings back the most recently closed tab, selected, where it was.
    pub fn reopen(&mut self) -> Option<TabId> {
        let (at, saved) = self.closed.pop()?;
        let pinned = self.pinned_count();
        let at = if saved.pinned { at.min(pinned) } else { at.clamp(pinned, self.list.len()) };
        let tab = self.make(saved, None);
        let id = self.insert(at, tab);
        self.activate(id);
        Some(id)
    }

    /// Moves a tab, keeping pinned tabs together at the front.
    pub fn move_to(&mut self, id: TabId, index: usize) {
        let (Some(from), Some(active)) = (self.index(id), self.active_id()) else { return };
        let pinned = self.pinned_count();
        let to = if self.list[from].pinned { index.min(pinned - 1) } else { index.clamp(pinned, self.list.len() - 1) };
        let tab = self.list.remove(from);
        self.list.insert(to, tab);
        self.activate(active);
    }

    pub fn set_pinned(&mut self, id: TabId, pinned: bool) {
        let (Some(from), Some(active)) = (self.index(id), self.active_id()) else { return };
        if self.list[from].pinned == pinned {
            return;
        }
        let mut tab = self.list.remove(from);
        tab.pinned = pinned;
        let to = self.pinned_count();
        self.list.insert(to, tab);
        self.activate(active);
    }

    /// Steps through tabs in strip order, wrapping around.
    pub fn step(&mut self, by: isize) {
        if !self.list.is_empty() {
            self.active = (self.active as isize + by).rem_euclid(self.list.len() as isize) as usize;
        }
    }

    pub fn activate_index(&mut self, index: usize) {
        if index < self.list.len() {
            self.active = index;
        }
    }

    pub fn activate_last(&mut self) {
        self.active = self.list.len().saturating_sub(1);
    }

    /// New-tab pages hold nothing worth restoring, so they are left out.
    pub fn session(&self) -> Session {
        let kept = |t: &&Tab| !t.url().is_empty();
        let before = self.list.iter().take(self.active).filter(kept).count();
        let tabs: Vec<SavedTab> = self.list.iter().filter(kept).map(Tab::save).collect();
        Session { active: before.min(tabs.len().saturating_sub(1)), tabs }
    }

    pub fn restore(session: Session) -> Tabs {
        let mut out = Tabs::default();
        for saved in session.tabs {
            let tab = out.make(saved, None);
            out.list.push(tab);
        }
        // Pinned tabs must come first even if the file says otherwise.
        let active = out.list.get(session.active).map(|t| t.id);
        out.list.sort_by_key(|t| !t.pinned);
        if let Some(id) = active {
            out.activate(id);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Opens tabs named after `urls`; the last one is active.
    fn tabs(urls: &str) -> Tabs {
        let mut t = Tabs::default();
        for u in urls.chars() {
            let id = t.open(Place::End);
            t.get_mut(id).unwrap().address.page_changed(&u.to_string());
            t.activate(id);
        }
        t
    }
    fn order(t: &Tabs) -> String {
        t.iter().map(|t| if t.url().is_empty() { "_" } else { t.url() }).collect()
    }
    fn active(t: &Tabs) -> &str {
        t.active().unwrap().url()
    }
    fn id(t: &Tabs, url: &str) -> TabId {
        t.iter().find(|t| t.url() == url).unwrap().id
    }

    #[test]
    fn closing_the_active_tab_goes_right_then_left() {
        let mut t = tabs("abc");
        t.activate(id(&t, "b"));
        t.close(id(&t, "b"));
        assert_eq!((order(&t).as_str(), active(&t)), ("ac", "c"));
        t.close(id(&t, "c"));
        assert_eq!(active(&t), "a");
        t.close(id(&t, "a"));
        assert!(t.is_empty() && t.active().is_none());
    }

    #[test]
    fn closing_another_tab_keeps_the_selection() {
        for closed in ["a", "c"] {
            let mut t = tabs("abc");
            t.activate(id(&t, "b"));
            t.close(id(&t, closed));
            assert_eq!(active(&t), "b");
        }
        let mut t = tabs("ab");
        t.close(TabId(999));
        assert_eq!(order(&t), "ab");
    }

    #[test]
    fn children_open_next_to_their_opener_and_return_to_it() {
        let mut t = tabs("ab");
        let a = id(&t, "a");
        t.activate(a);
        for u in ["1", "2"] {
            let c = t.open(Place::ChildOf(a));
            t.get_mut(c).unwrap().address.page_changed(u);
        }
        assert_eq!((order(&t).as_str(), active(&t)), ("a12b", "a"));
        t.activate(id(&t, "2"));
        t.close(id(&t, "2"));
        assert_eq!(active(&t), "a");
    }

    #[test]
    fn background_insert_before_active_keeps_the_selection() {
        let mut t = tabs("ab");
        let child = t.open(Place::ChildOf(id(&t, "a")));
        assert_ne!(t.active_id(), Some(child));
        assert_eq!(active(&t), "b");
    }

    #[test]
    fn pinned_tabs_stay_in_front() {
        let mut t = tabs("abcd");
        t.set_pinned(id(&t, "c"), true);
        t.set_pinned(id(&t, "d"), true);
        assert_eq!((order(&t).as_str(), active(&t)), ("cdab", "d"));
        t.move_to(id(&t, "a"), 0);
        assert_eq!(order(&t), "cdab");
        t.move_to(id(&t, "c"), 3);
        assert_eq!(order(&t), "dcab");
        let child = t.open(Place::ChildOf(id(&t, "d")));
        assert_eq!(order(&t), "dc_ab");
        t.close(child);
        t.set_pinned(id(&t, "d"), false);
        assert_eq!(order(&t), "cdab");
    }

    #[test]
    fn moving_follows_the_selection() {
        let mut t = tabs("abc");
        t.move_to(id(&t, "c"), 0);
        assert_eq!((order(&t).as_str(), active(&t)), ("cab", "c"));
        t.move_to(id(&t, "a"), 99);
        assert_eq!((order(&t).as_str(), active(&t)), ("cba", "c"));
    }

    #[test]
    fn reopening_restores_place_and_flags() {
        let mut t = tabs("abc");
        t.set_pinned(id(&t, "a"), true);
        t.close(id(&t, "b"));
        t.close(id(&t, "a"));
        assert_eq!(order(&t), "c");
        t.reopen();
        assert_eq!(order(&t), "ac");
        assert!(t.active().unwrap().pinned);
        t.reopen();
        assert_eq!((order(&t).as_str(), active(&t)), ("abc", "b"));
        assert_eq!(t.reopen(), None);
    }

    #[test]
    fn new_tab_pages_are_not_remembered() {
        let mut t = tabs("a");
        let blank = t.open(Place::End);
        t.activate(blank);
        assert_eq!(t.session().tabs.len(), 1);
        assert_eq!(t.session().active, 0);
        t.close(blank);
        assert!(!t.can_reopen());
    }

    #[test]
    fn stepping_wraps() {
        let mut t = tabs("abc");
        t.step(1);
        assert_eq!(active(&t), "a");
        t.step(-1);
        assert_eq!(active(&t), "c");
        t.activate_index(7);
        assert_eq!(active(&t), "c");
        Tabs::default().step(1);
    }

    #[test]
    fn session_round_trip() {
        let mut t = tabs("abc");
        t.set_pinned(id(&t, "b"), true);
        t.activate(id(&t, "a"));
        t.get_mut(id(&t, "a")).unwrap().muted = true;
        let again = Tabs::restore(t.session());
        assert_eq!((order(&again).as_str(), active(&again)), ("bac", "a"));
        assert_eq!(again.session(), t.session());
        assert!(Tabs::restore(Session::default()).is_empty());
        let odd = Session { active: 50, ..t.session() };
        assert!(Tabs::restore(odd).active().is_some());
    }

    fn listed(s: &str, index: usize) -> EngineList {
        EngineList { entries: s.chars().map(|c| Entry { url: c.to_string(), ..Default::default() }).collect(), index }
    }
    fn pages(t: &Tab) -> (String, String) {
        let h = t.save().history;
        let urls = |l: &[Entry]| l.iter().map(|e| e.url.as_str()).collect();
        (urls(&h.back), urls(&h.forward))
    }

    #[test]
    fn history_survives_unloading_and_jumping() {
        let mut t = tabs("c");
        let tab = t.active_mut().unwrap();
        tab.engine_history_changed(true, false);
        tab.engine_history_listed(listed("abc", 2));
        tab.stopped();
        assert!(tab.can_go_back() && !tab.can_go_forward() && !tab.engine_can(Step::Back));
        assert_eq!(pages(tab), ("ab".into(), "".into()));

        assert_eq!(tab.jump(Step::Back).as_deref(), Some("b"));
        // The engine briefly lists both pages; that must not leak in or clear "forward".
        tab.engine_history_changed(true, false);
        tab.engine_history_listed(listed("cb", 1));
        tab.address.page_changed("b");
        tab.clear_engine_history();
        assert_eq!(pages(tab), ("a".into(), "c".into()));
        assert!(tab.can_go_forward());

        // Following a link from here drops "forward", as in any browser.
        tab.engine_history_changed(true, false);
        tab.engine_history_listed(listed("bd", 1));
        tab.address.page_changed("d");
        assert!(!tab.can_go_forward());
        assert_eq!(pages(tab), ("ab".into(), "".into()));
    }

    #[test]
    fn the_past_can_be_forgotten() {
        let mut t = tabs("abc");
        t.close(id(&t, "b"));
        t.active_mut().unwrap().engine_history_listed(listed("xyc", 2));
        t.forget_past();
        assert!(!t.can_reopen());
        assert_eq!(pages(t.active().unwrap()), ("".into(), "".into()));
        assert_eq!(order(&t), "ac");
    }

    #[test]
    fn a_page_still_waiting_to_open_is_saved() {
        let mut t = tabs("a");
        let b = t.open(Place::End);
        t.get_mut(b).unwrap().pending = Some("b".into());
        assert_eq!(t.session().tabs[1].url, "b");
    }
}
