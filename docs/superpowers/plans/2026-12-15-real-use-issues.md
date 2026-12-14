# Problems from real use, 2026-12-15

Reported by the user after a day with the Milestone 4 build. Work is on `fix/real-use-issues`.

## 1. Asked about unsent text that nobody typed as a draft: fixed

**Cause.** Monkeytype catches keys in an invisible text box (`#wordsInput`: opacity 0, behind the page) that always holds the
word being typed, and one character even when no test is running. Our tracker counted it as a form field.

**Fix** (`engine/src/page.rs`). A field counts only if a person could see it: at least 8 pixels each way, not transparent, not
hidden, not off-screen, and the same for the frame it is in. It is looked at when first typed in *and* when asked, so a
draft in a panel that was closed since is still protected. One or two characters no longer count.

`tools/drafts.ps1` types into 17 kinds of field in `tools/pages/drafts.html`: 6 were wrong before, 0 now. On monkeytype
itself the tab closes without a question.

**What this gives up:** some code editors (Monaco, for example) also type into an invisible box. They are no longer
protected by this question.

## 2. "Stopping the test due to bad performance": not our doing

Monkeytype ends a test when one of its one-second ticks comes over 0.5 s late, or more than five come over 0.25 s late
([its source](https://github.com/monkeytypegame/monkeytype/blob/master/frontend/src/ts/test/engine/test-timer.ts)).
Chromium lines up the timers of every hidden tab to whole seconds, so leaving the tab during a test normally ends it.

Same steps in each browser: 50-word test, type, 13 s in another tab, return.

| | Test stopped |
|---|---|
| This browser | 15 of 15 |
| This browser without the "reduced" step | 12 of 12 |
| Edge | 10 of 10 |

Earlier Edge runs, in which it wasn't recorded whether the test had really started, gave 7 of 12. They are left out.

**Returning to a tab is smooth.** On an animated page, the 2 s after returning ran at 60 frames a second with no frame
over 34 ms in 24 of 24 returns here (8 of them without "reduced"), and in 9 of 10 in Edge. So "reduced after 2 s" stays.

## 3. No visible way to close a tab in the icons-only sidebar: fixed

A small round close button beside the icon, on the active tab and on the one under the mouse. It sits outside the icon, so
clicking the icon selects. Pinned tabs have none. `Ctrl+Shift+T` still brings back a tab closed by mistake.

## 4. WhatsApp calls the linked device "Edge": explained, nothing changed

A page is told the browser's name in two places. Measured with a local server:

| | By default | With our own name added through `SetUserAgent` |
|---|---|---|
| `User-Agent` | `... Chrome/158.0.0.0 Safari/537.36 Edg/158.0.0.0` | the same, plus `RustBrowser/0.1` |
| Client hints (`Sec-CH-UA`) | "Microsoft Edge", "Chromium", "Microsoft Edge WebView2" | exactly the same |

The default is already honest: it says openly that this is WebView2. Adding our name is possible, but the Edge names stay in
both places, so WhatsApp would most likely still say "Edge". Taking them out would make us look like plain Chrome, which the
design rules out. **Recommendation: leave it.** The gain is small, and any change could upset Google sign-in, which
works today and only the user can test. How WhatsApp picks the name was not tested.

## 5. Processor time

`tools/compare.ps1 -Settle 120 -Rounds 4`, the usual 8 sites, signed out, new profiles, one run each. Seconds of processor
time used in each 2-minute round, all processes together:

| | 0-2 min | 2-4 min | 4-6 min | 6-8 min |
|---|---|---|---|---|
| This browser | 4.5 | 1.9 | 0.9 | 0.1 |
| - of which our own process | 0.09 | 0.03 | 0.06 | 0.00 |
| Edge | 25.0 | 10.8 | 6.6 | 3.4 |

Physical memory at the end of each round: here 327, 257, 50 and 28 MB; Edge 482, 581, 302 and 215 MB.

Read it fairly: a new Edge profile does a lot of set-up work in its first minutes, so the later rounds mean more. Here,
background pages are suspended after 5 minutes, which is why the last rounds are so low; the pages are still there but their
scripts stand still. Other tests were running on the PC at the same time, so memory figures are lower than on a quiet PC
(Windows takes memory back when it runs short).

Our own code has nothing left worth fixing. Our process used 0.18 s in 8 minutes, 0.04% of one core. The script that watches
background pages for changes runs inside the page: it adds about half a microsecond per change (200,000 changes took
97 ms without it and 195 ms with it), and it only watches while the page is hidden.
