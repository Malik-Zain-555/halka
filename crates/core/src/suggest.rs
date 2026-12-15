//! What to offer under the address bar while someone types, and in which order.

use crate::input;

/// A page that might be what the user is after.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Candidate {
    pub url: String,
    pub title: String,
    pub visits: u32,
    /// How many of the visits began in the address bar.
    pub typed: u32,
    /// Seconds since the last visit.
    pub age: Option<u64>,
    pub bookmarked: bool,
    /// The search index found it, so it matches even if the spelling differs, as in "munchen" and "münchen".
    pub found: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suggestion {
    pub url: String,
    pub title: String,
    pub bookmarked: bool,
}

pub const LIMIT: usize = 7;
const DAY: u64 = 24 * 60 * 60;

/// The part of an address people recognise and type: no scheme, no "www.", no slash at the end.
pub fn short(url: &str) -> &str {
    let rest = ["https://", "http://"]
        .iter()
        .find_map(|s| url.get(..s.len()).filter(|start| start.eq_ignore_ascii_case(s)).map(|_| &url[s.len()..]))
        .unwrap_or(url);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    // Only for a bare site: elsewhere the slash is part of the address.
    if rest.find('/') == Some(rest.len().saturating_sub(1)) { rest.trim_end_matches('/') } else { rest }
}

/// The words to look for. The last one may be unfinished.
pub fn words(text: &str) -> Vec<String> {
    let text = text.trim_start().to_lowercase();
    short(&text).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// `word` begins one of the words in `text`. Both in lower case.
fn begins_a_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(i, _)| !text[..i].chars().next_back().is_some_and(char::is_alphanumeric))
}

pub fn rank(text: &str, candidates: Vec<Candidate>) -> Vec<Suggestion> {
    let typed = text.trim().to_lowercase();
    let typed = short(&typed);
    let words = words(text);
    if words.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(i64, Candidate)> =
        candidates.into_iter().filter_map(|c| Some((score(typed, &words, &c)?, c))).collect();
    // Equal scores: the shorter address is more likely the page people mean.
    scored.sort_by(|(a, x), (b, y)| b.cmp(a).then(x.url.len().cmp(&y.url.len())).then(x.url.cmp(&y.url)));

    let mut out: Vec<Suggestion> = Vec::new();
    for (_, c) in scored {
        let same = out.iter_mut().find(|s| short(&s.url) == short(&c.url));
        if let Some(same) = same {
            same.bookmarked |= c.bookmarked;
        } else if out.len() < LIMIT {
            out.push(Suggestion { url: c.url, title: c.title, bookmarked: c.bookmarked });
        }
    }
    out
}

/// `None` when it doesn't match.
fn score(typed: &str, words: &[String], c: &Candidate) -> Option<i64> {
    let url = c.url.to_lowercase();
    let url = short(&url);
    let title = c.title.to_lowercase();
    if !c.found && !words.iter().all(|w| begins_a_word(url, w) || begins_a_word(&title, w)) {
        return None;
    }
    let (host, _) = url.split_once('/').unwrap_or((url, ""));
    let mut score = 0;
    if url.starts_with(typed) {
        score += 100;
        // "you" should offer youtube.com before any one video.
        if url == host {
            score += 40;
        }
    }
    for w in words {
        score += if begins_a_word(host, w) { 40 } else if begins_a_word(&title, w) { 20 } else { 8 };
    }
    let used = 1 + c.visits as i64 + 4 * c.typed as i64;
    // Doubling the visits always adds the same, so a page open all day doesn't drown the rest.
    score += 10 * used.min(1 << 20).ilog2() as i64;
    score += match c.age {
        Some(age) if age < DAY => 30,
        Some(age) if age < 7 * DAY => 20,
        Some(age) if age < 30 * DAY => 10,
        _ => 0,
    };
    Some(score + if c.bookmarked { 20 } else { 0 })
}

/// One line of the list under the address bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// What pressing Enter on the typed text does: opens this address...
    Open(String),
    /// ...or searches the web for this.
    Search(String),
    Page(Suggestion),
    /// A search the search engine suggested.
    Suggested(String),
}

/// How many suggested searches are shown, and how many pages beside them.
const SEARCHES: usize = 4;
const PAGES_BESIDE_SEARCHES: usize = 4;

/// The open list. Its first row always stands for the text as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Omnibox {
    query: String,
    first: Option<Row>,
    pages: Vec<Suggestion>,
    searches: Vec<String>,
    rows: Vec<Row>,
    selected: usize,
}

impl Omnibox {
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
    pub fn selected(&self) -> usize {
        self.selected
    }
    pub fn is_open(&self) -> bool {
        !self.rows.is_empty()
    }
    pub fn close(&mut self) {
        *self = Omnibox::default();
    }

