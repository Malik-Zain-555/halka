//! Which tabs a page may open. Many pages use any click to open an advertisement, from servers that change too often
//! for a list. So the rule is about the click and not the address: it opens the link that was clicked, or a page of the
//! same site. Anything else waits behind the "Pop-up blocked" label.

use crate::sites::site_of;

/// Signing in and paying happen on other sites by nature, usually from a button that isn't a link.
const TRUSTED: &[&str] = &[
    "google.com", "youtube.com", "apple.com", "microsoft.com", "microsoftonline.com", "live.com", "facebook.com", "instagram.com",
    "whatsapp.com", "github.com", "gitlab.com", "x.com", "twitter.com", "linkedin.com", "discord.com", "amazon.com", "paypal.com",
    "stripe.com", "slack.com", "zoom.us", "okta.com", "auth0.com", "atlassian.com", "dropbox.com", "yahoo.com", "reddit.com",
    "telegram.org", "spotify.com", "notion.so", "figma.com",
];

/// `page` wants to open `url`. `pointed_at` is the address of the link under the mouse, as the engine shows it.
pub fn may_open(page: &str, pointed_at: &str, url: &str) -> bool {
    // Not a web page: empty windows that the page fills itself, files it made, mail addresses.
    let Some(target) = site_of(url) else { return true };
    is_same_owner(page, url) || is_same_owner(pointed_at, url) || TRUSTED.contains(&owner(&target))
}

/// The address of a link from the text the engine shows for it, which leaves out "http://" but not "https://".
pub fn shown_link(text: &str) -> String {
    let scheme = text.split_once(':').is_some_and(|(s, rest)| {
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-".contains(&b)) && !rest.starts_with(|c: char| c.is_ascii_digit())
    });
    if scheme { text.to_owned() } else { format!("http://{text}") }
}

/// Whether two addresses are web pages of one owner.
pub fn is_same_owner(a: &str, b: &str) -> bool {
    site_of(a).zip(site_of(b)).is_some_and(|(a, b)| owner(&a) == owner(&b))
}

/// The part of a host that one owner registered: "google.com" of "docs.google.com", "bbc.co.uk" of "news.bbc.co.uk".
/// Without the full list of shared endings this is a guess, which at worst lets a neighbour's page through.
fn owner(host: &str) -> &str {
    const SHARED: &[&str] = &["co", "com", "net", "org", "gov", "edu", "ac", "gob", "gop", "or", "ne", "go"];
    if host.starts_with('[') || host.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return host;
    }
    let dots: Vec<usize> = host.match_indices('.').map(|(i, _)| i).collect();
    let part = |from_end: usize| dots.len().checked_sub(from_end).map_or(0, |i| dots[i] + 1);
    let two = &host[part(2)..];
    let shared = two.split_once('.').is_some_and(|(second, last)| last.len() == 2 && SHARED.contains(&second));
    if shared { &host[part(3)..] } else { two }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owners() {
        for (host, wanted) in [
            ("docs.google.com", "google.com"),
            ("a.b.example.pk", "example.pk"),
            ("news.bbc.co.uk", "bbc.co.uk"),
            ("portal.riphah.edu.pk", "riphah.edu.pk"),
            ("example.com", "example.com"),
            ("localhost", "localhost"),
            ("10.0.0.1", "10.0.0.1"),
        ] {
            assert_eq!(owner(host), wanted);
        }
    }

    #[test]
    fn a_click_opens_the_link_that_was_clicked() {
        let page = "https://files.example/drive/1";
        assert!(may_open(page, "https://other.example.org/article", "https://other.example.org/article"));
        assert!(may_open(page, "https://t.example.org/x", "https://www.example.org/y"), "the same owner");
        assert!(!may_open(page, "", "https://nova.ad.lol/Same_Name.zip?download=1"), "a click on nothing");
        assert!(!may_open(page, "https://files.example/download", "https://ad.lol/"), "a click on something else");
    }

    #[test]
    fn links_are_read_as_the_engine_shows_them() {
        for (text, wanted) in [
            ("https://a.example/x", "https://a.example/x"),
            ("a.example/x", "http://a.example/x"),
            ("a.example:8130", "http://a.example:8130"),
            ("localhost:8130/x", "http://localhost:8130/x"),
            ("mailto:a@b.example", "mailto:a@b.example"),
            ("javascript:void(0)", "javascript:void(0)"),
        ] {
            assert_eq!(shown_link(text), wanted);
        }
        assert!(may_open("https://page.example/", &shown_link("old.example.org/a"), "http://old.example.org/a"));
    }

    #[test]
    fn a_page_opens_its_own_pages_empty_windows_and_sign_in() {
        let page = "https://www.shop.example/cart";
        for fine in ["https://pay.shop.example/", "about:blank", "", "blob:https://shop.example/1", "mailto:a@b.example", "https://accounts.google.com/o/oauth2"] {
            assert!(may_open(page, "", fine), "{fine}");
        }
        assert!(!may_open(page, "", "https://accounts.google.com.ad.lol/"));
    }
}
