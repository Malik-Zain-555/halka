# Browser (working title)

A low-memory Windows browser: Rust application, WebView2 page engine.

- Design: [docs/2026-12-15-browser-design.md](docs/2026-12-15-browser-design.md)
- Status: Milestone 1 (one-tab shell)

```powershell
cargo test
cargo run --release
```

Options: a URL to open, and `--profile <folder>` to keep browsing data somewhere other than `%LOCALAPPDATA%\RustBrowser`.
`tools/drive.ps1` has helpers for driving the window in scripted checks.
