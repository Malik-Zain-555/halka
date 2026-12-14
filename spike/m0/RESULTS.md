# Milestone 0 results (2026-12-15)

Throwaway spike, WebView2 158.0.4370.61, 7.7 GB RAM, Intel UHD. Raw output is in `results/`.
**Status: GO. No blocker found. Open items are listed at the end.**

## Memory (2 runs; GitHub active, Wikipedia and YouTube in the background)

All engine processes together. *Committed* is the steadier figure; *physical* (private working set) varies with Windows' trimming.

| State | Committed, MB | Physical, MB |
|---|---|---|
| Blank page only | 122 / 124 | 68 / 70 |
| 3 tabs, 2 hidden but not suspended | 807 / 780 | 614 / 662 |
| 1 active + 2 suspended, after 30 s | 585 / 584 | 219 / 269 |
| 1 active + 1 suspended (Wikipedia) | 381 / 380 | 198 / 127 |
| 1 active, rest discarded | 304 / 305 | 165 / 107 |
| After 6 restore/discard cycles | 334 / 347 | 153 / 139 |

- Suspending cuts physical RAM a lot but still holds commit: about 220 MB for YouTube, 76 MB for Wikipedia.
- Our own process: about 3 MB committed. The spike draws almost no UI, so this is a floor, not a forecast.
- Commit was 30-40 MB higher after the cycles. Not enough data to say whether that's a leak or cache. Check in Milestone 3.

## Returning to a tab

| Tab was | Time |
|---|---|
| Hidden, live | 25-54 ms |
| Suspended | 34-134 ms |
| Discarded, Wikipedia | load done in 0.4-0.9 s |
| Discarded, YouTube | first content about 0.9-1.3 s after navigation, load done in 1.6-2.4 s |

Discarded tabs were reloaded with a warm disk cache, so first visits or slow networks will be slower.

## Startup (warm only)

Window shown 57-77 ms; engine ready 78-129 ms; first blank page 543-552 ms. Cold start (after reboot) was not measured.

## Compatibility (one run)

- **WebGL 2:** on the Intel GPU through D3D11. 3.84 million triangles at 56 fps; a Three.js example at 60 fps.
- **YouTube:** 1080p60 for 15 s, 900 frames, 0 dropped. Signed out. The engine reported that navigation as unsuccessful although the video played; cause not investigated.
- **Codecs:** H.264, VP9 and AV1 reported as hardware-decoded; AAC reported as supported.
- **DRM:** a Widevine test stream played. PlayReady is reported available; Widevine hardware security is not. Netflix and similar services were not tested.

## Resize flicker (3 runs)

- Toggling the layout exposes a 240 px strip for about one frame, in roughly 4 of 20 toggles.
- Painting the area behind the page in the page's background colour hid it in all runs. No white flashes on toggle.
- Tested on a flat-colour page. On a real page, that strip is blank for one frame, so "zero flicker" means "no visible flash", not "no exposed frame".
- Window resizing exposed up to 6 px. One of three runs also recorded white pixels (up to 19 px); they may be the desktop behind the window. Unresolved.
- An earlier version of this test wrongly reported zero. Old pixels hid the strip; a control now checks the detector.

## Effect on the design

- Keep the suspended count adaptive: 2 when RAM allows, 0 under pressure. Prefer discarding heavy pages such as video first.
- Suspended tabs take up to 30 s to shrink, so the memory controller must wait before judging the effect.
- Repaint the whole host surface whenever the page background colour changes.

## Google sign-in

**Works.** The user signed in by hand on this PC, with the engine's default identity and no workarounds.

This is one account on one day. Microsoft's docs still say Google disables sign-in in embedded webviews, so it could stop working. Recheck before daily use (Milestone 6) and before public release (Milestone 7).

## Not yet tested

- Staying signed in after a restart, and signed-in YouTube and Gmail
- "Sign in with Google" pop-ups on other sites
- Netflix or other commercial DRM services, and bank sites
- Cold start after a reboot
- Layout switching on real pages, judged by eye
