//! Draws the top bar (and the notice shown when there is no page).
//! Uses software Direct2D: it redraws rarely, and a GPU device would cost memory in our process.

use crate::{
    ChromeState,
    platform::{list, theme::Theme},
};
use browser_core::{
    bar::BarItem,
    layout::{ChromeLayout, Hit, Mode, Rect, TabSlot},
    suggest::{Row, short},
    tabs::TabId,
};
use std::{collections::HashMap, sync::Arc};
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{Direct2D::{Common::*, *}, DirectWrite::*, Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, Gdi::HDC, Imaging::*},
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::Shell::SHCreateMemStream,
    },
    core::{HSTRING, Result, w},
};
use windows_numerics::{Matrix3x2, Vector2};

pub struct Renderer {
    target: ID2D1DCRenderTarget,
    dwrite: IDWriteFactory,
    fonts: Fonts,
    /// Decoded tab icons, with the bytes they came from.
    icons: HashMap<TabId, (Arc<[u8]>, Option<ID2D1Bitmap>)>,
    decoder: Option<IWICImagingFactory>,
    icon_size: u32,
}

struct Fonts {
    label: IDWriteTextFormat,
    icon: IDWriteTextFormat,
    caption_icon: IDWriteTextFormat,
    small_icon: IDWriteTextFormat,
    tiny_icon: IDWriteTextFormat,
    heading: IDWriteTextFormat,
    body: IDWriteTextFormat,
}

pub struct Scene<'a> {
    pub state: &'a ChromeState,
    pub layout: &'a ChromeLayout,
    pub theme: Theme,
    pub scale: f32,
    pub width: i32,
    pub height: i32,
    pub active: bool,
    pub maximized: bool,
    pub address_focused: bool,
    pub hover: Hit,
    pub pressed: Option<Hit>,
    pub dragged: Option<Dragged>,
    /// The list of suggestions, and the row under the mouse.
    pub list: Rect,
    pub list_hover: Option<usize>,
    pub fullscreen: bool,
    pub page: Rect,
    pub page_fill: u32,
}

/// Which window is being drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Frame,
    Sidebar,
    /// Suggestions under the address bar.
    List,
}

/// The tab being dragged, and how far it is from its place, along the tabs.
#[derive(Clone, Copy)]
pub struct Dragged {
    pub index: usize,
    pub shift: i32,
}

/// Anything larger isn't an icon, and decoding it would waste memory.
const MAX_ICON_PIXELS: u32 = 1024;
const PLUS: &str = "\u{E710}";
const GLOBE: &str = "\u{E774}";
const SEARCH: &str = "\u{E721}";
const CLOCK: &str = "\u{E81C}";
const STARRED: &str = "\u{E735}";
/// For AI Mode. Not in the icon font, so Windows takes it from another.
const SPARKLE: &str = "\u{2726}";
const CALCULATOR: &str = "\u{E8EF}";
const TAB: &str = "\u{E7C4}";
const POPUP_BLOCKED: &str = "Pop-up blocked";

pub const NOT_SECURE: &str = "Not secure";

fn color(rgb: u32) -> D2D1_COLOR_F {
    let c = |shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a: 1.0 }
}
fn rectf(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x as f32, top: r.y as f32, right: r.right() as f32, bottom: (r.y + r.h) as f32 }
}

