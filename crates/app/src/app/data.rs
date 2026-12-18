//! History, bookmarks, suggestions, and clearing browsing data.

use super::{App, EngineState, Focus};
use browser_core::{
    bar::BarItem,
    bookmarks::Bookmark,
    library::{Clearing, Shelf},
    suggest::{Found, Omnibox, Row, Suggestion},
    tabs::TabId,
    visits::{How, Note as Visit},
};
use browser_store::{Answer, Imported, Note, Question, now};
use browser_ui::LibraryState;
use std::{rc::Rc, time::Duration};

/// Suggestions in the OpenSearch form, `["text", ["one", "two"]]`. Google's has websites too: `["text", ["one",
/// "https://two/"], ["", "Two"], [], {"google:suggesttype": ["QUERY", "NAVIGATION"]}]`.
fn read_found(body: &[u8]) -> Option<Found> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    let kinds = v.get(4).and_then(|more| more.get("google:suggesttype"));
    let mut found = Found::default();
    for (i, text) in v.get(1)?.as_array()?.iter().enumerate() {
        let Some(text) = text.as_str() else { continue };
        match kinds.and_then(|k| k.get(i)).and_then(|k| k.as_str()) {
            None | Some("QUERY") => found.searches.push(text.chars().take(200).collect()),
            // Opened as typed, so only what may be typed. An unencrypted address isn't worth suggesting.
            Some("NAVIGATION") if text.starts_with("https://") && text.len() <= 500 && browser_core::input::parse(text).as_deref() == Some(text) => {
                let title = v.get(2).and_then(|t| t.get(i)).and_then(|t| t.as_str()).unwrap_or_default();
                found.sites.push(Suggestion { url: text.into(), title: title.chars().take(200).collect(), bookmarked: false });
            }
            // Sums, entities and the like, which need more than a line of text.
            _ => {}
        }
    }
    Some(found)
}

#[derive(Default)]
pub struct Data {
    /// Suggestions for the text being typed, and the tab it is typed in.
    omnibox: Omnibox,
    typing_in: Option<TabId>,
    /// The page last asked about, and the answer once it is known.
    starred: Option<(String, bool)>,
    library: Option<LibraryState>,
    /// The end of the list has been reached.
    library_complete: bool,
    /// Waiting for a page to clear the engine's data through.
    to_clear: Option<Clearing>,
    /// How many of the two sides, our history and the engine's data, are still being cleared.
    clearing: u32,
    clearing_failed: bool,
    bar: Vec<BarItem>,
    /// Asks the search engine for suggestions, on a thread of its own. Started when first needed.
    searcher: Option<std::sync::mpsc::Sender<String>>,
}

impl App {
    fn now(&self) -> Duration {
        self.started.elapsed()
    }

    fn ask_store(&self, question: Question) {
        if let Some(store) = &self.store {
            store.ask(question);
        }
    }

    // ---- Visits ----

    /// Writes down a visit or a page's title.
    pub(super) fn remember(&self, id: TabId, visit: Option<Visit>, title_known: bool) {
        let (Some(store), Some(visit), Some(tab)) = (&self.store, visit, self.tabs.get(id)) else { return };
        let title = if title_known { tab.title.clone() } else { String::new() };
        store.note(match visit {
            Visit::Visit { url, typed } => Note::Visit { url, title, typed, time: now() },
            Visit::Title { url } => Note::Title { url, title },
        });
    }

    pub(super) fn page_arrived(&mut self, id: TabId, error: bool) {
        let Some(tab) = self.tabs.get_mut(id) else { return };
        let url = tab.address.page_url().to_owned();
        let visit = tab.visits.arrived(&url, error);
        // The title still is that of the page before.
        self.remember(id, visit, false);
    }

    pub(super) fn page_finished(&mut self, id: TabId) {
        let now = self.now();
        let Some(tab) = self.tabs.get_mut(id) else { return };
        let visit = tab.visits.finished(now);
        self.remember(id, visit, true);
    }

    pub(super) fn page_moved(&mut self, id: TabId, url: &str) {
        let now = self.now();
        if let Some(tab) = self.tabs.get_mut(id) {
            tab.visits.moved(url, now);
        }
    }

