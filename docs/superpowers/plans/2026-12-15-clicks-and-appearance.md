# One click, one page; and one switch for light and dark

Asked for by the user on 2026-12-15, after a day with Milestone 6. On `feat/m6-daily-use`.

## Clicks that open advertisements

**Seen:** on a file-sharing page, a click anywhere opened a tab with a fake download named like the wanted file. The script
came from addresses that are on no list, and change. Lists can't win this, so the rule is now about the click:

> A click may open the link that was clicked, or a page of the same site. Anything else doesn't open.

- The engine itself says which link is under the mouse (its status text). Pages can't write that, and nothing is added to
  pages for this.
- Sites for signing in and paying are let through (`core::popups`), since those are opened from buttons.
- A tab opened empty or on the page's own site, and sent on to another site within 4 seconds, is closed again.
- A page can't turn itself into another site within 1.5 seconds of opening a tab.
- Known ad servers don't open in a tab even from a link.
- What was stopped shows as "Pop-up blocked" in the address bar: open it this time, or always let this site.
- It follows "Block ads on this site".

Also: an orange **"Ads allowed"** label shows on sites where ads were allowed earlier (that was the cause of the ads the user
still had on exe.io); a click blocks them again. New lists are now put in place before the old ones go, so nothing
loads unblocked in between.

## Appearance

"Overall appearance: System / Light / Dark" in the settings and the menu. It covers the window, the small windows, the
menus (a known gap of Milestone 6) and websites. Sites with a dark look of their own are told to use it; others are darkened
by the engine. New: pages that *say* they have a dark look but are light all the same are darkened too.

## The other gaps of Milestone 6

- The bar above the page can be answered from the keyboard (`Alt+Shift+A`, changeable), as a menu.
- "Clear browsing data" can clear the choices for sites.

## Checked

- `tools/popups.ps1` (7 checks), `tools/appearance.ps1` (13), `tools/daily.ps1` (34), `tools/ads.ps1` (13): 0 wrong.
- The file-sharing page itself: before, one click on an empty spot opened the fake download; now five such clicks open
  nothing. Its download button was not tried.
- With "Dark", looked at YouTube (also with "light" saved), GitHub, Wikipedia, Google, BBC, Stack Overflow, W3Schools, Daraz.

## Limits

- **Single-tab redirects**: a page that sends *itself* to an ad, without opening a tab, isn't stopped. It can't be told from
  an ordinary button.
- **An invisible link** laid over the whole page counts as a link, unless its server is listed.
- **Wrongly stopped:** a button (not a link) that opens another site in a new tab, if that site isn't known for signing in or
  paying. The label opens it.
- Dark menus use a Windows function without public documentation. If Windows drops it, menus become light again.

## Measurements left over from Milestone 6

Local pages, this PC, while it was also in use:

| | This browser | Edge (new profile) |
|---|---|---|
| Switching to a tab still in memory, until it is drawn (3 runs of 14) | 16-18 ms, slowest 43 ms | not measured: it ignores posted keys and couldn't be switched by script |
| WebGL, a full-page moving fractal (3 and 2 runs) | 60 frames a second | 58 and 44 frames a second |

The second Edge run was probably disturbed by its own set-up work, so read this as "no slower than Edge", not as faster.

**Still not measured:** 50 loaded tabs against Edge (it would take most of this PC's memory, so only when nobody is using
it), battery use (the charger was in), and starting right after a reboot.
