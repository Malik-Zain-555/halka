//! Draws the top bar (and the notice shown when there is no page).
//! Uses software Direct2D: it redraws rarely, and a GPU device would cost memory in our process.

use crate::{ChromeState, platform::theme::Theme};
use browser_core::layout::{ChromeLayout, Hit, Rect};
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{Direct2D::{Common::*, *}, DirectWrite::*, Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, Gdi::HDC},
    },
    core::{HSTRING, Result, w},
};
use windows_numerics::{Matrix3x2, Vector2};

pub struct Renderer {
    target: ID2D1DCRenderTarget,
    dwrite: IDWriteFactory,
    fonts: Fonts,
}

struct Fonts {
    label: IDWriteTextFormat,
    icon: IDWriteTextFormat,
    caption_icon: IDWriteTextFormat,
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
}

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
            Ok(Renderer { target, dwrite, fonts })
        }
    }

    /// Draws only `dirty`, so the off-screen bitmap stays as small as the change.
    pub fn draw(&mut self, hdc: HDC, dirty: RECT, scene: &Scene) -> Result<()> {
        unsafe {
            self.target.BindDC(hdc, &dirty)?;
            self.target.BeginDraw();
            self.target.SetTransform(&Matrix3x2::translation(-dirty.left as f32, -dirty.top as f32));
            let painted = self.paint(scene);
            let ended = self.target.EndDraw(None, None);
            painted.and(ended)
        }
    }

    fn paint(&self, s: &Scene) -> Result<()> {
        let t = s.theme;
        let px = |v: f32| v * s.scale;
        unsafe { self.target.Clear(Some(&color(t.strip))) };
        let strip = s.layout.strip_height;
        self.fill(Rect { x: 0, y: strip, w: s.width, h: s.height - strip }, t.bar, 0.0)?;

        for tab in &s.layout.tabs {
            // The extra height hides the bottom corners behind the toolbar.
            unsafe { self.target.PushAxisAlignedClip(&rectf(*tab), D2D1_ANTIALIAS_MODE_ALIASED) };
            self.fill(Rect { h: tab.h + px(10.0) as i32, ..*tab }, t.bar, px(8.0))?;
            unsafe { self.target.PopAxisAlignedClip() };
            let pad = px(12.0) as i32;
            let title = if s.state.title.is_empty() { "New tab" } else { &s.state.title };
            self.text(title, &self.fonts.label, Rect { x: tab.x + pad, w: (tab.w - pad * 2).max(0), ..*tab }, if s.active { t.text } else { t.muted })?;
        }

        let reload = if s.state.loading { "\u{E711}" } else { "\u{E72C}" };
        for (rect, hit, icon, enabled) in [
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
        if s.state.insecure {
            let a = s.layout.address;
            let pad = px(12.0) as i32;
            self.text(NOT_SECURE, &self.fonts.label, Rect { x: a.x + pad, w: (a.w - pad).max(0), ..a }, t.warning)?;
        }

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

        if let Some((heading, body)) = &s.state.notice {
            let side = px(32.0) as i32;
            let middle = s.layout.height + (s.height - s.layout.height) / 2;
            let w = (s.width - side * 2).max(0);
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
            let at = Vector2 { X: r.x as f32, Y: r.y as f32 };
            self.target.DrawTextLayout(at, &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
        Ok(())
    }

    pub fn text_width(&self, s: &str) -> Result<f32> {
        let wide: Vec<u16> = s.encode_utf16().collect();
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { self.dwrite.CreateTextLayout(&wide, &self.fonts.label, 4096.0, 100.0)?.GetMetrics(&mut m)? };
        Ok(m.width)
    }

    pub fn set_scale(&mut self, scale: f32) -> Result<()> {
        self.fonts = Fonts::new(&self.dwrite, scale)?;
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
            heading: make(&ui, 22.0, semibold, centre, mid, false)?,
            body: make(&ui, 14.0, normal, centre, top, true)?,
        })
    }
}
