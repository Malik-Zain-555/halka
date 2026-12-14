//! Decides which background tabs to suspend or unload, and works out how much memory each tab uses.
//! Times are measured from any fixed start; sizes are in bytes.

use crate::tabs::TabId;
use std::time::Duration;

/// How a tab that has a page is being kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parking {
    /// Running normally.
    Live,
    /// Waiting for the page to answer before it is suspended.
    Asking,
    /// Scripts stopped; Windows may take its memory.
    Suspended,
    /// Scripts running, caches trimmed. For tabs that must keep working.
    Reduced,
}

/// A tab that has a page but isn't on screen.
#[derive(Clone, Copy, Debug)]
pub struct Hidden {
    pub id: TabId,
    pub parking: Parking,
    pub hidden_for: Duration,
    pub loading: bool,
    /// Playing sound, in a call, downloading, or connected to a pop-up: it has to keep running.
    pub busy: bool,
    /// Pinned, or holds typed text: may be suspended, but never unloaded automatically.
    pub keep: bool,
    /// Memory used by this tab alone, when that can be known.
    pub bytes: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Machine {
    pub total: u64,
    pub available: u64,
    pub commit_limit: u64,
    pub commit_free: u64,
    /// Committed by the browser and all its engine processes.
    pub browser: u64,
    /// Windows itself says memory is low.
    pub low_signal: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Suspend(TabId),
    Reduce(TabId),
    Unload(TabId),
}

/// Lets someone flick between two tabs without the first one being touched.
const REDUCE_AFTER: Duration = Duration::from_secs(2);
/// While memory is free, background tabs go on working: chats receive messages, replies finish.
const SUSPEND_AFTER: Duration = Duration::from_secs(5 * 60);
const SUSPEND_AFTER_TIGHT: Duration = Duration::from_secs(30);
/// Tabs nobody has looked at for this long are unloaded even when memory is free, except the newest few.
const STALE_AFTER: Duration = Duration::from_secs(30 * 60);
const KEEP_SUSPENDED: usize = 8;
const LOAD_PATIENCE: Duration = Duration::from_secs(30);
/// Freed memory takes a while to show up, so wait before judging the effect.
const SETTLE: Duration = Duration::from_secs(5);
const SETTLE_URGENT: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Governor {
    tight: bool,
    wait_until: Duration,
}

impl Governor {
    pub fn is_tight(&self) -> bool {
        self.tight
    }

    pub fn decide(&mut self, now: Duration, m: &Machine, hidden: &[Hidden]) -> Vec<Action> {
        self.tight = self.judge(m);
        let mut out: Vec<Action> = hidden.iter().filter_map(|h| park(h, self.tight)).collect();

        let mut idle: Vec<&Hidden> =
            hidden.iter().filter(|h| h.parking == Parking::Suspended && !h.busy && !h.keep).collect();
        idle.sort_by_key(|h| h.hidden_for);
        let stale = idle.iter().skip(KEEP_SUSPENDED).filter(|h| h.hidden_for >= STALE_AFTER);
        out.extend(stale.map(|h| Action::Unload(h.id)));

        // One at a time when memory is short, the largest first, checking again in between.
        if self.tight
            && now >= self.wait_until
            && let Some(h) = idle.iter().max_by_key(|h| (h.bytes, h.hidden_for))
            && !out.contains(&Action::Unload(h.id))
        {
            out.push(Action::Unload(h.id));
            self.wait_until = now + if m.low_signal { SETTLE_URGENT } else { SETTLE };
        }
        out
    }

