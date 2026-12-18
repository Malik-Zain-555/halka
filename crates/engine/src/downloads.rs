//! How far all downloads are. The engine shows the list itself; this is for the button, and for not closing too early.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::Result;

thread_local!(static FOLLOWED: RefCell<Vec<Followed>> = const { RefCell::new(Vec::new()) });

/// After its connection broke, a download that hasn't moved for this long was given up or goes on unseen.
const PATIENCE: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Downloads {
    pub running: u32,
    /// Of all that are running together, if every one of them has a known size.
    pub percent: Option<u32>,
    /// Completely here, but the engine asks whether to keep them.
    pub waiting: u32,
}

/// One download, as the engine knows it. Does its duty once, whoever calls first.
pub(crate) struct Followed {
    operation: ICoreWebView2DownloadOperation,
    uri: String,
    ended: Rc<dyn Fn()>,
    /// Bytes received when last looked at, and since when that hasn't changed.
    seen: Cell<(i64, Instant)>,
    /// The ones it took the place of. Letting go of them stops the engine from updating this one.
    before: Vec<ICoreWebView2DownloadOperation>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Progress {
    state: COREWEBVIEW2_DOWNLOAD_STATE,
    why: COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON,
    resumable: bool,
    received: i64,
    total: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Running,
    Waiting,
    Over,
}

impl Progress {
    fn broke(&self) -> bool {
        self.why != COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE
    }

    /// `still`: how long nothing has arrived.
    fn stage(&self, still: Duration) -> Stage {
        if self.state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
            return Stage::Over;
        }
        if self.state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
            let paused = self.why == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED && self.resumable;
            return if paused { Stage::Running } else { Stage::Over };
        }
        if self.total > 0 && self.received == self.total {
            Stage::Waiting
        } else if self.broke() && still > PATIENCE {
            Stage::Over
        } else {
            Stage::Running
        }
    }
}

/// A download goes on when its tab is closed, so they are kept here and not with the page.
///
/// When a connection breaks, the engine tries again with a new operation and leaves the old one "in progress" for good.
/// So a new one that begins broken takes the place of an old broken one for the same address.
pub(crate) fn follow(operation: &ICoreWebView2DownloadOperation, uri: String, ended: Rc<dyn Fn()>) {
    let again = read(operation).is_ok_and(|p| p.broke());
    let ended_before = FOLLOWED.with(|f| {
        let mut all = f.borrow_mut();
        let old = again.then(|| all.iter().position(|o| o.uri == uri && read(&o.operation).is_ok_and(|p| p.broke()))).flatten();
        let (before, ended_before) = old.map(|i| all.remove(i)).map_or((Vec::new(), None), |mut old| {
            old.before.push(old.operation);
            (old.before, Some(old.ended))
        });
        all.push(Followed { operation: operation.clone(), uri, ended, seen: Cell::new((0, Instant::now())), before });
        ended_before
    });
    if let Some(ended) = ended_before {
        ended();
    }
}

/// Looks at the downloads that haven't ended and forgets the rest.
pub fn downloads() -> Downloads {
    let (mut sizes, mut waiting, mut over) = (Vec::new(), 0, Vec::new());
    FOLLOWED.with(|f| {
        f.borrow_mut().retain(|d| {
            let stage = read(&d.operation).map_or(Stage::Over, |p| {
                if d.seen.get().0 != p.received {
                    d.seen.set((p.received, Instant::now()));
                }
                let stage = p.stage(d.seen.get().1.elapsed());
                match stage {
                    Stage::Running => sizes.push((p.received, p.total)),
                    Stage::Waiting => waiting += 1,
                    Stage::Over => {}
                }
                stage
            });
            if stage == Stage::Over {
                over.push(d.ended.clone());
            }
            stage != Stage::Over
        })
    });
    over.iter().for_each(|ended| ended());
    Downloads { running: sizes.len() as u32, percent: percent(&sizes), waiting }
}

fn read(o: &ICoreWebView2DownloadOperation) -> Result<Progress> {
    let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
    let mut why = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
    let (mut received, mut total) = (0, 0);
    let mut resumable = windows::core::BOOL(0);
    unsafe {
        o.State(&mut state)?;
        o.InterruptReason(&mut why)?;
        o.CanResume(&mut resumable)?;
        o.BytesReceived(&mut received)?;
        o.TotalBytesToReceive(&mut total)?;
    }
    Ok(Progress { state, why, resumable: resumable.as_bool(), received, total })
}

fn percent(sizes: &[(i64, i64)]) -> Option<u32> {
    let total: i64 = sizes.iter().map(|s| s.1).sum();
    if total <= 0 || sizes.iter().any(|s| s.1 <= 0) {
        return None;
    }
    let received: i64 = sizes.iter().map(|s| s.0).sum();
    Some((received as f64 / total as f64 * 100.0).clamp(0.0, 100.0) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_covers_all_downloads_or_is_unknown() {
        assert_eq!(percent(&[(50, 100), (0, 100)]), Some(25));
        assert_eq!(percent(&[(50, 100), (10, -1)]), None);
        assert_eq!(percent(&[]), None);
        assert_eq!(percent(&[(300, 100)]), Some(100));
    }

    #[test]
    fn only_what_is_still_coming_counts_as_running() {
        let (now, long) = (Duration::ZERO, PATIENCE * 2);
        let going = Progress {
            state: COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS,
            why: COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE,
            resumable: false,
            received: 50,
            total: 100,
        };
        // A slow server is still a download.
        assert_eq!(going.stage(long), Stage::Running);
        assert_eq!(Progress { total: 0, received: 0, ..going }.stage(now), Stage::Running);
        // "isn't commonly downloaded": the file is here, the question isn't answered.
        assert_eq!(Progress { received: 100, ..going }.stage(now), Stage::Waiting);
        // The connection broke: tried again soon, or left behind.
        let broken = Progress { why: COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_SERVER_CONTENT_LENGTH_MISMATCH, ..going };
        assert_eq!(broken.stage(now), Stage::Running);
        assert_eq!(broken.stage(long), Stage::Over);

        let ended = |why, resumable| Progress { state: COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED, why, resumable, ..going }.stage(long);
        assert_eq!(ended(COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED, true), Stage::Running);
        assert_eq!(ended(COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED, false), Stage::Over);
        assert_eq!(Progress { state: COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED, ..going }.stage(now), Stage::Over);
    }
}
