//! Turns address-bar text into a URL to open or a web search.

use std::sync::atomic::{AtomicU8, Ordering};

#[cfg(test)]
const SEARCH: &str = "https://www.google.com/search?q=";

/// Google's AI Mode. Google doesn't document this address, so it is kept here and only here.
const AI_MODE: &str = "https://www.google.com/search?udm=50&q=";

/// What the address bar searches with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Engine {
    #[default]
    Google,
    Bing,
    DuckDuckGo,
    Brave,
}

/// In the order of the settings.
pub const ENGINES: [Engine; 4] = [Engine::Google, Engine::Bing, Engine::DuckDuckGo, Engine::Brave];

impl Engine {
    pub fn name(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::Bing => "Bing",
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Brave => "Brave Search",
        }
    }
    /// For saving. Never change these.
    pub fn code(self) -> u32 {
        self as u32
    }
    pub fn from_code(code: u32) -> Engine {
        ENGINES.get(code as usize).copied().unwrap_or_default()
    }
    fn search_prefix(self) -> &'static str {
        match self {
            Engine::Google => "https://www.google.com/search?q=",
            Engine::Bing => "https://www.bing.com/search?q=",
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=",
            Engine::Brave => "https://search.brave.com/search?q=",
        }
    }
    pub fn search(self, query: &str) -> String {
        format!("{}{}", self.search_prefix(), encode(query))
    }
    /// Where to ask for suggestions while typing. Each answers in the OpenSearch form: the text, then a list of searches.
    pub fn suggest(self, query: &str) -> String {
        let prefix = match self {
            Engine::Google => "https://suggestqueries.google.com/complete/search?client=chrome&ie=utf-8&oe=utf-8&q=",
            Engine::Bing => "https://api.bing.com/osjson.aspx?query=",
            Engine::DuckDuckGo => "https://duckduckgo.com/ac/?type=list&q=",
            Engine::Brave => "https://search.brave.com/api/suggest?q=",
        };
        format!("{prefix}{}", encode(query))
    }
}

static ENGINE: AtomicU8 = AtomicU8::new(0);

/// Chosen in the settings; every search from then on uses it.
pub fn set_engine(engine: Engine) {
    ENGINE.store(engine as u8, Ordering::Relaxed);
}

pub fn engine() -> Engine {
    Engine::from_code(ENGINE.load(Ordering::Relaxed) as u32)
}

/// Asks Google's AI Mode. Without a question it opens AI Mode itself.
pub fn ai_mode(query: &str) -> String {
    let query = query.trim();
    if query.is_empty() { AI_MODE.trim_end_matches("&q=").to_owned() } else { format!("{AI_MODE}{}", encode(query)) }
}

/// A word at the start that searches one site: "yt lofi" searches YouTube.
#[derive(Debug, PartialEq, Eq)]
pub struct SiteSearch {
    pub keyword: &'static str,
    pub name: &'static str,
    prefix: &'static str,
}

pub const SITE_SEARCHES: [SiteSearch; 10] = [
    SiteSearch { keyword: "yt", name: "YouTube", prefix: "https://www.youtube.com/results?search_query=" },
    SiteSearch { keyword: "w", name: "Wikipedia", prefix: "https://en.wikipedia.org/w/index.php?search=" },
    SiteSearch { keyword: "gh", name: "GitHub", prefix: "https://github.com/search?q=" },
    SiteSearch { keyword: "map", name: "Google Maps", prefix: "https://www.google.com/maps/search/" },
    SiteSearch { keyword: "img", name: "Google Images", prefix: "https://www.google.com/search?udm=2&q=" },
    SiteSearch { keyword: "tr", name: "Google Translate", prefix: "https://translate.google.com/?sl=auto&op=translate&text=" },
    SiteSearch { keyword: "amz", name: "Amazon", prefix: "https://www.amazon.com/s?k=" },
    SiteSearch { keyword: "dz", name: "Daraz", prefix: "https://www.daraz.pk/catalog/?q=" },
    SiteSearch { keyword: "rd", name: "Reddit", prefix: "https://www.reddit.com/search/?q=" },
    SiteSearch { keyword: "ai", name: "Google AI Mode", prefix: AI_MODE },
];

/// The site search the text starts with, and what to search there.
pub fn site_search(text: &str) -> Option<(&'static SiteSearch, &str)> {
    let (word, query) = text.trim_start().split_once(char::is_whitespace)?;
    let query = query.trim();
    let site = SITE_SEARCHES.iter().find(|s| s.keyword.eq_ignore_ascii_case(word))?;
    (!query.is_empty()).then_some((site, query))
}

