//! Startup timings. Does nothing unless `BROWSER_TRACE` names a file.

use std::{io::Write, path::PathBuf, sync::OnceLock, time::Instant};

static TRACE: OnceLock<Option<(PathBuf, Instant)>> = OnceLock::new();

pub fn mark(what: &str) {
    let trace = TRACE.get_or_init(|| std::env::var_os("BROWSER_TRACE").map(|p| (p.into(), Instant::now())));
    if let Some((path, start)) = trace {
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{what} {ms:.1}");
        }
    }
}
