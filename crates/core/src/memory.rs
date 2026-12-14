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

/// Suspended tabs kept when there is room, newest first.
const KEEP_SUSPENDED: usize = 2;
/// Lets someone flick between two tabs without the first one being stopped.
const SUSPEND_AFTER: Duration = Duration::from_secs(2);
const LOAD_PATIENCE: Duration = Duration::from_secs(30);
const UNLOAD_AFTER: Duration = Duration::from_secs(10);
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
        let mut out: Vec<Action> = hidden.iter().filter_map(park).collect();

        let mut idle: Vec<&Hidden> = hidden
            .iter()
            .filter(|h| h.parking == Parking::Suspended && !h.busy && !h.keep && h.hidden_for >= UNLOAD_AFTER)
            .collect();
        idle.sort_by_key(|h| h.hidden_for);
        let extra = idle.split_off(idle.len().min(KEEP_SUSPENDED));
        out.extend(extra.iter().map(|h| Action::Unload(h.id)));

        // One at a time when memory is short, the largest first, checking again in between.
        if self.tight && extra.is_empty() && now >= self.wait_until
            && let Some(h) = idle.iter().max_by_key(|h| (h.bytes, h.hidden_for)) {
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

fn park(h: &Hidden) -> Option<Action> {
    let settled = h.hidden_for >= if h.loading { LOAD_PATIENCE } else { SUSPEND_AFTER };
    match h.parking {
        _ if !settled => None,
        Parking::Live if h.busy => Some(Action::Reduce(h.id)),
        Parking::Live | Parking::Reduced if !h.busy => Some(Action::Suspend(h.id)),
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

    #[test]
    fn hidden_tabs_are_suspended_after_a_moment() {
        assert_eq!(decide(&ROOMY, &[tab(1, Parking::Live, 1)]), []);
        assert_eq!(decide(&ROOMY, &[tab(1, Parking::Live, 2)]), [Action::Suspend(TabId(1))]);
        assert_eq!(decide(&ROOMY, &[tab(1, Parking::Asking, 9)]), []);
    }

    #[test]
    fn busy_tabs_keep_running_until_they_are_done() {
        let busy = |p| Hidden { busy: true, ..tab(1, p, 60) };
        assert_eq!(decide(&SHORT, &[busy(Parking::Live)]), [Action::Reduce(TabId(1))]);
        assert_eq!(decide(&SHORT, &[busy(Parking::Reduced)]), []);
        assert_eq!(decide(&SHORT, &[tab(1, Parking::Reduced, 60)]), [Action::Suspend(TabId(1))]);
    }

    #[test]
    fn a_loading_tab_gets_time_to_finish() {
        let loading = |s| Hidden { loading: true, ..tab(1, Parking::Live, s) };
        assert_eq!(decide(&ROOMY, &[loading(10)]), []);
        assert_eq!(decide(&ROOMY, &[loading(30)]), [Action::Suspend(TabId(1))]);
    }

    #[test]
    fn only_the_two_newest_stay_suspended() {
        let tabs: Vec<Hidden> = (1..=4).map(|i| tab(i, Parking::Suspended, i * 20)).collect();
        assert_eq!(decide(&ROOMY, &tabs), [Action::Unload(TabId(3)), Action::Unload(TabId(4))]);
        assert_eq!(decide(&ROOMY, &tabs[..2]), []);
    }

    #[test]
    fn protected_tabs_are_never_unloaded_and_take_no_slot() {
        let mut tabs: Vec<Hidden> = (1..=5).map(|i| tab(i, Parking::Suspended, i * 20)).collect();
        for t in &mut tabs[..3] {
            t.keep = true;
        }
        assert_eq!(decide(&ROOMY, &tabs), []);
        let only_kept = decide(&Machine { low_signal: true, ..SHORT }, &tabs[..3]);
        assert_eq!(only_kept, []);
    }

    #[test]
    fn short_memory_unloads_the_largest_one_at_a_time() {
        let mut tabs = [tab(1, Parking::Suspended, 20), tab(2, Parking::Suspended, 40)];
        tabs[0].bytes = Some(300);
        tabs[1].bytes = Some(100);
        let mut g = Governor::default();
        assert_eq!(g.decide(secs(100), &SHORT, &tabs), [Action::Unload(TabId(1))]);
        assert_eq!(g.decide(secs(102), &SHORT, &tabs[1..]), [], "waits to see the effect");
        assert_eq!(g.decide(secs(105), &SHORT, &tabs[1..]), [Action::Unload(TabId(2))]);
    }

    #[test]
    fn just_left_tabs_survive_short_memory_briefly() {
        assert_eq!(decide(&SHORT, &[tab(1, Parking::Suspended, 9)]), []);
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
