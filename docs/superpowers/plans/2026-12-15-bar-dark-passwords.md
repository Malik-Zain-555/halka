# Bookmarks bar, dark websites, saved passwords

Asked for by the user on 2026-12-15. Built on `feat/bar-dark-passwords`, on top of Milestone 5.

## How it works

- **Bookmarks bar** under the address bar on every tab, in both layouts. It shows bookmarks in no folder, and what
  another browser kept in its own bar ("Bookmarks bar", "Favorites bar"). Other folders become one button each, with a
  list of their pages. What doesn't fit goes behind a button at the end. Click opens in the same tab, middle-click in a new
  one, right-click offers "Open in new tab" and "Remove bookmark". Shown by default; `Ctrl+Shift+D` or the menu hides it.
- **Dark websites** (menu): the engine draws every page dark, including pages without a dark look of their own. The engine
  only takes this setting when it starts, so switching asks to restart the browser; the tabs come back. Pages with their own
  dark look already followed Windows' dark mode before this change.
- **Saved passwords** (menu, on by default): the engine's own feature. After signing in it asks "Save your password?"
  (Save / Not now), and it fills the form in next time. Passwords are kept, encrypted, in the engine's part of the profile.
  "Clear browsing data" can delete them all.
- The menu, the clear-data window and saved choices (in the `meta` table, no new migration) were extended accordingly.

## Results (2026-12-15)

Checked in the real app: the bar in both layouts, items that don't fit, a folder imported from another browser's bar,
opening from the bar, hiding it from the menu (the page moves up), dark pages after a restart from the menu (Wikipedia and
rust-lang.org drawn dark, tabs restored), and a test login on a local page: the save question appeared, Save stored the
password encrypted, and the form was filled in on the next visit.

**Found and fixed on the way:** a filled-in login counted as text the user typed, so closing the window asked about losing
it. Fields the browser filled in itself no longer count.

**Not checked:** real sites' sign-in forms, Google sign-in with saving on, the light theme, and how forced dark looks on
pictures and on sites such as Google Docs.

**Known limits:**
- There is no list of saved passwords to look at, change or delete one by one; the engine offers no way to read them.
  A list of our own would need our own encrypted store, which is real security work.
- Forced dark sometimes gets colours wrong. There is no per-site exception yet.
- Bookmarks can't be reordered on the bar, and nothing can be dragged onto it.
