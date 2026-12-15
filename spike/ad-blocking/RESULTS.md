# Blocking ads and trackers: measured test (2026-12-15)

An experiment on branch `spike/ad-blocking`, not part of the everyday build. Four ways were tried, chosen with
`BROWSER_BLOCK` when the browser starts (`crates/engine/src/block.rs`):

| Mode | What it is |
|---|---|
| `off` | Nothing blocked. The engine's own tracking prevention is at its usual level, "balanced". |
| `strict` | The engine's own tracking prevention at "strict". One setting; no lists from us. |
| `hook` | Every request is shown to our code, which blocks nothing. Measures the cost of looking. |
| `adblock` | The same, with Brave's `adblock` library deciding, using EasyList and EasyPrivacy. |
| `rules` | EasyList and EasyPrivacy turned into a rule list (`convert.mjs`) that the engine applies itself, as an extension with no code. |

Lists: EasyList and EasyPrivacy of 14 December 2026. Of their 113,500 lines, the rule list kept 96,606 blocked sites and
13,344 other rules. Left out: 25,000 rules that hide parts of pages, and about 3,600 others (pop-up rules, regular
expressions and a few rare options).

## Cost of looking at each request

A local page fetching 500 tiny files, 50 at a time, then one at a time. Two runs each:

| Mode | 500 requests | One request |
|---|---|---|
| off | 252-264 ms | 1.2 ms |
| strict | 258-259 ms | 1.1-1.2 ms |
| hook | 347-1,253 ms | 1.8-6.9 ms |
| adblock | 353-396 ms | 2.2-2.4 ms |
| rules | 286-350 ms | 1.3-1.7 ms |

Showing requests to our code costs about 1 ms each, because every request waits for our window's thread. The engine's own
rules cost almost nothing.

## Six news and ad-heavy sites

BBC News, The Guardian, CNN, Dawn, Forbes and Speedtest, opened one after another, 14 s each, new profile; then the whole
process tree. Two runs, the second in reverse order:

| Mode | Physical memory | Processor time | Processes | Requests on Speedtest / Forbes / CNN |
|---|---|---|---|---|
| off | 918 / 805 MB | 102 / 80 s | 43 / 31 | 139-147 / 185-186 / 250 |
| strict | 478 / 602 MB | 57 / 55 s | 17 / 18 | 104-110 / 110-118 / 190-197 |
| hook | 722 / 706 MB | 80 / 75 s | 29 / 25 | 140-143 / 187-195 / 250 |
| adblock | 529 / 536 MB | 54 / 54 s | 18 / 18 | 43 / 82-83 / 129-135 |
| rules | 518 / 593 MB | 42 / 57 s | 17 / 18 | 43 / 81-82 / 96-135 |

- **Any blocking roughly halves memory and processor time** on such sites. Most of it is ads that don't get to run.
- **`strict` alone gets most of that**, but lets more through: Speedtest still showed its ads.
- **`rules` and `adblock` block the most.** Brave's library added 3 MB to our own process and loaded in 50 ms from a
  prepared file (210 ms the first time).
- Load times varied too much from run to run to compare.
- One run per order only, on a PC that had other programs open; treat differences under about 20% as noise.

**What it looks like:** no ads, and the pages worked. The space where an ad was stays empty, sometimes as a grey box,
because rules that hide parts of pages were left out.

## Recommendation

Use the engine's own rules (`rules`), together with `strict`:

- the work happens inside the engine, so our process doesn't grow and nothing waits for our thread;
- the list has to be turned into rules when the lists are updated (EasyList changes every few days), which can be done
  in the background and takes a moment;
- hiding the empty spaces needs the 25,000 hiding rules as a style sheet: the next thing to build and measure.

Not tested: video ads on YouTube (these need more than blocking addresses and change often), sites that refuse to work
with a blocker, signed-in sites, Google sign-in with blocking on, and running with both `strict` and `rules`.
