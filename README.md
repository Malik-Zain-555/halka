# Browser (working title)

A low-memory Windows browser: Rust application, WebView2 page engine.

- Design: [docs/2026-12-15-browser-design.md](docs/2026-12-15-browser-design.md)
- Status: Milestone 6, daily use (tabs on top or in a sidebar, saved sessions, memory management, history, bookmarks, suggestions, website colours, saved passwords, ad blocking, downloads, permissions per site, find, zoom, settings, changeable shortcuts)

```powershell
cargo test
cargo run --release
```

Options: a URL to open, and `--profile <folder>` to keep browsing data somewhere other than `%LOCALAPPDATA%\RustBrowser`.
`tools/drive.ps1` has helpers for driving the window in scripted checks.

`tools/compare.ps1 -New <path to browser.exe>` compares memory and processor time with Edge on the same sites.
`tools/drafts.ps1` checks when closing a tab asks about unsent text.
`tools/flicker.ps1` checks that switching layouts exposes nothing behind the page.
`tools/ads.ps1` checks ad blocking on pages that look for it, with a local imitation of a link shortener.
`tools/daily.ps1` checks downloads, zoom, permissions, find, settings and changed shortcuts.
`tools/looks.ps1 -Shots <folder>` takes pictures of every window in light and dark at 150%.
`tools/popups.ps1` checks that a click opens only what was clicked.
`tools/appearance.ps1` checks the System / Light / Dark switch.
