//! The bar above a page: questions and remarks about it, one at a time.

use super::App;
use browser_core::{sites::site_of, tabs::TabId};
use browser_ui::Ask;
use std::time::{Duration, Instant};

/// How long after a page has loaded to look for a message against ad blocking. Pages take a while to make up their mind.
const LOOK_AFTER: [Duration; 3] = [Duration::from_secs(2), Duration::from_secs(6), Duration::from_secs(14)];

pub struct Waiting {
    id: u64,
    tab: TabId,
    what: What,
}

enum What {
    /// The page objects to ad blocking.
    Ads { host: String },
}

impl App {
    /// What to show for the tab on screen.
    pub(super) fn ask(&self) -> Option<Ask> {
        let active = self.tabs.active_id()?;
        let waiting = self.asks.iter().find(|a| a.tab == active)?;
        let (text, buttons) = match &waiting.what {
            What::Ads { host } => (
                format!("{host} says it won\u{2019}t work with ad blocking. Allowing ads here also allows its pop-ups, which can be misleading."),
                vec!["Allow ads on this site".to_owned()],
            ),
        };
        Some(Ask { id: waiting.id, text, buttons })
    }

    fn add_ask(&mut self, tab: TabId, what: What) {
        self.next_ask += 1;
        self.asks.push(Waiting { id: self.next_ask, tab, what });
    }

    pub(super) fn answered(&mut self, id: u64, button: Option<usize>) {
        let Some(at) = self.asks.iter().position(|a| a.id == id) else { return };
        let Waiting { tab, what, .. } = self.asks.remove(at);
        match what {
            What::Ads { host } => match button {
                Some(_) if self.tabs.active_id() == Some(tab) => self.choose_for_site(|c| c.block_ads = Some(false)),
                Some(_) => {}
                // Not asked again until the browser is restarted.
                None => {
                    self.ads_stay_blocked.insert(host);
                }
            },
        }
    }

    /// The page in this tab is being replaced or closed, so nothing about it needs an answer any more.
    pub(super) fn forget_asks(&mut self, tab: TabId) {
        self.asks.retain(|a| a.tab != tab);
    }

    // ---- Pages that object to ad blocking ----

    pub(super) fn look_for_objections(&mut self, id: TabId) {
        if let Some(live) = self.live.get_mut(&id) {
            live.loaded_at = Some((Instant::now(), 0));
        }
    }

    /// The site of this tab's page, if it is worth asking about ads there.
    fn could_allow_ads(&self, id: TabId) -> Option<String> {
        let host = site_of(self.tabs.get(id)?.url())?;
        let ask = self.blocks_ads_on(&host) && !self.ads_stay_blocked.contains(&host) && !self.asks.iter().any(|a| a.tab == id);
        ask.then_some(host)
    }

    /// The tab on screen, if a look at its page is still to come.
    fn look_due(&self) -> Option<TabId> {
        let id = self.visible?;
        let (_, looks) = self.live.get(&id)?.loaded_at?;
        (looks < LOOK_AFTER.len() && self.could_allow_ads(id).is_some()).then_some(id)
    }

    pub(super) fn looks_waiting(&self) -> bool {
        self.look_due().is_some()
    }

    /// Looks only at the page on screen, a few times after it has loaded.
    pub(super) fn check_objections(&mut self, now: Instant) {
        let Some(id) = self.look_due() else { return };
        let sink = self.view_sink(id);
        if let Some(live) = self.live.get_mut(&id)
            && let Some((since, looks)) = &mut live.loaded_at
            && now - *since >= LOOK_AFTER[*looks]
            && let (Some(view), Some(sink)) = (&live.view, sink)
        {
            *looks += 1;
            view.ask_objects(sink);
        }
    }

    pub(super) fn page_objects(&mut self, id: TabId) {
        if let Some(host) = self.could_allow_ads(id) {
            self.add_ask(id, What::Ads { host });
        }
    }
}
