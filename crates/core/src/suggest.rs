//! What to offer under the address bar while someone types, and in which order.

use crate::{calc, input, known};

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
    /// A well-known website, or one the search engine suggested.
    Site(Suggestion),
    /// A search the search engine suggested.
    Suggested(String),
    /// What Enter does when the text starts with a site's keyword: "yt lofi" searches YouTube.
    SiteSearch { name: String, query: String, url: String },
    /// The answer to a sum or a conversion.
    Answer(String),
    /// A tab that is open already.
    Tab(Suggestion),
    /// Asks Google's AI Mode about the text.
    Ai(String),
}

/// How many open tabs are offered.
const TABS: usize = 2;

/// How many suggested searches are shown, and how many pages beside them.
const SEARCHES: usize = 4;
const PAGES_BESIDE_SEARCHES: usize = 4;
/// How many of those places suggested websites may take.
const SITES: usize = 2;

/// What a search engine suggests for a text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub searches: Vec<String>,
    pub sites: Vec<Suggestion>,
}

/// The open list. Its first row always stands for the text as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Omnibox {
    query: String,
    first: Option<Row>,
    pages: Vec<Suggestion>,
    /// The search engine's answer, and the text it is for.
    found: Found,
    found_for: String,
    rows: Vec<Row>,
    selected: usize,
    /// The page the address bar fills in, as browsers do: "y" becomes "youtube.com". Only while typing goes on,
    /// so that Backspace takes the filled-in part away and leaves what was typed.
    inline: Option<Suggestion>,
    extending: bool,
    /// The tabs open apart from the one typed in.
    tabs: Vec<Suggestion>,
    /// Offers to ask AI Mode. Kept when the list closes.
    ai: bool,
}

