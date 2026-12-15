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
    /// In percent.
    pub zoom: Option<u32>,
    pub allowed: Permissions,
    pub denied: Permissions,
}

impl SiteChoice {
    pub fn is_default(&self) -> bool {
        *self == SiteChoice::default()
    }

    /// `None` means: ask.
    pub fn may(&self, p: Permission) -> Option<bool> {
        if self.denied.has(p) { Some(false) } else { self.allowed.has(p).then_some(true) }
    }

    pub fn set_may(&mut self, p: Permission, may: Option<bool>) {
        self.allowed.set(p, may == Some(true));
        self.denied.set(p, may == Some(false));
    }
}

/// Something a page has to ask for. Their order is their number in saved data: only add at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Microphone,
    Camera,
    Location,
    Notifications,
    Clipboard,
    Sensors,
    Downloads,
    Fonts,
    Windows,
    Midi,
}

impl Permission {
    pub const ALL: [Permission; 10] = [
        Permission::Microphone,
        Permission::Camera,
        Permission::Location,
        Permission::Notifications,
        Permission::Clipboard,
        Permission::Sensors,
        Permission::Downloads,
        Permission::Fonts,
        Permission::Windows,
        Permission::Midi,
    ];
    /// Always offered in the menu for a site. The others only once something was decided.
    pub const USUAL: usize = 5;

    pub fn label(self) -> &'static str {
        match self {
            Permission::Microphone => "Microphone",
            Permission::Camera => "Camera",
            Permission::Location => "Location",
            Permission::Notifications => "Notifications",
            Permission::Clipboard => "Reading the clipboard",
            Permission::Sensors => "Motion and light sensors",
            Permission::Downloads => "Several downloads at once",
            Permission::Fonts => "List of fonts",
            Permission::Windows => "Placing windows",
            Permission::Midi => "MIDI devices",
        }
    }

    /// What a site wants to do, to go after "example.com wants to".
    pub fn wish(self) -> &'static str {
        match self {
            Permission::Microphone => "use your microphone",
            Permission::Camera => "use your camera",
            Permission::Location => "know where you are",
            Permission::Notifications => "show notifications",
            Permission::Clipboard => "see what you copied, including from other programs",
            Permission::Sensors => "use this PC\u{2019}s motion and light sensors",
            Permission::Downloads => "download several files",
            Permission::Fonts => "see which fonts are on this PC, which can help to recognise you",
            Permission::Windows => "open and place windows on your screens",
            Permission::Midi => "control MIDI music devices",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Permissions(pub u32);

impl Permissions {
    pub fn has(self, p: Permission) -> bool {
        self.0 & (1 << p as u32) != 0
    }
    fn set(&mut self, p: Permission, on: bool) {
        self.0 = self.0 & !(1 << p as u32) | (on as u32) << p as u32;
    }
}

const ZOOMS: [u32; 17] = [25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400, 500];

/// The next size up (or down) from this one, in percent.
pub fn zoom_step(now: u32, up: bool) -> u32 {
    if up {
        ZOOMS.into_iter().find(|z| *z > now).unwrap_or(ZOOMS[ZOOMS.len() - 1])
    } else {
        ZOOMS.into_iter().rev().find(|z| *z < now).unwrap_or(ZOOMS[0])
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

/// The start of an address up to the host and port: what the engine keeps permissions for.
pub fn origin_of(url: &str) -> Option<String> {
    site_of(url)?;
    let start = url.find("://")? + 3;
    let end = url[start..].find(['/', '?', '#']).map_or(url.len(), |i| start + i);
    let host = url[start..end].rsplit('@').next()?;
    Some(format!("{}{host}", &url[..start]))
}

/// A site's name for showing in little room. The end says whose site it is, so that is what stays.
pub fn short_name(host: &str) -> String {
    const ROOM: usize = 48;
    let cut = host.chars().count().saturating_sub(ROOM);
    if cut == 0 { host.to_owned() } else { format!("\u{2026}{}", host.chars().skip(cut).collect::<String>()) }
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
    fn a_long_name_keeps_the_end_that_matters() {
        assert_eq!(short_name("a.example"), "a.example");
        let trick = format!("accounts.google.com.{}.evil.example", "x".repeat(60));
        assert!(short_name(&trick).ends_with("xx.evil.example") && !short_name(&trick).contains("google"));
        assert_eq!(short_name(&trick).chars().count(), 49);
    }

    #[test]
    fn origins_keep_the_scheme_and_port() {
        assert_eq!(origin_of("https://www.a.example/x?y#z").as_deref(), Some("https://www.a.example"));
        assert_eq!(origin_of("http://user@localhost:8125").as_deref(), Some("http://localhost:8125"));
        assert_eq!(origin_of("about:blank"), None);
    }

    #[test]
    fn permissions_are_asked_for_until_decided() {
        let mut c = SiteChoice::default();
        for (i, p) in Permission::ALL.into_iter().enumerate() {
            assert_eq!(p as usize, i);
            assert_eq!(c.may(p), None);
        }
        c.set_may(Permission::Camera, Some(true));
        c.set_may(Permission::Midi, Some(false));
        assert_eq!((c.may(Permission::Camera), c.may(Permission::Midi), c.may(Permission::Microphone)), (Some(true), Some(false), None));
        c.set_may(Permission::Camera, Some(false));
        assert_eq!((c.may(Permission::Camera), c.allowed), (Some(false), Permissions(0)));
        // Damaged data that says both is treated as a no.
        assert_eq!(SiteChoice { allowed: Permissions(2), denied: Permissions(2), ..Default::default() }.may(Permission::Camera), Some(false));
        c.set_may(Permission::Camera, None);
        c.set_may(Permission::Midi, None);
        assert!(c.is_default());
    }

    #[test]
    fn zooming_goes_through_the_usual_steps_and_stops_at_the_ends() {
        assert_eq!([zoom_step(100, true), zoom_step(100, false), zoom_step(104, true), zoom_step(104, false)], [110, 90, 110, 100]);
        assert_eq!([zoom_step(500, true), zoom_step(25, false)], [500, 25]);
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