    /// The user changed the text. Returns what to look up, if anything. Pages found for the text a moment
    /// ago stay until the new ones arrive, so the list doesn't blink with every letter.
    pub fn typed(&mut self, text: &str) -> Option<String> {
        let Some(url) = input::parse(text) else {
            self.close();
            return None;
        };
        let first = if input::is_search(text) { Row::Search(text.trim().trim_start_matches('?').trim().to_owned()) } else { Row::Open(url) };
        // An address isn't a search, so searches suggested for the text before it make no sense now.
        if matches!(first, Row::Open(_)) {
            self.searches.clear();
        }
        self.query = text.to_owned();
        self.selected = 0;
        self.first = Some(first);
        self.rebuild();
        Some(text.to_owned())
    }

    /// Whether the search engine should be asked about this text.
    pub fn wants_searches(&self) -> bool {
        matches!(self.first, Some(Row::Search(_)))
    }

    /// Ignores answers to older text, and never changes the list under a selection.
    pub fn answered(&mut self, query: &str, pages: Vec<Suggestion>) {
        if self.is_open() && self.selected == 0 && self.query == query {
            self.pages = pages;
            self.rebuild();
        }
    }

    /// Searches suggested for `query`, with the same rules as [`Omnibox::answered`].
    pub fn searched(&mut self, query: &str, searches: Vec<String>) {
        if self.is_open() && self.selected == 0 && self.query == query {
            self.searches = searches;
            self.rebuild();
        }
    }

    fn rebuild(&mut self) {
        let Some(first) = self.first.clone() else { return };
        let typed = match &first {
            Row::Search(text) => text.to_lowercase(),
            _ => String::new(),
        };
        let opens = match &first {
            Row::Open(url) => Some(short(url).to_owned()),
            _ => None,
        };
        let searches: Vec<Row> = self
            .searches
            .iter()
            .filter(|s| s.trim().to_lowercase() != typed && !s.trim().is_empty())
            .take(SEARCHES)
            .map(|s| Row::Suggested(s.clone()))
            .collect();
        let room = if searches.is_empty() { LIMIT } else { PAGES_BESIDE_SEARCHES };
        // The first row opens that one already.
        let pages = self.pages.iter().filter(|p| Some(short(&p.url)) != opens.as_deref()).take(room).cloned().map(Row::Page);
        self.rows = std::iter::once(first).chain(pages).chain(searches).collect();
    }

    /// Moves the selection, wrapping around. Returns the text now selected, or `None` for the typed text.
    pub fn step(&mut self, by: isize) -> Option<&str> {
        if self.is_open() {
            self.selected = (self.selected as isize + by).rem_euclid(self.rows.len() as isize) as usize;
        }
        self.text_of(self.selected)
    }

