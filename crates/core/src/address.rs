//! What a tab's address bar shows. Each tab has its own, so half-typed text survives switching tabs.

#[derive(Default)]
pub struct AddressBar {
    /// The page really shown, as reported by the engine.
    page_url: String,
    /// Opened by the user and still on its way.
    submitted: Option<String>,
    /// Typed and not yet submitted.
    draft: Option<String>,
    /// A suggestion picked with the arrow keys and not opened yet. Stands in for what was typed.
    preview: Option<String>,
}

impl AddressBar {
    pub fn page_url(&self) -> &str {
        &self.page_url
    }

    pub fn is_editing(&self) -> bool {
        self.draft.is_some()
    }

    /// A picked suggestion beats typing, which beats a page on its way, which beats the current page.
    pub fn text(&self) -> &str {
        if let Some(text) = self.preview.as_ref().or(self.draft.as_ref()) {
            return text;
        }
        match self.submitted.as_deref().unwrap_or(&self.page_url) {
            "about:blank" => "",
            text => text,
        }
    }

    pub fn edited(&mut self, text: String) {
        self.draft = Some(text);
        self.preview = None;
    }

    /// Shows a suggestion in place of what was typed, or with `None` what was typed.
    pub fn preview(&mut self, url: Option<&str>) {
        self.preview = url.map(str::to_owned);
    }

    /// Enter was pressed. Returns the URL to open, if any.
    pub fn submit(&mut self, text: &str) -> Option<String> {
        let url = crate::input::parse(text)?;
        self.opening(&url);
        Some(url)
    }

    pub fn opening(&mut self, url: &str) {
        self.draft = None;
        self.preview = None;
        self.submitted = Some(url.to_owned());
    }

    /// Esc: forget what was typed.
    pub fn revert(&mut self) {
        self.draft = None;
        self.preview = None;
    }

    pub fn page_changed(&mut self, url: &str) {
        self.page_url = url.to_owned();
        self.submitted = None;
    }

    /// Loading ended, possibly without moving (stopped, or turned into a download).
    pub fn finished(&mut self) {
        self.submitted = None;
    }

    /// True when the page was loaded without encryption over the network.
    pub fn is_insecure(&self) -> bool {
        let Some(rest) = self.page_url.strip_prefix("http://") else { return false };
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host = host.rsplit_once(':').map_or(host, |(h, p)| if p.bytes().all(|b| b.is_ascii_digit()) { h } else { host });
        !matches!(host, "localhost" | "127.0.0.1" | "[::1]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_does_not_overwrite_typing() {
        let mut a = AddressBar::default();
        a.page_changed("https://a.com/");
        assert_eq!(a.text(), "https://a.com/");
        a.edited("hal".into());
        a.page_changed("https://b.com/");
        a.finished();
        assert_eq!(a.text(), "hal");
        a.revert();
        assert_eq!(a.text(), "https://b.com/");
    }

    #[test]
    fn suggestions_never_replace_what_was_typed() {
        let mut a = AddressBar::default();
        a.edited("you".into());
        a.preview(Some("https://www.youtube.com/"));
        a.page_changed("https://b.com/");
        assert_eq!(a.text(), "https://www.youtube.com/");
        a.preview(None);
        assert_eq!(a.text(), "you");
        a.preview(Some("https://www.youtube.com/"));
        assert_eq!(a.submit("https://www.youtube.com/").as_deref(), Some("https://www.youtube.com/"));
        assert!(!a.is_editing());
    }

    #[test]
    fn clearing_the_box_is_still_editing() {
        let mut a = AddressBar::default();
        a.page_changed("https://a.com/");
        a.edited(String::new());
        assert!(a.is_editing());
        assert_eq!(a.text(), "");
    }

    #[test]
    fn submit_ends_editing_but_empty_submit_does_not() {
        let mut a = AddressBar::default();
        a.edited("  ".into());
        assert_eq!(a.submit("  "), None);
        assert!(a.is_editing());
        assert_eq!(a.submit("example.com").as_deref(), Some("https://example.com"));
        assert_eq!(a.text(), "https://example.com");
        assert!(!a.is_editing());
    }

    #[test]
    fn stopped_navigation_shows_the_real_page_again() {
        let mut a = AddressBar::default();
        a.page_changed("https://a.com/");
        a.submit("slow.example");
        a.finished();
        assert_eq!(a.text(), "https://a.com/");
    }

    #[test]
    fn blank_page_shows_nothing() {
        let mut a = AddressBar::default();
        a.page_changed("about:blank");
        assert_eq!(a.text(), "");
        // ...but someone typing it must not have it erased under their fingers.
        a.edited("about:blank".into());
        assert_eq!(a.text(), "about:blank");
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