impl SiteSearch {
    pub fn url(&self, query: &str) -> String {
        format!("{}{}", self.prefix, encode(query))
    }
}

/// Names like `node.js` look like hosts. These endings are not real top-level domains.
const FILE_ENDINGS: &[&str] = &[
    "js", "ts", "jsx", "tsx", "css", "html", "htm", "json", "xml", "txt", "pdf", "exe", "dll", "cpp", "toml", "yaml",
    "yml", "php", "jpg", "jpeg", "png", "gif", "svg", "doc", "docx", "xls", "xlsx", "ini", "log",
];

/// What address-bar text stands for.
#[derive(Debug, PartialEq, Eq)]
enum Meaning {
    Open(String),
    Search(String),
    Site(String),
}

fn meaning(text: &str) -> Option<Meaning> {
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(query) = text.strip_prefix('?') {
        let query = query.trim();
        return (!query.is_empty()).then(|| Meaning::Search(query.to_owned()));
    }
    if has_allowed_scheme(text) {
        return Some(Meaning::Open(text.replace(' ', "%20")));
    }
    if let Some((site, query)) = site_search(text) {
        return Some(Meaning::Site(site.url(query)));
    }
    if text.contains(char::is_whitespace) {
        return Some(Meaning::Search(text.to_owned()));
    }
    Some(match host_kind(text) {
        Host::Local => Meaning::Open(format!("http://{text}")),
        Host::Public => Meaning::Open(format!("https://{text}")),
        Host::No => Meaning::Search(text.to_owned()),
    })
}

/// `None` when there is nothing to open.
pub fn parse(text: &str) -> Option<String> {
    parse_with(text, engine())
}

pub fn parse_with(text: &str, engine: Engine) -> Option<String> {
    Some(match meaning(text)? {
        Meaning::Open(url) | Meaning::Site(url) => url,
        Meaning::Search(query) => engine.search(&query),
    })
}

/// Whether opening this text searches the web with the search engine.
pub fn is_search(text: &str) -> bool {
    matches!(meaning(text), Some(Meaning::Search(_)))
}

/// `javascript:` and `data:` are left out on purpose: pasted into an address bar they are
/// used to trick people into running code on the page they are viewing.
fn has_allowed_scheme(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    ["http://", "https://", "file:///"].iter().any(|s| lower.len() > s.len() && lower.starts_with(s))
        || lower == "about:blank"
        || (lower.starts_with("edge://") && !lower.contains(' '))
}

enum Host {
    Local,
    Public,
    No,
}

fn host_kind(text: &str) -> Host {
    let authority = text.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return Host::No;
    }
    if let Some(rest) = authority.strip_prefix('[') {
        let Some((ip, port)) = rest.split_once(']') else { return Host::No };
        let port_ok = port.is_empty() || port.strip_prefix(':').is_some_and(valid_port);
        return if port_ok && ip.parse::<std::net::Ipv6Addr>().is_ok() { Host::Local } else { Host::No };
    }
    let host = match authority.split_once(':') {
        Some((host, port)) if valid_port(port) => host,
        Some(_) => return Host::No,
        None => authority,
    };
    if host.eq_ignore_ascii_case("localhost") || host.parse::<std::net::Ipv4Addr>().is_ok() {
        return Host::Local;
    }
    let host = host.strip_suffix('.').unwrap_or(host);
    let labels: Vec<&str> = host.split('.').collect();
    let label_ok = |l: &&str| {
        !l.is_empty() && !l.starts_with('-') && !l.ends_with('-') && l.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_')
    };
    if labels.len() < 2 || !labels.iter().all(label_ok) {
        return Host::No;
    }
    let last = labels[labels.len() - 1].to_lowercase();
    let last_ok = last.starts_with("xn--") || (last.chars().count() >= 2 && last.chars().all(char::is_alphabetic));
    // `example.com/app.js` has a real host; only a bare `app.js` is ambiguous.
    if !last_ok || (authority == text && FILE_ENDINGS.contains(&last.as_str())) {
        return Host::No;
    }
    Host::Public
}

fn valid_port(port: &str) -> bool {
    !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok()
}