/// What the address bar shows when `typed` is filled in to this page: the typed letters as they are, then the rest
/// of the page's short address. `None` unless the address begins with what was typed and goes on.
pub fn fill_in(typed: &str, url: &str) -> Option<String> {
    if typed.is_empty() || !typed.is_ascii() || typed.contains(char::is_whitespace) || typed.contains("://") {
        return None;
    }
    let s = short(url);
    let (start, rest) = (s.get(..typed.len())?, s.get(typed.len()..)?);
    (!rest.is_empty() && start.eq_ignore_ascii_case(typed)).then(|| format!("{typed}{rest}"))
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
        *self = Omnibox { ai: self.ai, ..Omnibox::default() };
    }

    pub fn set_ai(&mut self, on: bool) {
        self.ai = on;
    }

    /// The tabs open now, apart from the one typed in, to offer switching to them.
    pub fn set_tabs(&mut self, tabs: Vec<Suggestion>) {
        self.tabs = tabs;
    }

    /// The empty address bar was clicked: offers the most used sites.
    pub fn show_top(&mut self, pages: Vec<Suggestion>) {
        self.close();
        self.pages = pages;
        self.rows = self.pages.iter().take(LIMIT).cloned().map(Row::Page).collect();
    }

    /// The row Enter stands for when the address bar shows `text`, unless it is the text as typed: a row picked
    /// with the arrow keys, or a top site.
    pub fn chosen(&self, text: &str) -> Option<usize> {
        let row = self.rows.get(self.selected)?;
        let typed_row = self.first.as_ref() == Some(row);
        let shows = self.text_of(self.selected).unwrap_or(&self.query);
        // Top sites are offered for an empty bar, which stays empty until one is picked with the arrow keys.
        let top = self.first.is_none() && text.is_empty();
        (!typed_row && (shows == text || top)).then_some(self.selected)
    }

    /// The user changed the text. Returns what to look up, if anything. Pages found for the text a moment
    /// ago stay until the new ones arrive, so the list doesn't blink with every letter.
    pub fn typed(&mut self, text: &str) -> Option<String> {
        let Some(url) = input::parse(text) else {
            self.close();
            return None;
        };
        let first = if let Some((site, query)) = input::site_search(text) {
            Row::SiteSearch { name: site.name.into(), query: query.into(), url }
        } else if input::is_search(text) {
            Row::Search(text.trim().trim_start_matches('?').trim().to_owned())
        } else {
            Row::Open(url)
        };
        // An address isn't a search, so searches suggested for the text before it make no sense now.
        if matches!(first, Row::Open(_)) {
            self.found = Found::default();
        }
        self.extending = text.len() > self.query.len() && text.starts_with(&self.query);
        self.query = text.to_owned();
        self.keep_fitting();
        self.selected = 0;
        self.first = Some(first);
        self.pick_inline();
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
            self.pick_inline();
            self.rebuild();
        }
    }

    /// What was suggested for `query`. People type faster than the internet answers, so an answer to the beginning
    /// of what is there now is used too, as far as it fits. Never changes the list under a selection.
    pub fn searched(&mut self, query: &str, found: Found) {
        let begins = !query.is_empty() && self.query.starts_with(query);
        if self.is_open() && self.selected == 0 && self.wants_searches() && begins {
            self.found = found;
            self.found_for = query.to_owned();
            self.keep_fitting();
            self.rebuild();
        }
    }

    /// The best page that what is typed fills in to. Pages found for shorter text count until the answer comes.
    fn pick_inline(&mut self) {
        let query = &self.query;
        self.inline = self.extending.then(|| self.pages.iter().find(|p| fill_in(query, &p.url).is_some()).cloned()).flatten();
    }

    /// What the address bar shows while `text` is typed, and from where the filled-in part goes, in UTF-16 units.
    pub fn filled(&self, text: &str) -> Option<(String, usize)> {
        let page = self.inline.as_ref().filter(|_| self.selected == 0 && self.query == text)?;
        Some((fill_in(text, &page.url)?, text.encode_utf16().count()))
    }

    /// The page to open when Enter is pressed on this text, if it is the filled-in address.
    pub fn filled_page(&self, text: &str) -> Option<&str> {
        let page = self.inline.as_ref()?;
        (fill_in(&self.query, &page.url).as_deref() == Some(text)).then_some(page.url.as_str())
    }

    /// An answer to exactly this text may correct its spelling. From an older one only what goes on as typed is left.
    fn keep_fitting(&mut self) {
        if self.found_for == self.query {
            return;
        }
        let typed = self.query.trim_start().trim_start_matches('?').trim_start().to_lowercase();
        self.found.searches.retain(|s| s.to_lowercase().starts_with(&typed));
        self.found.sites.retain(|s| short(&s.url).starts_with(&typed) || begins_a_word(&s.title.to_lowercase(), &typed));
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
            .found
            .searches
            .iter()
            .filter(|s| s.trim().to_lowercase() != typed && !s.trim().is_empty())
            .take(SEARCHES)
            .map(|s| Row::Suggested(s.clone()))
            .collect();
        let room = if searches.is_empty() { LIMIT } else { PAGES_BESIDE_SEARCHES };
        let inline = self.inline.as_ref().map(|p| short(&p.url));
        // The first row opens that one already.
        let pages: Vec<&Suggestion> = self.pages.iter().filter(|p| Some(short(&p.url)) != opens.as_deref() && Some(short(&p.url)) != inline).collect();
        let mut seen: Vec<String> = pages.iter().map(|p| short(&p.url)).chain(inline).chain(opens.as_deref()).map(str::to_lowercase).collect();
        let mut fresh = |s: &Suggestion| {
            let url = short(&s.url).to_lowercase();
            let new = !seen.contains(&url);
            new.then(|| seen.push(url)).is_some()
        };
        // Well-known sites, then those the search engine suggested, each keep a place below the pages.
        let well_known: Vec<Suggestion> = match &first {
            Row::SiteSearch { .. } => Vec::new(),
            _ => known::find(&self.query).into_iter().filter(|s| fresh(s)).collect(),
        };
        let sites: Vec<Suggestion> = self.found.sites.iter().filter(|s| fresh(s)).take(SITES).cloned().collect();
        let kept = well_known.len().min(1) + sites.len().min(1);
        let mut places: Vec<Row> = pages.into_iter().take(room.saturating_sub(inline.is_some() as usize + kept)).cloned().map(Row::Page).collect();
        places.extend(well_known.into_iter().map(Row::Site));
        places.extend(sites.into_iter().map(Row::Site));
        places.truncate(room.saturating_sub(inline.is_some() as usize));

        let answer = calc::answer(&self.query).map(Row::Answer);
        let ai = match &first {
            Row::Search(text) if self.ai => Some(Row::Ai(text.clone())),
            _ => None,
        };
        let tabs: Vec<Row> = tabs_for(&self.query, &self.tabs).into_iter().take(TABS).map(Row::Tab).collect();
        // The filled-in page is what Enter opens, so it comes first.
        let inline = self.inline.clone().map(Row::Page);
        self.rows = inline.into_iter().chain([Some(first), answer, ai].into_iter().flatten()).chain(tabs).chain(places).chain(searches).collect();
    }

    /// Moves the selection, wrapping around. Returns the text now selected, or `None` for the typed text.
    pub fn step(&mut self, by: isize) -> Option<&str> {
        if self.is_open() {
            self.selected = (self.selected as isize + by).rem_euclid(self.rows.len() as isize) as usize;
        }
        self.text_of(self.selected)
    }

    /// What a row puts in the address bar: a page's address or a suggested search. `None` where it is what was typed.
    pub fn text_of(&self, row: usize) -> Option<&str> {
        match self.rows.get(row)? {
            Row::Page(p) | Row::Site(p) | Row::Tab(p) => Some(&p.url),
            Row::Suggested(s) => Some(s),
            _ => None,
        }
    }
}