impl Renderer {
    pub fn new(scale: f32) -> Result<Renderer> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            })?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let fonts = Fonts::new(&dwrite, scale)?;
            let icon_size = (16.0 * scale).round() as u32;
            Ok(Renderer { target, dwrite, fonts, icons: HashMap::new(), decoder: None, icon_size })
        }
    }

    /// Draws only `dirty`, so the off-screen bitmap stays as small as the change.
    pub fn draw(&mut self, hdc: HDC, dirty: RECT, part: Part, scene: &Scene) -> Result<()> {
        self.refresh_icons(scene.state);
        unsafe {
            self.target.BindDC(hdc, &dirty)?;
            self.target.BeginDraw();
            // Everything is laid out in main-window coordinates, but two parts are drawn in their own windows.
            let (left, top) = match part {
                Part::Frame => (0, 0),
                Part::Sidebar => (0, scene.layout.height),
                Part::List => (scene.list.x, scene.list.y),
            };
            self.target.SetTransform(&Matrix3x2::translation(-(dirty.left + left) as f32, -(dirty.top + top) as f32));
            let painted = match part {
                Part::Frame => self.paint(scene),
                Part::Sidebar => self.sidebar(scene),
                Part::List => self.list(scene),
            };
            let ended = self.target.EndDraw(None, None);
            painted.and(ended)
        }
    }

    fn paint(&self, s: &Scene) -> Result<()> {
        let t = s.theme;
        unsafe { self.target.Clear(Some(&color(t.strip))) };
        if s.fullscreen {
            return self.notice(s);
        }
        self.fill(Rect { x: 0, y: s.layout.height, w: s.width, h: s.height - s.layout.height }, s.page_fill, 0.0)?;
        if !s.layout.mode.is_sidebar() {
            self.top_tabs(s)?;
        }
        self.toolbar(s)?;
        self.bookmarks_bar(s)?;
        self.ask_bar(s)?;
        self.caption_buttons(s)?;
        self.notice(s)
    }

    fn top_tabs(&self, s: &Scene) -> Result<()> {
        let t = s.theme;
        let strip = s.layout.strip_height;
        self.fill(Rect { x: 0, y: strip, w: s.width, h: s.layout.height - strip }, t.bar, 0.0)?;
        self.clipped_tabs(s)?;
        if let Some(c) = self.button_fill(s, Hit::NewTab, t.hover, t.pressed) {
            self.fill(s.layout.new_tab, c, 6.0 * s.scale)?;
        }
        self.text(PLUS, &self.fonts.small_icon, s.layout.new_tab, t.text)
    }

    fn sidebar(&self, s: &Scene) -> Result<()> {
        let t = s.theme;
        unsafe { self.target.Clear(Some(&color(t.strip))) };
        self.clipped_tabs(s)?;
        let narrow = s.layout.mode == Mode::SidebarNarrow;
        let collapse = if narrow { "\u{E8A0}" } else { "\u{E89F}" };
        for (rect, hit, icon, label) in [
            (s.layout.new_tab, Hit::NewTab, PLUS, "New tab"),
            (s.layout.toggle_sidebar.unwrap_or_default(), Hit::ToggleSidebar, collapse, "Show only icons"),
        ] {
            if let Some(c) = self.button_fill(s, hit, t.tab_hover, t.pressed) {
                self.fill(rect, c, 8.0 * s.scale)?;
            }
            if narrow {
                self.text(icon, &self.fonts.small_icon, rect, t.muted)?;
                continue;
            }
            let icon_w = (32.0 * s.scale) as i32;
            self.text(icon, &self.fonts.small_icon, Rect { w: icon_w, ..rect }, t.muted)?;
            self.text(label, &self.fonts.label, Rect { x: rect.x + icon_w, w: (rect.w - icon_w).max(0), ..rect }, t.muted)?;
        }
        Ok(())
    }

    fn list(&self, s: &Scene) -> Result<()> {
        let t = s.theme;
        let px = |v: f32| (v * s.scale) as i32;
        unsafe { self.target.Clear(Some(&color(t.bar))) };
        for (i, item) in s.state.list.iter().enumerate() {
            let r = list::row(s.list, i, s.scale);
            let selected = i == s.state.list_selected;
            if selected || s.list_hover == Some(i) {
                self.fill(r, if selected { t.hover } else { t.tab_hover }, 6.0 * s.scale)?;
            }
            let search_with = format!("Search with {}", browser_core::input::engine().name());
            let site_search = match item {
                Row::SiteSearch { name, .. } => format!("Search {name}"),
                _ => String::new(),
            };
            let (icon, title, detail) = match item {
                Row::Open(url) => (GLOBE, short(url), "Open this address"),
                Row::Search(text) => (SEARCH, text.as_str(), search_with.as_str()),
                Row::SiteSearch { query, .. } => (SEARCH, query.as_str(), site_search.as_str()),
                Row::Answer(text) => (CALCULATOR, text.as_str(), ""),
                Row::Tab(p) => (TAB, if p.title.is_empty() { short(&p.url) } else { p.title.as_str() }, "Switch to this tab"),
                Row::Ai(text) => (SPARKLE, text.as_str(), "Ask Google AI Mode"),
                Row::Suggested(text) => (SEARCH, text.as_str(), ""),
                Row::Site(p) => (GLOBE, if p.title.is_empty() { short(&p.url) } else { p.title.as_str() }, if p.title.is_empty() { "" } else { short(&p.url) }),
                Row::Page(p) if p.title.is_empty() => (if p.bookmarked { STARRED } else { CLOCK }, short(&p.url), ""),
                Row::Page(p) => (if p.bookmarked { STARRED } else { CLOCK }, p.title.as_str(), short(&p.url)),
            };
            let icon_w = px(34.0);
            // Signs outside the icon font come from an ordinary one.
            let in_font = icon.chars().next().is_some_and(|c| ('\u{E000}'..'\u{F900}').contains(&c));
            let ink = if matches!(item, Row::Ai(_)) { t.accent } else { t.muted };
            if in_font {
                self.text(icon, &self.fonts.small_icon, Rect { w: icon_w, ..r }, ink)?;
            } else {
                // The label font starts at the left, so it starts where an icon of the icon font would.
                self.text(icon, &self.fonts.label, Rect { x: r.x + px(11.0), w: icon_w - px(11.0), ..r }, ink)?;
            }
            let room = (r.w - icon_w - px(8.0)).max(0);
            let wanted = self.text_width(title)?.ceil() as i32 + px(1.0);
            let title_w = if detail.is_empty() { room } else { wanted.min(room * 6 / 10) };
            self.text(title, &self.fonts.label, Rect { x: r.x + icon_w, w: title_w, ..r }, t.text)?;
            let x = r.x + icon_w + title_w + px(12.0);
            let ink = if matches!(item, Row::Page(_) | Row::Site(_) | Row::Tab(_) | Row::Ai(_)) { t.accent } else { t.muted };
            self.text(detail, &self.fonts.label, Rect { x, w: (r.right() - px(8.0) - x).max(0), ..r }, ink)?;
        }
        self.outline(s.list, t.hover, 0.0, s.scale.max(1.0))
    }

    fn clipped_tabs(&self, s: &Scene) -> Result<()> {
        unsafe { self.target.PushAxisAlignedClip(&rectf(s.layout.strip), D2D1_ANTIALIAS_MODE_ALIASED) };
        let strip_drawn = self.tabs(s);
        unsafe { self.target.PopAxisAlignedClip() };
        strip_drawn
    }

    fn toolbar(&self, s: &Scene) -> Result<()> {
        let t = s.theme;
        let px = |v: f32| v * s.scale;
        let reload = if s.state.loading() { "\u{E711}" } else { "\u{E72C}" };
        for (rect, hit, icon, enabled) in [
            (s.layout.toggle_layout, Hit::ToggleLayout, "\u{E90C}", true),
            (s.layout.back, Hit::Back, "\u{E72B}", s.state.can_go_back),
            (s.layout.forward, Hit::Forward, "\u{E72A}", s.state.can_go_forward),
            (s.layout.reload, Hit::Reload, reload, true),
        ] {
            if enabled && let Some(c) = self.button_fill(s, hit, t.hover, t.pressed) {
                self.fill(rect, c, px(6.0))?;
            }
            let c = if enabled { t.text } else { mix(t.muted, t.bar) };
            self.text(icon, &self.fonts.icon, rect, c)?;
        }

        self.fill(s.layout.address, t.field, px(8.0))?;
        if s.address_focused {
            self.outline(s.layout.address, t.accent, px(8.0), px(1.5))?;
        }
        let mut text_x = s.layout.address.x + px(12.0) as i32;
        if let Some(r) = s.layout.site {
            if let Some(c) = self.button_fill(s, Hit::Site, t.hover, t.pressed) {
                let inset = px(3.0) as i32;
                self.fill(Rect { x: r.x + inset, y: r.y + inset, w: r.w - inset * 2, h: r.h - inset * 2 }, c, px(6.0))?;
            }
            self.text("\u{E9E9}", &self.fonts.small_icon, r, t.muted)?;
            text_x = r.right() - px(6.0) as i32;
        }
        if s.state.insecure {
            let a = s.layout.address;
            self.text(NOT_SECURE, &self.fonts.label, Rect { x: text_x, w: (a.right() - text_x).max(0), ..a }, t.warning)?;
        }

        if let Some(r) = s.layout.blocked_popup {
            let c = if s.hover == Hit::BlockedPopup { t.text } else { t.accent };
            self.text(POPUP_BLOCKED, &self.fonts.label, Rect { x: r.x + px(8.0) as i32, w: r.w - px(8.0) as i32, ..r }, c)?;
        }
        if let (Some(r), Some(on)) = (s.layout.star, s.state.starred) {
            if let Some(c) = self.button_fill(s, Hit::Star, t.hover, t.pressed) {
                let inset = px(3.0) as i32;
                self.fill(Rect { x: r.x + inset, y: r.y + inset, w: r.w - inset * 2, h: r.h - inset * 2 }, c, px(6.0))?;
            }
            self.text(if on { STARRED } else { "\u{E734}" }, &self.fonts.icon, r, if on { t.accent } else { t.muted })?;
        }
        if let Some(r) = s.layout.ai_mode {
            let inset = px(3.0) as i32;
            let inner = Rect { x: r.x + inset, y: r.y + inset, w: r.w - inset * 2, h: r.h - inset * 2 };
            let fill = self.button_fill(s, Hit::AiMode, t.hover, t.pressed).unwrap_or(t.tab_hover);
            self.fill(inner, fill, px(6.0))?;
            let icon = px(26.0) as i32;
            self.text(SPARKLE, &self.fonts.label, Rect { x: inner.x + px(2.0) as i32, w: icon, ..r }, t.accent)?;
            self.text("AI Mode", &self.fonts.label, Rect { x: inner.x + icon, w: inner.w - icon, ..r }, t.text)?;
        }
        if let Some(r) = s.layout.ads_allowed {
            let c = if s.hover == Hit::AdsAllowed { t.text } else { t.warning };
            self.text("Ads allowed", &self.fonts.label, Rect { x: r.x + px(8.0) as i32, w: r.w - px(8.0) as i32, ..r }, c)?;
        }
        if let (Some(r), Some(zoom)) = (s.layout.zoom, s.state.zoom) {
            let text = format!("{zoom}%");
            let w = self.text_width(&text)?.ceil() as i32 + 1;
            let c = if s.hover == Hit::Zoom { t.text } else { t.accent };
            self.text(&text, &self.fonts.label, Rect { x: r.x + (r.w - w) / 2, w, ..r }, c)?;
        }
        if let (Some(r), Some(d)) = (s.layout.downloads, s.state.downloads) {
            if let Some(c) = self.button_fill(s, Hit::Downloads, t.hover, t.pressed) {
                self.fill(r, c, px(6.0))?;
            }
            self.text("\u{E896}", &self.fonts.icon, r, if d.running + d.waiting > 0 { t.accent } else { t.text })?;
            if d.running > 0 {
                let track = Rect { x: r.x + px(6.0) as i32, y: r.y + r.h - px(5.0) as i32, w: r.w - px(12.0) as i32, h: px(3.0) as i32 };
                self.fill(track, t.pressed, px(1.5))?;
                // Of unknown size: a full bar, since it only says that something is going on.
                let done = track.w * d.percent.unwrap_or(100) as i32 / 100;
                self.fill(Rect { w: done, ..track }, t.accent, px(1.5))?;
            }
        }
        if let Some(c) = self.button_fill(s, Hit::Menu, t.hover, t.pressed) {
            self.fill(s.layout.menu, c, px(6.0))?;
        }
        self.text("\u{E712}", &self.fonts.icon, s.layout.menu, t.text)?;
        Ok(())
    }

    fn bookmarks_bar(&self, s: &Scene) -> Result<()> {
        let (Some(row), Some(items)) = (s.layout.bar, &s.state.bar) else { return Ok(()) };
        let t = s.theme;
        let px = |v: f32| (v * s.scale) as i32;
        if items.is_empty() {
            let hint = "Bookmarks appear here. Click the star in the address bar to add one.";
            return self.text(hint, &self.fonts.label, Rect { x: row.x + px(16.0), w: row.w - px(32.0), ..row }, t.muted);
        }
        for (i, (r, item)) in s.layout.bar_items.iter().zip(items).enumerate() {
            if let Some(c) = self.button_fill(s, Hit::BarItem(i), t.hover, t.pressed) {
                self.fill(*r, c, 6.0 * s.scale)?;
            }
            let icon = if matches!(item, BarItem::Folder { .. }) { "\u{E8B7}" } else { GLOBE };
            let icon_r = Rect { x: r.x + px(8.0), w: px(16.0), ..*r };
            self.text(icon, &self.fonts.small_icon, icon_r, t.muted)?;
            let x = icon_r.right() + px(6.0);
            self.text(item.label(), &self.fonts.label, Rect { x, w: (r.right() - px(8.0) - x).max(0), ..*r }, t.text)?;
        }
        if let Some(r) = s.layout.bar_more {
            if let Some(c) = self.button_fill(s, Hit::BarMore, t.hover, t.pressed) {
                self.fill(r, c, 6.0 * s.scale)?;
            }
            self.text("\u{E76C}", &self.fonts.small_icon, r, t.text)?;
        }
        Ok(())
    }

    fn ask_bar(&self, s: &Scene) -> Result<()> {
        let (Some(row), Some(ask)) = (s.layout.ask, &s.state.ask) else { return Ok(()) };
        let t = s.theme;
        let px = |v: f32| (v * s.scale) as i32;
        self.fill(row, t.field, 0.0)?;
        let x = row.x + px(16.0);
        let end = s.layout.ask_buttons.first().or(s.layout.ask_close.as_ref()).map_or(row.right(), |r| r.x) - px(12.0);
        self.text(&ask.text, &self.fonts.label, Rect { x, w: (end - x).max(0), ..row }, t.text)?;
        let last = ask.buttons.len().saturating_sub(1);
        for (i, (r, label)) in s.layout.ask_buttons.iter().zip(&ask.buttons).enumerate() {
            let held = self.button_fill(s, Hit::AskButton(i), t.hover, t.pressed);
            let (back, ink) = if i == last && ask.suggest { (held.map_or(t.accent, |_| mix(t.accent, t.field)), t.bar) } else { (held.unwrap_or(t.bar), t.text) };
            self.fill(*r, back, 6.0 * s.scale)?;
            let w = self.text_width(label)?.ceil() as i32 + px(1.0);
            self.text(label, &self.fonts.label, Rect { x: r.x + (r.w - w) / 2, w, ..*r }, ink)?;
        }
        if let Some(r) = s.layout.ask_close {
            if let Some(c) = self.button_fill(s, Hit::AskClose, t.hover, t.pressed) {
                self.fill(r, c, 6.0 * s.scale)?;
            }
            self.text("\u{E711}", &self.fonts.small_icon, r, t.text)?;
        }
        Ok(())
    }

    fn caption_buttons(&self, s: &Scene) -> Result<()> {
        let t = s.theme;
        let max_icon = if s.maximized { "\u{E923}" } else { "\u{E922}" };
        for (rect, hit, icon) in [
            (s.layout.minimize, Hit::Minimize, "\u{E921}"),
            (s.layout.maximize, Hit::Maximize, max_icon),
            (s.layout.close, Hit::Close, "\u{E8BB}"),
        ] {
            let close = hit == Hit::Close;
            let (hover, pressed) = if close { (0xC42B1C, 0xB3261A) } else { (t.hover, t.pressed) };
            let fill = self.button_fill(s, hit, hover, pressed);
            if let Some(c) = fill {
                self.fill(rect, c, 0.0)?;
            }
            let c = if close && fill.is_some() { 0xFFFFFF } else if s.active { t.text } else { t.muted };
            self.text(icon, &self.fonts.caption_icon, rect, c)?;
        }
        Ok(())
    }

    /// Back to front: inactive tabs, the active one, then the one being dragged.
    fn tabs(&self, s: &Scene) -> Result<()> {
        let lifted = s.dragged.map(|d| d.index);
        let visible = |i: &usize| {
            let (tab, strip) = (s.layout.along(s.layout.tabs[*i].rect), s.layout.along(s.layout.strip));
            tab.1 > strip.0 && tab.0 < strip.1
        };
        for i in (0..s.layout.tabs.len()).filter(visible).filter(|i| *i != s.state.active && Some(*i) != lifted) {
            self.tab(s, i, 0)?;
        }
        if Some(s.state.active) != lifted && s.state.active < s.layout.tabs.len() {
            self.tab(s, s.state.active, 0)?;
        }
        if let Some(d) = s.dragged {
            self.tab(s, d.index, d.shift)?;
        }
        Ok(())
    }

    fn tab(&self, s: &Scene, i: usize, shift: i32) -> Result<()> {
        let (Some(slot), Some(tab)) = (s.layout.tabs.get(i), s.state.tabs.get(i)) else { return Ok(()) };
        let t = s.theme;
        let px = |v: f32| v * s.scale;
        let vertical = s.layout.mode.is_sidebar();
        let moved = |r: Rect| if vertical { Rect { y: r.y + shift, ..r } } else { Rect { x: r.x + shift, ..r } };
        let TabSlot { rect, icon, title, audio, close, .. } = *slot;
        let rect = moved(rect);
        let active = i == s.state.active;
        let hovered = matches!(s.hover, Hit::Tab(h) | Hit::TabClose(h) | Hit::TabAudio(h) if h == i);
        let back = if active { Some(t.bar) } else if hovered { Some(t.tab_hover) } else { None };
        if let Some(c) = back {
            // On top, the extra height hides the bottom corners, so the tab runs into the toolbar.
            let extra = if vertical { 0 } else { px(10.0) as i32 };
            self.fill(Rect { h: rect.h + extra, ..rect }, c, px(8.0))?;
        } else if !vertical && i + 1 != s.state.active {
            let line = px(16.0) as i32;
            let r = Rect { x: rect.right() + px(1.5) as i32, y: rect.y + (rect.h - line) / 2, w: px(1.0).max(1.0) as i32, h: line };
            self.fill(r, t.tab_hover, 0.0)?;
        }
        let ink = if active && s.active { t.text } else { t.muted };
        let faded = !tab.loaded && !active;
        let ink = if faded { mix(ink, t.strip) } else { ink };
        if icon.w > 0 {
            let icon = moved(icon);
            if tab.loading {
                self.outline(icon, t.accent, icon.w as f32 / 2.0, px(2.0))?;
            } else if let Some((_, Some(bitmap))) = self.icons.get(&tab.id) {
                unsafe {
                    self.target.DrawBitmap(bitmap, Some(&rectf(icon)), if faded { 0.45 } else { 1.0 }, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                }
            } else {
                self.text(GLOBE, &self.fonts.small_icon, icon, if faded { ink } else { t.muted })?;
            }
        }
        if title.w > 0 {
            self.text(tab.shown_title(), &self.fonts.label, moved(title), ink)?;
        }
        if let Some(r) = audio {
            if let Some(c) = self.button_fill(s, Hit::TabAudio(i), t.hover, t.pressed) {
                self.fill(moved(r), c, px(4.0))?;
            }
            self.text(if tab.muted { "\u{E74F}" } else { "\u{E767}" }, &self.fonts.small_icon, moved(r), ink)?;
        }
        if let Some(r) = close {
            let fill = self.button_fill(s, Hit::TabClose(i), t.hover, t.pressed);
            // On a tab that is only an icon it needs a shape of its own to be noticed.
            if s.layout.mode == Mode::SidebarNarrow {
                self.fill(moved(r), fill.map_or(t.field, |_| t.pressed), r.w as f32 / 2.0)?;
            } else if let Some(c) = fill {
                self.fill(moved(r), c, px(4.0))?;
            }
            self.text("\u{E8BB}", &self.fonts.tiny_icon, moved(r), ink)?;
        }
        Ok(())
    }

    /// Decodes new icons and forgets those of closed tabs.
    fn refresh_icons(&mut self, state: &ChromeState) {
        self.icons.retain(|id, _| state.tabs.iter().any(|t| t.id == *id));
        for tab in &state.tabs {
            match &tab.icon {
                None => {
                    self.icons.remove(&tab.id);
                }
                Some(png) if self.icons.get(&tab.id).is_some_and(|(old, _)| old == png) => {}
                Some(png) => {
                    let bitmap = self.decode(png).ok();
                    self.icons.insert(tab.id, (png.clone(), bitmap));
                }
            }
        }
    }

    fn decode(&mut self, png: &[u8]) -> Result<ID2D1Bitmap> {
        unsafe {
            let wic = match &self.decoder {
                Some(w) => w.clone(),
                None => {
                    let w: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
                    self.decoder.insert(w).clone()
                }
            };
            let stream = SHCreateMemStream(Some(png)).ok_or_else(windows::core::Error::empty)?;
            let frame = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h)?;
            if w == 0 || h == 0 || w > MAX_ICON_PIXELS || h > MAX_ICON_PIXELS {
                return Err(windows::core::Error::empty());
            }
            let scaled = wic.CreateBitmapScaler()?;
            scaled.Initialize(&frame, self.icon_size, self.icon_size, WICBitmapInterpolationModeFant)?;
            let pixels = wic.CreateFormatConverter()?;
            let format = &GUID_WICPixelFormat32bppPBGRA;
            pixels.Initialize(&scaled, format, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            self.target.CreateBitmapFromWicBitmap(&pixels, None)
        }
    }

    fn notice(&self, s: &Scene) -> Result<()> {
        let t = s.theme;
        let px = |v: f32| v * s.scale;
        if let Some((heading, body)) = &s.state.notice {
            let page = s.page;
            let side = page.x + px(32.0) as i32;
            let middle = page.y + page.h / 2;
            let w = (page.w - px(64.0) as i32).max(0);
            self.text(heading, &self.fonts.heading, Rect { x: side, y: middle - px(52.0) as i32, w, h: px(40.0) as i32 }, t.text)?;
            self.text(body, &self.fonts.body, Rect { x: side, y: middle - px(8.0) as i32, w, h: px(60.0) as i32 }, t.muted)?;
        }
        Ok(())
    }

    /// A button lights up when hovered, and darkens only while the press that started on it is held.
    fn button_fill(&self, s: &Scene, hit: Hit, hover: u32, pressed: u32) -> Option<u32> {
        match s.pressed {
            Some(p) => (p == hit && s.hover == hit).then_some(pressed),
            None => (s.hover == hit).then_some(hover),
        }
    }

    fn fill(&self, r: Rect, c: u32, radius: f32) -> Result<()> {
        unsafe {
            let brush = self.target.CreateSolidColorBrush(&color(c), None)?;
            if radius > 0.0 {
                self.target.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rectf(r), radiusX: radius, radiusY: radius }, &brush);
            } else {
                self.target.FillRectangle(&rectf(r), &brush);
            }
        }
        Ok(())
    }

    fn outline(&self, r: Rect, c: u32, radius: f32, width: f32) -> Result<()> {
        unsafe {
            let brush = self.target.CreateSolidColorBrush(&color(c), None)?;
            let mut f = rectf(r);
            let half = width / 2.0;
            f.left += half;
            f.top += half;
            f.right -= half;
            f.bottom -= half;
            self.target.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: f, radiusX: radius, radiusY: radius }, &brush, width, None);
        }
        Ok(())
    }

    fn text(&self, s: &str, format: &IDWriteTextFormat, r: Rect, c: u32) -> Result<()> {
        let wide: Vec<u16> = s.encode_utf16().take(512).collect();
        unsafe {
            let brush = self.target.CreateSolidColorBrush(&color(c), None)?;
            let layout = self.dwrite.CreateTextLayout(&wide, format, r.w.max(0) as f32, r.h.max(0) as f32)?;
            // Colour smoothing helps letters but leaves orange and blue edges on thin icon lines.
            let icon = wide.first().is_some_and(|c| (0xE000..0xF900).contains(c));
            let mode = if icon { D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE } else { D2D1_TEXT_ANTIALIAS_MODE_DEFAULT };
            self.target.SetTextAntialiasMode(mode);
            let at = Vector2 { X: r.x as f32, Y: r.y as f32 };
            self.target.DrawTextLayout(at, &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
        Ok(())
    }

    pub fn text_width(&self, s: &str) -> Result<f32> {
        let wide: Vec<u16> = s.encode_utf16().take(512).collect();
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { self.dwrite.CreateTextLayout(&wide, &self.fonts.label, 4096.0, 100.0)?.GetMetrics(&mut m)? };
        Ok(m.width)
    }

    pub fn set_scale(&mut self, scale: f32) -> Result<()> {
        self.fonts = Fonts::new(&self.dwrite, scale)?;
        self.icon_size = (16.0 * scale).round() as u32;
        self.icons.clear();
        Ok(())
    }
}

fn mix(a: u32, b: u32) -> u32 {
    let c = |shift: u32| (((a >> shift) & 0xFF) + ((b >> shift) & 0xFF)) / 2;
    (c(16) << 16) | (c(8) << 8) | c(0)
}

impl Fonts {
    fn new(dwrite: &IDWriteFactory, scale: f32) -> Result<Fonts> {
        let make = |family: &HSTRING, size: f32, weight, align, vertical, wrap: bool| -> Result<IDWriteTextFormat> {
            unsafe {
                let f = dwrite.CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size * scale, w!(""))?;
                f.SetTextAlignment(align)?;
                f.SetParagraphAlignment(vertical)?;
                if !wrap {
                    f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                    let dots = dwrite.CreateEllipsisTrimmingSign(&f)?;
                    f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots)?;
                }
                Ok(f)
            }
        };
        let ui = HSTRING::from("Segoe UI");
        // Present on Windows 10 and 11, with the same code points as the Windows 11 icon font.
        let icons = HSTRING::from("Segoe MDL2 Assets");
        let (normal, semibold) = (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        let (left, centre) = (DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_CENTER);
        let (top, mid) = (DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        Ok(Fonts {
            label: make(&ui, 12.0, normal, left, mid, false)?,
            icon: make(&icons, 14.0, normal, centre, mid, false)?,
            caption_icon: make(&icons, 10.0, normal, centre, mid, false)?,
            small_icon: make(&icons, 12.0, normal, centre, mid, false)?,
            tiny_icon: make(&icons, 8.0, normal, centre, mid, false)?,
            heading: make(&ui, 22.0, semibold, centre, mid, false)?,
            body: make(&ui, 14.0, normal, centre, top, true)?,
        })
    }
}
