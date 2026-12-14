//! The sidebar's window, and the slide between layouts.
//!
//! The page lives in another process, so making it re-layout on every animation frame would stutter.
//! Instead this window slides over the page, and the page is resized exactly once: at the end when the
//! page gets smaller, at the start when it gets larger. Either way the sidebar covers the change.

use super::{Inner, colorref, lparam_point};
use crate::UiEvent;
use browser_core::layout::Mode;
use std::{
    cell::Cell,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::DwmFlush, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::WM_MOUSELEAVE, WindowsAndMessaging::*},
    },
    core::{BOOL, Result, w},
};

pub const SLIDE: u32 = WM_APP + 2;
const SLIDE_TIME: Duration = Duration::from_millis(150);

#[derive(Clone, Copy)]
struct Slide {
    start: Instant,
    from: i32,
    to: i32,
    /// Moves in from the side. Otherwise its right edge moves, between wide and narrow.
    whole: bool,
}

#[derive(Default)]
pub struct Sidebar {
    pub hwnd: Cell<HWND>,
    slide: Cell<Option<Slide>>,
    /// What to draw while sliding out, when the current layout has no sidebar any more.
    last: Cell<Mode>,
    /// The layout the page is sized for. Lags behind while the sidebar slides over it.
    page_mode: Cell<Mode>,
}

impl Sidebar {
    pub fn create(&self, owner: &Inner) -> Result<()> {
        unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance,
                lpszClassName: w!("BrowserSidebar"),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(windows::core::Error::from_thread());
            }
            let parent = Some(owner.hwnd.get());
            let style = WS_CHILD | WS_CLIPSIBLINGS;
            let hwnd =
                CreateWindowExW(WINDOW_EX_STYLE(0), w!("BrowserSidebar"), w!("Tabs"), style, 0, 0, 0, 0, parent, None, Some(instance), None)?;
            self.hwnd.set(hwnd);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, owner as *const Inner as isize);
        }
        Ok(())
    }

    pub fn page_mode(&self) -> Mode {
        self.page_mode.get()
    }

    /// The layout this window draws.
    pub fn drawn_mode(&self, current: Mode) -> Mode {
        if current.is_sidebar() { current } else { self.last.get() }
    }

    pub fn redraw(&self) {
        let _ = unsafe { InvalidateRect(Some(self.hwnd.get()), None, false) };
    }
}

impl Inner {
    /// The layout changed from `old` to the current one.
    pub(super) fn change_layout(&self, old: Mode) {
        let new = self.state.borrow().layout;
        let bar = &self.sidebar;
        if old.is_sidebar() {
            bar.last.set(old);
        }
        let (from, to) = (old.sidebar_width(self.scale.get()), new.sidebar_width(self.scale.get()));
        let animate = unsafe { IsWindowVisible(self.hwnd.get()) }.as_bool() && !self.is_fullscreen() && animations_enabled();
        let slide = Slide { start: Instant::now(), from, to, whole: from == 0 || to == 0 };
        bar.slide.set(animate.then_some(slide));
        if !animate || to < from {
            bar.page_mode.set(new);
        }
        self.show_active_tab();
        self.place_edit();
        self.place_sidebar();
        self.redraw(true);
        unsafe {
            let _ = UpdateWindow(self.hwnd.get());
            let _ = UpdateWindow(bar.hwnd.get());
        }
        self.page_moved();
        if animate {
            let _ = unsafe { PostMessageW(Some(self.hwnd.get()), SLIDE, WPARAM(0), LPARAM(0)) };
        }
    }

    pub(super) fn slide_step(&self) {
        let Some(s) = self.sidebar.slide.get() else { return };
        if s.start.elapsed() >= SLIDE_TIME {
            self.end_slide();
            self.page_moved();
            return;
        }
        self.place_sidebar();
        unsafe {
            let _ = UpdateWindow(self.sidebar.hwnd.get());
            // Waits for the screen's next refresh, so there is one step per frame.
            let _ = DwmFlush();
            let _ = PostMessageW(Some(self.hwnd.get()), SLIDE, WPARAM(0), LPARAM(0));
        }
    }