    /// What a row puts in the address bar: a page's address or a suggested search. `None` for the first row.
    pub fn text_of(&self, row: usize) -> Option<&str> {
        match self.rows.get(row)? {
            Row::Page(p) => Some(&p.url),
            Row::Suggested(s) => Some(s),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(url: &str, title: &str, visits: u32) -> Candidate {
        Candidate { url: url.into(), title: title.into(), visits, age: Some(400 * DAY), ..Default::default() }
    }
    fn urls(text: &str, c: &[Candidate]) -> Vec<String> {
        rank(text, c.to_vec()).into_iter().map(|s| s.url).collect()
    }

    #[test]
    fn addresses_are_shortened_to_what_people_type() {
        assert_eq!(short("https://www.example.com/"), "example.com");
        assert_eq!(short("HTTP://example.com/a/"), "example.com/a/");
        assert_eq!(short("https://example.com/?q=a/"), "example.com/?q=a/");
        assert_eq!(short("file:///C:/x"), "file:///C:/x");
        assert_eq!(short(""), "");
        assert_eq!(short("اردو"), "اردو");
    }

    #[test]
    fn words_come_from_text_and_addresses_alike() {
        assert_eq!(words("https://www.You-Tube.com/wa"), ["you", "tube", "com", "wa"]);
        assert_eq!(words("  Rust book "), ["rust", "book"]);
        assert!(words(" /.-").is_empty());
    }

    #[test]
    fn a_site_comes_before_its_pages_and_before_mentions_of_it() {
        let c = [
            page("https://www.youtube.com/watch?v=1", "A video", 3),
            page("https://blog.example/youtube-tips", "Tips for YouTube", 9),
            page("https://www.youtube.com/", "YouTube", 3),
        ];
        assert_eq!(urls("you", &c)[0], "https://www.youtube.com/");
        assert_eq!(urls("you", &c)[1], "https://www.youtube.com/watch?v=1");
        assert_eq!(urls("youtube.com/wa", &c), ["https://www.youtube.com/watch?v=1"]);
    }

    #[test]
    fn every_word_must_begin_a_word_somewhere() {
        let c = [page("https://doc.rust-lang.org/book/", "The Rust Programming Language", 1)];
        assert_eq!(urls("rust prog", &c).len(), 1);
        assert_eq!(urls("prog doc", &c).len(), 1);
        assert!(urls("rust python", &c).is_empty());
        assert!(urls("ust", &c).is_empty());
        assert!(urls("", &c).is_empty());
    }

    #[test]
    fn use_recency_typing_and_bookmarks_all_count() {
        let base = page("https://a.example/x", "Same", 4);
        let other = |c: Candidate| Candidate { url: "https://b.example/xx".into(), ..c };
        for better in [
            Candidate { visits: 64, ..base.clone() },
            Candidate { typed: 8, ..base.clone() },
            Candidate { age: Some(60), ..base.clone() },
            Candidate { bookmarked: true, ..base.clone() },
        ] {
            assert_eq!(urls("same", &[base.clone(), other(better)])[0], "https://b.example/xx");
        }
        assert_eq!(urls("same", &[other(base.clone()), base.clone()])[0], base.url);
    }

    #[test]
    fn the_same_page_is_offered_once_and_the_list_is_short() {
        let mark = Candidate { bookmarked: true, age: None, ..page("http://example.com", "Example", 0) };
        let got = rank("exa", vec![page("https://www.example.com/", "Example", 50), mark]);
        assert_eq!(got, [Suggestion { url: "https://www.example.com/".into(), title: "Example".into(), bookmarked: true }]);
        let many: Vec<Candidate> = (0..50).map(|i| page(&format!("https://example.com/{i}"), "", 1)).collect();
        assert_eq!(urls("exa", &many).len(), LIMIT);
    }

    #[test]
    fn what_the_index_found_is_trusted() {
        let c = Candidate { found: true, ..page("https://x.example/", "München", 1) };
        assert_eq!(urls("munchen", &[c]).len(), 1);
    }

    fn offered(urls: &[&str]) -> Vec<Suggestion> {
        urls.iter().map(|u| Suggestion { url: u.to_string(), ..Default::default() }).collect()
    }

    #[test]
    fn the_first_row_says_what_enter_does() {
        let mut o = Omnibox::default();
        assert_eq!(o.typed("  "), None);
        assert!(!o.is_open());
        assert_eq!(o.typed("rust book").as_deref(), Some("rust book"));
        assert_eq!(o.rows(), [Row::Search("rust book".into())]);
        o.typed("example.com");
        assert_eq!(o.rows(), [Row::Open("https://example.com".into())]);
        o.answered("example.com", offered(&["https://www.example.com/", "https://example.com/a"]));
        assert_eq!(o.rows().len(), 2, "the same site isn't listed twice");
    }

    #[test]
    fn late_answers_and_answers_under_a_selection_are_ignored() {
        let mut o = Omnibox::default();
        o.typed("ab");
        o.answered("a", offered(&["https://old/"]));
        assert_eq!(o.rows().len(), 1);
        o.answered("ab", offered(&["https://x/", "https://y/"]));
        o.typed("abc");
        assert_eq!(o.rows().len(), 3, "kept until the new answer");
        assert_eq!(o.step(1), Some("https://x/"));
        o.answered("abc", offered(&["https://z/"]));
        assert_eq!(o.text_of(1), Some("https://x/"));
        o.close();
        o.answered("", offered(&["https://z/"]));
        assert!(!o.is_open());
    }

    #[test]
    fn suggested_searches_come_after_a_few_pages_and_only_for_searches() {
        let mut o = Omnibox::default();
        o.typed("rust b");
        assert!(o.wants_searches());
        o.answered("rust b", offered(&["https://1/", "https://2/", "https://3/", "https://4/", "https://5/"]));
        assert_eq!(o.rows().len(), 6);
        o.searched("rust b", vec!["rust b".into(), "rust book".into(), "rust borrow checker".into(), " ".into()]);
        let kinds: Vec<&str> = o.rows().iter().map(|r| match r { Row::Search(_) => "s", Row::Page(_) => "p", Row::Suggested(_) => "g", Row::Open(_) => "o" }).collect();
        assert_eq!(kinds.concat(), "sppppgg", "the typed text itself isn't suggested again");
        assert_eq!(o.step(-1), Some("rust borrow checker"));
        o.searched("rust b", vec![]);
        assert_eq!(o.rows().len(), 7, "not changed under a selection");
        o.typed("example.com");
        assert!(!o.wants_searches());
        assert!(o.rows().iter().all(|r| !matches!(r, Row::Suggested(_))));
        o.searched("old", vec!["x".into()]);
        assert!(o.rows().iter().all(|r| !matches!(r, Row::Suggested(_))));
    }

    #[test]
    fn stepping_wraps_through_the_typed_text() {
        let mut o = Omnibox::default();
        assert_eq!(o.step(1), None);
        o.typed("a");
        o.answered("a", offered(&["https://x/", "https://y/"]));
        assert_eq!(o.step(-1), Some("https://y/"));
        assert_eq!(o.step(1), None);
        assert_eq!(o.step(1), Some("https://x/"));
        assert_eq!(o.selected(), 1);
    }
}
