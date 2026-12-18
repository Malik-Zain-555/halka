//! Questions asked of a page before it is suspended, unloaded or closed, and putting its scroll back.

use browser_core::history::{EngineList, Entry, Step};
use serde_json::Value;
use std::{
    hash::{BuildHasher, Hasher},
    sync::OnceLock,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageFacts {
    /// Holds text the user typed that hasn't been sent or cleared.
    pub unsaved: bool,
    /// Has an open connection to another person, or is using the camera, microphone or screen.
    pub in_call: bool,
    /// Its content was still changing a moment ago: a reply being written, or messages coming in.
    pub changing: bool,
    /// Another page opened this one and they can still talk to each other.
    pub has_opener: bool,
    pub scroll: u32,
    /// The colour at the page's left edge, as 0xRRGGBB. `None` means nothing is set, which shows as white.
    pub color: Option<u32>,
}

/// The one thing we add to a page. The name differs on every run, so sites can't look for it.
fn name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| format!("_{:016x}", std::collections::hash_map::RandomState::new().build_hasher().finish()))
}

/// Runs in every frame before the page's own scripts. It remembers which fields were typed in
/// (not what was typed) and which calls were opened, and reports nothing by itself. The engine
/// suspends pages in the middle of a call, so calls have to be noticed here.
/// `Proxy` keeps the page's view of the wrapped functions unchanged.
pub fn tracker() -> String {
    TRACKER.replace("NAME", name())
}

const TRACKER: &str = r#"(() => {
  // Typing games and code editors catch keys in a field nobody can see. What is in there isn't a draft.
  const inSight = t => {
    const r = t.getBoundingClientRect(), w = t.ownerDocument.defaultView;
    return r.width >= 8 && r.height >= 8 && r.right + w.scrollX > 0 && r.bottom + w.scrollY > 0 &&
      t.checkVisibility({ opacityProperty: true, visibilityProperty: true }) &&
      (!w.frameElement || inSight(w.frameElement));
  };
  const seen = new WeakSet(), fields = [];
  addEventListener('input', e => {
    const t = e.composedPath()[0];
    if (e.isTrusted && t instanceof Element && !seen.has(t)) {
      seen.add(t);
      // Looked at now too: a field that was in sight may be in a closed panel by the time we're asked.
      fields.push({ field: new WeakRef(t), shown: inSight(t) });
    }
  }, { capture: true, passive: true });
  // One or two characters are quicker to type again than to be asked about.
  const enough = text => text.trim().length > 2;
  const holdsText = ({ field, shown }) => {
    const t = field.deref();
    if (!t || !t.isConnected || !(shown || inSight(t))) return false;
    // Filled in from saved passwords or addresses, not typed.
    if (t.matches(':autofill')) return false;
    if (t.isContentEditable) return enough(t.textContent);
    if (t.type === 'search' || t.name === 'q' || /^(searchbox|combobox)$/.test(t.getAttribute('role') || '')) return false;
    if (t.tagName === 'TEXTAREA' || (t.tagName === 'INPUT' && !/^(checkbox|radio|range|color)$/.test(t.type)))
      return enough(t.value) && t.value !== t.defaultValue;
    return false;
  };
  const calls = [], streams = [];
  if (window.RTCPeerConnection)
    window.RTCPeerConnection = new Proxy(window.RTCPeerConnection, {
      construct(target, args, self) {
        const call = Reflect.construct(target, args, self);
        calls.push(new WeakRef(call));
        return call;
      }
    });
  const media = window.MediaDevices && MediaDevices.prototype;
  for (const name of media ? ['getUserMedia', 'getDisplayMedia'] : [])
    if (media[name])
      media[name] = new Proxy(media[name], {
        apply(target, self, args) {
          const result = Reflect.apply(target, self, args);
          result.then(s => streams.push(new WeakRef(s)), () => {});
          return result;
        }
      });
  const inCall = () =>
    calls.some(r => /^(connecting|connected|disconnected)$/.test(r.deref()?.connectionState)) ||
    streams.some(r => r.deref()?.getTracks().some(t => t.readyState === 'live'));
  let changed = -Infinity;
  const watcher = new MutationObserver(() => { changed = performance.now(); });
  // Only watches while in the background, so it costs nothing on the page being used.
  const watch = () => {
    watcher.disconnect();
    if (document.hidden && document.documentElement)
      watcher.observe(document.documentElement, { childList: true, characterData: true, subtree: true });
  };
  document.addEventListener('visibilitychange', watch);
  const changing = () => performance.now() - changed < 10000;
  Object.defineProperty(window, 'NAME', { value: () => [fields.some(holdsText), inCall(), changing()] });
})()"#;

