//! The built-in ad blocking: keeps the public lists up to date, turns them into rules for the engine on a thread of
//! its own, and puts the result in place through any open page.

use super::{App, Background};
use browser_core::adblock::{self, LISTS};
use browser_engine::EngineEvent;
use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// The lists change every few days.
const FRESH_FOR: Duration = Duration::from_secs(4 * 24 * 60 * 60);
const MAX_LIST: usize = 30 * 1024 * 1024;
/// Names the folder of rules now in place.
const IN_PLACE: &str = "in-place.txt";

/// The result of preparing the rules on the thread.
pub struct Prepared {
    pub folder: Result<PathBuf, String>,
}

#[derive(Default)]
pub struct Blocker {
    /// What to do once a page exists to do it through.
    wanted: Option<Want>,
    /// Another preparation was asked for while one was running.
    again: bool,
    preparing: bool,
    /// Reload this tab once the new rules are in place, so a choice made for its site shows.
    reload: Option<browser_core::tabs::TabId>,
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

    /// Brings the blocker in line with the settings: prepares rules (on a thread) or removes them.
    pub(super) fn update_blocker(&mut self) {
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
            let folder = prepare(&dir, &allowed);
            courier.deliver(Background::Blocker(Prepared { folder }));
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
        // Without lists there is nothing to block with; pages work as before.
        if let Ok(folder) = prepared.folder
            && self.settings.block_ads
        {
            self.blocker.wanted = Some(Want::Install(folder));
            self.apply_blocker();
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

    pub(super) fn reload_when_blocker_set(&mut self, id: browser_core::tabs::TabId) {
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
fn prepare(dir: &Path, allowed: &[String]) -> Result<PathBuf, String> {
    let lists_dir = dir.join("lists");
    std::fs::create_dir_all(&lists_dir).map_err(|e| e.to_string())?;
    let mut texts = Vec::new();
    for (name, url) in LISTS {
        let path = lists_dir.join(name);
        let age = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
        if age.is_none_or(|a| a > FRESH_FOR)
            && let Ok(body) = browser_net::get(url, MAX_LIST)
            // Not a login page from a hotel's network, for example.
            && body.starts_with(b"[Adblock")
        {
            let part = lists_dir.join(format!("{name}.part"));
            let _ = std::fs::write(&part, &body).and_then(|()| std::fs::rename(&part, &path));
        }
        if let Ok(text) = std::fs::read_to_string(&path) {
            texts.push(text);
        }
    }
    if texts.is_empty() {
        return Err("the ad-blocking lists couldn't be downloaded".into());
    }
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    let made = adblock::convert(&refs, allowed);
    let hash = [&made.manifest, &made.rules, &made.css].iter().fold(0xcbf29ce484222325u64, |h, part| {
        part.bytes().fold(h, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
    });
    let folder = dir.join(format!("rules-{hash:016x}"));
    if !folder.join("manifest.json").exists() {
        let part = dir.join(format!("rules-{hash:016x}.part"));
        let _ = std::fs::remove_dir_all(&part);
        std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
        for (file, text) in [("rules.json", &made.rules), ("hide.css", &made.css), ("manifest.json", &made.manifest)] {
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
    Ok(folder)
}