/// Open tabs whose title or address has a word that begins with each word typed.
fn tabs_for(text: &str, tabs: &[Suggestion]) -> Vec<Suggestion> {
    let words = words(text);
    if words.is_empty() || input::site_search(text).is_some() {
        return Vec::new();
    }
    let fits = |t: &&Suggestion| {
        let (title, url) = (t.title.to_lowercase(), short(&t.url).to_lowercase());
        words.iter().all(|w| begins_a_word(&title, w) || begins_a_word(&url, w))
    };
    tabs.iter().filter(fits).cloned().collect()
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
        o.typed("qzx");
        o.answered("qz", offered(&["https://old/"]));
        assert_eq!(o.rows().len(), 1);
        o.answered("qzx", offered(&["https://x/", "https://y/"]));
        o.typed("qzxc");
        assert_eq!(o.rows().len(), 3, "kept until the new answer");
        assert_eq!(o.step(1), Some("https://x/"));
        o.answered("qzxc", offered(&["https://z/"]));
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
        o.searched("rust b", searches(&["rust b", "rust book", "rust borrow checker", " "]));
        let kinds: Vec<&str> = o.rows().iter().map(|r| match r { Row::Search(_) => "s", Row::Page(_) => "p", Row::Site(_) => "w", Row::Suggested(_) => "g", Row::Open(_) => "o", _ => "?" }).collect();
        assert_eq!(kinds.concat(), "sppppgg", "the typed text itself isn't suggested again");
        assert_eq!(o.step(-1), Some("rust borrow checker"));
        o.searched("rust b", Found::default());
        assert_eq!(o.rows().len(), 7, "not changed under a selection");
        o.typed("example.com");
        assert!(!o.wants_searches());
        assert!(o.rows().iter().all(|r| !matches!(r, Row::Suggested(_))));
        o.searched("old", searches(&["x"]));
        assert!(o.rows().iter().all(|r| !matches!(r, Row::Suggested(_))));
    }

    fn searches(all: &[&str]) -> Found {
        Found { searches: all.iter().map(|s| s.to_string()).collect(), ..Default::default() }
    }

    #[test]
    fn answers_to_the_beginning_of_the_text_are_used_as_far_as_they_fit() {
        let shown = |o: &Omnibox| o.rows().iter().filter_map(|r| match r { Row::Suggested(s) => Some(s.clone()), _ => None }).collect::<Vec<_>>();
        let mut o = Omnibox::default();
        o.typed("whats");
        o.searched("wha", searches(&["what is ai", "WhatsApp web", "whale"]));
        assert_eq!(shown(&o), ["WhatsApp web"], "late, but still right");
        o.typed("whatsx");
        assert!(shown(&o).is_empty(), "nothing for other text stays");
        o.typed("whats");
        o.searched("whatsapp", searches(&["whatsapp login"]));
        assert!(shown(&o).is_empty(), "the text got shorter since");
        o.searched("whats", searches(&["what's up"]));
        assert_eq!(shown(&o), ["what's up"], "an answer to this very text may spell it differently");
    }

    #[test]
    fn suggested_websites_stand_below_known_pages_and_are_not_repeated() {
        let site = |url: &str, title: &str| Suggestion { url: url.into(), title: title.into(), bookmarked: false };
        let found = Found { sites: vec![site("https://web.whatsapp.com/", "WhatsApp Web"), site("https://www.whatsapp.com/", "WhatsApp")], ..Default::default() };
        let mut o = Omnibox::default();
        o.typed("whatsapp");
        o.answered("whatsapp", offered(&["https://whatsapp.com", "https://2/", "https://3/", "https://4/"]));
        o.searched("whatsapp", found);
        assert_eq!(o.rows().len(), 6);
        assert_eq!(o.rows()[5], Row::Site(site("https://web.whatsapp.com/", "WhatsApp Web")));
        o.typed("whatsapp w");
        assert!(matches!(o.rows().last(), Some(Row::Site(_))), "its name goes on as typed");
        o.typed("whatsapp x");
        assert!(!o.rows().iter().any(|r| matches!(r, Row::Site(_))));
    }

    #[test]
    fn a_used_address_is_filled_in_while_typing_goes_on() {
        assert_eq!(fill_in("y", "https://www.youtube.com/").as_deref(), Some("youtube.com"));
        assert_eq!(fill_in("YouT", "https://youtube.com/").as_deref(), Some("YouTube.com"));
        assert_eq!(fill_in("m", "https://moellim.riphah.edu.pk/my/").as_deref(), Some("moellim.riphah.edu.pk/my/"));
        for (typed, url) in [("youtube.com", "https://youtube.com/"), ("tube", "https://youtube.com/"), ("y t", "https://y.t/"), ("", "https://a/")] {
            assert_eq!(fill_in(typed, url), None, "{typed}");
        }
        let mut o = Omnibox::default();
        o.typed("y");
        o.answered("y", offered(&["https://toon.example/y"]));
        assert_eq!(o.filled("y"), None, "only an address that begins with what was typed");
        o.answered("y", offered(&["https://www.youtube.com/", "https://www.youtube.com/watch?v=1", "https://toon.example/y"]));
        assert_eq!(o.filled("y"), Some(("youtube.com".into(), 1)));
        assert_eq!(o.rows()[0], Row::Page(offered(&["https://www.youtube.com/"])[0].clone()), "Enter opens it");
        assert_eq!(o.rows()[1], Row::Search("y".into()));
        assert_eq!(o.rows().iter().filter(|r| matches!(r, Row::Page(p) if p.url == "https://www.youtube.com/")).count(), 1);
        assert_eq!(o.filled_page("youtube.com"), Some("https://www.youtube.com/"));
        assert_eq!(o.filled_page("y"), None);

        o.typed("yo");
        assert_eq!(o.filled("yo"), Some(("youtube.com".into(), 2)), "kept until the new answer comes");
        o.typed("y");
        assert_eq!(o.filled("y"), None, "Backspace leaves what was typed");
        assert_eq!(o.rows()[0], Row::Search("y".into()));
        o.typed("yx");
        assert_eq!(o.filled("yx"), None, "nothing that fits");
        o.typed("y");
        o.typed("yo");
        o.step(1);
        assert_eq!(o.filled("yo"), None, "not while another row is picked");
    }

    #[test]
    fn known_sites_answers_tabs_and_ai_mode_have_rows_of_their_own() {
        let mut o = Omnibox::default();
        o.set_ai(true);
        o.close();
        o.typed("whats");
        assert_eq!(o.rows()[0], Row::Search("whats".into()));
        assert_eq!(o.rows()[1], Row::Ai("whats".into()));
        assert!(matches!(&o.rows()[2], Row::Site(s) if s.url == "https://web.whatsapp.com/"), "the real site, with nothing known yet");
        o.answered("whats", offered(&["https://web.whatsapp.com/"]));
        assert_eq!(o.rows().iter().filter(|r| matches!(r, Row::Page(p) | Row::Site(p) if p.url.contains("whatsapp.com"))).count(), 1);

        o.typed("12*3");
        assert_eq!(o.rows()[1], Row::Answer("12*3 = 36".into()));
        o.typed("yt lofi");
        assert!(matches!(&o.rows()[0], Row::SiteSearch { name, query, .. } if name == "YouTube" && query == "lofi"));
        assert!(!o.wants_searches() && !o.rows().iter().any(|r| matches!(r, Row::Ai(_) | Row::Site(_))));

        o.set_tabs(vec![Suggestion { url: "https://mail.example/".into(), title: "Inbox (3)".into(), bookmarked: false }]);
        o.typed("inb");
        assert!(o.rows().contains(&Row::Tab(Suggestion { url: "https://mail.example/".into(), title: "Inbox (3)".into(), bookmarked: false })));
        o.typed("qzx");
        assert!(!o.rows().iter().any(|r| matches!(r, Row::Tab(_))));
        o.set_ai(false);
        o.typed("qzxy");
        assert!(!o.rows().iter().any(|r| matches!(r, Row::Ai(_))));
    }

    #[test]
    fn the_empty_bar_offers_top_sites_and_enter_takes_what_is_picked() {
        let mut o = Omnibox::default();
        o.show_top(offered(&["https://a.example/", "https://b.example/"]));
        assert_eq!(o.rows().len(), 2);
        assert_eq!(o.chosen(""), Some(0), "Enter opens the first top site");
        o.step(1);
        assert_eq!(o.chosen("https://b.example/"), Some(1));
        o.typed("qz");
        assert_eq!(o.chosen("qz"), None, "the typed text is what Enter opens");
        o.answered("qz", offered(&["https://x.example/qz"]));
        o.step(1);
        assert_eq!(o.chosen("https://x.example/qz"), Some(1));
        assert_eq!(o.chosen("something else"), None);
    }

    #[test]
    fn stepping_wraps_through_the_typed_text() {
        let mut o = Omnibox::default();
        assert_eq!(o.step(1), None);
        o.typed("qz");
        o.answered("qz", offered(&["https://x/", "https://y/"]));
        assert_eq!(o.step(-1), Some("https://y/"));
        assert_eq!(o.step(1), None);
        assert_eq!(o.step(1), Some("https://x/"));
        assert_eq!(o.selected(), 1);
    }
}
