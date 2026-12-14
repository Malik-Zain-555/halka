//! EXPERIMENT, not for everyday use: four ways to block ads, chosen with `BROWSER_BLOCK`.
//!
//! off | strict (the engine's own tracking prevention) | hook (every request is shown to us, none blocked)
//! | adblock (the same, decided by Brave's library) | rules (a rule list the engine applies by itself)

use adblock::{
    Engine,
    lists::{FilterSet, ParseOptions},
    request::Request,
};
use std::{cell::RefCell, io::Write, time::Instant};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::core::{BOOL, HSTRING, Interface, Result, w};

pub fn mode() -> String {
    std::env::var("BROWSER_BLOCK").unwrap_or_default()
}

#[derive(Default)]
struct State {
    engine: Option<Engine>,
    asked: u64,
    blocked: u64,
    micros: f64,
}

thread_local!(static STATE: RefCell<State> = RefCell::default());

fn log(text: &str) {
    if let Some(path) = std::env::var_os("BROWSER_BLOCK_LOG")
        && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path)
    {
        let _ = writeln!(f, "{text}");
    }
}

/// Totals so far, written after each page load.
pub fn report() {
    STATE.with_borrow(|s| {
        if s.asked > 0 {
            log(&format!("asked {} blocked {} ms {:.1}", s.asked, s.blocked, s.micros / 1000.0));
        }
    });
}

/// Loads the lists named in `BROWSER_BLOCK_LISTS` (separated by `;`), or a prepared file next to them.
fn load() {
    let start = Instant::now();
    let lists = std::env::var("BROWSER_BLOCK_LISTS").unwrap_or_default();
    let prepared = format!("{}.dat", lists.split(';').next().unwrap_or_default());
    let mut engine = Engine::new_with_filter_set(FilterSet::new(false));
    let ready = std::fs::read(&prepared).is_ok_and(|bytes| engine.deserialize(&bytes).is_ok());
    if !ready {
        let mut set = FilterSet::new(false);
        for path in lists.split(';') {
            set.add_filter_list(std::fs::read_to_string(path).unwrap_or_default(), ParseOptions::default());
        }
        engine = Engine::new_with_filter_set(set);
        let _ = std::fs::write(&prepared, engine.serialize());
    }
    log(&format!("loaded prepared={ready} in {:.0} ms", start.elapsed().as_secs_f64() * 1000.0));
    STATE.with_borrow_mut(|s| s.engine = Some(engine));
}

fn kind(context: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    match context {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "sub_frame",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "xmlhttprequest",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
        _ => "other",
    }
}

pub unsafe fn attach(page: &ICoreWebView2) -> Result<()> {
    let mode = mode();
    unsafe {
        let profile = page.cast::<ICoreWebView2_13>()?.Profile()?;
        match mode.as_str() {
            "strict" => profile
                .cast::<ICoreWebView2Profile3>()?
                .SetPreferredTrackingPreventionLevel(COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT)?,
            "rules" => {
                let folder = HSTRING::from(std::env::var("BROWSER_BLOCK_RULES").unwrap_or_default());
                let start = Instant::now();
                let done = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |result, _| {
                    log(&format!("rules {:?} in {:.0} ms", result.map_err(|e| e.message()), start.elapsed().as_secs_f64() * 1000.0));
                    Ok(())
                }));
                profile.cast::<ICoreWebView2Profile7>()?.AddBrowserExtension(&folder, &done)?;
            }
            "hook" | "adblock" => {
                let deciding = mode == "adblock";
                if deciding && STATE.with_borrow(|s| s.engine.is_none()) {
                    load();
                }
                let environment = page.cast::<ICoreWebView2_2>()?.Environment()?;
                let everything = COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL;
                page.cast::<ICoreWebView2_22>()?.AddWebResourceRequestedFilterWithRequestSourceKinds(
                    w!("*"),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    everything,
                )?;
                let handler = WebResourceRequestedEventHandler::create(Box::new(move |page, args| {
                    let (Some(page), Some(args)) = (page, args) else { return Ok(()) };
                    let start = Instant::now();
                    let url = super::read(|out| args.Request()?.Uri(out))?;
                    let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                    args.ResourceContext(&mut context)?;
                    let source = super::read(|out| page.Source(out))?;
                    // The page itself is never blocked.
                    let own = context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT && url == source;
                    let block = deciding
                        && !own
                        && STATE.with_borrow(|s| {
                            let request = Request::new(&url, &source, kind(context), "GET");
                            s.engine.as_ref().zip(request.ok()).is_some_and(|(e, r)| e.check_network_request(&r).should_block())
                        });
                    if block {
                        args.SetResponse(&environment.CreateWebResourceResponse(None, 403, w!("Blocked"), w!(""))?)?;
                    }
                    STATE.with_borrow_mut(|s| {
                        s.asked += 1;
                        s.blocked += block as u64;
                        s.micros += start.elapsed().as_secs_f64() * 1e6;
                    });
                    Ok(())
                }));
                let mut token = 0i64;
                page.add_WebResourceRequested(&handler, &mut token)?;
                let _ = BOOL(0);
            }
            _ => {}
        }
    }
    Ok(())
}
