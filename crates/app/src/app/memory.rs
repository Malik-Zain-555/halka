//! Suspending, unloading and measuring tabs, and the resource monitor.

use super::{App, EngineState, Leaving, Live};
use crate::trace;
use browser_core::{
    memory::{Action, Hidden, Parking, Report, Usage},
    tabs::{Tab, TabId},
};
use browser_engine::{Snapshot, View, Why, machine};
use browser_ui::{MonitorRow, MonitorState};
use std::time::{Duration, Instant};

const MEASURE_EVERY: Duration = Duration::from_secs(5);
const MONITOR_EVERY: Duration = Duration::from_millis(1900);
/// How long a page may take to answer before it is treated as stuck.
const ANSWER_PATIENCE: Duration = Duration::from_secs(10);
/// How soon to ask again after the engine said a page is in use.
const REFUSED_FOR: Duration = Duration::from_secs(60);
const CHANGING_PATIENCE: Duration = Duration::from_secs(20 * 60);
/// Dying before this counts as a start-up crash.
const RUNNING_WELL_AFTER: Duration = Duration::from_secs(30);

impl App {
    pub(super) fn tick(&mut self) {
        let now = Instant::now();
        self.settle_visits();
        self.check_leaving(now);
        self.check_objections(now);
        if self.downloads.is_some_and(|d| d.running > 0) {
            self.follow_downloads();
        }
        if self.closing {
            return;
        }
        if !self.marked_well && now - self.started >= RUNNING_WELL_AFTER {
            self.marked_well = true;
            if let Some(store) = &self.store {
                store.running_well();
            }
        }
        let stuck: Vec<TabId> = self
            .live
            .iter()
            .filter(|(_, l)| l.parking == Parking::Asking && now - l.asked_at > ANSWER_PATIENCE)
            .map(|(id, _)| *id)
            .collect();
        for id in stuck {
            self.suspend_answer(id, false);
        }
        let every = if self.monitor_open { MONITOR_EVERY } else { MEASURE_EVERY };
        if self.measured_at.is_none_or(|t| now - t >= every) {
            self.measure();
        }
        self.govern();
    }

    /// The shortest time until something here needs doing. `None` lets the whole program sleep.
    pub(super) fn timer(&self) -> Option<u32> {
        let hidden = || self.live.iter().filter(|(id, _)| self.visible != Some(**id)).map(|(_, l)| l);
        if self.leaving.is_some() {
            Some(50)
        } else if self.visits_waiting() || self.looks_waiting() || self.downloads.is_some_and(|d| d.running > 0) || hidden().any(|l| matches!(l.parking, Parking::Live | Parking::Asking)) {
            Some(1000)
        } else if self.monitor_open {
            Some(2000)
        } else if hidden().next().is_some() || !self.marked_well {
            Some(5000)
        } else {
            None
        }
    }

    pub(super) fn measure(&mut self) {
        let EngineState::Ready(engine) = &self.engine else { return };
        let frames = self.live.iter().filter_map(|(id, l)| Some((*id, l.view.as_ref()?.frame_id()?))).collect();
        engine.measure(frames, self.engine_sink());
        self.measured_at = Some(Instant::now());
    }

    pub(super) fn measured(&mut self, report: Report) {
        self.report = report;
        self.govern();
    }

    fn govern(&mut self) {
        let now = Instant::now();
        let mut machine = machine();
        machine.browser = self.report.committed();
        let hidden: Vec<Hidden> = self.tabs.iter().filter_map(|t| self.hidden(t, now)).collect();
        for action in self.governor.decide(now - self.started, &machine, &hidden) {
            match action {
                Action::Suspend(id) => {
                    let sink = self.view_sink(id);
                    if let Some(live) = self.live.get_mut(&id)
                        && let Some(view) = &live.view
                        && let Some(sink) = sink
                    {
                        live.parking = Parking::Asking;
                        live.asked_at = now;
                        view.ask(Why::BeforeSuspending, sink);
                    }
                }
                Action::Reduce(id) => {
                    if let Some(live) = self.live.get_mut(&id)
                        && let Some(view) = &live.view
                    {
                        view.set_reduced(true);
                        live.parking = Parking::Reduced;
                    }
                }
                Action::Unload(id) => self.unload(id),
            }
        }
    }