    /// Jumps to the final position. The caller resizes the page.
    pub(super) fn end_slide(&self) {
        self.sidebar.slide.set(None);
        self.sidebar.page_mode.set(self.state.borrow().layout);
        self.place_sidebar();
    }

    /// Sizes the page for the current layout now, not one message later.
    fn page_moved(&self) {
        self.emit(UiEvent::Resized(self.page_rect()));
        (self.on_wake)();
        self.back_page();
    }

    pub(super) fn place_sidebar(&self) {
        let current = self.state.borrow().layout;
        let bar = &self.sidebar;
        let slide = bar.slide.get();
        let hwnd = bar.hwnd.get();
        if self.is_fullscreen() || (slide.is_none() && !current.is_sidebar()) {
            let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
            return;
        }
        let Some(area) = self.layout_for(bar.drawn_mode(current)).sidebar else { return };
        let (x, width) = match slide {
            None => (0, area.w),
            Some(s) => {
                let t = (s.start.elapsed().as_secs_f32() / SLIDE_TIME.as_secs_f32()).min(1.0);
                let eased = 1.0 - (1.0 - t).powi(3);
                let shown = s.from + ((s.to - s.from) as f32 * eased).round() as i32;
                let full = s.from.max(s.to);
                if s.whole { (shown - full, full) } else { (0, shown) }
            }
        };
        let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        // Pages are created later than this window and would otherwise cover it.
        let _ = unsafe { SetWindowPos(hwnd, Some(HWND_TOP), x, area.y, width, area.h, flags) };
    }

    /// Paints the page's background colour *behind* the page. When the page moves, its process needs a
    /// frame to catch up, and whatever is behind it shows through for that moment.
    pub(super) fn back_page(&self) {
        let page = self.page_rect();
        let hwnd = self.hwnd.get();
        unsafe {
            // A DC without DCX_CLIPCHILDREN can draw underneath the child windows.
            let dc = GetDCEx(Some(hwnd), None, DCX_CACHE);
            if dc.is_invalid() {
                return;
            }
            if let Some(bar) = self.layout().sidebar.filter(|_| !self.is_fullscreen()) {
                ExcludeClipRect(dc, bar.x, bar.y, bar.right(), bar.y + bar.h);
            }
            let brush = CreateSolidBrush(colorref(self.page_fill()));
            let area = RECT { left: page.x, top: page.y, right: page.right(), bottom: page.y + page.h };
            FillRect(dc, &area, brush);
            let _ = DeleteObject(brush.into());
            ReleaseDC(Some(hwnd), dc);
        }
    }

    pub(super) fn page_fill(&self) -> u32 {
        self.state.borrow().page_color.unwrap_or(self.theme.get().bar)
    }
}

/// The Windows accessibility setting "Animation effects".
fn animations_enabled() -> bool {
    let mut on = BOOL(1);
    let _ = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    on.as_bool()
}

/// Passes everything to the main window's code, in the main window's coordinates.
extern "system" fn proc(hwnd: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let Some(owner) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Inner).as_ref() else {
            return DefWindowProcW(hwnd, m, wp, lp);
        };
        match m {
            WM_PAINT => {
                owner.paint_sidebar();
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MBUTTONUP | WM_RBUTTONUP | WM_MOUSELEAVE => {
                let p = lparam_point(lp);
                let top = owner.layout_for(owner.sidebar.drawn_mode(owner.state.borrow().layout)).height;
                let moved = LPARAM((((p.y + top) as isize) << 16) | (p.x as isize & 0xFFFF));
                if let Some(r) = owner.mouse(hwnd, m, wp, moved) {
                    return r;
                }
            }
            // These carry screen coordinates already.
            WM_MOUSEWHEEL => return owner.message(m, wp, lp).unwrap_or_default(),
            _ => {}
        }
        DefWindowProcW(hwnd, m, wp, lp)
    }
}
