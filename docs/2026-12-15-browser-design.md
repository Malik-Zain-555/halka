# Halka, a low-RAM Rust browser for Windows: architecture plan

## Context

You want a daily-use Windows browser that starts instantly, stays small with dozens of tabs open, runs every modern site including WebGL, and switches between top tabs and a sidebar with `Ctrl+B`.

I think the reason is that mainstream browsers are too heavy for a PC like yours: 7.7 GB RAM, about 0.8 GB free when I checked, Intel UHD graphics. This plan treats that machine as the reference device.

**Audience (your decision):** you first, the public later. Nobody else gets a build until the release gate, Milestone 7, is passed.

**Revision 2** includes the points that held up from an outside AI review: an adaptive memory budget, benchmarked suspend counts, crash recovery, a resource monitor, signed updates before release, and fairer benchmarks.

**Recommendation:** write the whole browser application in Rust, and use the Chromium engine already installed on Windows (WebView2) to render pages. Save RAM by keeping very few tabs alive.

## Read first: three limits

1. **"Pure Rust" and "zero compatibility issues" can't both hold.** The only serious Rust engine, Servo, isn't ready (see below). All our code will be Rust; the page engine will be Chromium (C++).
2. **Google sign-in may not work.** Microsoft's docs say Google has disabled its authentication in embedded webviews, including WebView2. Developer reports are mixed. If blocked, you could watch YouTube signed out, but not use Gmail or "Sign in with Google". I won't disguise the browser to get around the block. **Milestone 0 tests this before anything else is built.**
3. **A live tab costs what Chromium costs.** We can't shrink YouTube or a Three.js scene. We can control how many tabs are live, and our own overhead.

## Engine choice

| Option | For | Against | Verdict |
|---|---|---|---|
| **WebView2** (v158 installed) | Current Chromium; GPU, WebGL and codecs included; Microsoft ships security updates; nothing to bundle | Google sign-in risk; some Edge features missing (sync, extension UI) | **Use** |
| **CEF** (`cef` 158) | More control over the engine | Standard builds lack H.264/AAC, so many videos fail. Fixing that means building Chromium ourselves, with codec licensing. We'd also ship the engine and every security patch. No evidence it avoids the Google block | Reject |
| **Servo** 0.9 | Real Rust engine, improving fast | WebGL 2 reportedly still behind a flag; Google Docs needs experimental features; an independent February 2026 analysis had 72.5% of web-platform tests passing | Reject for now |

The engine sits behind one internal crate, so Servo could be reconsidered later.

## Stack

| Part | Choice | Why |
|---|---|---|
| Win32 bindings | `windows` **0.62** | Newest is 0.101, but `webview2-com` requires 0.62. One shared version avoids duplicate, incompatible types |
| Engine bindings | `webview2-com` 0.39.1 | Direct COM access to the suspend and memory APIs. `wry`/Tauri would hide controls we need |
| Browser UI | Win32 + Direct2D/DirectWrite, drawn only on change | No UI framework, and no second web page just to draw tabs. The address bar uses a native edit control, so IME and accessibility come built in |
| Page hosting | Windowed WebView2 | Windows handles input directly. Microsoft documents lower frame rates and broken DRM for its WPF composition control, so I'm avoiding that route |
| Concurrency | One UI thread + one database thread | No async runtime needed |
| Storage | `rusqlite`, bundled SQLite, small cache | Searches history on disk instead of holding it in RAM. SQLite is C, but it isn't a runtime |
| Build | MSVC, LTO, `panic=abort`, static CRT | Small single executable |

## Keeping multi-tab RAM low

All tabs share **one environment and one user data folder**, so they share one browser and one GPU process. Each tab is then in one of four states:

| State | When | Cost | Coming back |
|---|---|---|---|
| **Active** | On screen | Full | - |
| **Suspended** | Just left; the 0-2 most recent, set by Milestone 0 results and current memory | Scripts paused; Windows can reclaim its memory, but the process remains | Near instant |
| **Low-memory** | Hidden but must keep running (audio, call, download) | Reduced, scripts run | Instant |
| **Discarded** | Everything else | Engine view destroyed; we keep URL, title, icon, scroll position and URL history (target: under 5 KB) | Page reloads |

- **Adaptive budget:** every few seconds, compare free physical memory, system commit and the engine's total use.
  - *Ceiling:* 20% of RAM (about 1.5 GB here). This is a maximum, never an assumption.
  - *Reserve:* keep about 10% of RAM (0.8 GB here) free for other apps. Below that, discard the least recently used hidden tab, then check again. With 0.8 GB free, as today, only the active tab might stay live.
  - Windows' low-memory signal triggers this immediately. Separate start and stop thresholds prevent repeated discarding and reloading.
