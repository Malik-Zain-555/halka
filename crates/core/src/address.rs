//! What the address bar shows, and who may change it.

#[derive(Default)]
pub struct AddressBar {
    page_url: String,
    editing: bool,
}

impl AddressBar {
    /// The committed page URL, as reported by the engine.
    pub fn page_url(&self) -> &str {
        &self.page_url
    }

    pub fn is_editing(&self) -> bool {
        self.editing
    }

    pub fn user_edited(&mut self) {
        self.editing = true;
    }

    /// The page moved. Returns text to show, or `None` to leave the user's typing alone.
    pub fn page_changed(&mut self, url: &str) -> Option<String> {
        self.page_url = url.to_owned();
        (!self.editing).then(|| self.display())
    }

    /// Enter was pressed. Returns the URL to open, if any.
    pub fn submit(&mut self, text: &str) -> Option<String> {
        let url = crate::input::parse(text)?;
        self.editing = false;
        Some(url)
    }

    /// Esc, or a navigation that ended without moving: go back to the truth.
    pub fn revert(&mut self) -> String {
        self.editing = false;
        self.display()
    }

    pub fn navigation_finished(&self) -> Option<String> {
        (!self.editing).then(|| self.display())
    }

    /// True when the page was loaded without encryption over the network.
    pub fn is_insecure(&self) -> bool {
        let Some(rest) = self.page_url.strip_prefix("http://") else { return false };
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host = host.rsplit_once(':').map_or(host, |(h, p)| if p.bytes().all(|b| b.is_ascii_digit()) { h } else { host });
        !matches!(host, "localhost" | "127.0.0.1" | "[::1]")
    }

    fn display(&self) -> String {
        if self.page_url == "about:blank" { String::new() } else { self.page_url.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_does_not_overwrite_typing() {
        let mut a = AddressBar::default();
        assert_eq!(a.page_changed("https://a.com/").as_deref(), Some("https://a.com/"));
        a.user_edited();
        assert_eq!(a.page_changed("https://b.com/"), None);
        assert_eq!(a.navigation_finished(), None);
        assert_eq!(a.revert(), "https://b.com/");
        assert!(!a.is_editing());
    }

    #[test]
    fn submit_ends_editing_but_empty_submit_does_not() {
        let mut a = AddressBar::default();
        a.user_edited();
        assert_eq!(a.submit("  "), None);
        assert!(a.is_editing());
        assert_eq!(a.submit("example.com").as_deref(), Some("https://example.com"));
        assert!(!a.is_editing());
    }

    #[test]
    fn stopped_navigation_shows_the_real_page_again() {
        let mut a = AddressBar::default();
        a.page_changed("https://a.com/");
        a.user_edited();
        a.submit("slow.example");
        assert_eq!(a.navigation_finished().as_deref(), Some("https://a.com/"));
    }

    #[test]
    fn blank_page_shows_nothing() {
        assert_eq!(AddressBar::default().page_changed("about:blank").as_deref(), Some(""));
    }

    #[test]
    fn only_remote_http_is_insecure() {
        let check = |url: &str| {
            let mut a = AddressBar::default();
            a.page_changed(url);
            a.is_insecure()
        };
        assert!(check("http://example.com/"));
        assert!(check("http://localhost.evil.com/"));
        assert!(!check("https://example.com/"));
        assert!(!check("http://localhost:3000/"));
        assert!(!check("http://[::1]:80/"));
        assert!(!check(""));
    }
}
