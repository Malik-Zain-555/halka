//! The built-in ad blocking: keeps the public lists up to date, turns them into rules for the engine on a thread of
//! its own, and puts the result in place through any open page.

use super::{App, Background};
use browser_core::{
    adblock::{self, EMPTY, LISTS, SiteRules, is_listed},
    sites::site_of,
    tabs::TabId,
};
use browser_engine::EngineEvent;
use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// The lists change every few days.
const FRESH_FOR: Duration = Duration::from_secs(4 * 24 * 60 * 60);
const MAX_LIST: usize = 30 * 1024 * 1024;
/// Names the folder of rules now in place.
const IN_PLACE: &str = "in-place.txt";
/// In the folder of rules: what to hide on particular sites.
const SITES: &str = "sites.txt";
/// And the servers no page needs to open in a tab.
const SERVERS: &str = "servers.bin";

/// The result of preparing the rules on the thread.
pub struct Prepared {
    pub made: Result<Made, String>,
}

pub struct Made {
    folder: PathBuf,
    days: u64,
    /// What to hide on particular sites, and where to find it in the open file.
    sites: Option<(File, SiteRules)>,
    servers: Option<File>,
}

/// For the settings window.
#[derive(Default)]
enum Status {
    #[default]
    Preparing,
    /// How many days old the oldest list is.
    Ready(u64),
    Failed(String),
}

#[derive(Default)]
pub struct Blocker {
    status: Status,
    /// What to do once a page exists to do it through.
    wanted: Option<Want>,
    /// Another preparation was asked for while one was running.
    again: bool,
    preparing: bool,
    /// Reload this tab once the new rules are in place, so a choice made for its site shows.
    reload: Option<TabId>,
    sites: Option<(File, SiteRules)>,
    servers: Option<File>,
}

enum Want {
    Install(PathBuf),
    Remove,
}

impl App {
    fn blocking_dir(&self) -> PathBuf {
        // The engine's folder is inside the profile; the lists go next to it.
        self.user_data.parent().map_or_else(|| self.user_data.join("Blocking"), |p| p.join("Blocking"))
    }

    pub(super) fn blocks_video_ads(&self) -> bool {
        self.blocks_ads_on("youtube.com")
    }

    /// Brings the blocker in line with the settings: prepares rules (on a thread) or removes them.
    pub(super) fn update_blocker(&mut self) {
        let video = self.blocks_video_ads();
        self.live.values().filter_map(|l| l.view.as_ref()).for_each(|v| v.set_video_ads_blocked(video));
        if !self.settings.block_ads {
            self.blocker.wanted = Some(Want::Remove);
            return self.apply_blocker();
        }
        if self.blocker.preparing {
            self.blocker.again = true;
            return;
        }
        self.blocker.preparing = true;
        let allowed: Vec<String> = self.sites.iter().filter(|(_, c)| c.block_ads == Some(false)).map(|(s, _)| s.clone()).collect();
        let (dir, courier) = (self.blocking_dir(), self.courier.clone());
        let started = std::thread::Builder::new().name("ad lists".into()).spawn(move || {
            let made = prepare(&dir, &allowed);
            courier.deliver(Background::Blocker(Prepared { made }));
        });
        if started.is_err() {
            self.blocker.preparing = false;
        }
    }

    pub(super) fn blocker_prepared(&mut self, prepared: Prepared) {
        self.blocker.preparing = false;
        if std::mem::take(&mut self.blocker.again) {
            return self.update_blocker();
        }
        self.blocker.status = match &prepared.made {
            Ok(made) => Status::Ready(made.days),
            Err(why) => Status::Failed(why.clone()),
        };
        // Without lists there is nothing to block with; pages work as before.
        if let Ok(made) = prepared.made
            && self.settings.block_ads
        {
            self.blocker.sites = made.sites;
            self.blocker.servers = made.servers;
            self.blocker.wanted = Some(Want::Install(made.folder));
            self.apply_blocker();
        }
    }

    /// How ad blocking is doing, in a line for the settings window.
    pub(super) fn blocking_status(&self) -> String {
        match &self.blocker.status {
            _ if !self.settings.block_ads => "Off".into(),
            Status::Preparing => "Getting the lists of ad servers. Pages opened until then still show ads.".into(),
            Status::Ready(0) => "Working, with today\u{2019}s lists of ad servers".into(),
            Status::Ready(1) => "Working, with yesterday\u{2019}s lists of ad servers".into(),
            Status::Ready(days) => format!("Working, with lists of ad servers from {days} days ago"),
            Status::Failed(why) => format!("Not working: {why}."),
        }
    }

    pub(super) fn retry_blocker(&mut self) {
        if self.settings.block_ads && matches!(self.blocker.status, Status::Failed(_)) {
            self.blocker.status = Status::Preparing;
            self.update_blocker();
        }
    }

    /// Through any open page: the engine applies the rules to all of them.
    pub(super) fn apply_blocker(&mut self) {
        let Some(view) = self.live.values().find_map(|l| l.view.as_ref()) else { return };
        let Some(want) = self.blocker.wanted.take() else { return };
        let in_place = std::fs::read_to_string(self.blocking_dir().join(IN_PLACE)).ok();
        match &want {
            Want::Install(folder) => {
                let name = folder.file_name().map(|n| n.to_string_lossy().into_owned());
                // Unchanged since the last time: keep what the engine has, if it still has it.
                view.set_blocker(Some(folder), name == in_place, self.engine_sink());
                self.blocker_now = name;
            }
            Want::Remove => {
                view.set_blocker(None, false, self.engine_sink());
                self.blocker_now = None;
            }
        }
    }

