<img src="packaging/icon.png" width="96" alt="">

# Halka

A light web browser for Windows: a small Rust program around WebView2, the Chromium engine that Windows already has.
*Halka* is Urdu for "light in weight".

- Design: [docs/2026-12-15-browser-design.md](docs/2026-12-15-browser-design.md)
- Status: Milestones 0 to 6 are done. Milestone 7, what a public release needs, has its installer. Left: signed updates,
  a code-signing certificate, a screen-reader and keyboard audit, tests on other PCs, and a way to report vulnerabilities.
- It has: tabs on top or in a sidebar, saved sessions, memory management, history, bookmarks, suggestions, website colours, saved passwords, ad blocking, downloads, permissions per site, find, zoom, settings, changeable shortcuts

```powershell
cargo test
cargo run --release
```

The program is one file, `target\release\Halka.exe`. Building it needs the Windows SDK; running it needs the WebView2 Runtime.
`tools/package.ps1` makes the installer, `dist\Halka-Setup.exe`. `tools/install.ps1` checks it by installing and removing it for real.
`tools/icon.ps1` makes the icon from `packaging/icon.svg`.


Options: a URL to open, and `--profile <folder>` to keep browsing data somewhere other than `%LOCALAPPDATA%\Halka`
(or `%LOCALAPPDATA%\RustBrowser`, the name from before, if that has data).
`tools/drive.ps1` has helpers for driving the window in scripted checks.

`tools/compare.ps1 -New <path to Halka.exe>` compares memory and processor time with Edge on the same sites.
`tools/drafts.ps1` checks when closing a tab asks about unsent text.
`tools/flicker.ps1` checks that switching layouts exposes nothing behind the page.
`tools/ads.ps1` checks ad blocking on pages that look for it, with a local imitation of a link shortener.
`tools/daily.ps1` checks downloads, zoom, permissions, find, settings and changed shortcuts.
`tools/downloads.ps1` checks that the downloads button is right when connections break.
`tools/swipe.ps1` checks going back by swiping in restored tabs.
`tools/addressbar.ps1` checks well-known sites, site keywords, AI Mode, tab search, top sites and the choice of search engine.
`tools/looks.ps1 -Shots <folder>` takes pictures of every window in light and dark at 150%.
`tools/popups.ps1` checks that a click opens only what was clicked.
`tools/appearance.ps1` checks the System / Light / Dark switch.