    pub(super) fn visits_waiting(&self) -> bool {
        self.tabs.iter().any(|t| t.visits.is_waiting())
    }

    pub(super) fn settle_visits(&mut self) {
        let now = self.now();
        let waiting: Vec<TabId> = self.tabs.iter().filter(|t| t.visits.is_waiting()).map(|t| t.id).collect();
        for id in waiting {
            let visit = self.tabs.get_mut(id).and_then(|t| t.visits.settled(now));
            self.remember(id, visit, true);
        }
    }

    // ---- Suggestions ----

    pub(super) fn address_typed(&mut self, id: TabId, text: &str) {
        self.data.typing_in = Some(id);
        let others = self.tabs.iter().filter(|t| t.id != id && t.url().starts_with("http"));
        let tabs = others.map(|t| Suggestion { url: t.url().to_owned(), title: t.title.clone(), bookmarked: false }).collect();
        self.data.omnibox.set_tabs(tabs);
        if let Some(query) = self.data.omnibox.typed(text) {
            if self.settings.search_suggestions && self.data.omnibox.wants_searches() {
                self.ask_searches(query.clone());
            }
            self.ask_store(Question::Suggest(query));
        }
    }

    /// Only the newest text is looked up; older questions still waiting are dropped.
    fn ask_searches(&mut self, text: String) {
        if self.data.searcher.is_none() {
            let (send, questions) = std::sync::mpsc::channel::<String>();
            let courier = self.courier.clone();
            let started = std::thread::Builder::new().name("search suggestions".into()).spawn(move || {
                while let Ok(mut text) = questions.recv() {
                    text = questions.try_iter().last().unwrap_or(text);
                    let query = text.trim().trim_start_matches('?').trim();
                    let url = browser_core::input::engine().suggest(query);
                    let body = browser_net::get(&url, 64 * 1024).ok();
                    // Without an answer, what is shown stays.
                    if let Some(found) = body.and_then(|body| read_found(&body)) {
                        courier.deliver(super::Background::Searches { text, found });
                    }
                }
            });
            if started.is_ok() {
                self.data.searcher = Some(send);
            }
        }
        if let Some(searcher) = &self.data.searcher {
            let _ = searcher.send(text);
        }
    }

    /// What the address bar of this tab shows while `text` is typed, filled in to a page, and where that part starts.
    pub(super) fn filled(&self, id: TabId, text: &str) -> Option<(String, usize)> {
        self.data.omnibox.filled(text).filter(|_| self.data.typing_in == Some(id))
    }

    /// The page Enter opens when the address bar shows what the browser filled in.
    pub(super) fn filled_page(&self, text: &str) -> Option<String> {
        self.data.omnibox.filled_page(text).map(str::to_owned)
    }

    /// Goes to the open tab showing `url`, and forgets what was typed in tab `from`.
    fn switch_to(&mut self, from: TabId, url: &str) {
        self.close_suggestions();
        if let Some(tab) = self.tabs.get_mut(from) {
            tab.address.revert();
        }
        let found = self.tabs.iter().find(|t| t.id != from && t.url() == url).map(|t| t.id);
        if let Some(id) = found {
            self.tabs.activate(id);
            self.activated();
        }
    }

    /// The row Enter stands for, when it isn't the typed text.
    pub(super) fn chosen_row(&self, text: &str) -> Option<usize> {
        self.data.typing_in.filter(|id| Some(*id) == self.tabs.active_id())?;
        self.data.omnibox.chosen(text)
    }

    /// The empty address bar was clicked: the most used sites are offered once they are known.
    pub(super) fn address_clicked(&mut self) {
        let Some(tab) = self.tabs.active() else { return };
        if tab.address.text().is_empty() && !self.data.omnibox.is_open() {
            self.data.typing_in = Some(tab.id);
            self.ask_store(Question::Top);
        }
    }

    fn show_top(&mut self, pages: Vec<Suggestion>) {
        let empty = self.tabs.active().is_some_and(|t| t.address.text().is_empty() && Some(t.id) == self.data.typing_in);
        if empty && !self.data.omnibox.is_open() && self.window.address_has_focus() {
            self.data.omnibox.show_top(pages);
        }
    }

