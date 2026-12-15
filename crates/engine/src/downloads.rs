//! How far all downloads are. The engine shows the list itself; this is for the button, and for not closing too early.

use std::cell::RefCell;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::Result;

thread_local!(static RUNNING: RefCell<Vec<ICoreWebView2DownloadOperation>> = const { RefCell::new(Vec::new()) });

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Downloads {
    pub running: u32,
    /// Of all that are running together, if every one of them has a known size.
    pub percent: Option<u32>,
}

/// A download goes on when its tab is closed, so they are kept here and not with the page.
pub(crate) fn follow(operation: &ICoreWebView2DownloadOperation) {
    RUNNING.with(|r| r.borrow_mut().push(operation.clone()));
}

/// Looks at the downloads that are still running and forgets the rest.
pub fn downloads() -> Downloads {
    let mut sizes = Vec::new();
    RUNNING.with(|r| {
        r.borrow_mut().retain(|o| {
            let Ok(Some(size)) = progress(o) else { return false };
            sizes.push(size);
            true
        })
    });
    Downloads { running: sizes.len() as u32, percent: percent(&sizes) }
}

/// Bytes received and expected. `None` once it has ended, well or not. A paused one counts as running.
fn progress(o: &ICoreWebView2DownloadOperation) -> Result<Option<(i64, i64)>> {
    let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
    let (mut received, mut total) = (0, 0);
    let mut resumable = windows::core::BOOL(0);
    unsafe {
        o.State(&mut state)?;
        if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
            return Ok(None);
        }
        if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
            let mut why = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
            o.InterruptReason(&mut why)?;
            o.CanResume(&mut resumable)?;
            if why != COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED || !resumable.as_bool() {
                return Ok(None);
            }
        }
        o.BytesReceived(&mut received)?;
        o.TotalBytesToReceive(&mut total)?;
    }
    Ok(Some((received, total)))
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
    #[test]
    fn progress_covers_all_downloads_or_is_unknown() {
        assert_eq!(super::percent(&[(50, 100), (0, 100)]), Some(25));
        assert_eq!(super::percent(&[(50, 100), (10, -1)]), None);
        assert_eq!(super::percent(&[]), None);
        assert_eq!(super::percent(&[(300, 100)]), Some(100));
    }
}
