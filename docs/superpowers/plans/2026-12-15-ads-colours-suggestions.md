# Ad blocking, website colours, search suggestions

Asked for by the user on 2026-12-15, after the measured test on `spike/ad-blocking` (see its `RESULTS.md`). Built on
`feat/adblock-colours-suggest`, on top of `feat/bar-dark-passwords`.

## How it works

**Ad blocking** (on by default; "Block ads" in the menu):
- `core::adblock` turns EasyList and EasyPrivacy into rules the engine applies by itself, packed as an extension with no
  code. Nothing runs in pages and no request waits for this program, which the test showed matters.
- The lists are downloaded at start when missing or older than 4 days, through Windows' own HTTP library (`crates/net`),
  on a thread of their own. If the download fails the last copy is used; without any copy, pages simply aren't filtered.
- A style sheet hides 13,600 common ad containers on every site. Hiding rules for particular sites are not used yet.
- Rules are written to a folder named after their contents. The engine keeps the extension between runs, so an unchanged
  set isn't installed again.

**Website colours** (menu: follow Windows / always dark / always light; follow Windows is the default):
- Each page is told the colour the user prefers, so sites with a dark look of their own switch to it by themselves.
  Sites without one are darkened by the engine. The engine leaves pages that have a dark look alone.
- This is set per page through the engine's DevTools connection, so changes, including Windows switching between light
  and dark, apply at once. The restart the previous version needed is gone.

**For each site** (the button at the left of the address bar): dark on this site, block ads on this site, and back to the
usual settings. Choices are kept in a new `site` table (migration 5). Changing ad blocking for a site rebuilds the rules and
reloads the page.

**Search suggestions** (on by default; can be switched off in the menu): while typing something that isn't an address, the
text goes to Google's suggestion service, as in other browsers, and up to four suggested searches appear under the matching
pages from history. Addresses typed are not sent.

## Results (2026-12-15)

Checked in the real app with a new profile:

| | Result |
|---|---|
| First start: lists downloaded, rules made and in place | 3.2 s after start; pages work meanwhile |
| Later starts | in place again after 0.45 s, nothing rebuilt |
| Speedtest requests | 43-45 blocked, 140 with ads allowed for that site, 44 after "Use the usual settings" |
| Our own process with blocking on | 7 MB |
| Rules made | 13,400 blocking rules covering 96,600 sites; 13,600 hidden containers |
| Cost of the hiding style sheet | 6,000 elements styled in 24.9 ms instead of 22.5 ms (median of 3) |
| Colours | Wikipedia darkened when following a dark Windows; "always light" and "dark on this site" applied at once; rust-lang.org unaffected by Wikipedia's choice |
| Suggestions | "lahore wea" gave Google's suggestions below history; none when switched off |

**Not checked:** switching Windows between light and dark while pages are open (the code path is the same as the menu's),
YouTube video ads, sites that refuse to work with a blocker, Google sign-in with blocking on, and how darkened pages look
on more sites.

**Known limits:**
- Some empty spaces remain where an ad was (Dawn's top slot, for example), because hiding rules for particular sites aren't
  used yet.
- Ad blocking only starts once the lists have been downloaded the first time.
- Search suggestions send what is typed to Google. They can be switched off in the menu.