    /// Two different thresholds, so one tab more or less doesn't flip the answer back and forth.
    fn judge(&self, m: &Machine) -> bool {
        if m.total == 0 {
            return false;
        }
        let reserve = m.total / 10;
        let ceiling = m.total / 5;
        let commit_reserve = m.commit_limit / 20;
        let (reserve, ceiling, commit_reserve) = if self.tight {
            (reserve + reserve / 4, ceiling - ceiling / 10, commit_reserve + commit_reserve / 4)
        } else {
            (reserve, ceiling, commit_reserve)
        };
        m.low_signal || m.available < reserve || m.commit_free < commit_reserve || m.browser > ceiling
    }
}

/// First trim its caches, which it doesn't notice. Stop its scripts only much later, or when memory is short.
fn park(h: &Hidden, tight: bool) -> Option<Action> {
    if h.loading && h.hidden_for < LOAD_PATIENCE {
        return None;
    }
    let suspend_after = if tight { SUSPEND_AFTER_TIGHT } else { SUSPEND_AFTER };
    match h.parking {
        Parking::Live | Parking::Reduced if !h.busy && h.hidden_for >= suspend_after => Some(Action::Suspend(h.id)),
        Parking::Live if h.hidden_for >= REDUCE_AFTER => Some(Action::Reduce(h.id)),
        _ => None,
    }
}

/// One engine process, and the tabs with content in it. Helper processes have none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Process {
    /// Physical memory only this process uses: the number Task Manager shows.
    pub physical: u64,
    pub committed: u64,
    pub tabs: Vec<TabId>,
}

/// Several tabs of one site can share a process, so an exact figure per tab doesn't always exist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Usage {
    Alone(u64),
    /// The total for this tab and the ones it shares processes with.
    Shared(u64),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub processes: Vec<Process>,
}