- **Never discarded automatically:** tabs playing audio, in a call, downloading, pinned, or with unsaved form input. If these alone exceed the budget, we show it in the resource monitor instead of losing your work.
- **Restored sessions start discarded.** Opening with 50 tabs loads only one page.
- **One method per tab:** suspend *or* low-memory, never both. Microsoft advises against mixing them.
- **We won't** disable site isolation, the sandbox or the GPU to improve the numbers.

**The trade-off:** returning to a discarded tab reloads it, and in-page state is lost. Back/forward still works from our saved URL list, but as fresh loads.

**What we restore:** URL, title, icon, back/forward list, scroll position, pinned/muted flags and last-active time. Scroll is applied after the page has loaded and grown tall enough, with a time limit. **What we don't:** a site's internal state, or form contents. Saving form text to disk could store private data, so we protect those tabs from discarding instead.

## Crash recovery

- **Browser crash or power loss:** tab changes are saved to SQLite within about a second. The next start restores the session with tabs discarded.
- **Crash loop:** after two quick crashes in a row, start without loading any page, so one bad site can't lock you out.
- **Page crash:** only the affected tabs show a "Reload" screen. If the whole engine process dies, we recreate it and reload the active tab.

## Resource monitor

A native panel (`Shift+Esc`) lists total browser memory, and each tab's state and memory, with discard buttons.

Tabs can share a Chromium process, so exact per-tab memory doesn't always exist. A tab with its own process gets a real figure; shared ones are grouped and labelled "shared". The total covers our process and every engine process. It samples only while open.

## Instant startup

1. Show the window with tabs and a usable address bar, before touching the engine.
2. Start the engine and read the session in parallel. Anything typed early is queued.
3. Load only the active tab. The new-tab page is native, so it needs no engine view.

No background preloading at login, because that would spend RAM while the browser is closed.

## Tab layouts and flicker

- One tab list feeds two layout functions (top and sidebar), so switching never touches pages or tab state.
- `Ctrl+B` or a button toggles the layout. The sidebar also collapses to icons.
- **Flicker control:** the sidebar animates *over* the page, then the page resizes **once**. Animating the page's size would force a full re-layout every frame.
- The page resizes in another process, so a strip may be exposed for a frame. We paint it in the page's background colour. I expect this to look clean, but no documented fix guarantees it, so Milestone 0 tests it.
- `Ctrl+B` is also **Bold** in Google Docs and other editors. As you specified, the browser takes it; it will be rebindable in settings.

## Version 1 scope

- **Tabs:** `Ctrl+T`, `Ctrl+W`, `Ctrl+Shift+T`, `Ctrl+Tab`, `Ctrl+1-9`, drag to reorder, pin, mute
- **Navigation:** `Ctrl+L` address/search bar with history and bookmark suggestions, back/forward/reload, find, zoom
- **Data:** bookmarks (`Ctrl+D`) with HTML import/export, history (`Ctrl+H`), session restore, clear browsing data
- **Control:** resource monitor, rebindable shortcuts
- **Needed for real sites:** pop-ups (bank logins), fullscreen, downloads, permission prompts, opt-in password saving
- **Security rules:** the engine's standard certificate warning stays, and we never add an automatic or remembered bypass. Permissions default to asking, per site. Pages get no access to native objects.

**Not in v1:** extensions, sync, ad blocking, private windows.

**Before public release only:** signed auto-updates and an installer. Until then you update by rebuilding. The engine gets Microsoft's updates either way, and we prompt for a restart when a new version is ready.

## Project structure

```
browser/
├─ Cargo.toml              workspace, pinned versions, release profile
├─ crates/
│  ├─ core/                pure logic, no Windows code, fully unit-tested
│  │   tabs.rs  lifecycle.rs  layout.rs  omnibox.rs  commands.rs
│  ├─ engine/              the only crate that knows WebView2
│  │   environment.rs  view.rs  events.rs  suspend.rs  memory.rs
│  ├─ store/               SQLite on its own thread
│  │   schema.rs  history.rs  bookmarks.rs  session.rs
│  ├─ ui/                  window, drawing, input
│  │   platform/ (all raw Win32: window, DPI, input, focus, drag, accessibility)
│  │   render.rs  tabstrip.rs  sidebar.rs  toolbar.rs  popup.rs  monitor.rs
│  └─ app/                 main.rs: startup and wiring
├─ tools/bench/            startup and RAM measurement
└─ docs/
```

