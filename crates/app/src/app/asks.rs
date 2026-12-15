//! The bar above a page: questions and remarks about it, one at a time.

use super::App;
use browser_core::{
    sites::{Permission, short_name, site_of},
    tabs::TabId,
};
use browser_engine::PermissionRequest;
use browser_ui::Ask;
use std::time::{Duration, Instant};

/// How long after a page has loaded to look for a message against ad blocking. Pages take a while to make up their mind.
const LOOK_AFTER: [Duration; 3] = [Duration::from_secs(2), Duration::from_secs(6), Duration::from_secs(14)];

/// A page that keeps asking after this many times of "not now" is refused until the next start.
const PATIENCE: u32 = 2;
/// More questions than this from one page at a time are refused.
const MOST: usize = 6;

pub struct Waiting {
    id: u64,
    tab: TabId,
    what: What,
}

enum What {
    /// The page objects to ad blocking.
    Ads { host: String },
    /// Dropping the request refuses it, this time only.
    /// `inside`: it comes from another site's part of the page, so the answer counts only once.
    Permission { host: String, request: PermissionRequest, inside: bool },
}

impl App {
    /// What to show for the tab on screen.
    pub(super) fn ask(&self) -> Option<Ask> {
        let active = self.tabs.active_id()?;
        let here = || self.asks.iter().filter(|a| a.tab == active);
        let waiting = here().find(|a| matches!(a.what, What::Permission { .. })).or_else(|| here().next())?;
        let (text, buttons) = match &waiting.what {
            What::Ads { host } => (
                format!("{} says it won\u{2019}t work with ad blocking. Allowing ads here also allows its pop-ups, which can be misleading.", short_name(host)),
                vec!["Allow ads on this site".to_owned()],
            ),
            What::Permission { host, request, inside } => {
                let inside = if *inside { " (a part of this page)" } else { "" };
                (format!("{}{inside} wants to {}.", short_name(host), request.permission.wish()), vec!["Block".into(), "Allow".into()])
            }
        };
        Some(Ask { id: waiting.id, text, buttons, suggest: matches!(waiting.what, What::Ads { .. }) })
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
            What::Permission { host, request, inside } => {
                let p = request.permission;
                let Some(button) = button else {
                    *self.put_off.entry((host, p as u32)).or_default() += 1;
                    return;
                };
                let allow = button == 1;
                request.answer(allow, !inside);
                if inside {
                    return;
                }
                self.change_site(&host, |c| c.set_may(p, Some(allow)));
                // The same question may be waiting more than once, also in other tabs.
                let same = |a: &mut Waiting| {
                    matches!(&a.what, What::Permission { host: h, request: r, inside: false } if *h == host && r.permission == p)
                };
                for other in self.asks.extract_if(.., same) {
                    if let What::Permission { request, .. } = other.what {
                        request.answer(allow, true);
                    }
                }
            }
        }
    }

    /// The page in this tab is being replaced or closed, so nothing about it needs an answer any more.
    pub(super) fn forget_asks(&mut self, tab: TabId) {
        self.asks.retain(|a| a.tab != tab);
    }

    /// Whether the page on screen waits for an answer it can only get outside full screen.
    pub(super) fn needs_the_bar(&self) -> bool {
        self.asks.iter().any(|a| Some(a.tab) == self.tabs.active_id() && matches!(a.what, What::Permission { .. }))
    }

    pub(super) fn permission_wanted(&mut self, tab: TabId, request: PermissionRequest) {
        let Some(host) = site_of(&request.url) else { return };
        let p = request.permission;
        // What a site may do on its own pages it may not do, unasked, inside someone else's.
        let inside = self.tabs.get(tab).and_then(|t| site_of(t.address.page_url())).as_ref() != Some(&host);
        if let Some(may) = self.sites.get(&host).and_then(|c| c.may(p)).filter(|may| !inside || !may) {
            return request.answer(may, !inside);
        }
        let put_off = self.put_off.get(&(host.clone(), p as u32)).is_some_and(|n| *n >= PATIENCE);
        if !put_off && self.asks.iter().filter(|a| a.tab == tab).count() < MOST {
            self.add_ask(tab, What::Permission { host, request, inside });
        }
    }

    /// What the menu for a site shows: the usual permissions, and others once they were decided.
    pub(super) fn permissions_of(&self, host: &str) -> Vec<(Permission, Option<bool>)> {
        let choice = self.sites.get(host).copied().unwrap_or_default();
        let shown = Permission::ALL.into_iter().enumerate().filter(|(i, p)| *i < Permission::USUAL || *p == Permission::Popups || choice.may(*p).is_some());
        shown.map(|(_, p)| (p, choice.may(p))).collect()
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
