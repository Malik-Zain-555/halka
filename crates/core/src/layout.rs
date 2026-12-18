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
    /// Switches between top tabs and the sidebar.
    ToggleLayout,
    /// Shrinks the sidebar to icons, or widens it again.
    ToggleSidebar,
    Back,
    Forward,
    Reload,
    Address,
    /// Bookmarks the page.
    Star,
    /// Asks Google's AI Mode.
    AiMode,
    /// Choices for the site of the page.
    Site,
    /// The page's size, when it isn't the usual one. Clicking goes back to that.
    Zoom,
    /// Ads are allowed on this site. Clicking blocks them again.
    AdsAllowed,
    Downloads,
    Menu,
    /// An item on the bookmarks bar.
    BarItem(usize),
    /// The items that don't fit.
    BarMore,
    BlockedPopup,
    /// A button on the bar that asks something about the page.
    AskButton(usize),
    AskClose,
    Minimize,
    Maximize,
    Close,
    /// Empty title-bar space: drags the window.
    Drag,
    Nothing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Top,
    Sidebar,
    /// Icons only.
    SidebarNarrow,
}

impl Mode {
    pub fn is_sidebar(self) -> bool {
        self != Mode::Top
    }
    pub fn sidebar_width(self, scale: f32) -> i32 {
        let width = match self {
            Mode::Top => 0.0,
            Mode::Sidebar => SIDEBAR,
            Mode::SidebarNarrow => SIDEBAR_NARROW,
        };
        (width * scale).round() as i32
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabShape {
    pub pinned: bool,
    /// Shows a speaker: playing sound, or muted.
    pub audio: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ChromeInput<'a> {
    pub mode: Mode,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
    pub tabs: &'a [TabShape],
    pub active: usize,
    /// The tab under the mouse.
    pub hovered: Option<usize>,
    /// How far the tab strip is scrolled. Out-of-range values are corrected.
    pub scroll: i32,
    pub blocked_popup: bool,
    /// There is a page that can be bookmarked.
    pub star: bool,
    /// The AI Mode button.
    pub ai_mode: bool,
    /// The page belongs to a site, which can have choices of its own.
    pub site: bool,
    /// The page isn't shown at its usual size.
    pub zoom: bool,
    pub ads_allowed: bool,
    /// Something was downloaded since the start.
    pub downloads: bool,
    /// The bookmarks bar, given as how wide each item wants to be. `None` hides it.
    pub bar: Option<&'a [i32]>,
    /// The bar that asks something about the page, given as how wide each button wants to be.
    pub ask: Option<&'a [i32]>,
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
    pub mode: Mode,
    pub tabs: Vec<TabSlot>,
    /// Tabs are only visible and clickable inside this area.
    pub strip: Rect,
    pub scroll: i32,
    pub max_scroll: i32,
    pub new_tab: Rect,
    /// The whole sidebar, when there is one.
    pub sidebar: Option<Rect>,
    pub toggle_layout: Rect,
    pub toggle_sidebar: Option<Rect>,
    pub back: Rect,
    pub forward: Rect,
    pub reload: Rect,
    pub address: Rect,
    pub star: Option<Rect>,
    pub ai_mode: Option<Rect>,
    pub site: Option<Rect>,
    pub blocked_popup: Option<Rect>,
    pub zoom: Option<Rect>,
    pub ads_allowed: Option<Rect>,
    pub downloads: Option<Rect>,
    pub menu: Rect,
    /// The bookmarks bar, its items in order (those that fit), and the button for the rest.
    pub bar: Option<Rect>,
    pub bar_items: Vec<Rect>,
    pub bar_more: Option<Rect>,
    /// The bar that asks something, below the bookmarks bar, with its buttons in order.
    pub ask: Option<Rect>,
    pub ask_buttons: Vec<Rect>,
    pub ask_close: Option<Rect>,
    pub minimize: Rect,
    pub maximize: Rect,
    pub close: Rect,
    pub strip_height: i32,
    /// Height of everything above the page.
    pub height: i32,
    pub page: Rect,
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
/// The close button on a tab that shows only its icon.
const CORNER_BUTTON: f32 = 16.0;
const POPUP_LABEL: f32 = 124.0;
const ZOOM_LABEL: f32 = 48.0;
const ADS_LABEL: f32 = 88.0;
/// A sparkle and "AI Mode".
const AI_LABEL: f32 = 84.0;
/// In a smaller address bar the text needs the room more.
const ADDRESS_ROOMY: f32 = 160.0;
const SIDEBAR: f32 = 240.0;
const SIDEBAR_NARROW: f32 = 52.0;
const ROW: f32 = 36.0;
const ROW_GAP: f32 = 2.0;
const BAR: f32 = 32.0;
const BAR_ITEM_MAX: f32 = 180.0;
const ASK: f32 = 44.0;

pub fn chrome_layout(input: &ChromeInput) -> ChromeLayout {
    if input.mode.is_sidebar() { sidebar_layout(input) } else { top_layout(input) }
}

fn top_layout(input: &ChromeInput) -> ChromeLayout {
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

    let (bar_row, items, more) = bookmarks_bar(input, strip_h + px(TOOLBAR), width);
    let height = strip_h + px(TOOLBAR) + bar_row.map_or(0, |r| r.h);
    let (ask, ask_buttons, ask_close) = ask_bar(input, height);
    let height = height + ask.map_or(0, |r| r.h);
    let bar = toolbar(input, strip_h, width - left);
    ChromeLayout {
        bar: bar_row,
        bar_items: items,
        bar_more: more,
        ask,
        ask_buttons,
        ask_close,
        mode: input.mode,
        tabs,
        strip: Rect { x: left, y: 0, w: strip_w, h: strip_h },
        scroll,
        max_scroll,
        new_tab: Rect { x: left + total.min(strip_w) + gap, y: tab_top + (tab_h - plus) / 2, w: plus, h: plus },
        sidebar: None,
        toggle_sidebar: None,
        minimize: caption_button(3),
        maximize: caption_button(2),
        close: caption_button(1),
        strip_height: strip_h,
        height,
        page: Rect { x: 0, y: height, w: width, h: (input.height - height).max(0) },
        ..bar
    }
}

/// One row on top with the toolbar and window buttons, tabs down the left side.
fn sidebar_layout(input: &ChromeInput) -> ChromeLayout {
    let width = input.width;
    let px = |v: f32| (v * input.scale).round() as i32;
    let (bar_row, items, more) = bookmarks_bar(input, px(TOOLBAR), width);
    let top = px(TOOLBAR) + bar_row.map_or(0, |r| r.h);
    let (ask, ask_buttons, ask_close) = ask_bar(input, top);
    let top = top + ask.map_or(0, |r| r.h);
    let caption = px(CAPTION_BUTTON);
    let caption_button = |from_right: i32| Rect { x: width - caption * from_right, y: 0, w: caption, h: px(TOOLBAR) };
    let narrow = input.mode == Mode::SidebarNarrow;
    let sidebar = Rect { x: 0, y: top, w: input.mode.sidebar_width(input.scale), h: (input.height - top).max(0) };

    let (pad, gap, row) = (px(8.0), px(ROW_GAP), px(ROW));
    let row_rect = |y: i32| Rect { x: pad, y, w: sidebar.w - pad * 2, h: row };
    // At the bottom, always in view: the button that narrows the sidebar.
    let footer = row_rect(sidebar.y + sidebar.h - row - pad);
    let list_top = top + px(4.0);
    let list_h = (footer.y - gap * 2 - row - gap - list_top).max(0);

    let pinned = input.tabs.iter().filter(|t| t.pinned).count();
    // Sets pinned tabs apart from the rest.
    let divider = if pinned > 0 && pinned < input.tabs.len() { px(10.0) } else { 0 };
    let count = input.tabs.len() as i32;
    let total = (count * (row + gap) - gap).max(0) + divider;
    let max_scroll = (total - list_h).max(0);
    let scroll = input.scroll.clamp(0, max_scroll);

    let tabs = input.tabs.iter().enumerate().map(|(i, shape)| {
        let below_pins = if i >= pinned { divider } else { 0 };
        let rect = row_rect(list_top - scroll + i as i32 * (row + gap) + below_pins);
        if narrow {
            let icon = px(ICON);
            let icon = Rect { x: rect.centre() - icon / 2, y: rect.y + (rect.h - icon) / 2, w: icon, h: icon };
            // Sits beside the icon, partly outside the tab, so aiming at the icon can't hit it.
            let size = px(CORNER_BUTTON);
            let close = (!shape.pinned && (i == input.active || input.hovered == Some(i)))
                .then(|| Rect { x: icon.right(), y: rect.y, w: size, h: size });
            return TabSlot { rect, icon, close, pinned: shape.pinned, ..Default::default() };
        }
        let mut slot = tab_slot(rect, TabShape { pinned: false, ..*shape }, i == input.active, &px);
        slot.pinned = shape.pinned;
        if shape.pinned && let Some(close) = slot.close.take() {
            // A pinned tab isn't closed by a stray click, so its title gets the space.
            slot.title.w = slot.audio.map_or(close.right(), |a| a.x) - slot.title.x;
        }
        slot
    });
    ChromeLayout {
        mode: input.mode,
        tabs: tabs.collect(),
        strip: Rect { x: 0, y: list_top, w: sidebar.w, h: list_h },
        scroll,
        max_scroll,
        new_tab: row_rect(list_top + total.min(list_h) + gap),
        toggle_sidebar: Some(footer),
        minimize: caption_button(3),
        maximize: caption_button(2),
        close: caption_button(1),
        strip_height: px(TOOLBAR),
        height: top,
        page: Rect { x: sidebar.w, y: top, w: (width - sidebar.w).max(0), h: sidebar.h },
        bar: bar_row,
        bar_items: items,
        bar_more: more,
        ask,
        ask_buttons,
        ask_close,
        sidebar: Some(sidebar),
        ..toolbar(input, 0, width - caption * 3 - px(DRAG_SPACE))
    }
}

/// The row under the toolbar, starting at `y`: as many items as fit, then a button for the rest.
fn bookmarks_bar(input: &ChromeInput, y: i32, width: i32) -> (Option<Rect>, Vec<Rect>, Option<Rect>) {
    let Some(wanted) = input.bar else { return (None, Vec::new(), None) };
    let px = |v: f32| (v * input.scale).round() as i32;
    let row = Rect { x: 0, y, w: width, h: px(BAR) };
    let (left, gap, h) = (px(8.0), px(2.0), px(28.0));
    let item_y = y + (row.h - h) / 2;
    let more_w = px(28.0);
    let end = width - left;
    let mut items = Vec::new();
    let mut x = left;
    for (i, w) in wanted.iter().enumerate() {
        let w = (*w).clamp(h, px(BAR_ITEM_MAX));
        // The last item doesn't need room left for the button.
        let room = if i + 1 == wanted.len() { end } else { end - more_w - gap };
        if x + w > room {
            break;
        }
        items.push(Rect { x, y: item_y, w, h });
        x += w + gap;
    }
    let more = (items.len() < wanted.len()).then(|| Rect { x: end - more_w, y: item_y, w: more_w, h });
    (Some(row), items, more)
}

/// A row across the window starting at `y`, with buttons and a cross at its right end.
fn ask_bar(input: &ChromeInput, y: i32) -> (Option<Rect>, Vec<Rect>, Option<Rect>) {
    let Some(wanted) = input.ask else { return (None, Vec::new(), None) };
    let px = |v: f32| (v * input.scale).round() as i32;
    let row = Rect { x: 0, y, w: input.width, h: px(ASK) };
    let (gap, h) = (px(8.0), px(30.0));
    let at = y + (row.h - h) / 2;
    let close = Rect { x: input.width - gap - h, y: at, w: h, h };
    let mut right = close.x - gap;
    let mut buttons: Vec<Rect> = wanted.iter().rev().map(|w| {
        let r = Rect { x: right - w, y: at, w: *w, h };
        right = r.x - gap;
        r
    }).collect();
    buttons.reverse();
    (Some(row), buttons, Some(close))
}

/// The buttons and address bar, in a row starting at `y` and ending at `right`.
fn toolbar(input: &ChromeInput, y: i32, right: i32) -> ChromeLayout {
    let px = |v: f32| (v * input.scale).round() as i32;
    let (left, gap, size) = (px(8.0), px(4.0), px(32.0));
    let top = y + (px(TOOLBAR) - size) / 2;
    let button = |i: i32| Rect { x: left + i * (size + gap), y: top, w: size, h: size };
    let address_x = button(4).x + gap;
    let menu = Rect { x: right - size, y: top, w: size, h: size };
    let downloads = input.downloads.then(|| Rect { x: menu.x - gap - size, ..menu });
    let address = Rect { x: address_x, y: top, w: (downloads.unwrap_or(menu).x - gap - address_x).max(0), h: size };
    let star = (input.star && address.w > px(ADDRESS_ROOMY)).then(|| Rect { x: address.right() - size, w: size, ..address });
    let end = star.map_or(address.right(), |s| s.x);
    let ai_mode = (input.ai_mode && address.w > px(ADDRESS_ROOMY)).then(|| Rect { x: end - px(AI_LABEL), w: px(AI_LABEL), ..address });
    let end = ai_mode.map_or(end, |a| a.x);
    let zoom = (input.zoom && address.w > px(ADDRESS_ROOMY)).then(|| Rect { x: end - px(ZOOM_LABEL), w: px(ZOOM_LABEL), ..address });
    let end = zoom.map_or(end, |z| z.x);
    let ads = px(ADS_LABEL);
    let ads_allowed = (input.ads_allowed && address.w > ads * 3).then(|| Rect { x: end - ads, w: ads, ..address });
    let end = ads_allowed.map_or(end, |a| a.x);
    let site = (input.site && address.w > px(ADDRESS_ROOMY)).then_some(Rect { w: size, ..address });
    let label = px(POPUP_LABEL);
    ChromeLayout {
        toggle_layout: button(0),
        back: button(1),
        forward: button(2),
        reload: button(3),
        address,
        blocked_popup: (input.blocked_popup && address.w > label * 2)
            .then(|| Rect { x: end - label, w: label, ..address }),
        star,
        ai_mode,
        site,
        zoom,
        ads_allowed,
        downloads,
        menu,
        ..Default::default()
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
            (self.toggle_layout, Hit::ToggleLayout),
            (self.toggle_sidebar.unwrap_or_default(), Hit::ToggleSidebar),
            (self.back, Hit::Back),
            (self.forward, Hit::Forward),
            (self.reload, Hit::Reload),
            (self.menu, Hit::Menu),
            (self.downloads.unwrap_or_default(), Hit::Downloads),
            (self.star.unwrap_or_default(), Hit::Star),
            (self.ai_mode.unwrap_or_default(), Hit::AiMode),
            (self.zoom.unwrap_or_default(), Hit::Zoom),
            (self.ads_allowed.unwrap_or_default(), Hit::AdsAllowed),
            (self.site.unwrap_or_default(), Hit::Site),
            (self.blocked_popup.unwrap_or_default(), Hit::BlockedPopup),
            (self.bar_more.unwrap_or_default(), Hit::BarMore),
            (self.address, Hit::Address),
            (self.ask_close.unwrap_or_default(), Hit::AskClose),
        ] {
            if r.contains(x, y) {
                return hit;
            }
        }
        if let Some(i) = self.bar_items.iter().position(|r| r.contains(x, y)) {
            return Hit::BarItem(i);
        }
        if let Some(i) = self.ask_buttons.iter().position(|r| r.contains(x, y)) {
            return Hit::AskButton(i);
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

    /// Start and end of `r` in the direction the tabs run: down the sidebar, or across the top.
    pub fn along(&self, r: Rect) -> (i32, i32) {
        if self.mode.is_sidebar() { (r.y, r.y + r.h) } else { (r.x, r.right()) }
    }

    /// The scroll position nearest the current one that shows the whole tab.
    pub fn scroll_to_show(&self, index: usize) -> i32 {
        let Some(t) = self.tabs.get(index) else { return self.scroll };
        let (tab, strip) = (self.along(t.rect), self.along(self.strip));
        let after = (tab.1 - strip.1).max(0);
        let before = (strip.0 - tab.0).max(0);
        (self.scroll + if before > 0 { -before } else { after }).clamp(0, self.max_scroll)
    }

    /// Where a dragged tab belongs when its middle is at `centre`. Pinned tabs only swap with pinned ones.
    pub fn drop_index(&self, dragged: usize, centre: i32) -> usize {
        let Some(me) = self.tabs.get(dragged) else { return dragged };
        let middle = |r: Rect| (self.along(r).0 + self.along(r).1) / 2;
        (0..self.tabs.len())
            .filter(|i| self.tabs[*i].pinned == me.pinned)
            .min_by_key(|i| (middle(self.tabs[*i].rect) - centre).abs())
            .unwrap_or(dragged)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(width: i32, scale: f32, tabs: &[TabShape], active: usize, scroll: i32) -> ChromeLayout {
        chrome_layout(&ChromeInput { width, height: 800, scale, tabs, active, scroll, ..Default::default() })
    }
    fn side(mode: Mode, height: i32, tabs: &[TabShape], active: usize, scroll: i32) -> ChromeLayout {
        chrome_layout(&ChromeInput { mode, width: 1280, height, scale: 1.0, tabs, active, scroll, ..Default::default() })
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
                    assert!(l.address.w > 0 && l.reload.right() <= l.address.x && l.address.right() < l.menu.x);
                    assert!(l.menu.right() <= l.close.right());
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
        side(Mode::Sidebar, 0, &[PLAIN; 9], 0, 99).hit(10, 60);
        side(Mode::SidebarNarrow, 90, &[], 0, 0).hit(10, 60);
        layout(100, 2.0, &[PLAIN; 50], 0, 5).hit(50, 10);
    }

    #[test]
    fn the_sidebar_takes_its_width_from_the_page_and_no_more() {
        for (mode, w) in [(Mode::Sidebar, 240), (Mode::SidebarNarrow, 52)] {
            let l = side(mode, 800, &[PLAIN; 3], 0, 0);
            assert_eq!(l.page, Rect { x: w, y: 44, w: 1280 - w, h: 756 });
            assert_eq!(l.sidebar.unwrap().right(), l.page.x);
            assert!(l.address.right() < l.menu.x && l.menu.right() < l.minimize.x && l.address.w > 0);
        }
        assert_eq!(layout(1280, 1.0, &[PLAIN], 0, 0).page, Rect { x: 0, y: 84, w: 1280, h: 716 });
    }

    #[test]
    fn sidebar_rows_do_not_overlap_and_the_buttons_stay_in_view() {
        for mode in [Mode::Sidebar, Mode::SidebarNarrow] {
            for count in [1, 5, 80] {
                let mut shapes = vec![TabShape { pinned: true, audio: true }; count / 4];
                shapes.resize(count, TabShape { pinned: false, audio: true });
                let l = side(mode, 700, &shapes, count - 1, i32::MAX);
                assert!(l.tabs.windows(2).all(|p| p[0].rect.y + p[0].rect.h < p[1].rect.y));
                let last = l.tabs[count - 1].rect;
                assert!(last.y + last.h <= l.strip.y + l.strip.h, "{mode:?} {count}");
                assert!(l.new_tab.y >= l.strip.y + l.strip.h.min(last.y + last.h - l.strip.y));
                let footer = l.toggle_sidebar.unwrap();
                assert!(l.new_tab.y + l.new_tab.h <= footer.y && footer.y + footer.h <= 700);
                for t in &l.tabs {
                    let parts = [Some(t.icon), Some(t.title), t.audio, t.close].into_iter().flatten().filter(|r| r.w > 0);
                    let parts: Vec<Rect> = parts.collect();
                    assert!(parts.windows(2).all(|p| p[0].right() <= p[1].x), "{t:?}");
                    // The icon-only close button may stick out of the tab, but not out of the sidebar.
                    let end = if mode == Mode::SidebarNarrow { l.page.x } else { t.rect.right() };
                    assert!(parts.iter().all(|p| p.x >= t.rect.x && p.right() <= end));
                    assert!(!(t.pinned && t.close.is_some()));
                }
            }
        }
    }

    #[test]
    fn icon_only_tabs_can_be_closed_but_not_by_aiming_at_the_icon() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let tabs = [PINNED, PLAIN, PLAIN, PLAIN];
            let l = chrome_layout(&ChromeInput {
                mode: Mode::SidebarNarrow, width: 1280, height: 800, scale, tabs: &tabs, active: 1, hovered: Some(2), ..Default::default()
            });
            let shown: Vec<bool> = l.tabs.iter().map(|t| t.close.is_some()).collect();
            assert_eq!(shown, [false, true, true, false], "the active tab and the one under the mouse");
            for i in [1, 2] {
                let (t, c) = (l.tabs[i], l.tabs[i].close.unwrap());
                assert_eq!(l.hit(c.centre(), c.y + c.h / 2), Hit::TabClose(i));
                assert!(c.x >= t.icon.right() && c.right() <= l.sidebar.unwrap().right());
                assert!(c.y >= t.rect.y && c.y + c.h <= t.rect.y + t.rect.h, "not over its neighbours");
                assert_eq!(l.hit(t.icon.centre(), t.icon.y), Hit::Tab(i));
            }
        }
        let pinned = chrome_layout(&ChromeInput {
            mode: Mode::SidebarNarrow, width: 1280, height: 800, scale: 1.0, tabs: &[PINNED], hovered: Some(0), ..Default::default()
        });
        assert_eq!(pinned.tabs[0].close, None);
    }

    #[test]
    fn sidebar_hits_scrolling_and_dragging_run_downwards() {
        let l = side(Mode::Sidebar, 800, &[PINNED, PLAIN, PLAIN, PLAIN], 1, 0);
        let mid = |i: usize| (l.tabs[i].rect.centre(), l.tabs[i].rect.y + 18);
        assert_eq!(l.hit(mid(2).0, mid(2).1), Hit::Tab(2));
        assert_eq!(l.hit(l.tabs[2].close.unwrap().centre(), mid(2).1), Hit::TabClose(2));
        assert_eq!(l.hit(l.toggle_sidebar.unwrap().centre(), l.toggle_sidebar.unwrap().y + 5), Hit::ToggleSidebar);
        assert_eq!(l.hit(1000, 100), Hit::Nothing);
        assert_eq!(l.hit(l.menu.right() + 10, 10), Hit::Drag, "the window can still be moved");
        assert_eq!(l.drop_index(1, mid(3).1), 3);
        assert_eq!(l.drop_index(1, 0), 1, "not above the pinned tabs");

        let l = side(Mode::Sidebar, 500, &[PLAIN; 60], 40, 0);
        let l = side(Mode::Sidebar, 500, &[PLAIN; 60], 40, l.scroll_to_show(40));
        let r = l.tabs[40].rect;
        assert!(r.y >= l.strip.y && r.y + r.h <= l.strip.y + l.strip.h);
    }

    #[test]
    fn the_bookmarks_bar_moves_the_page_down_and_shows_what_fits() {
        let widths = [100, 1000, 60, 60, 60, 60, 60, 60, 60, 60, 60, 60, 60, 60, 60, 60, 60, 60, 60, 60];
        for mode in [Mode::Top, Mode::Sidebar, Mode::SidebarNarrow] {
            let input = ChromeInput { mode, width: 1000, height: 800, scale: 1.0, tabs: &[PLAIN], ..Default::default() };
            let without = chrome_layout(&input);
            let with = chrome_layout(&ChromeInput { bar: Some(&widths), ..input });
            let bar = with.bar.unwrap();
            assert_eq!(with.page.y, without.page.y + bar.h, "{mode:?}");
            assert_eq!(with.page.h, without.page.h - bar.h);
            assert_eq!(bar.y, without.page.y, "right under the toolbar");
            if let Some(side) = with.sidebar {
                assert_eq!(side.y, bar.y + bar.h, "the sidebar starts under the bar");
            }
            // An item wider than the most allowed is cut down; the items that don't fit go behind a button.
            assert_eq!(with.bar_items[1].w, 180);
            let more = with.bar_more.unwrap();
            assert!(with.bar_items.len() < widths.len());
            assert!(with.bar_items.windows(2).all(|p| p[0].right() < p[1].x));
            assert!(with.bar_items.last().unwrap().right() < more.x && more.right() <= 1000);
            assert_eq!(with.hit(with.bar_items[2].centre(), with.bar_items[2].y + 5), Hit::BarItem(2));
            assert_eq!(with.hit(more.centre(), more.y + 5), Hit::BarMore);
            assert_eq!(with.hit(with.address.x + 5, with.address.y + 5), Hit::Address, "the toolbar didn't move");
        }
        let few = chrome_layout(&ChromeInput { width: 1000, height: 800, scale: 1.0, bar: Some(&[50, 50]), ..Default::default() });
        assert_eq!((few.bar_items.len(), few.bar_more), (2, None));
        let empty = chrome_layout(&ChromeInput { width: 1000, height: 800, scale: 1.0, bar: Some(&[]), ..Default::default() });
        assert!(empty.bar.is_some() && empty.bar_items.is_empty() && empty.bar_more.is_none());
    }

    #[test]
    fn a_question_about_the_page_gets_a_row_of_its_own() {
        for mode in [Mode::Top, Mode::Sidebar] {
            for scale in [1.0, 1.5] {
                let input = ChromeInput { mode, width: 1200, height: 800, scale, tabs: &[PLAIN], bar: Some(&[50]), ..Default::default() };
                let without = chrome_layout(&input);
                let l = chrome_layout(&ChromeInput { ask: Some(&[90, 140]), ..input });
                let row = l.ask.unwrap();
                assert_eq!((row.y, l.page.y, l.height), (without.page.y, without.page.y + row.h, row.y + row.h));
                assert_eq!(l.sidebar.map_or(l.page.y, |s| s.y), l.page.y);
                let [a, b] = l.ask_buttons[..] else { panic!() };
                let x = l.ask_close.unwrap();
                assert!(a.w == 90 && b.w == 140 && a.right() < b.x && b.right() < x.x && x.right() <= 1200);
                assert_eq!(l.hit(b.centre(), b.y + 3), Hit::AskButton(1));
                assert_eq!(l.hit(x.centre(), x.y + 3), Hit::AskClose);
            }
        }
    }

    #[test]
    fn popup_label_sits_inside_the_address_bar() {
        let l = chrome_layout(&ChromeInput { width: 1280, height: 800, scale: 1.0, tabs: &[PLAIN], blocked_popup: true, ..Default::default() });
        let p = l.blocked_popup.unwrap();
        assert_eq!(p.right(), l.address.right());
        assert_eq!(l.hit(p.centre(), p.y + 5), Hit::BlockedPopup);
        assert_eq!(l.hit(l.menu.centre(), l.menu.y + 5), Hit::Menu);
        let ai = chrome_layout(&ChromeInput { width: 1280, height: 800, scale: 1.0, tabs: &[PLAIN], star: true, ai_mode: true, ..Default::default() });
        let (a, s) = (ai.ai_mode.unwrap(), ai.star.unwrap());
        assert!(a.right() <= s.x && a.x > ai.address.x, "AI Mode stands left of the star, inside the address bar");
        assert_eq!(ai.hit(a.centre(), a.y + 5), Hit::AiMode);
        let l = chrome_layout(&ChromeInput { width: 1280, height: 800, scale: 1.0, tabs: &[PLAIN], blocked_popup: true, star: true, ..Default::default() });
        let (p, s) = (l.blocked_popup.unwrap(), l.star.unwrap());
        assert_eq!((p.right(), s.right()), (s.x, l.address.right()));
        assert_eq!(l.hit(s.centre(), s.y + 5), Hit::Star);
        let all = ChromeInput {
            width: 1280, height: 800, scale: 1.0, tabs: &[PLAIN], blocked_popup: true, star: true, zoom: true, ads_allowed: true, downloads: true, ..Default::default()
        };
        let l = chrome_layout(&all);
        let (p, z, s, d) = (l.blocked_popup.unwrap(), l.zoom.unwrap(), l.star.unwrap(), l.downloads.unwrap());
        let a = l.ads_allowed.unwrap();
        assert_eq!((p.right(), a.right(), z.right(), s.right()), (a.x, z.x, s.x, l.address.right()));
        assert_eq!(l.hit(a.centre(), a.y + 5), Hit::AdsAllowed);
        assert!(l.address.right() < d.x && d.right() < l.menu.x);
        assert_eq!((l.hit(z.centre(), z.y + 5), l.hit(d.centre(), d.y + 5)), (Hit::Zoom, Hit::Downloads));
        let tight = ChromeInput { mode: Mode::Sidebar, width: 420, height: 300, scale: 1.0, tabs: &[PLAIN], star: true, site: true, ..Default::default() };
        assert_eq!((chrome_layout(&tight).star, chrome_layout(&tight).site), (None, None));
        let l = chrome_layout(&ChromeInput { width: 1280, height: 800, scale: 1.0, tabs: &[PLAIN], site: true, ..Default::default() });
        let site = l.site.unwrap();
        assert_eq!((site.x, site.y, site.h), (l.address.x, l.address.y, l.address.h));
        assert_eq!(l.hit(site.centre(), site.y + 5), Hit::Site);
    }
}