/// Text as it goes into an address: letters and digits as they are, spaces as `+`, the rest in `%` codes.
pub fn encode(query: &str) -> String {
    let mut url = String::new();
    for b in query.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => url.push(b as char),
            b' ' => url.push('+'),
            _ => url.push_str(&format!("%{b:02X}")),
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opens(text: &str, url: &str) {
        assert_eq!(parse_with(text, Engine::Google).as_deref(), Some(url), "input {text:?}");
    }
    fn searches(text: &str) {
        let got = parse_with(text, Engine::Google).unwrap_or_default();
        assert!(got.starts_with(SEARCH), "{text:?} gave {got:?}");
    }

    #[test]
    fn empty_input_does_nothing() {
        for t in ["", "   ", "\r\n", "?", " ? "] {
            assert_eq!(parse_with(t, Engine::Bing), None, "{t:?}");
        }
    }

    #[test]
    fn full_urls_are_kept() {
        opens("https://example.com/a?b=c#d", "https://example.com/a?b=c#d");
        opens("  HTTP://Example.com ", "HTTP://Example.com");
        opens("https://example.com/a b", "https://example.com/a%20b");
        opens("file:///C:/x.html", "file:///C:/x.html");
        opens("about:blank", "about:blank");
    }

    #[test]
    fn bare_hosts_get_https() {
        opens("example.com", "https://example.com");
        opens("example.com/app.js", "https://example.com/app.js");
        opens("sub.example.co.uk:8443/x", "https://sub.example.co.uk:8443/x");
        opens("example.com?q=1", "https://example.com?q=1");
        opens("münchen.de", "https://münchen.de");
    }

    #[test]
    fn local_addresses_get_http() {
        opens("localhost:3000/x", "http://localhost:3000/x");
        opens("192.168.1.1", "http://192.168.1.1");
        opens("[::1]:8080", "http://[::1]:8080");
    }

    #[test]
    fn things_that_only_look_like_urls_are_searched() {
        for t in [
            "node.js", "3.14", "what is a.b?", "rust", "a..b", ".com", "c++", "foo/bar", "me@example.com",
            "example.com:99999", "example.com:", "1.2.3.4.5", "[nonsense]", "https://", "?example.com",
        ] {
            searches(t);
        }
    }

    #[test]
    fn searches_are_told_from_addresses() {
        assert!(is_search("rust book") && is_search("?example.com") && is_search("node.js"));
        assert!(!is_search("example.com") && !is_search("") && !is_search(&format!("{SEARCH}x")));
        assert!(is_search("so what"), "only the keywords: a sentence may start with one");
    }

    #[test]
    fn script_urls_are_never_run() {
        for t in ["javascript:alert(1)", "JavaScript:alert(1)", "java\nscript:alert(1)", "data:text/html,<b>x", "vbscript:x"] {
            searches(t);
        }
    }

    #[test]
    fn the_chosen_engine_searches() {
        assert_eq!(parse_with("rust book", Engine::Bing).as_deref(), Some("https://www.bing.com/search?q=rust+book"));
        assert_eq!(parse_with("?a.com", Engine::DuckDuckGo).as_deref(), Some("https://duckduckgo.com/?q=a.com"));
        assert_eq!(parse_with("x", Engine::Brave).as_deref(), Some("https://search.brave.com/search?q=x"));
        assert_eq!(parse_with("a.com", Engine::Brave).as_deref(), Some("https://a.com"));
        for e in ENGINES {
            assert_eq!(Engine::from_code(e.code()), e);
        }
        assert_eq!(Engine::from_code(99), Engine::Google);
    }

    #[test]
    fn a_keyword_searches_one_site() {
        opens("yt lofi beats", "https://www.youtube.com/results?search_query=lofi+beats");
        opens("W  Lahore ", "https://en.wikipedia.org/w/index.php?search=Lahore");
        opens("ai what is rust", "https://www.google.com/search?udm=50&q=what+is+rust");
        assert!(!is_search("yt lofi") && is_search("yt") && is_search("yt ") && is_search("ytx lofi"));
        searches("youtube lofi");
        assert_eq!(ai_mode(" "), "https://www.google.com/search?udm=50");
        let keywords: std::collections::HashSet<_> = SITE_SEARCHES.iter().map(|s| s.keyword).collect();
        assert_eq!(keywords.len(), SITE_SEARCHES.len());
    }

    #[test]
    fn search_text_is_encoded() {
        opens("a b&c=d", "https://www.google.com/search?q=a+b%26c%3Dd");
        opens("اردو", "https://www.google.com/search?q=%D8%A7%D8%B1%D8%AF%D9%88");
    }
}