impl Report {
    pub fn physical(&self) -> u64 {
        self.processes.iter().map(|p| p.physical).sum()
    }
    pub fn committed(&self) -> u64 {
        self.processes.iter().map(|p| p.committed).sum()
    }
    pub fn tab(&self, id: TabId) -> Option<Usage> {
        self.measure(id, |p| p.physical)
    }
    /// Committed memory that unloading this tab would give back.
    pub fn freed_by(&self, id: TabId) -> Option<u64> {
        match self.measure(id, |p| p.committed) {
            Some(Usage::Alone(b)) => Some(b),
            _ => None,
        }
    }
    fn measure(&self, id: TabId, size: impl Fn(&Process) -> u64) -> Option<Usage> {
        let mine: Vec<&Process> = self.processes.iter().filter(|p| p.tabs.contains(&id)).collect();
        if mine.is_empty() {
            return None;
        }
        let total = mine.iter().map(|p| size(p)).sum();
        Some(if mine.iter().all(|p| p.tabs.iter().all(|t| *t == id)) { Usage::Alone(total) } else { Usage::Shared(total) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;
    const ROOMY: Machine =
        Machine { total: 8 * GB, available: 4 * GB, commit_limit: 16 * GB, commit_free: 8 * GB, browser: GB / 2, low_signal: false };
    const SHORT: Machine = Machine { available: GB / 2, ..ROOMY };

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }
    fn tab(id: u64, parking: Parking, hidden: u64) -> Hidden {
        Hidden { id: TabId(id), parking, hidden_for: secs(hidden), loading: false, busy: false, keep: false, bytes: None }
    }
    fn decide(m: &Machine, hidden: &[Hidden]) -> Vec<Action> {
        Governor::default().decide(secs(100), m, hidden)
    }

    const ID: TabId = TabId(1);

    #[test]
    fn background_tabs_keep_working_while_memory_is_free() {
        assert_eq!(decide(&ROOMY, &[tab(1, Parking::Live, 1)]), []);
        assert_eq!(decide(&ROOMY, &[tab(1, Parking::Live, 2)]), [Action::Reduce(ID)]);
        assert_eq!(decide(&ROOMY, &[tab(1, Parking::Reduced, 299)]), []);
        assert_eq!(decide(&ROOMY, &[tab(1, Parking::Reduced, 300)]), [Action::Suspend(ID)]);
        assert_eq!(decide(&ROOMY, &[tab(1, Parking::Asking, 900)]), []);
    }

    #[test]
    fn short_memory_suspends_sooner() {
        assert_eq!(decide(&SHORT, &[tab(1, Parking::Reduced, 29)]), []);
        assert_eq!(decide(&SHORT, &[tab(1, Parking::Reduced, 30)]), [Action::Suspend(ID)]);
    }

    #[test]
    fn busy_tabs_keep_running_until_they_are_done() {
        let busy = |p| Hidden { busy: true, ..tab(1, p, 3600) };
        assert_eq!(decide(&SHORT, &[busy(Parking::Live)]), [Action::Reduce(ID)]);
        assert_eq!(decide(&SHORT, &[busy(Parking::Reduced)]), []);
    }

    #[test]
    fn a_loading_tab_gets_time_to_finish() {
        let loading = |s| Hidden { loading: true, ..tab(1, Parking::Live, s) };
        assert_eq!(decide(&ROOMY, &[loading(10)]), []);
        assert_eq!(decide(&ROOMY, &[loading(30)]), [Action::Reduce(ID)]);
    }

    #[test]
    fn with_free_memory_only_stale_tabs_beyond_the_newest_few_are_unloaded() {
        let fresh: Vec<Hidden> = (1..=12).map(|i| tab(i, Parking::Suspended, 400 + i)).collect();
        assert_eq!(decide(&ROOMY, &fresh), []);
        let old: Vec<Hidden> = (1..=10).map(|i| tab(i, Parking::Suspended, 1800 + i)).collect();
        assert_eq!(decide(&ROOMY, &old), [Action::Unload(TabId(9)), Action::Unload(TabId(10))]);
    }

    #[test]
    fn protected_tabs_are_never_unloaded() {
        let tabs: Vec<Hidden> = (1..=12).map(|i| Hidden { keep: true, ..tab(i, Parking::Suspended, 9000) }).collect();
        assert_eq!(decide(&Machine { low_signal: true, ..SHORT }, &tabs), []);
    }

    #[test]
    fn short_memory_unloads_the_largest_one_at_a_time() {
        let mut tabs = [tab(1, Parking::Suspended, 60), tab(2, Parking::Suspended, 90)];
        tabs[0].bytes = Some(300);
        tabs[1].bytes = Some(100);
        let mut g = Governor::default();
        assert_eq!(g.decide(secs(100), &SHORT, &tabs), [Action::Unload(ID)]);
        assert_eq!(g.decide(secs(102), &SHORT, &tabs[1..]), [], "waits to see the effect");
        assert_eq!(g.decide(secs(105), &SHORT, &tabs[1..]), [Action::Unload(TabId(2))]);
    }

    #[test]
    fn each_limit_counts_and_recovery_needs_a_margin() {
        for m in [
            SHORT,
            Machine { commit_free: GB / 2, ..ROOMY },
            Machine { browser: 2 * GB, ..ROOMY },
            Machine { low_signal: true, ..ROOMY },
        ] {
            let mut g = Governor::default();
            g.decide(secs(0), &m, &[]);
            assert!(g.is_tight(), "{m:?}");
        }
        let edge = Machine { available: 8 * GB / 10 + 1000, ..ROOMY };
        let mut g = Governor::default();
        g.decide(secs(0), &edge, &[]);
        assert!(!g.is_tight());
        g.decide(secs(1), &SHORT, &[]);
        g.decide(secs(2), &edge, &[]);
        assert!(g.is_tight(), "barely above the limit is not recovered");
        g.decide(secs(3), &ROOMY, &[]);
        assert!(!g.is_tight());
        g.decide(secs(4), &Machine::default(), &[]);
        assert!(!g.is_tight(), "unknown memory must not unload anything");
    }

    #[test]
    fn memory_is_attributed_honestly() {
        let p = |physical, tabs: &[u64]| Process { physical, committed: physical * 2, tabs: tabs.iter().map(|t| TabId(*t)).collect() };
        let r = Report { processes: vec![p(50, &[]), p(100, &[1]), p(10, &[1, 1]), p(200, &[2, 3])] };
        assert_eq!(r.physical(), 360);
        assert_eq!(r.tab(TabId(1)), Some(Usage::Alone(110)));
        assert_eq!(r.freed_by(TabId(1)), Some(220));
        assert_eq!(r.tab(TabId(2)), Some(Usage::Shared(200)));
        assert_eq!(r.freed_by(TabId(2)), None);
        assert_eq!(r.tab(TabId(9)), None);
    }
}
