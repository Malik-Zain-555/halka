# Pages that object to ad blocking, and ads that got through

Reported by the user on 2026-12-15 with screenshots: exe.io and cuty.io link pages refused to continue, ShrinkMe showed
fake "Download Now" and "Play Now" buttons, YouTube showed a sponsored tile and ads in videos. The user asked that sites
should not notice the blocking, because allowing ads brings the ads back. Work is on `fix/ads-on-link-pages`.

## Causes

| Seen | Cause |
|---|---|
| exeygo.com, cuttty.com: "turn off your ad blocker" | The page contacts about 14 known ad servers and some ordinary ones. Our rules made every request to the ad servers *fail*, which gives it away. |
| shrinki.cc: fake buttons | Ordinary pictures on ShrinkMe's own server, inside links to `hai8g.com`. The lists know that server, but only in rule types (`popup`, `document`) that `core::adblock` left out. |
| Dawn: empty box at the top | A rule with an exception for *any* site was dropped for *all* sites. Ten sites need Google's ad slots to stay visible, so they stayed visible everywhere. |
| YouTube: sponsored tile | Hiding rules for particular sites weren't used. |
| YouTube: ads in videos | They come from the same servers as the videos, so addresses can't tell them apart. |

## What was done

- **Empty answers.** Scripts and background requests to blocked servers now get an empty file instead of failing. No ad
  loads, and the page sees a request that worked. Everything else (pictures, frames) is still blocked.
- **The lists' own exceptions are respected**: sites where hiding is known to be noticed are left unhidden, and parts that
  some sites need are kept on those sites only.
- **Links to servers used only for ads are hidden**, with whatever picture is in them. Whole pages that are only traps
  (`document` rules, 540 servers) don't open.
- **Hiding on particular sites**: one line for each of some 8,500 sites in a file on disk. Our process keeps 8 bytes for
  each and reads a line only when a page of that site opens. Giving these to the engine instead would have put thousands of
  entries into every page process.
- **YouTube**: a small script takes the plan for the ads out of the data that comes with a video. It ends at its first line
  on any other site. "Block ads on this site" switches it off with the rest.
- **A third list**, EasyList's own for pages that object to blocking.
- **A bar above the page** when a page objects anyway, with "Allow ads on this site" and a cross. The page on screen is
  looked at 2, 6 and 14 seconds after loading, inside the page; only yes or no comes back. Closing the bar keeps it closed for
  that site until the next start. Clicks in its first 0.6 s don't count.

The waiting steps, captchas and "Continue" buttons of such pages are left alone.

## Results (2026-12-15)

Real pages, new profile, nothing clicked:

| | Before | Now |
|---|---|---|
| exeygo.com, cuttty.com | "turn off your ad blocker" | "You can continue now", ads still blocked |
| shrinki.cc | fake buttons shown | hidden |
| dawn.com | 270-pixel empty box | gone |
| YouTube, 2 videos opened and 3 more by clicking on | ad plan present (checked on 2) | no ad plan, videos play |
| YouTube search | two sponsored results, 281 pixels each | gone |

`tools/ads.ps1` repeats the rest with a local imitation of such a site (13 checks, 0 wrong), including the bar, allowing ads
with an ad server on another address, and being sent on to a second site that objects too.

| Cost | Before | Now |
|---|---|---|
| 500 small requests (2 runs) | 976 / 920 ms | 864 / 898 ms |
| Styling 6,000 elements (3 runs) | 39 / 38 / 50 ms | 39 / 39 / 20 ms |
| Page process | 26-28 MB | 28-31 MB |
| Engine's main process | 40 MB | 42-43 MB |
| Our process | 9-11 MB | 10 MB |

All within what varies from run to run, except 2-3 MB in the engine's main process.

BBC, CNN, the Guardian, Forbes, Speedtest and Dawn still work and raise no false question.

## Not tested, and limits

- **The steps after the first page** of the three link sites. They need a person.
- **YouTube signed in**, Shorts, live streams and the home page tile on a signed-in account. The tests were signed out.
- **This can stop working at any time.** Sites, YouTube most of all, change how they look for blockers. YouTube's terms don't
  allow blocking its ads, and it sometimes shows a warning or slows down videos. If it does, switch "Block ads on this site"
  off for YouTube.
- A page that checks whether an ad really appeared will still notice. That is what the bar is for.
- The bar can't be reached with the keyboard yet.
