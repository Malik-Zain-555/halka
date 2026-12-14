//! Positions of everything in the top bar, in physical pixels.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn centre(&self) -> i32 {
        self.x + self.w / 2
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Tab(usize),
    TabClose(usize),
    TabAudio(usize),
    NewTab,
    Back,
    Forward,
    Reload,
    Address,
    BlockedPopup,
    Minimize,
    Maximize,
    Close,
    /// Empty title-bar space: drags the window.
    Drag,
    Nothing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabShape {
    pub pinned: bool,
    /// Shows a speaker: playing sound, or muted.
    pub audio: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ChromeInput<'a> {
    pub width: i32,
    pub scale: f32,
    pub tabs: &'a [TabShape],
    pub active: usize,
    /// How far the tab strip is scrolled. Out-of-range values are corrected.
    pub scroll: i32,
    pub blocked_popup: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabSlot {
    pub rect: Rect,
    pub icon: Rect,
    pub title: Rect,
    pub audio: Option<Rect>,
    pub close: Option<Rect>,
    pub pinned: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChromeLayout {
    pub tabs: Vec<TabSlot>,
    /// Tabs are only visible and clickable inside this area.
    pub strip: Rect,
    pub scroll: i32,
    pub max_scroll: i32,
    pub new_tab: Rect,
    pub back: Rect,
    pub forward: Rect,
    pub reload: Rect,
    pub address: Rect,
    pub blocked_popup: Option<Rect>,
    pub minimize: Rect,
    pub maximize: Rect,
    pub close: Rect,
    pub strip_height: i32,
    /// Where the page starts.
    pub height: i32,
}

const STRIP: f32 = 40.0;
const TOOLBAR: f32 = 44.0;
const CAPTION_BUTTON: f32 = 46.0;
const TAB_MAX: f32 = 240.0;
const TAB_MIN: f32 = 44.0;
const TAB_PINNED: f32 = 40.0;
/// Narrower tabs only show a close button when active, so a click to select can't close.
const TAB_ROOMY: f32 = 96.0;
const DRAG_SPACE: f32 = 40.0;
const ICON: f32 = 16.0;
const SMALL_BUTTON: f32 = 20.0;
const POPUP_LABEL: f32 = 124.0;

pub fn chrome_layout(input: &ChromeInput) -> ChromeLayout {
    let width = input.width;
    let px = |v: f32| (v * input.scale).round() as i32;
    let strip_h = px(STRIP);
    let caption = px(CAPTION_BUTTON);
    let caption_button = |from_right: i32| Rect { x: width - caption * from_right, y: 0, w: caption, h: strip_h };

    let left = px(8.0);
    let gap = px(4.0);
    let tab_top = px(6.0);
    let tab_h = strip_h - tab_top;
    let plus = px(28.0);
    let strip_w = (width - caption * 3 - px(DRAG_SPACE) - plus - gap - left).max(0);

    let pinned_w = px(TAB_PINNED);
    let pinned = input.tabs.iter().filter(|t| t.pinned).count() as i32;
    let normal = input.tabs.len() as i32 - pinned;
    let room = strip_w - pinned * (pinned_w + gap) - gap * (normal - 1).max(0);
    let normal_w = (room / normal.max(1)).clamp(px(TAB_MIN), px(TAB_MAX));
    let total = pinned * (pinned_w + gap) + normal * (normal_w + gap) - gap;
    let total = total.max(0);
    let max_scroll = (total - strip_w).max(0);
    let scroll = input.scroll.clamp(0, max_scroll);

    let mut x = left - scroll;
    let mut tabs = Vec::with_capacity(input.tabs.len());
    for (i, shape) in input.tabs.iter().enumerate() {
        let w = if shape.pinned { pinned_w } else { normal_w };
        tabs.push(tab_slot(Rect { x, y: tab_top, w, h: tab_h }, *shape, i == input.active, &px));
        x += w + gap;
    }

    let size = px(32.0);
    let top = strip_h + (px(TOOLBAR) - size) / 2;
    let nav = |i: i32| Rect { x: left + i * (size + gap), y: top, w: size, h: size };
    let address_x = nav(3).x + gap;
    let address = Rect { x: address_x, y: top, w: (width - address_x - left).max(0), h: size };
    let label = px(POPUP_LABEL);
    ChromeLayout {
        tabs,
        strip: Rect { x: left, y: 0, w: strip_w, h: strip_h },
        scroll,
        max_scroll,
        new_tab: Rect { x: left + total.min(strip_w) + gap, y: tab_top + (tab_h - plus) / 2, w: plus, h: plus },
        back: nav(0),
        forward: nav(1),
        reload: nav(2),
        address,
        blocked_popup: (input.blocked_popup && address.w > label * 2)
            .then(|| Rect { x: address.right() - label, w: label, ..address }),
        minimize: caption_button(3),
        maximize: caption_button(2),
        close: caption_button(1),
        strip_height: strip_h,
        height: strip_h + px(TOOLBAR),
    }
}

fn tab_slot(rect: Rect, shape: TabShape, active: bool, px: &dyn Fn(f32) -> i32) -> TabSlot {
    let icon = px(ICON);
    let small = px(SMALL_BUTTON);
    let pad = px(8.0);
    let centred = |x: i32, size: i32| Rect { x, y: rect.y + (rect.h - size) / 2, w: size, h: size };
    let roomy = rect.w >= px(TAB_ROOMY);
    if shape.pinned || !roomy {
        // Only one thing fits. The active tab's close button matters most, except on pinned tabs.
        let middle = centred(rect.centre() - small / 2, small);
        let close = (active && !shape.pinned).then_some(middle);
        return TabSlot {
            rect,
            icon: if close.is_some() { Rect::default() } else { centred(rect.centre() - icon / 2, icon) },
            title: Rect::default(),
            audio: None,
            close,
            pinned: shape.pinned,
        };
    }
    let close = centred(rect.right() - pad / 2 - small, small);
    let audio = shape.audio.then(|| centred(close.x - small, small));
    let icon = centred(rect.x + pad, icon);
    let title_x = icon.right() + pad;
    let title_end = audio.map_or(close.x, |a| a.x) - px(2.0);
    TabSlot {
        rect,
        icon,
        title: Rect { x: title_x, w: (title_end - title_x).max(0), ..rect },
        audio,
        close: Some(close),
        pinned: false,
    }
}

impl ChromeLayout {
    pub fn hit(&self, x: i32, y: i32) -> Hit {
        for (r, hit) in [
            (self.close, Hit::Close),
            (self.maximize, Hit::Maximize),
            (self.minimize, Hit::Minimize),
            (self.new_tab, Hit::NewTab),
            (self.back, Hit::Back),
            (self.forward, Hit::Forward),
            (self.reload, Hit::Reload),
            (self.blocked_popup.unwrap_or_default(), Hit::BlockedPopup),
            (self.address, Hit::Address),
        ] {
            if r.contains(x, y) {
                return hit;
            }
        }
        if self.strip.contains(x, y) {
            for (i, t) in self.tabs.iter().enumerate() {
                if t.close.is_some_and(|r| r.contains(x, y)) {
                    return Hit::TabClose(i);
                }
                if t.audio.is_some_and(|r| r.contains(x, y)) {
                    return Hit::TabAudio(i);
                }
                if t.rect.contains(x, y) {
                    return Hit::Tab(i);
                }
            }
        }
        if (0..self.strip_height).contains(&y) { Hit::Drag } else { Hit::Nothing }
    }

    /// The scroll position nearest the current one that shows the whole tab.
    pub fn scroll_to_show(&self, index: usize) -> i32 {
        let Some(t) = self.tabs.get(index) else { return self.scroll };
        let right = (t.rect.right() - self.strip.right()).max(0);
        let left = (self.strip.x - t.rect.x).max(0);
        (self.scroll + if left > 0 { -left } else { right }).clamp(0, self.max_scroll)
    }

    /// Where a dragged tab belongs when its middle is at `centre`. Pinned tabs only swap with pinned ones.
    pub fn drop_index(&self, dragged: usize, centre: i32) -> usize {
        let Some(me) = self.tabs.get(dragged) else { return dragged };
        (0..self.tabs.len())
            .filter(|i| self.tabs[*i].pinned == me.pinned)
            .min_by_key(|i| (self.tabs[*i].rect.centre() - centre).abs())
            .unwrap_or(dragged)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(width: i32, scale: f32, tabs: &[TabShape], active: usize, scroll: i32) -> ChromeLayout {
        chrome_layout(&ChromeInput { width, scale, tabs, active, scroll, blocked_popup: false })
    }
    const PLAIN: TabShape = TabShape { pinned: false, audio: false };
    const PINNED: TabShape = TabShape { pinned: true, audio: false };

    #[test]
    fn nothing_overlaps_at_any_size_or_scale() {
        for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
            for width_dip in [420, 600, 1280, 3840] {
                for count in [1, 5, 60] {
                    let mut shapes = vec![PINNED; count / 5];
                    shapes.resize(count, TabShape { audio: true, ..PLAIN });
                    let l = layout((width_dip as f32 * scale) as i32, scale, &shapes, count - 1, i32::MAX);
                    for pair in l.tabs.windows(2) {
                        assert!(pair[0].rect.right() < pair[1].rect.x);
                    }
                    for t in &l.tabs {
                        let parts = [Some(t.icon), Some(t.title), t.audio, t.close];
                        let parts: Vec<Rect> = parts.into_iter().flatten().filter(|r| r.w > 0).collect();
                        assert!(parts.windows(2).all(|p| p[0].right() <= p[1].x), "{t:?}");
                        assert!(parts.iter().all(|p| p.x >= t.rect.x && p.right() <= t.rect.right()));
                    }
                    assert!(l.new_tab.x >= l.strip.x && l.new_tab.right() < l.minimize.x);
                    assert!(l.tabs[count - 1].rect.right() <= l.strip.right(), "scrolled to the end, last tab shows");
                    assert!(l.address.w > 0 && l.reload.right() <= l.address.x);
                    assert_eq!(l.close.right(), (width_dip as f32 * scale) as i32);
                }
            }
        }
    }

    #[test]
    fn hits() {
        let l = layout(1280, 1.0, &[PLAIN, PLAIN], 0, 0);
        assert_eq!(l.hit(1279, 0), Hit::Close, "the screen corner must close a maximised window");
        assert_eq!(l.hit(20, 20), Hit::Tab(0));
        assert_eq!(l.hit(260, 20), Hit::Tab(1));
        let c = l.tabs[1].close.unwrap();
        assert_eq!(l.hit(c.centre(), 22), Hit::TabClose(1));
        assert_eq!(l.hit(l.new_tab.centre(), 22), Hit::NewTab);
        assert_eq!(l.hit(700, 20), Hit::Drag);
        assert_eq!(l.hit(l.address.x + 5, l.address.y + 5), Hit::Address);
        assert_eq!(l.hit(700, 500), Hit::Nothing);
    }

    #[test]
    fn tabs_scrolled_out_of_view_cannot_be_clicked() {
        let l = layout(800, 1.0, &[PLAIN; 60], 0, 0);
        assert!(l.max_scroll > 0);
        for x in l.strip.right()..l.minimize.x {
            assert!(!matches!(l.hit(x, 20), Hit::Tab(_) | Hit::TabClose(_)), "x={x}");
        }
    }

    #[test]
    fn narrow_background_tabs_have_no_close_button() {
        let l = layout(1280, 1.0, &[PLAIN; 40], 3, 0);
        assert!(l.tabs[3].close.is_some());
        assert!(l.tabs.iter().enumerate().all(|(i, t)| i == 3 || t.close.is_none()));
    }

    #[test]
    fn scrolling_shows_the_active_tab() {
        for target in [0, 30, 59] {
            for start in [0, 900, i32::MAX] {
                let l = layout(800, 1.0, &[PLAIN; 60], target, start);
                let l = layout(800, 1.0, &[PLAIN; 60], target, l.scroll_to_show(target));
                let r = l.tabs[target].rect;
                assert!(r.x >= l.strip.x && r.right() <= l.strip.right(), "{target} {start}");
            }
        }
        let l = layout(1280, 1.0, &[PLAIN; 2], 1, 0);
        assert_eq!(l.scroll_to_show(1), 0);
    }

    #[test]
    fn dragging_finds_the_slot_and_respects_pins() {
        let l = layout(1280, 1.0, &[PINNED, PINNED, PLAIN, PLAIN, PLAIN], 2, 0);
        assert_eq!(l.drop_index(2, l.tabs[4].rect.centre()), 4);
        assert_eq!(l.drop_index(2, 0), 2);
        assert_eq!(l.drop_index(0, 5000), 1);
        assert_eq!(l.drop_index(99, 0), 99);
    }

    #[test]
    fn tiny_windows_do_not_panic() {
        layout(0, 1.0, &[], 0, 0);
        layout(100, 2.0, &[PLAIN; 50], 0, 5).hit(50, 10);
    }

    #[test]
    fn popup_label_sits_inside_the_address_bar() {
        let l = chrome_layout(&ChromeInput { width: 1280, scale: 1.0, tabs: &[PLAIN], blocked_popup: true, ..Default::default() });
        let p = l.blocked_popup.unwrap();
        assert_eq!(p.right(), l.address.right());
        assert_eq!(l.hit(p.centre(), p.y + 5), Hit::BlockedPopup);
    }
}
