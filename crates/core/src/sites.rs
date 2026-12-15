//! Choices made for one site, and how pages should look.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Colors {
    /// Dark when Windows is dark, light when it is light.
    #[default]
    FollowWindows,
    Dark,
    Light,
}

impl Colors {
    pub fn code(self) -> u32 {
        match self {
            Colors::FollowWindows => 0,
            Colors::Dark => 1,
            Colors::Light => 2,
        }
    }
    pub fn from_code(code: u32) -> Colors {
        match code {
            1 => Colors::Dark,
            2 => Colors::Light,
            _ => Colors::FollowWindows,
        }
    }
}

/// `None` means "as for every other site".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SiteChoice {
    pub dark: Option<bool>,
    pub block_ads: Option<bool>,
}

impl SiteChoice {
    pub fn is_default(&self) -> bool {
        self.dark.is_none() && self.block_ads.is_none()
    }
}

/// How the engine should draw a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    /// The page is told the user prefers dark, so a site with a dark look of its own uses it.
    pub prefer_dark: bool,
    /// Pages without a dark look of their own are darkened by the engine. It leaves pages with one alone.
    pub darken: bool,
}

pub fn look(colors: Colors, windows_dark: bool, site: SiteChoice) -> Look {
    let dark = site.dark.unwrap_or(match colors {
        Colors::FollowWindows => windows_dark,
        Colors::Dark => true,
        Colors::Light => false,
    });
    Look { prefer_dark: dark, darken: dark }
}

/// The part of an address that choices are kept for: the host, without "www.". `None` for anything but web pages.
pub fn site_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = if host.starts_with('[') { host.split_once(']').map(|(h, _)| &host[..h.len() + 1])? } else { host.split(':').next()? };
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").map(str::to_owned).unwrap_or(host);
    (!host.is_empty()).then_some(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_are_hosts_without_www() {
        assert_eq!(site_of("https://www.YouTube.com/watch?v=1").as_deref(), Some("youtube.com"));
        assert_eq!(site_of("http://localhost:8940/x").as_deref(), Some("localhost"));
        assert_eq!(site_of("https://user:pw@mail.example.com/").as_deref(), Some("mail.example.com"));
        assert_eq!(site_of("http://[::1]:80/").as_deref(), Some("[::1]"));
        for none in ["", "about:blank", "file:///C:/x", "edge://settings", "https://"] {
            assert_eq!(site_of(none), None, "{none}");
        }
    }

    #[test]
    fn a_site_choice_beats_the_general_one_which_can_follow_windows() {
        let none = SiteChoice::default();
        assert!(look(Colors::FollowWindows, true, none).darken);
        assert!(!look(Colors::FollowWindows, false, none).darken);
        assert!(look(Colors::Dark, false, none).prefer_dark);
        assert!(!look(Colors::Light, true, none).darken);
        let never = SiteChoice { dark: Some(false), ..none };
        assert_eq!(look(Colors::Dark, true, never), Look { prefer_dark: false, darken: false });
        assert!(look(Colors::Light, false, SiteChoice { dark: Some(true), ..none }).darken);
        for c in [Colors::FollowWindows, Colors::Dark, Colors::Light] {
            assert_eq!(Colors::from_code(c.code()), c);
        }
        assert!(none.is_default() && !never.is_default());
    }
}
