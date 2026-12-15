//! Turns address-bar text into a URL to open or a web search.

const SEARCH: &str = "https://www.google.com/search?q=";

/// Names like `node.js` look like hosts. These endings are not real top-level domains.
const FILE_ENDINGS: &[&str] = &[
    "js", "ts", "jsx", "tsx", "css", "html", "htm", "json", "xml", "txt", "pdf", "exe", "dll", "cpp", "toml", "yaml",
    "yml", "php", "jpg", "jpeg", "png", "gif", "svg", "doc", "docx", "xls", "xlsx", "ini", "log",
];

/// `None` when there is nothing to open.
pub fn parse(text: &str) -> Option<String> {
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(query) = text.strip_prefix('?') {
        let query = query.trim();
        return (!query.is_empty()).then(|| search(query));
    }
    if has_allowed_scheme(text) {
        return Some(text.replace(' ', "%20"));
    }
    if text.contains(char::is_whitespace) {
        return Some(search(text));
    }
    Some(match host_kind(text) {
        Host::Local => format!("http://{text}"),
        Host::Public => format!("https://{text}"),
        Host::No => search(text),
    })
}

/// Whether opening this text searches the web.
pub fn is_search(text: &str) -> bool {
    parse(text).is_some_and(|url| url.starts_with(SEARCH)) && !has_allowed_scheme(text.trim())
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

fn search(query: &str) -> String {
    format!("{SEARCH}{}", encode(query))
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
        assert_eq!(parse(text).as_deref(), Some(url), "input {text:?}");
    }
    fn searches(text: &str) {
        let got = parse(text).unwrap_or_default();
        assert!(got.starts_with(SEARCH), "{text:?} gave {got:?}");
    }

    #[test]
    fn empty_input_does_nothing() {
        for t in ["", "   ", "\r\n", "?", " ? "] {
            assert_eq!(parse(t), None, "{t:?}");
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
    }

    #[test]
    fn script_urls_are_never_run() {
        for t in ["javascript:alert(1)", "JavaScript:alert(1)", "java\nscript:alert(1)", "data:text/html,<b>x", "vbscript:x"] {
            searches(t);
        }
    }

    #[test]
    fn search_text_is_encoded() {
        opens("a b&c=d", "https://www.google.com/search?q=a+b%26c%3Dd");
        opens("اردو", "https://www.google.com/search?q=%D8%A7%D8%B1%D8%AF%D9%88");
    }
}
