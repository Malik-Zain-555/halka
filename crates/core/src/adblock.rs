//! Turns the public filter lists (EasyList and EasyPrivacy) into what the engine applies by itself: a list of
//! blocking rules and a style sheet that hides the spaces where ads were. It is packed as an extension with no code,
//! so nothing runs in pages and no request waits for this program. What to hide on one particular site is kept apart,
//! and given only to pages of that site.

use std::collections::{BTreeMap, BTreeSet};

/// Where the lists come from, and the name of each saved copy.
/// The last one is for pages that stop working, or show a warning, when ads are blocked.
pub const LISTS: [(&str, &str); 3] = [
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
    ("easyprivacy.txt", "https://easylist.to/easylist/easyprivacy.txt"),
    ("warnings.txt", "https://easylist-downloads.adblockplus.org/antiadblockfilters.txt"),
];
const TRACKERS: &str = "easyprivacy.txt";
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
    /// The same, for parts that some sites need to keep. Not used on those sites.
    pub css_mostly: String,
    /// Hides parts of particular sites. Read with [`SiteRules`].
    pub sites: String,
    pub manifest: String,
    /// Servers no page needs to open in a tab. Read with [`is_listed`].
    pub servers: Vec<u8>,
    pub rule_count: usize,
    pub hidden_count: usize,
}

/// Answers given in place of blocked scripts and background requests: the name of each file and what is in it.
/// Pages often take a failed request to an ad server as a sign of trouble and stop working. An empty answer loads
/// no ad either.
pub const EMPTY: [(&str, &str); 2] = [("empty.js", ""), ("empty.txt", "")];