    /// The search engine and AI Mode as the settings say.
    pub(super) fn apply_search_settings(&mut self) {
        browser_core::input::set_engine(self.settings.engine);
        self.data.omnibox.set_ai(self.settings.ai_mode);
    }

    pub(super) fn searched(&mut self, text: &str, found: Found) {
        self.data.omnibox.searched(text, found);
    }

    /// Closes the list and puts back what was typed. Returns whether it was open.
    pub(super) fn close_suggestions(&mut self) -> bool {
        let open = self.data.omnibox.is_open();
        self.data.omnibox.close();
        if let Some(tab) = self.data.typing_in.take().and_then(|id| self.tabs.get_mut(id)) {
            tab.address.preview(None);
        }
        open
    }

    pub(super) fn step_suggestions(&mut self, by: isize) {
        let Some(tab) = self.data.typing_in.and_then(|id| self.tabs.get_mut(id)) else { return };
        if self.data.omnibox.is_open() {
            tab.address.preview(self.data.omnibox.step(by));
        }
    }

    pub(super) fn choose_suggestion(&mut self, row: usize) {
        let Some(id) = self.data.typing_in else { return };
        let url = match self.data.omnibox.rows().get(row) {
            Some(Row::Page(p) | Row::Site(p)) => p.url.clone(),
            Some(Row::Open(url)) => url.clone(),
            Some(Row::Search(text) | Row::Suggested(text) | Row::Answer(text)) => browser_core::input::parse(&format!("?{text}")).unwrap_or_default(),
            Some(Row::SiteSearch { url, .. }) => url.clone(),
            Some(Row::Ai(text)) => browser_core::input::ai_mode(text),
            Some(Row::Tab(p)) => {
                let url = p.url.clone();
                return self.switch_to(id, &url);
            }
            None => return,
        };
        self.open_typed(id, url);
    }

    /// Opens what was typed or chosen in the address bar.
    pub(super) fn open_typed(&mut self, id: TabId, url: String) {
        self.close_suggestions();
        if let Some(tab) = self.tabs.get_mut(id) {
            tab.visits.opening(How::Typed);
        }
        self.load(id, url);
        self.focus = Focus::Page;
    }

    /// The rows to show, unless the typing is in a tab that isn't on screen.
    pub(super) fn suggestions(&self) -> (Vec<Row>, usize) {
        if self.data.typing_in.is_some() && self.data.typing_in == self.tabs.active_id() {
            (self.data.omnibox.rows().to_vec(), self.data.omnibox.selected())
        } else {
            (Vec::new(), 0)
        }
    }

    // ---- Bookmarks ----

    pub(super) fn ask_bar(&self) {
        self.ask_store(Question::Bar);
    }

    pub(super) fn bar(&self) -> Vec<BarItem> {
        self.data.bar.clone()
    }

    pub(super) fn open_bookmark(&mut self, url: String, new_tab: bool) {
        match self.tabs.active_id() {
            Some(id) if !new_tab => self.open_typed(id, url),
            _ => self.open_in_new_tab(&url),
        }
    }

    pub(super) fn remove_bookmark(&mut self, url: &str) {
        let Some(store) = &self.store else { return };
        store.unbookmark(url.to_owned());
        if let Some((_, on)) = self.data.starred.as_mut().filter(|(u, _)| u == url) {
            *on = false;
        }
        if let Some(library) = self.data.library.as_mut().filter(|l| l.shelf == Shelf::Bookmarks) {
            Rc::make_mut(&mut library.rows).retain(|r| r.url != url);
        }
        self.ask_bar();
    }

    /// Keeps the star right for the page on screen.
    pub(super) fn check_star(&mut self) {
        let Some(tab) = self.tabs.active() else { return };
        let url = tab.url();
        let can = ["https://", "http://", "file:///"].iter().any(|s| url.starts_with(s)) && self.store.is_some();
        if !can {
            self.data.starred = None;
        } else if self.data.starred.as_ref().is_none_or(|(known, _)| known != url) {
            let url = url.to_owned();
            self.data.starred = Some((url.clone(), false));
            self.ask_store(Question::Starred(url));
        }
    }