/// Where [`SWIPE`] runs: beside the page's own scripts, which can't see or call anything in there.
pub fn swipe_world() -> String {
    format!("{}s", name())
}

/// Notices two fingers moving sideways on a touchpad where nothing can scroll that way, and tells the browser so through
/// a function that exists only in its own world. The engine does the same by itself, but only for pages it knows.
pub fn swipe() -> String {
    SWIPE.replace("NAME", &swipe_world())
}

const SWIPE: &str = r#"(() => {
  if (top !== self) return;
  const FAR = 250, PAUSE = 150;
  let last = -Infinity, sum = 0, off = false, used = false;
  const scrolls = (e, dx) => {
    const root = e === document.scrollingElement, style = getComputedStyle(e);
    if (root ? style.overflowX === 'hidden' : !/auto|scroll/.test(style.overflowX)) return false;
    const room = e.scrollWidth - e.clientWidth, at = Math.abs(e.scrollLeft);
    // Text from right to left starts at 0 and goes below it.
    const left = style.direction === 'rtl' ? room - at : at;
    return room > 1 && (dx < 0 ? left > 1 : left < room - 1);
  };
  addEventListener('wheel', e => {
    if (!e.isTrusted) return;
    const fresh = e.timeStamp - last > PAUSE;
    last = e.timeStamp;
    if (fresh) { sum = 0; off = used = false; }
    // A map or the like may still use it: this runs before the page's own scripts, and a timer after them.
    setTimeout(() => { used ||= e.defaultPrevented; });
    if (off) return;
    const dx = e.deltaX;
    // A mouse wheel that tilts moves in large, whole steps. With a key held it means something else.
    const mouse = Math.abs(dx) >= 50 && e.wheelDeltaX % 120 === 0;
    const own = document.documentElement && getComputedStyle(document.documentElement).overscrollBehaviorX !== 'auto';
    if (e.ctrlKey || e.shiftKey || mouse || own || Math.abs(e.deltaY) > Math.abs(dx) || dx * sum < 0 ||
        e.composedPath().some(t => t instanceof Element && scrolls(t, dx))) {
      off = true;
      return;
    }
    sum += dx;
    if (Math.abs(sum) > FAR) {
      off = true;
      setTimeout(() => { if (!used) globalThis['NAME']?.(sum < 0 ? 'back' : 'forward'); });
    }
  }, { passive: true, capture: true });
})()"#;

/// Which way a message from [`SWIPE`] goes.
pub fn read_swipe(json: &str) -> Option<Step> {
    let v: Value = serde_json::from_str(json).ok()?;
    if v.get("name")?.as_str()? != swipe_world() {
        return None;
    }
    match v.get("payload")?.as_str()? {
        "back" => Some(Step::Back),
        "forward" => Some(Step::Forward),
        _ => None,
    }
}

pub fn question() -> String {
    QUESTION.replace("NAME", name())
}

const QUESTION: &str = r#"(() => {
  let unsaved = false, inCall = false, changing = false;
  const look = w => {
    try { const [u, c, m] = w['NAME'](); unsaved ||= u; inCall ||= c; changing ||= m; } catch {}
    try { for (let i = 0; i < w.frames.length; i++) look(w.frames[i]); } catch {}
  };
  look(window);
  let color = null;
  for (let e = document.elementFromPoint(2, innerHeight / 2) || document.body; e && color === null; e = e.parentElement) {
    const rgb = /^rgb\((\d+), (\d+), (\d+)\)$/.exec(getComputedStyle(e).backgroundColor);
    if (rgb) color = rgb[1] * 65536 + rgb[2] * 256 + +rgb[3];
  }
  return [unsaved, inCall, changing, !!window.opener, Math.max(0, Math.round(scrollY)), color];
})()"#;