    pub(super) fn blocker_set(&mut self, done: Result<(), String>) {
        let file = self.blocking_dir().join(IN_PLACE);
        if done.is_ok() {
            let _ = match &self.blocker_now {
                Some(name) => std::fs::write(&file, name),
                None => std::fs::remove_file(&file),
            };
            if let Some(id) = self.blocker.reload.take() {
                self.reload(id, false);
            }
        }
        crate::trace::mark(&format!("blocker set: {done:?}"));
    }

    /// Hides what the lists name for this one site. Most sites have nothing listed and get nothing.
    pub(super) fn hide_on_site(&mut self, id: TabId) {
        let Some(site) = self.tabs.get(id).and_then(|t| site_of(t.address.page_url())) else { return };
        if !self.blocks_ads_on(&site) {
            return;
        }
        let Some((file, index)) = &mut self.blocker.sites else { return };
        let css = index.css(&site, &mut |at| {
            let mut line = String::new();
            file.seek(SeekFrom::Start(at as u64)).ok()?;
            BufReader::new(&mut *file).read_line(&mut line).ok()?;
            Some(line)
        });
        if !css.is_empty()
            && let Some(view) = self.view(id)
        {
            view.add_css(&css);
        }
    }

    /// Whether a page that blocks ads wants to open a known ad server in a tab.
    pub(super) fn is_ad_tab(&mut self, opener: TabId, url: &str) -> bool {
        let page = self.tabs.get(opener).and_then(|t| site_of(t.address.page_url()));
        let Some(site) = site_of(url).filter(|s| Some(s) != page.as_ref()) else { return false };
        if page.is_some_and(|p| !self.blocks_ads_on(&p)) || !self.blocks_ads_on(&site) {
            return false;
        }
        let Some(file) = &mut self.blocker.servers else { return false };
        let count = file.metadata().map_or(0, |m| m.len() / 8) as u32;
        is_listed(&site, count, &mut |i| {
            let mut one = [0; 8];
            file.seek(SeekFrom::Start(i as u64 * 8)).ok()?;
            file.read_exact(&mut one).ok()?;
            Some(u64::from_le_bytes(one))
        })
    }

    pub(super) fn reload_when_blocker_set(&mut self, id: TabId) {
        self.blocker.reload = Some(id);
    }

    pub(super) fn on_blocker_event(&mut self, e: EngineEvent) {
        if let EngineEvent::BlockerSet(done) = e {
            self.blocker_set(done);
        }
    }
}

/// Downloads lists that are missing or old, then writes the rules into a folder named after their contents.
/// A list that can't be downloaded is used as last saved.
fn prepare(dir: &Path, allowed: &[String]) -> Result<Made, String> {
    let lists_dir = dir.join("lists");
    std::fs::create_dir_all(&lists_dir).map_err(|e| e.to_string())?;
    let mut texts = Vec::new();
    let mut days = 0;
    let age = |path: &Path| std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
    for (name, url) in LISTS {
        let path = lists_dir.join(name);
        if age(&path).is_none_or(|a| a > FRESH_FOR)
            && let Ok(body) = browser_net::get(url, MAX_LIST)
            // Not a login page from a hotel's network, for example.
            && body.starts_with(b"[Adblock")
        {
            let part = lists_dir.join(format!("{name}.part"));
            let _ = std::fs::write(&part, &body).and_then(|()| std::fs::rename(&part, &path));
        }
        if let Ok(text) = std::fs::read_to_string(&path) {
            days = days.max(age(&path).map_or(0, |a| a.as_secs() / (24 * 60 * 60)));
            texts.push(text);
        }
    }
    if texts.is_empty() {
        return Err("the ad-blocking lists couldn't be downloaded".into());
    }
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    let made = adblock::convert(&refs, allowed);
    let parts = [&made.manifest, &made.rules, &made.css, &made.css_mostly, &made.sites].map(|p| p.as_bytes());
    let hash = parts.into_iter().chain([&made.servers[..]]).flatten().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ *b as u64).wrapping_mul(0x100000001b3)
    });
    let folder = dir.join(format!("rules-{hash:016x}"));
    if !folder.join("manifest.json").exists() {
        let part = dir.join(format!("rules-{hash:016x}.part"));
        let _ = std::fs::remove_dir_all(&part);
        std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
        let files = [
            ("rules.json", &*made.rules),
            ("hide.css", &made.css),
            ("hide-mostly.css", &made.css_mostly),
            (SITES, &made.sites),
            ("manifest.json", &made.manifest),
        ];
        std::fs::write(part.join(SERVERS), &made.servers).map_err(|e| e.to_string())?;
        for (file, text) in files.into_iter().chain(EMPTY) {
            std::fs::write(part.join(file), text).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&part, &folder).map_err(|e| e.to_string())?;
    }
    // Older folders, except the one the engine may still be using.
    let keep = std::fs::read_to_string(dir.join(IN_PLACE)).unwrap_or_default();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("rules-") && entry.path() != folder && name != keep {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    let sites = File::open(folder.join(SITES)).ok().map(|f| (f, SiteRules::index(&made.sites)));
    let servers = File::open(folder.join(SERVERS)).ok();
    Ok(Made { folder, days, sites, servers })
}