/// `allowed` are sites (as from [`crate::sites::site_of`]) where nothing is blocked or hidden.
pub fn convert(lists: &[&str], allowed: &[String]) -> Converted {
    let (mut blocked, mut blocked_elsewhere, mut dangerous) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    let mut rules: Vec<String> = Vec::new();
    let (mut hide, mut keep) = (BTreeSet::new(), BTreeSet::new());
    let mut on_sites: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    // Parts with an exception somewhere, those with one for all sites, and the pages that have any exception.
    let (mut never, mut keeping) = (BTreeSet::new(), BTreeSet::new());
    let mut unhidden: BTreeSet<String> = BTreeSet::new();
    // Servers that pages only ever link to for ads.
    let mut ad_links = BTreeSet::new();
    let mut servers: Vec<u64> = Vec::new();
    // The list of trackers is left out of those: links in mails and newsletters often pass through one.
    let numbered = lists.iter().zip(LISTS.iter().map(|(name, _)| *name).chain(std::iter::repeat("")));
    for (line, name) in numbered.flat_map(|(l, name)| l.lines().map(move |line| (line.trim(), name))) {
        if line.is_empty() || line.starts_with('!') || line.starts_with('[') {
            continue;
        }
        if let Some((domains, selector)) = line.split_once("#@#") {
            keep.insert(selector);
            if domains.is_empty() {
                never.insert(selector);
            }
            keeping.extend(domains.split(',').filter(|d| is_host(d)).flat_map(|d| pages_of(&format!("||{d}^"), "")));
            continue;
        }
        // Scripted hiding is left out.
        if line.contains("#?#") || line.contains("#$#") {
            continue;
        }
        if let Some((domains, selector)) = line.split_once("##") {
            if domains.is_empty() {
                hide.insert(selector.to_owned());
            } else if is_safe_selector(selector) && !domains.contains('~') {
                for site in domains.split(',').filter(|d| is_site_pattern(d)) {
                    on_sites.entry(site).or_default().insert(selector);
                }
            }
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
            Some(at) => (&line[..at], &line[at + 1..]),
            _ => (line, ""),
        };
        if allow && options.split(',').any(|o| matches!(o, "generichide" | "elemhide")) {
            unhidden.extend(pages_of(pattern, options));
            continue;
        }
        if !allow && let Some(site) = whole_site(pattern) {
            if name != TRACKERS && options.split(',').all(|o| matches!(o, "" | "popup" | "document" | "third-party")) {
                servers.push(long_hash(site));
            }
            if options.is_empty() {
                blocked.insert(site.to_owned());
                continue;
            }
            if options == "third-party" {
                blocked_elsewhere.insert(site.to_owned());
                continue;
            }
            if options.split(',').all(|o| matches!(o, "popup" | "document" | "third-party")) {
                ad_links.insert(site);
                if options.split(',').any(|o| o == "document") {
                    dangerous.insert(site.to_owned());
                }
                continue;
            }
        }
        if let Some(condition) = condition(pattern, options) {
            let (priority, action) = if allow { (3, "allow") } else { (1, "block") };
            rules.push(format!(r#"{{"priority":{priority},"action":{{"type":"{action}"}},"condition":{{{condition}}}}}"#));
        }
    }
    let list = |set: &BTreeSet<String>| set.iter().map(|s| json(s)).collect::<Vec<_>>().join(",");
    let allowed: Vec<&String> = allowed.iter().filter(|s| is_host(s)).collect();
    let allowed_sites = allowed.iter().map(|s| json(s)).collect::<Vec<_>>().join(",");
    for (set, elsewhere) in [(&blocked, ""), (&blocked_elsewhere, r#","domainType":"thirdParty""#)] {
        if set.is_empty() {
            continue;
        }
        let condition = format!(r#""requestDomains":[{}]{elsewhere}"#, list(set));
        rules.push(format!(r#"{{"priority":1,"action":{{"type":"block"}},"condition":{{{condition}}}}}"#));
        for (kind, (file, _)) in ["script", "xmlhttprequest"].into_iter().zip(EMPTY) {
            rules.push(format!(
                r#"{{"priority":2,"action":{{"type":"redirect","redirect":{{"extensionPath":"/{file}"}}}},"condition":{{{condition},"resourceTypes":["{kind}"]}}}}"#
            ));
        }
    }
    if !dangerous.is_empty() {
        // Whole pages that are only ads or traps. Unless the site that opened it is one where ads are allowed.
        let except = if allowed.is_empty() { String::new() } else { format!(r#","excludedInitiatorDomains":[{allowed_sites}]"#) };
        let condition = format!(r#""requestDomains":[{}],"resourceTypes":["main_frame"]{except}"#, list(&dangerous));
        rules.push(format!(r#"{{"priority":1,"action":{{"type":"block"}},"condition":{{{condition}}}}}"#));
    }
    if !allowed.is_empty() {
        let condition = format!(r#""requestDomains":[{allowed_sites}],"resourceTypes":["main_frame","sub_frame"]"#);
        rules.push(format!(r#"{{"priority":4,"action":{{"type":"allowAllRequests"}},"condition":{{{condition}}}}}"#));
    }
    let rule_count = rules.len();
    let rules = rules.iter().enumerate().map(|(i, r)| format!(r#"{{"id":{},{}"#, i + 1, &r[1..])).collect::<Vec<_>>();

    // One rule per selector: a selector the engine doesn't understand then spoils only itself.
    hide.retain(|s| !never.contains(s.as_str()) && is_safe_selector(s));
    hide.extend(ad_links.iter().map(|host| format!(r#"a[href*="//{host}/"]"#)));
    let hidden_count = hide.len();
    let (mostly, always): (Vec<String>, Vec<String>) = hide.into_iter().partition(|s| keep.contains(s.as_str()));
    let css_of = |list: &[String]| list.iter().map(|s| format!("{s}{{display:none!important}}\n")).collect::<String>();
    let (css, css_mostly) = (css_of(&always), css_of(&mostly));
    let sites = on_sites.iter().filter_map(|(site, selectors)| {
        let css: String = selectors.iter().filter(|s| !keep.contains(*s)).map(|s| format!("{s}{{display:none!important}}")).collect();
        (!css.is_empty()).then(|| format!("{site}\t{css}\n"))
    });
    let sites = sites.collect();
    unhidden.extend(allowed.iter().flat_map(|s| pages_of(&format!("||{s}^"), "")));
    keeping.extend(unhidden.iter().cloned());
    let excluded = [&unhidden, &keeping].map(&list);
    let styles = [("hide.css", &css, &excluded[0]), ("hide-mostly.css", &css_mostly, &excluded[1])].into_iter().filter(|(_, css, _)| !css.is_empty());
    let styles = styles.map(|(file, _, excluded)| {
        format!(r#"{{"matches":["<all_urls>"],"exclude_matches":[{excluded}],"css":["{file}"],"all_frames":true,"run_at":"document_start"}}"#)
    });
    let styles = styles.collect::<Vec<_>>().join(",\n");
    let files = EMPTY.iter().map(|(f, _)| json(f)).collect::<Vec<_>>().join(",");
    let manifest = format!(
        r#"{{"manifest_version":3,"name":{},"version":"1.0","permissions":["declarativeNetRequest"],"host_permissions":["<all_urls>"],
"declarative_net_request":{{"rule_resources":[{{"id":"lists","enabled":true,"path":"rules.json"}}]}},
"web_accessible_resources":[{{"resources":[{files}],"matches":["<all_urls>"],"use_dynamic_url":true}}],
"content_scripts":[{styles}]}}"#,
        json(NAME),
    );
    servers.sort_unstable();
    servers.dedup();
    let servers = servers.iter().flat_map(|h| h.to_le_bytes()).collect();
    Converted { servers, rules: format!("[{}]", rules.join(",\n")), css, css_mostly, sites, manifest, rule_count, hidden_count }
}

/// Whether a host, or a site it belongs to, is in [`Converted::servers`]. `count` is how many there are, and `read`
/// gives one of them. They stay on disk, because this is asked only when a page opens a tab.
pub fn is_listed(host: &str, count: u32, read: &mut dyn FnMut(u32) -> Option<u64>) -> bool {
    let starts = std::iter::once(0).chain(host.match_indices('.').map(|(i, _)| i + 1));
    starts.map(|i| &host[i..]).filter(|part| part.contains('.')).any(|part| {
        let wanted = long_hash(part);
        let (mut from, mut to) = (0, count);
        while from < to {
            let middle = from + (to - from) / 2;
            match read(middle) {
                Some(h) if h == wanted => return true,
                Some(h) if h < wanted => from = middle + 1,
                Some(_) => to = middle,
                None => return false,
            }
        }
        false
    })
}

fn long_hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

/// Finds what to hide on one site in the text made by [`convert`]: one line for each site, in order.
/// The text stays on disk; this keeps only a number for each line.
#[derive(Default)]
pub struct SiteRules {
    /// A hash of the site, and where its line starts.
    lines: Vec<(u32, u32)>,
}

impl SiteRules {
    pub fn index(text: &str) -> SiteRules {
        let mut at = 0u32;
        let mut lines = Vec::new();
        for line in text.split_inclusive('\n') {
            if let Some((site, _)) = line.split_once('\t') {
                lines.push((hash(site), at));
            }
            at += line.len() as u32;
        }
        lines.sort_unstable();
        lines.shrink_to_fit();
        SiteRules { lines }
    }

    /// Where the lines that may apply to this host start. `read` fetches the line at a position.
    pub fn css(&self, host: &str, read: &mut dyn FnMut(u32) -> Option<String>) -> String {
        let mut out = String::new();
        for name in names_of(host) {
            let h = hash(&name);
            let from = self.lines.partition_point(|(other, _)| *other < h);
            for (_, at) in self.lines[from..].iter().take_while(|(other, _)| *other == h) {
                if let Some(css) = read(*at).as_deref().and_then(|line| line.strip_prefix(name.as_str())?.strip_prefix('\t')) {
                    out.push_str(css.trim_end());
                }
            }
        }
        out
    }
}

/// The host, the sites it belongs to, and each of those with its ending left open ("example.*").
fn names_of(host: &str) -> Vec<String> {
    let starts = std::iter::once(0).chain(host.match_indices('.').map(|(i, _)| i + 1));
    let mut out: Vec<String> = Vec::new();
    for part in starts.map(|i| &host[i..]) {
        // Not for an ending alone, such as "com".
        if !part.contains('.') {
            continue;
        }
        out.push(part.to_owned());
        out.extend(part.match_indices('.').map(|(i, _)| format!("{}.*", &part[..i])));
    }
    out
}

fn hash(s: &str) -> u32 {
    s.bytes().fold(0x811c9dc5, |h, b| (h ^ b as u32).wrapping_mul(0x01000193))
}

/// The pages an exception to hiding is for, as the engine's match patterns.
fn pages_of(pattern: &str, options: &str) -> Vec<String> {
    // The engine takes no "any part of" for a number address. For a name it includes the name itself.
    let page = |host: &str, path: &str| {
        let any = if host.bytes().all(|b| b.is_ascii_digit() || b == b'.') { "" } else { "*." };
        format!("*://{any}{host}/{path}*")
    };
    if pattern.is_empty() {
        let list = options.split(',').find_map(|o| o.strip_prefix("domain=")).unwrap_or_default();
        return list.split('|').filter(|d| is_host(d)).map(|d| page(d, "")).collect();
    }
    let Some(rest) = pattern.strip_prefix("||").or_else(|| pattern.strip_prefix("://")) else { return Vec::new() };
    let end = rest.find(['/', '^', ':']).unwrap_or(rest.len());
    let (host, path) = (&rest[..end], rest[end..].trim_start_matches(['/', '^', ':']));
    // Open-ended addresses can't be expressed.
    if !is_host(host) || host.ends_with('.') || path.contains(['*', '^', '|']) || !path.is_ascii() {
        return Vec::new();
    }
    vec![page(host, path)]
}

/// A host, or one whose ending is left open ("example.*").
fn is_site_pattern(s: &str) -> bool {
    is_host(s.strip_suffix(".*").unwrap_or(s))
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
||trap.example^$document
@@||picky.example^$generichide
@@||search.example/find?$generichide
@@$generichide,domain=one.example|two.example
##.ad-banner
##div[id^=\"ad-\"]
##.not-an-ad
news.example#@#.not-an-ad
site.example,shop.*##.only-there
sub.site.example##.deeper
site.example##.not-an-ad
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
        assert!(has(&c.rules, r#""priority":3,"action":{"type":"allow"}"#));
        assert!(has(&c.rules, r#""urlFilter":"-ad-slot.""#));
        assert!(!has(&c.rules, "regex") && !has(&c.rules, "popup"));
        assert!(has(&c.rules, r#""requestDomains":["trap.example"],"resourceTypes":["main_frame"]"#));
        assert_eq!(c.rule_count, 10);
        // Every rule has its own number.
        for n in 1..=10 {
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
        assert!(c.css.starts_with(".ad-banner{display:none!important}\n") && has(&c.css, "\ndiv[id^=\"ad-\"]{display:none!important}\n"));
        assert!(!has(&c.css, "not-an-ad") && !has(&c.css, "bad"));
        assert_eq!(c.hidden_count, 5);
        // Hidden everywhere but on the site that needs it.
        assert_eq!(c.css_mostly, ".not-an-ad{display:none!important}\n");
        let (_, mostly) = c.manifest.rsplit_once("\n").unwrap();
        assert!(has(mostly, "hide-mostly.css") && has(mostly, "*://*.news.example/*"));
        assert_eq!(c.manifest.matches("news.example").count(), 1);
        assert!(convert(&[LIST, "#@#.not-an-ad"], &[]).css_mostly.is_empty());
    }

    #[test]
    fn pictures_that_link_to_ad_servers_are_hidden_wherever_they_are_kept() {
        let c = convert(&[LIST], &[]);
        for host in ["popup.example", "trap.example"] {
            assert!(has(&c.css, &format!("a[href*=\"//{host}/\"]{{display:none!important}}")));
        }
    }

    #[test]
    fn scripts_and_requests_to_ad_servers_get_an_empty_answer() {
        let c = convert(&[LIST], &[]);
        let answer = r#""priority":2,"action":{"type":"redirect","redirect":{"extensionPath":"/empty.js"}},"condition":{"requestDomains":["ads.example"],"resourceTypes":["script"]}"#;
        assert!(has(&c.rules, answer));
        assert!(has(&c.rules, r#""requestDomains":["tracker.example"],"domainType":"thirdParty","resourceTypes":["xmlhttprequest"]"#));
        assert!(has(&c.manifest, r#""resources":["empty.js","empty.txt"]"#));
    }

    #[test]
    fn pages_the_lists_say_not_to_touch_are_not_touched() {
        let c = convert(&[LIST, "@@://127.0.0.1$generichide\n@@://localhost:$generichide\n@@://10.0.0.$generichide\n@@||a.*/x$generichide"], &[]);
        for page in ["*://*.picky.example/*", "*://*.search.example/find?*", "*://*.two.example/*", "*://127.0.0.1/*", "*://*.localhost/*"] {
            assert!(has(&c.manifest, &format!("\"{page}\"")), "{page}");
        }
        assert!(!has(&c.manifest, "10.0.0") && !has(&c.manifest, "a.*") && !has(&c.manifest, "*.127"));
    }

    #[test]
    fn ad_servers_are_known_when_a_page_opens_one() {
        let c = convert(&[LIST, "||mail-tracker.example^"], &[]);
        let count = (c.servers.len() / 8) as u32;
        let listed = |host| is_listed(host, count, &mut |i| c.servers.as_chunks::<8>().0.get(i as usize).map(|b| u64::from_le_bytes(*b)));
        for ad in ["ads.example", "deep.ads.example", "popup.example", "trap.example", "tracker.example"] {
            assert!(listed(ad), "{ad}");
        }
        for fine in ["example", "myads.example", "news.example", "mail-tracker.example", ""] {
            assert!(!listed(fine), "{fine}");
        }
    }

    #[test]
    fn what_to_hide_on_one_site_is_found_by_its_host() {
        let c = convert(&[LIST], &[]);
        let index = SiteRules::index(&c.sites);
        let css = |host| index.css(host, &mut |at| c.sites[at as usize..].lines().next().map(str::to_owned));
        assert_eq!(css("site.example"), ".only-there{display:none!important}");
        assert_eq!(css("a.sub.site.example"), ".deeper{display:none!important}.only-there{display:none!important}");
        assert_eq!(css("www.shop.co.example"), ".only-there{display:none!important}");
        for none in ["othersite.example", "example", "", "shop"] {
            assert_eq!(css(none), "", "{none}");
        }
    }

    #[test]
    fn allowed_sites_are_left_alone() {
        let c = convert(&[LIST], &["shop.example".into(), "bad site\"".into()]);
        assert!(has(&c.rules, r#""action":{"type":"allowAllRequests"},"condition":{"requestDomains":["shop.example"],"resourceTypes":["main_frame","sub_frame"]}"#));
        assert_eq!(c.manifest.matches(r#""*://*.shop.example/*""#).count(), 2);
        assert!(has(&c.rules, r#""resourceTypes":["main_frame"],"excludedInitiatorDomains":["shop.example"]"#));
        assert!(!has(&c.manifest, "bad site"));
    }

    #[test]
    fn the_output_is_valid_for_odd_input() {
        let c = convert(&["||a.example^$domain=b\"c.example", "##a[title=\"x\\\"]", "@@", "$", "||*x^", "||ünï.example^"], &[]);
        assert!(!has(&c.rules, "b\"c") && c.css.is_empty());
        assert_eq!(json("a\"b\\c\n"), r#""a\"b\\c\u000a""#);
    }
}