pub fn read_answer(json: &str) -> Option<PageFacts> {
    let v: Value = serde_json::from_str(json).ok()?;
    Some(PageFacts {
        unsaved: v.get(0)?.as_bool()?,
        in_call: v.get(1)?.as_bool()?,
        changing: v.get(2)?.as_bool()?,
        has_opener: v.get(3)?.as_bool()?,
        scroll: v.get(4)?.as_f64()?.clamp(0.0, u32::MAX as f64) as u32,
        color: v.get(5).and_then(Value::as_u64).and_then(|c| u32::try_from(c).ok()).filter(|c| *c <= 0xFF_FFFF),
    })
}

pub fn read_history(json: &str) -> Option<EngineList> {
    let v: Value = serde_json::from_str(json).ok()?;
    let text = |e: &Value, key: &str| e.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    let entries = v.get("entries")?.as_array()?;
    Some(EngineList {
        entries: entries.iter().map(|e| Entry { url: text(e, "url"), title: text(e, "title") }).collect(),
        index: v.get("currentIndex")?.as_u64()? as usize,
    })
}

/// YouTube sends the plan for its video ads along with each video, from the same servers, so addresses can't tell
/// them apart. This takes the plan out before the player reads it. On any other site it ends at the first line.
pub const VIDEO_ADS: &str = r#"(() => {
  if (!/(^|\.)youtube(-nocookie)?\.com$/.test(location.hostname)) return;
  const plan = ['adPlacements', 'adSlots', 'playerAds', 'adBreakHeartbeatParams'];
  const strip = o => { if (o && typeof o === 'object') for (const k of plan) if (k in o) delete o[k]; };
  const clean = data => {
    try {
      for (const d of Array.isArray(data) ? data.slice(0, 20) : [data]) {
        if (!d || typeof d !== 'object') continue;
        strip(d);
        strip(d.playerResponse);
        // Shorts: whole entries in the sequence are ads.
        for (const s of [d, d.reelWatchSequenceResponse])
          if (Array.isArray(s?.entries)) s.entries = s.entries.filter(e => !e?.command?.reelWatchEndpoint?.adClientParams?.isAd);
      }
    } catch {}
    return data;
  };
  let first;
  Object.defineProperty(window, 'ytInitialPlayerResponse', { configurable: true, enumerable: true, get: () => first, set: v => { first = clean(v); } });
  JSON.parse = new Proxy(JSON.parse, { apply: (f, self, args) => clean(Reflect.apply(f, self, args)) });
  Response.prototype.json = new Proxy(Response.prototype.json, { apply: (f, self, args) => Reflect.apply(f, self, args).then(clean) });
})()"#;

/// The engine darkens pages, except those that say they have a dark look of their own. Some of those are light all the
/// same, for example because light was chosen in an account. Taking back what such a page says lets the engine darken it.
pub const DARKEN: &str = r#"(() => {
  if (!matchMedia('(prefers-color-scheme: dark)').matches) return;
  const light = e => {
    const c = e && /^rgba?\((\d+), (\d+), (\d+)(?:, ([\d.]+))?\)$/.exec(getComputedStyle(e).backgroundColor);
    return !c || c[4] !== undefined && +c[4] < 0.5 ? undefined : (c[1] * 299 + c[2] * 587 + c[3] * 114) / 1000 > 150;
  };
  const says = /\bdark\b/.test(getComputedStyle(document.documentElement).colorScheme) ||
    /\bdark\b/.test(document.querySelector('meta[name="color-scheme"]')?.content || '');
  if (!says || (light(document.body) ?? light(document.documentElement)) !== true) return;
  document.querySelectorAll('meta[name="color-scheme"]').forEach(m => { m.content = 'light'; });
  const s = new CSSStyleSheet();
  s.replaceSync(':root { color-scheme: light !important }');
  document.adoptedStyleSheets = [...document.adoptedStyleSheets, s];
})()"#;