    fn hidden(&self, tab: &Tab, now: Instant) -> Option<Hidden> {
        let live = self.live.get(&tab.id)?;
        live.view.as_ref()?;
        let active = self.tabs.active_id() == Some(tab.id);
        if active && !self.minimized {
            return None;
        }
        Some(Hidden {
            id: tab.id,
            parking: live.parking,
            hidden_for: now - live.hidden_since?,
            loading: tab.loading,
            busy: self.busy(tab, live, now).is_some(),
            keep: active || tab.pinned || tab.unsaved,
            bytes: self.report.freed_by(tab.id),
        })
    }

    /// Why this tab has to keep running, if it does.
    fn busy(&self, tab: &Tab, live: &Live, now: Instant) -> Option<&'static str> {
        if tab.awake || tab.pinned {
            Some("Kept running")
        } else if tab.audible {
            Some("Playing sound")
        } else if live.downloading {
            Some("Downloading")
        } else if self.is_linked(tab.id, live) {
            Some("Linked to a pop-up")
        } else if live.refused_at.is_some_and(|t| now - t < REFUSED_FOR) {
            Some("In use")
        } else {
            None
        }
    }

    /// A login pop-up and the page waiting for it talk to each other, so neither may stop.
    fn is_linked(&self, id: TabId, live: &Live) -> bool {
        let waits = |l: &Live| l.has_opener != Some(false);
        waits(live) || self.tabs.iter().any(|t| t.opener() == Some(id) && self.live.get(&t.id).is_some_and(waits))
    }

    /// Keeps "how long has it been hidden" right. Runs after the visible page is settled.
    pub(super) fn note_visibility(&mut self) {
        let now = Instant::now();
        for (id, live) in &mut self.live {
            if self.visible == Some(*id) {
                if live.parking == Parking::Reduced
                    && let Some(view) = &live.view
                {
                    view.set_reduced(false);
                }
                live.parking = Parking::Live;
                live.hidden_since = None;
                live.refused_at = None;
            } else {
                live.hidden_since.get_or_insert(now);
            }
        }
    }

    pub(super) fn snapshot(&mut self, id: TabId, s: Snapshot) {
        let Some(tab) = self.tabs.get_mut(id) else { return };
        if let Some(page) = s.page {
            tab.unsaved = page.unsaved;
            // Just after loading, a page is still at the top on its way to where it was.
            if s.why != Why::Save || page.scroll > 0 {
                tab.scroll = page.scroll;
            }
            if let Some(live) = self.live.get_mut(&id) {
                live.has_opener = Some(page.has_opener);
                live.page_color = page.color;
            }
        }
        if let Some(list) = s.history {
            tab.engine_history_listed(list);
        }
        match s.why {
            Why::Save => {
                if let Some(live) = self.live.get_mut(&id) {
                    live.saving = false;
                }
            }
            Why::BeforeClosing => self.left_answer(id),
            Why::BeforeSuspending if s.page.is_some_and(|p| p.in_call || (p.changing && !self.patience_over(id))) => {
                self.suspend_answer(id, false);
            }
            Why::BeforeSuspending => {
                let still_hidden = self.visible != Some(id);
                let sink = self.view_sink(id);
                if let Some(live) = self.live.get_mut(&id).filter(|l| still_hidden && l.parking == Parking::Asking)
                    && let Some(view) = &live.view
                    && let Some(sink) = sink
                {
                    view.set_reduced(false);
                    view.suspend(sink);
                }
            }
        }
    }

    /// A page that never stops changing, such as one with a ticking clock, can't stay awake for ever.
    fn patience_over(&self, id: TabId) -> bool {
        let hidden = self.live.get(&id).and_then(|l| l.hidden_since);
        hidden.is_some_and(|t| t.elapsed() > CHANGING_PATIENCE)
    }

    pub(super) fn suspend_answer(&mut self, id: TabId, accepted: bool) {
        // Shown again in the meantime: the engine has already woken it.
        let Some(live) = self.live.get_mut(&id).filter(|l| l.parking == Parking::Asking) else { return };
        trace::mark(&format!("suspend tab {} accepted {accepted}", id.0));
        if accepted {
            live.parking = Parking::Suspended;
        } else {
            live.parking = Parking::Reduced;
            live.refused_at = Some(Instant::now());
            live.view.iter().for_each(|v| v.set_reduced(true));
        }
    }

    /// Asks live pages for what's needed to restore them after a crash, one question at a time.
    pub(super) fn ask_pages(&mut self) {
        let due: Vec<TabId> = self.live.iter().filter(|(_, l)| l.save_wanted && !l.saving).map(|(id, _)| *id).collect();
        for id in due {
            let sink = self.view_sink(id);
            if let Some(live) = self.live.get_mut(&id)
                && let Some(view) = &live.view
                && let Some(sink) = sink
            {
                live.save_wanted = false;
                live.saving = true;
                view.ask(Why::Save, sink);
            }
        }
    }

    pub(super) fn unload(&mut self, id: TabId) {
        trace::mark(&format!("unload tab {} tight {}", id.0, self.governor.is_tight()));
        if let Some(tab) = self.tabs.get_mut(id) {
            tab.stopped();
        }
        self.drop_view(id);
    }

    // ---- Closing without losing typed text ----

    pub(super) fn leave(&mut self, what: Leaving) {
        if self.leaving.is_some() {
            self.leave_next.push_back(what);
            return;
        }
        let what = match what {
            // Decided only now, because the tab that was active may have just closed.
            Leaving::ActiveTab => match self.tabs.active_id() {
                Some(id) => Leaving::Tabs(vec![id]),
                None => return,
            },
            other => other,
        };
        let mut waiting = Vec::new();
        for id in self.affected(&what) {
            // A suspended page was asked just before it was suspended, and can't have changed since.
            let awake = self.live.get(&id).filter(|l| l.has_content && l.parking != Parking::Suspended);
            if let Some(view) = awake.and_then(|l| l.view.as_ref())
                && let Some(sink) = self.view_sink(id)
            {
                view.ask(Why::BeforeClosing, sink);
                waiting.push(id);
            }
        }
        // A page that is stuck must not be able to keep its tab open.
        self.leaving = Some((what, waiting, Instant::now() + Duration::from_millis(400)));
        self.check_leaving(Instant::now());
    }

    fn affected(&self, what: &Leaving) -> Vec<TabId> {
        match what {
            Leaving::Tabs(ids) => ids.clone(),
            Leaving::Unload(id) => vec![*id],
            Leaving::Window => self.tabs.iter().map(|t| t.id).collect(),
            Leaving::ActiveTab => Vec::new(),
        }
    }

    fn left_answer(&mut self, id: TabId) {
        if let Some((_, waiting, _)) = &mut self.leaving {
            waiting.retain(|w| *w != id);
        }
        self.check_leaving(Instant::now());
    }

    fn check_leaving(&mut self, now: Instant) {
        if !self.leaving.as_ref().is_some_and(|(_, waiting, deadline)| waiting.is_empty() || now >= *deadline) {
            return;
        }
        let Some((what, ..)) = self.leaving.take() else { return };
        let unsaved = |id: &TabId| self.tabs.get(*id).is_some_and(|t| t.unsaved);
        let lost = self.affected(&what).iter().filter(|id| unsaved(id)).count();
        // The last tab takes the window with it.
        let ends = matches!(what, Leaving::Window) || matches!(&what, Leaving::Tabs(ids) if ids.len() >= self.tabs.len());
        let (downloads, undecided) = if ends { let d = browser_engine::downloads(); (d.running, d.waiting) } else { (0, 0) };
        let question = match (lost, &what) {
            (0, _) if downloads == 1 => Some("A download is still running. Close the browser and stop it?".into()),
            (0, _) if downloads > 1 => Some(format!("{downloads} downloads are still running. Close the browser and stop them?")),
            (0, _) if undecided > 0 => Some("A finished download still asks whether to keep it. Close the browser and lose the file?".into()),
            (0, _) => None,
            (_, _) if downloads > 0 => Some("You have text you typed but haven't sent, and a download is still running. Close the browser and lose both?".into()),
            (_, Leaving::Unload(_)) => Some("This tab has text you typed but haven't sent. Unload it and lose the text?".into()),
            (1, Leaving::Window) => Some("One tab has text you typed but haven't sent. Your tabs will be back next time, but that text won't. Close anyway?".into()),
            (1, _) => Some("This tab has text you typed but haven't sent. Close it and lose the text?".into()),
            (n, _) => Some(format!("{n} tabs have text you typed but haven't sent. Close them and lose the text?")),
        };
        if question.is_none_or(|q: String| self.window.confirm(&q)) {
            match what {
                Leaving::Tabs(ids) => ids.into_iter().for_each(|id| self.close_tab(id)),
                Leaving::Unload(id) => self.unload(id),
                Leaving::Window => self.close_window(),
                Leaving::ActiveTab => {}
            }
        }
        if !self.closing
            && let Some(next) = self.leave_next.pop_front()
        {
            self.leave(next);
        }
    }

    // ---- Resource monitor ----

    pub(super) fn monitor(&self) -> Option<MonitorState> {
        if !self.monitor_open {
            return None;
        }
        let now = Instant::now();
        let m = machine();
        let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
        let tight = if self.governor.is_tight() { " Memory is short: background tabs are being unloaded." } else { "" };
        let rows = self.tabs.iter().map(|tab| {
            let live = self.live.get(&tab.id);
            let active = self.tabs.active_id() == Some(tab.id);
            let state = match live {
                None if tab.url().is_empty() => "Empty",
                None => "Unloaded",
                Some(_) if active => "Active",
                Some(l) if l.parking == Parking::Suspended => "Suspended",
                Some(l) => self.busy(tab, l, now).unwrap_or("Background"),
            };
            MonitorRow {
                id: tab.id,
                title: super::title(tab),
                state: state.into(),
                memory: match live.and_then(|_| self.report.tab(tab.id)) {
                    Some(Usage::Alone(b)) => megabytes(b),
                    Some(Usage::Shared(b)) => format!("{} shared", megabytes(b)),
                    None => String::new(),
                },
                can_unload: !active && live.is_some(),
            }
        });
        Some(MonitorState {
            summary: format!(
                "Halka: {} in {} processes.\nFree on this PC: {:.1} of {:.1} GB.{tight}",
                megabytes(self.report.physical()),
                self.report.processes.len(),
                gb(m.available),
                gb(m.total),
            ),
            rows: rows.collect(),
        })
    }
}

fn megabytes(b: u64) -> String {
    format!("{} MB", (b + (1 << 19)) >> 20)
}

impl Live {
    pub(super) fn new(number: u64, has_opener: Option<bool>, restore_scroll: Option<u32>) -> Live {
        Live {
            number,
            view: None::<View>,
            has_content: false,
            opener: None,
            parking: Parking::Live,
            hidden_since: None,
            asked_at: Instant::now(),
            refused_at: None,
            downloading: false,
            has_opener,
            restore_scroll,
            page_color: None,
            look: None,
            save_wanted: false,
            saving: false,
            loaded_at: None,
            zoom: 100,
            opened_at: None,
            by_script: false,
        }
    }
}