    pub(super) fn starred(&self) -> Option<bool> {
        self.data.starred.as_ref().map(|(_, on)| *on)
    }

    pub(super) fn toggle_bookmark(&mut self) {
        let (Some(store), Some(tab), Some((url, on))) = (&self.store, self.tabs.active(), &mut self.data.starred) else { return };
        if *on {
            if self.window.confirm("Remove the bookmark for this page?") {
                let url = url.clone();
                self.remove_bookmark(&url);
            }
        } else {
            let title = super::title(tab);
            store.bookmark(Bookmark { url: url.clone(), title, folder: Vec::new(), added: now() });
            *on = true;
        }
    }

    pub(super) fn import_bookmarks(&mut self) {
        if let (Some(file), Some(store)) = (self.window.pick_bookmark_file(false), &self.store) {
            store.import(file);
        }
    }

    pub(super) fn export_bookmarks(&mut self) {
        if let (Some(file), Some(store)) = (self.window.pick_bookmark_file(true), &self.store) {
            store.export(file);
        }
    }

    // ---- The history and bookmarks window ----

    pub(super) fn open_library(&mut self, shelf: Shelf) {
        if self.data.library.as_ref().is_some_and(|l| l.shelf == shelf) {
            self.window.raise_library();
            return;
        }
        let text = self.data.library.as_ref().map(|l| l.text.clone()).unwrap_or_default();
        self.list_from_start(shelf, text);
    }

    pub(super) fn close_library(&mut self) {
        self.data.library = None;
    }

    pub(super) fn search_library(&mut self, text: String) {
        if let Some(library) = &self.data.library {
            let shelf = library.shelf;
            self.list_from_start(shelf, text);
        }
    }

    fn list_from_start(&mut self, shelf: Shelf, text: String) {
        // The old rows stay until the new ones arrive, unless they are of the other kind.
        let old = self.data.library.take().filter(|l| l.shelf == shelf);
        let rows = old.map(|l| l.rows).unwrap_or_default();
        self.data.library = Some(LibraryState { shelf, text: text.clone(), rows, loading: self.store.is_some() });
        self.data.library_complete = false;
        self.ask_store(Question::List { shelf, text, before: None });
    }

    pub(super) fn library_more(&mut self) {
        let Some(library) = self.data.library.as_mut().filter(|l| !l.loading && !self.data.library_complete) else { return };
        let Some(last) = library.rows.last() else { return };
        library.loading = true;
        let question = Question::List { shelf: library.shelf, text: library.text.clone(), before: Some(last.id) };
        self.ask_store(question);
    }

    pub(super) fn remove_from_library(&mut self, url: &str) {
        let (Some(store), Some(library)) = (&self.store, &mut self.data.library) else { return };
        match library.shelf {
            Shelf::History => store.forget(url.to_owned()),
            Shelf::Bookmarks => return self.remove_bookmark(url),
        }
        Rc::make_mut(&mut library.rows).retain(|r| r.url != url);
    }

    pub(super) fn library(&self) -> Option<LibraryState> {
        self.data.library.clone()
    }

    // ---- Clearing ----

    pub(super) fn clear_data(&mut self, what: Clearing) {
        self.data.clearing_failed = false;
        self.data.clearing = 1;
        if what.history {
            self.tabs.forget_past();
            for id in self.live.keys() {
                if let (Some(view), Some(sink)) = (self.view(*id), self.view_sink(*id)) {
                    view.clear_history(sink);
                }
            }
            if let Some(store) = &self.store {
                self.data.clearing += 1;
                store.clear_history(what.past.map(|seconds| now() - seconds));
            }
        }
        if what.sites {
            self.drop_site_choices();
        }
        if !(what.history || what.cookies || what.cache || what.passwords) {
            return self.cleared(true);
        }
        if matches!(self.engine, EngineState::Failed) {
            return self.cleared(false);
        }
        self.data.to_clear = Some(what);
        self.clear_engine_data();
        if self.data.to_clear.is_some()
            && let Some(id) = self.tabs.active_id()
        {
            // Nothing is loaded, so a blank page has to be made first.
            self.ensure_view(id, None);
        }
    }