`core` takes events and returns actions ("suspend tab 4", "resize page to X"). That keeps the discard policy and both layouts testable without opening a window. Raw Win32 types never leave `ui/platform` and `engine`. It's a thin layer for what we use, not a general UI toolkit.

## Milestones

0. **Throwaway spike, go/no-go.** One window, two engine views. Test Google sign-in (you sign in yourself), YouTube, a Three.js scene, a DRM video, and resize flicker. Measure RAM and tab-switch time for 1 active tab plus 0, 1 and 2 suspended tabs, and how much memory returns after a discard. **I stop and report here.**
1. **Shell:** window, DPI, drawing, top tabs, address bar, one live tab.
2. **Tabs:** full tab management, shortcuts, pop-ups, fullscreen. Session storage starts here, because crash recovery and discarding depend on it.
3. **Memory:** the four states, adaptive budget, protections, crash recovery, resource monitor.
4. **Layouts:** sidebar, collapse, `Ctrl+B`, animation.
5. **Data:** history, bookmarks, import/export, suggestions.
6. **Daily use:** downloads, permissions, find, settings, security review, dependency audit, full benchmark. You can switch to it here.
7. **Public release gate:** signed auto-updates, installer, code-signing certificate (usually paid), screen-reader and keyboard audit, other GPUs and 4 GB PCs, a way to report vulnerabilities.

If Google sign-in fails at Milestone 0, you choose: accept the limit, or stop before investing more. I have no proven alternative engine to offer.

## Verification

These are **targets, not measurements**. Milestone 0 replaces them with real numbers from this PC.

| Measure | Target |
|---|---|
| Window visible and typeable (warm start) | under 150 ms |
| First page starts loading (warm start) | under 700 ms |
| Our own process, 50 tabs open | under 40 MB private |
| Each extra discarded tab | under 5 KB, plus a shared icon cache |
| 50 tabs, most discarded | within 10% of the live tabs alone |
| 50 tabs, our whole process tree vs Edge's | lower private memory; switching to live or suspended tabs no slower |
| Address bar suggestions, 100k history entries | under 10 ms |

- **Unit tests** (`cargo test`): tab operations, discard policy and its protections, simulated memory pressure, both layouts, suggestion ranking, storage.
- **Crash tests:** kill the browser, a page process and the engine process; confirm each recovers as described.
- **Benchmark against Edge:** same PC, same 50 sites, same steps, repeated runs, entire process tree on both sides. Edge runs with its sleeping tabs on, as normal users have it. Record:
  - cold and warm startup, and time to first page render
  - private memory, working set and commit
  - tab switching, with suspended and discarded tabs reported separately
  - memory recovered after discarding
  - WebGL frame rate, CPU use and battery drain
- **Known weak spot:** returning to a discarded tab will be slower than an Edge tab that is still in memory. We report that openly alongside the RAM saved.
- **Manual checks:** YouTube at 1080p, Three.js examples, WebGL conformance samples, `edge://gpu` for hardware acceleration, your bank's login page (you sign in), and a screen recording of `Ctrl+B` checked frame by frame.

## After approval

I'll ask where the project should live, create the Git repo, save this design in `docs/`, and build **only Milestone 0**.

## Sources

- WebView2: [process model](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/process-model), [performance](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/performance), [feature differences and Google sign-in](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/browser-features), [hosting modes](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/windowed-vs-visual-hosting), [suspend API](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2_3), [memory level spec](https://github.com/MicrosoftEdge/WebView2Feedback/blob/main/specs/MemoryUsageTargetLevel.md), [WPF composition control limits](https://learn.microsoft.com/en-us/dotnet/api/microsoft.web.webview2.wpf.webview2compositioncontrol)
- Per-tab memory: [process info API](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2environment13?view=webview2-1.0.4370.26), [per-process frame data](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2processextendedinfo?view=webview2-1.0.4258.31)
- Google sign-in reports: [#1584](https://github.com/MicrosoftEdge/WebView2Feedback/issues/1584), [#2552](https://github.com/MicrosoftEdge/WebView2Feedback/issues/2552), [a contrary result](https://github.com/a98c14/youtube-download-helper/pull/67)
- Servo: [0.9 release](https://phoronix.com/news/Servo-0.9-Released), [0.9 feature flags](https://hwbusters.com/news/servo-0-9-renders-google-docs-and-cuts-peak-memory-by-three-quarters-since-september/), [readiness analysis](https://tangled.org/burrito.space/servo-readiness-report)
- CEF: [Rust bindings](https://github.com/tauri-apps/cef-rs), [codec builds](https://github.com/cefsharp/CefSharp/discussions/5181)
- Crate versions: crates.io, checked 2026-12-15