/// Not a `<style>` element, which many sites' security rules forbid.
pub fn add_css(css: &str) -> String {
    format!(
        "(() => {{ const s = new CSSStyleSheet(); s.replaceSync({}); document.adoptedStyleSheets = [...document.adoptedStyleSheets, s]; }})()",
        Value::from(css)
    )
}

/// Whether the page shows a message asking to turn off ad blocking. Answers true or false; nothing it reads leaves
/// the page. It looks only at short pieces of visible text outside links, and gives up on very long pages.
pub const OBJECTS: &str = r#"(() => {
  const blocker = /\bad[\s-]?block|\bblocks? ads\b|blocking ads|\bad[\s-]?free extension/i;
  const request = /turn(ing)?[^.]{0,20}\boff\b|switch[^.]{0,20}\boff\b|disabl|de-?activat|\bpaus(e|ing)\b|white-?list|allow-?list|allow (the )?ads|unblock|detected|remove your/i;
  if (!document.body) return false;
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n = 0, t; n < 30000 && (t = walk.nextNode()); n++) {
    if (t.length < 7 || t.length > 600 || !blocker.test(t.data)) continue;
    let e = t.parentElement;
    if (!e || e.closest('script, style, noscript, template, a, nav, code, textarea')) continue;
    // The message may be split over a few elements, such as a word in bold.
    for (let up = 0; up < 3 && e && e.textContent.length <= 600; up++, e = e.parentElement)
      if (request.test(e.textContent)) { if (e.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return true; break; }
  }
  return false;
})()"#;

/// Scrolls down once the page is tall enough, and gives up if the user starts using it first.
pub fn scroll_to(y: u32) -> String {
    format!(
        r#"(() => {{
  const end = Date.now() + 6000; let stop = false;
  for (const e of ['wheel', 'touchstart', 'keydown', 'mousedown'])
    addEventListener(e, () => {{ stop = true; }}, {{ once: true, passive: true, capture: true }});
  const go = () => {{
    if (stop) return;
    const r = document.scrollingElement;
    if (r && r.scrollHeight - innerHeight >= {y}) {{
      scrollTo({{ top: {y}, behavior: 'instant' }});
      if (document.readyState === 'complete') return;
    }}
    if (Date.now() < end) setTimeout(go, 50);
  }};
  go();
}})()"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_messages_count_as_swipes() {
        let said = |name: &str, what: &str| read_swipe(&serde_json::json!({ "name": name, "payload": what }).to_string());
        assert!(matches!(said(&swipe_world(), "back"), Some(Step::Back)));
        assert!(matches!(said(&swipe_world(), "forward"), Some(Step::Forward)));
        assert!(said(&swipe_world(), "https://x/").is_none() && said("other", "back").is_none() && read_swipe("").is_none());
    }

    #[test]
    fn reads_what_the_page_says() {
        assert_eq!(read_answer("[true,false,false,false,12,null]"), Some(PageFacts { unsaved: true, scroll: 12, ..Default::default() }));
        assert_eq!(read_answer("[false,false,false,false,0,255]").unwrap().color, Some(255));
        assert_eq!(read_answer("[false,false,false,false,0,99999999999]").unwrap().color, None);
        assert_eq!(read_answer("null"), None);
        assert_eq!(read_answer(r#"[1,2,"x"]"#), None);
        assert_eq!(read_answer("not json"), None);
    }

    #[test]
    fn reads_the_engine_history() {
        let h = read_history(r#"{"currentIndex":1,"entries":[{"id":2,"url":"a","title":"A"},{"id":3,"url":"b"}]}"#).unwrap();
        assert_eq!((h.index, h.entries.len(), h.entries[0].title.as_str()), (1, 2, "A"));
        assert_eq!(read_history("{}"), None);
    }

    #[test]
    fn styles_cannot_break_out_of_their_script() {
        assert!(add_css("a[b=\"c\"]\\\n").contains(r#"replaceSync("a[b=\"c\"]\\\n")"#));
    }

    #[test]
    fn scripts_use_the_same_private_name() {
        assert!(tracker().contains(name()) && question().contains(name()));
        assert!(!tracker().contains("NAME") && !question().contains("NAME"));
    }
}