    /// The engine clears its data through any page, so this is tried again each time one is made.
    pub(super) fn clear_engine_data(&mut self) {
        if let Some(view) = self.live.values().find_map(|l| l.view.as_ref())
            && let Some(what) = self.data.to_clear.take()
        {
            view.clear_data(what, self.engine_sink());
        }
    }

    pub(super) fn cleared(&mut self, ok: bool) {
        self.data.clearing_failed |= !ok;
        self.data.clearing = self.data.clearing.saturating_sub(1);
        if self.data.clearing == 0 {
            self.window.inform(if self.data.clearing_failed {
                "Some browsing data couldn't be cleared. Please try again."
            } else {
                "The browsing data was cleared."
            });
        }
    }

    // ---- Answers ----

    pub(super) fn on_answer(&mut self, answer: Answer) {
        match answer {
            Answer::Suggestions { text, pages } => self.data.omnibox.answered(&text, pages),
            Answer::Top(pages) => self.show_top(pages),
            Answer::Starred { url, on } => {
                if let Some((_, known)) = self.data.starred.as_mut().filter(|(u, _)| *u == url) {
                    *known = on;
                }
            }
            Answer::List { shelf, text, before, rows } => {
                let Some(library) = self.data.library.as_mut().filter(|l| l.shelf == shelf && l.text == text) else { return };
                library.loading = false;
                self.data.library_complete = rows.is_empty();
                match before {
                    None => library.rows = Rc::new(rows),
                    // A list that was started again in the meantime no longer ends where this part begins.
                    Some(id) if library.rows.last().is_some_and(|r| r.id == id) => Rc::make_mut(&mut library.rows).extend(rows),
                    Some(_) => self.data.library_complete = false,
                }
            }
            Answer::Bar(items) => self.data.bar = items,
            Answer::Changed => {
                self.ask_bar();
                if let Some((url, _)) = &self.data.starred {
                    self.ask_store(Question::Starred(url.clone()));
                }
                if let Some(library) = &self.data.library {
                    let (shelf, text) = (library.shelf, library.text.clone());
                    self.list_from_start(shelf, text);
                }
            }
            Answer::HistoryCleared(done) => self.cleared(done.is_ok()),
            Answer::Imported(Ok(Imported { added, already_there })) => {
                let rest = if already_there > 0 { format!(" Already there: {already_there}.") } else { String::new() };
                self.window.inform(&format!("Bookmarks added: {added}.{rest}"));
            }
            Answer::Imported(Err(why)) => self.window.inform(&format!("The bookmarks weren't imported: {why}.")),
            Answer::Exported(Ok(count)) => self.window.inform(&format!("Bookmarks saved to the file: {count}.")),
            Answer::Exported(Err(why)) => self.window.inform(&format!("The bookmarks weren't exported: {why}.")),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn suggestions_are_read_from_the_answer() {
        let got = super::read_found(br#"["lah",["lahore weather","lahore","lah\u00f6"]]"#);
        assert_eq!(got.unwrap().searches, ["lahore weather", "lahore", "lah\u{f6}"]);
        assert_eq!(super::read_found(b"<html>"), None);
        assert_eq!(super::read_found(b"[1]"), None);
    }

    #[test]
    fn suggested_websites_are_told_from_searches() {
        let got = super::read_found(
            br#"["wha",["whatsapp web","https://web.whatsapp.com/","http://plain.example/","javascript:alert(1)","1+1"],["","WhatsApp Web","","",""],[],
            {"google:suggesttype":["QUERY","NAVIGATION","NAVIGATION","NAVIGATION","CALCULATOR"]}]"#,
        )
        .unwrap();
        assert_eq!(got.searches, ["whatsapp web"]);
        assert_eq!(got.sites.len(), 1);
        assert_eq!((got.sites[0].url.as_str(), got.sites[0].title.as_str()), ("https://web.whatsapp.com/", "WhatsApp Web"));
    }
}
