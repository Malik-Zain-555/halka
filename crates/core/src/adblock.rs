//! Turns the public filter lists (EasyList and EasyPrivacy) into what the engine applies by itself: a list of
//! blocking rules and a style sheet that hides the spaces where ads were. It is packed as an extension with no code,
//! so nothing runs in pages and no request waits for this program.

use std::collections::BTreeSet;

/// Where the lists come from, and the name of each saved copy.
pub const LISTS: [(&str, &str); 2] =
    [("easylist.txt", "https://easylist.to/easylist/easylist.txt"), ("easyprivacy.txt", "https://easylist.to/easylist/easyprivacy.txt")];
/// The name the extension goes by, so the browser can find and replace its own.
pub const NAME: &str = "Built-in ad blocking";

const TYPES: [(&str, &str); 11] = [
    ("script", "script"),
    ("image", "image"),
    ("stylesheet", "stylesheet"),
    ("object", "object"),
    ("xmlhttprequest", "xmlhttprequest"),
    ("subdocument", "sub_frame"),
    ("ping", "ping"),
    ("websocket", "websocket"),
    ("media", "media"),
    ("font", "font"),
    ("other", "other"),
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Converted {
    /// The rules, as JSON.
    pub rules: String,
    /// Hides page parts commonly used for ads, on every site.
    pub css: String,
    pub manifest: String,
    pub rule_count: usize,
    pub hidden_count: usize,
}

/// `allowed` are sites (as from [`crate::sites::site_of`]) where nothing is blocked or hidden.
pub fn convert(lists: &[&str], allowed: &[String]) -> Converted {
    let (mut blocked, mut blocked_elsewhere) = (BTreeSet::new(), BTreeSet::new());
    let mut rules: Vec<String> = Vec::new();
    let (mut hide, mut keep) = (BTreeSet::new(), BTreeSet::new());
    for line in lists.iter().flat_map(|l| l.lines()).map(str::trim) {
        if line.is_empty() || line.starts_with('!') || line.starts_with('[') {
            continue;
        }
        if let Some((domains, selector)) = line.split_once("#@#") {
            // An exception anywhere: that part is then left alone everywhere, to be safe.
            let _ = domains;
            keep.insert(selector.to_owned());
            continue;
        }
        if let Some(selector) = line.strip_prefix("##") {
            hide.insert(selector.to_owned());
            continue;
        }
        // Hiding on particular sites, and scripted hiding, are left out.
        if line.contains("##") || line.contains("#?#") || line.contains("#$#") {
            continue;
        }
        let (allow, line) = match line.strip_prefix("@@") {
            Some(rest) => (true, rest),
            None => (false, line),
        };
        if line.starts_with('/') && (line.ends_with('/') || line.contains("/$")) {
            continue; // Regular expressions.
        }
        let (pattern, options) = match line.rfind('$') {
            Some(at) if at > 0 => (&line[..at], &line[at + 1..]),
            _ => (line, ""),
        };
        if !allow && options.is_empty() && let Some(site) = whole_site(pattern) {
            blocked.insert(site.to_owned());
            continue;
        }
        if !allow && options == "third-party" && let Some(site) = whole_site(pattern) {
            blocked_elsewhere.insert(site.to_owned());
            continue;
        }
        if let Some(condition) = condition(pattern, options) {
            let (priority, action) = if allow { (2, "allow") } else { (1, "block") };
            rules.push(format!(r#"{{"priority":{priority},"action":{{"type":"{action}"}},"condition":{{{condition}}}}}"#));
        }
    }
    let list = |set: &BTreeSet<String>| set.iter().map(|s| json(s)).collect::<Vec<_>>().join(",");
    if !blocked.is_empty() {
        rules.push(format!(r#"{{"priority":1,"action":{{"type":"block"}},"condition":{{"requestDomains":[{}]}}}}"#, list(&blocked)));
    }
    if !blocked_elsewhere.is_empty() {
        let condition = format!(r#""requestDomains":[{}],"domainType":"thirdParty""#, list(&blocked_elsewhere));
        rules.push(format!(r#"{{"priority":1,"action":{{"type":"block"}},"condition":{{{condition}}}}}"#));
    }
    let allowed: Vec<&String> = allowed.iter().filter(|s| is_host(s)).collect();
    if !allowed.is_empty() {
        let sites = allowed.iter().map(|s| json(s)).collect::<Vec<_>>().join(",");
        let condition = format!(r#""requestDomains":[{sites}],"resourceTypes":["main_frame","sub_frame"]"#);
        rules.push(format!(r#"{{"priority":3,"action":{{"type":"allowAllRequests"}},"condition":{{{condition}}}}}"#));
    }
    let rule_count = rules.len();
    let rules = rules.iter().enumerate().map(|(i, r)| format!(r#"{{"id":{},{}"#, i + 1, &r[1..])).collect::<Vec<_>>();

    // One rule per selector: a selector the engine doesn't understand then spoils only itself.
    let hidden: Vec<&String> = hide.iter().filter(|s| !keep.contains(*s) && is_safe_selector(s)).collect();
    let css = hidden.iter().map(|s| format!("{s}{{display:none!important}}\n")).collect::<String>();
    let excluded = allowed.iter().flat_map(|s| [json(&format!("*://{s}/*")), json(&format!("*://*.{s}/*"))]).collect::<Vec<_>>();
    let manifest = format!(
        r#"{{"manifest_version":3,"name":{},"version":"1.0","permissions":["declarativeNetRequest"],
"declarative_net_request":{{"rule_resources":[{{"id":"lists","enabled":true,"path":"rules.json"}}]}},
"content_scripts":[{{"matches":["<all_urls>"],"exclude_matches":[{}],"css":["hide.css"],"all_frames":true,"run_at":"document_start"}}]}}"#,
        json(NAME),
        excluded.join(",")
    );
    Converted { rules: format!("[{}]", rules.join(",\n")), css, manifest, rule_count, hidden_count: hidden.len() }
}

/// `||example.com^` blocks a whole site.
fn whole_site(pattern: &str) -> Option<&str> {
    pattern.strip_prefix("||")?.strip_suffix('^').filter(|s| is_host(s))
}

fn is_host(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
}

/// The condition part of a rule, or `None` for options the engine's rules can't express.
fn condition(pattern: &str, options: &str) -> Option<String> {
    let (mut yes, mut no, mut parts) = (Vec::new(), Vec::new(), Vec::new());
    for option in options.split(',').filter(|o| !o.is_empty()) {
        let (negated, name) = match option.strip_prefix('~') {
            Some(n) => (true, n),
            None => (false, option),
        };
        if let Some((_, kind)) = TYPES.iter().find(|(n, _)| *n == name) {
            if negated { no.push(*kind) } else { yes.push(*kind) }
        } else if name == "third-party" {
            parts.push(format!(r#""domainType":"{}""#, if negated { "firstParty" } else { "thirdParty" }));
        } else if name == "match-case" {
            parts.push(r#""isUrlFilterCaseSensitive":true"#.to_owned());
        } else {
            // Pop-up, redirect and other rules that can't be expressed leave the whole rule out.
            let list = name.strip_prefix("domain=")?;
            let (exclude, include): (Vec<&str>, Vec<&str>) = list.split('|').partition(|d| d.starts_with('~'));
            let include: Vec<String> = include.iter().filter(|d| is_host(d)).map(|d| json(d)).collect();
            let exclude: Vec<String> = exclude.iter().map(|d| &d[1..]).filter(|d| is_host(d)).map(json).collect();
            if !include.is_empty() {
                parts.push(format!(r#""initiatorDomains":[{}]"#, include.join(",")));
            }
            if !exclude.is_empty() {
                parts.push(format!(r#""excludedInitiatorDomains":[{}]"#, exclude.join(",")));
            }
        }
    }
    if !pattern.is_ascii() || pattern.bytes().any(|b| b.is_ascii_control() || b == b' ') || pattern.starts_with("||*") {
        return None;
    }
    if !yes.is_empty() {
        parts.push(format!(r#""resourceTypes":[{}]"#, yes.iter().map(|t| json(t)).collect::<Vec<_>>().join(",")));
    } else if !no.is_empty() {
        let kinds: Vec<String> = TYPES.iter().map(|(_, k)| *k).filter(|k| !no.contains(k)).map(json).collect();
        parts.push(format!(r#""resourceTypes":[{}]"#, kinds.join(",")));
    }
    if !pattern.is_empty() && pattern != "*" {
        parts.push(format!(r#""urlFilter":{}"#, json(pattern)));
    }
    (!parts.is_empty()).then(|| parts.join(","))
}

/// Leaves out anything that could end the rule early or start another.
fn is_safe_selector(s: &str) -> bool {
    !s.is_empty() && !s.contains(['{', '}', '\\']) && !s.contains("/*") && !s.contains(":style(") && !s.contains(":-abp-")
}

fn json(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "[Adblock Plus 2.0]
! comment
||ads.example^
||tracker.example^$third-party
/banner/*$image,domain=news.example|~sub.news.example
@@||ads.example/ok.js$script
-ad-slot.$~image
/^https?:\\/\\/regex/
||popup.example^$popup
##.ad-banner
##div[id^=\"ad-\"]
##.not-an-ad
news.example#@#.not-an-ad
site.example##.only-there
##.bad{x}";

    fn has(text: &str, part: &str) -> bool {
        text.contains(part)
    }

    #[test]
    fn rules_cover_whole_sites_patterns_and_exceptions() {
        let c = convert(&[LIST], &[]);
        assert!(has(&c.rules, r#""requestDomains":["ads.example"]"#));
        assert!(has(&c.rules, r#""requestDomains":["tracker.example"],"domainType":"thirdParty""#));
        assert!(has(&c.rules, r#""initiatorDomains":["news.example"],"excludedInitiatorDomains":["sub.news.example"],"resourceTypes":["image"],"urlFilter":"/banner/*""#));
        assert!(has(&c.rules, r#""priority":2,"action":{"type":"allow"}"#));
        assert!(has(&c.rules, r#""urlFilter":"-ad-slot.""#));
        assert!(!has(&c.rules, "regex") && !has(&c.rules, "popup"));
        assert_eq!(c.rule_count, 5);
        // Every rule has its own number.
        for n in 1..=5 {
            assert!(has(&c.rules, &format!(r#"{{"id":{n},"priority""#)));
        }
    }

    #[test]
    fn a_type_left_out_leaves_all_the_others() {
        let c = convert(&["-ad-slot.$~image"], &[]);
        assert!(has(&c.rules, r#""resourceTypes":["script","stylesheet","object""#));
        assert!(!has(&c.rules, r#""image""#));
    }

    #[test]
    fn hiding_skips_exceptions_and_unsafe_selectors() {
        let c = convert(&[LIST], &[]);
        assert_eq!(c.css, ".ad-banner{display:none!important}\ndiv[id^=\"ad-\"]{display:none!important}\n");
        assert_eq!(c.hidden_count, 2);
    }

    #[test]
    fn allowed_sites_are_left_alone() {
        let c = convert(&[LIST], &["shop.example".into(), "bad site\"".into()]);
        assert!(has(&c.rules, r#""action":{"type":"allowAllRequests"},"condition":{"requestDomains":["shop.example"],"resourceTypes":["main_frame","sub_frame"]}"#));
        assert!(has(&c.manifest, r#""exclude_matches":["*://shop.example/*","*://*.shop.example/*"]"#));
        assert!(!has(&c.manifest, "bad site"));
    }

    #[test]
    fn the_output_is_valid_for_odd_input() {
        let c = convert(&["||a.example^$domain=b\"c.example", "##a[title=\"x\\\"]", "@@", "$", "||*x^", "||ünï.example^"], &[]);
        assert!(!has(&c.rules, "b\"c") && c.css.is_empty());
        assert_eq!(json("a\"b\\c\n"), r#""a\"b\\c\u000a""#);
    }
}
