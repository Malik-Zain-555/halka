//! Window, message loop, title-bar behaviour and input.
//!
//! Win32 can call `wndproc` again from inside almost any call made here. So: state lives in cells, and no
//! `RefCell` borrow is held across a call that can send messages.

mod edit;
pub mod theme;

use crate::{
    ChromeState, UiEvent,
    render::{NOT_SECURE, Renderer, Scene},
};
use browser_core::{
    commands::{Command, Mods, command_for},
    layout::{ChromeLayout, Hit, Rect, chrome_layout},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use theme::Theme;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, Result, w},
};

const WAKE: u32 = WM_APP + 1;
const EDIT_ID: usize = 100;
const MIN_WIDTH: f32 = 420.0;
const MIN_HEIGHT: f32 = 300.0;

type OnEvent = Box<dyn Fn(UiEvent)>;
type OnWake = Box<dyn Fn()>;

/// Asks the message loop to call the wake handler. Also works while Windows runs its own
/// loop, such as during a window drag.
#[derive(Clone, Default)]
pub struct Waker(Rc<Cell<isize>>);

impl Waker {
    pub fn wake(&self) {
        if self.0.get() != 0 {
            let _ = unsafe { PostMessageW(Some(HWND(self.0.get() as _)), WAKE, WPARAM(0), LPARAM(0)) };
        }
    }
}

pub struct Window(Rc<Inner>);

struct Inner {
    hwnd: Cell<HWND>,
    edit: Cell<HWND>,
    edit_font: Cell<HFONT>,
    edit_brush: Cell<HBRUSH>,
    /// Set while we change the text ourselves, so it isn't mistaken for typing.
    setting_text: Cell<bool>,
    address_empty: Cell<bool>,
    scale: Cell<f32>,
    theme: Cell<Theme>,
    renderer: RefCell<Renderer>,
    state: RefCell<ChromeState>,
    hover: Cell<Hit>,
    pressed: Cell<Option<Hit>>,
    active: Cell<bool>,
    /// Which side gets the keyboard back when the window is activated again.
    focus_on_address: Cell<bool>,
    waker: Waker,
    on_event: OnEvent,
    on_wake: OnWake,
}

fn lparam_point(lp: LPARAM) -> POINT {
    POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 }
}
fn colorref(rgb: u32) -> COLORREF {
    COLORREF(((rgb & 0xFF) << 16) | (rgb & 0xFF00) | (rgb >> 16))
}

impl Window {
    /// `on_event` must only queue; `on_wake` is where queued work is done.
    pub fn new(waker: Waker, on_event: OnEvent, on_wake: OnWake) -> Result<Window> {
        unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                lpszClassName: w!("BrowserWindow"),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(windows::core::Error::from_thread());
            }
            let inner = Rc::new(Inner {
                hwnd: Cell::default(),
                edit: Cell::default(),
                edit_font: Cell::default(),
                edit_brush: Cell::default(),
                setting_text: Cell::new(false),
                address_empty: Cell::new(true),
                scale: Cell::new(1.0),
                theme: Cell::new(theme::current()),
                renderer: RefCell::new(Renderer::new(1.0)?),
                state: RefCell::default(),
                hover: Cell::new(Hit::Nothing),
                pressed: Cell::new(None),
                active: Cell::new(true),
                focus_on_address: Cell::new(true),
                waker,
                on_event,
                on_wake,
            });
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("BrowserWindow"),
                w!("New tab"),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                None,
                None,
                Some(instance),
                None,
            )?;
            inner.hwnd.set(hwnd);
            inner.scale.set(GetDpiForWindow(hwnd) as f32 / 96.0);
            inner.renderer.borrow_mut().set_scale(inner.scale.get())?;
            let edit = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                w!(""),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                0,
                0,
                10,
                10,
                Some(hwnd),
                Some(HMENU(EDIT_ID as _)),
                Some(instance),
                None,
            )?;
            inner.edit.set(edit);
            // From here on, messages reach `Inner`. The window owns one strong reference until WM_NCDESTROY,
            // so the edit control's plain pointer stays valid even if a later step fails.
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::into_raw(inner.clone()) as isize);
            edit::attach(edit, &inner)?;
            SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(32 * 1024)), None);
            inner.apply_theme();
            inner.apply_font();

            inner.waker.0.set(hwnd.0 as isize);
            let (x, y, cx, cy) = inner.first_position();
            SetWindowPos(hwnd, None, x, y, cx, cy, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED)?;
            inner.place_edit();
            Ok(Window(inner))
        }
    }

    pub fn show(&self) {
        unsafe {
            let _ = ShowWindow(self.0.hwnd.get(), SW_SHOWDEFAULT);
            let _ = UpdateWindow(self.0.hwnd.get());
        }
        self.focus_address();
    }

    pub fn handle(&self) -> isize {
        self.0.hwnd.get().0 as isize
    }

    pub fn page_rect(&self) -> Rect {
        self.0.page_rect()
    }

    pub fn set_state(&self, new: ChromeState) {
        let old = self.0.state.replace(new.clone());
        if old == new {
            return;
        }
        if old.title != new.title {
            let title = if new.title.is_empty() { "New tab" } else { &new.title };
            let _ = unsafe { SetWindowTextW(self.0.hwnd.get(), &HSTRING::from(title)) };
        }
        if old.insecure != new.insecure {
            self.0.place_edit();
        }
        self.0.redraw(old.notice != new.notice);
    }

    pub fn set_address(&self, text: &str) {
        if edit::text(self.0.edit.get()) == text {
            return;
        }
        self.0.setting_text.set(true);
        let _ = unsafe { SetWindowTextW(self.0.edit.get(), &HSTRING::from(text)) };
        self.0.setting_text.set(false);
    }

    /// Focuses the address bar with everything selected, ready to be typed over.
    pub fn focus_address(&self) {
        unsafe {
            let _ = SetFocus(Some(self.0.edit.get()));
            SendMessageW(self.0.edit.get(), EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        }
    }

    pub fn address_has_focus(&self) -> bool {
        unsafe { GetFocus() == self.0.edit.get() }
    }

    /// The page is about to take the keyboard.
    pub fn page_will_focus(&self) {
        self.0.focus_on_address.set(false);
    }

    pub fn close(&self) {
        let _ = unsafe { DestroyWindow(self.0.hwnd.get()) };
    }
}

impl Inner {
    fn emit(&self, e: UiEvent) {
        (self.on_event)(e);
    }

    fn px(&self, v: f32) -> i32 {
        (v * self.scale.get()).round() as i32
    }

    fn client(&self) -> RECT {
        let mut r = RECT::default();
        let _ = unsafe { GetClientRect(self.hwnd.get(), &mut r) };
        r
    }

    fn is_maximized(&self) -> bool {
        unsafe { IsZoomed(self.hwnd.get()) }.as_bool()
    }

    fn layout(&self) -> ChromeLayout {
        chrome_layout(self.client().right, self.scale.get(), 1)
    }

    fn page_rect(&self) -> Rect {
        let c = self.client();
        let top = self.layout().height;
        Rect { x: 0, y: top, w: c.right, h: (c.bottom - top).max(0) }
    }

    fn redraw(&self, page_area_too: bool) {
        let mut r = self.client();
        if !page_area_too {
            r.bottom = r.bottom.min(self.layout().height);
        }
        let _ = unsafe { InvalidateRect(Some(self.hwnd.get()), Some(&r), false) };
    }

    /// 1280x800 at 100% scaling, shrunk and centred to fit the current monitor.
    fn first_position(&self) -> (i32, i32, i32, i32) {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let work = unsafe {
            let _ = GetMonitorInfoW(MonitorFromWindow(self.hwnd.get(), MONITOR_DEFAULTTONEAREST), &mut info);
            info.rcWork
        };
        let (mw, mh) = (work.right - work.left, work.bottom - work.top);
        let (w, h) = (self.px(1280.0).min(mw * 95 / 100), self.px(800.0).min(mh * 95 / 100));
        (work.left + (mw - w) / 2, work.top + (mh - h) / 2, w, h)
    }

    fn apply_theme(&self) {
        let t = theme::current();
        self.theme.set(t);
        unsafe {
            let dark = windows::core::BOOL::from(t.dark);
            let _ = DwmSetWindowAttribute(self.hwnd.get(), DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
            let old = self.edit_brush.replace(CreateSolidBrush(colorref(t.field)));
            let _ = DeleteObject(old.into());
            let _ = InvalidateRect(Some(self.edit.get()), None, true);
        }
        self.redraw(true);
    }

    fn apply_font(&self) {
        unsafe {
            let font = CreateFontW(
                -self.px(14.0),
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI"),
            );
            SendMessageW(self.edit.get(), WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
            let _ = DeleteObject(self.edit_font.replace(font).into());
        }
    }

    fn place_edit(&self) {
        let a = self.layout().address;
        let pad = self.px(12.0);
        let label = if self.state.borrow().insecure {
            self.renderer.borrow().text_width(NOT_SECURE).unwrap_or(0.0).ceil() as i32 + pad
        } else {
            0
        };
        let height = unsafe {
            let dc = GetDC(Some(self.edit.get()));
            let old = SelectObject(dc, self.edit_font.get().into());
            let mut m = TEXTMETRICW::default();
            let _ = GetTextMetricsW(dc, &mut m);
            SelectObject(dc, old);
            ReleaseDC(Some(self.edit.get()), dc);
            m.tmHeight
        };
        let (x, w) = (a.x + pad + label, (a.w - pad * 2 - label).max(0));
        let y = a.y + (a.h - height) / 2;
        let _ = unsafe { SetWindowPos(self.edit.get(), None, x, y, w, height, SWP_NOZORDER | SWP_NOACTIVATE) };
    }

    fn paint(&self) {
        let mut ps = PAINTSTRUCT::default();
        let hdc = unsafe { BeginPaint(self.hwnd.get(), &mut ps) };
        let c = self.client();
        let dirty = ps.rcPaint;
        if dirty.right > dirty.left && dirty.bottom > dirty.top {
            let layout = self.layout();
            let state = self.state.borrow();
            let scene = Scene {
                state: &state,
                layout: &layout,
                theme: self.theme.get(),
                scale: self.scale.get(),
                width: c.right,
                height: c.bottom,
                active: self.active.get(),
                maximized: self.is_maximized(),
                address_focused: unsafe { GetFocus() } == self.edit.get(),
                hover: self.hover.get(),
                pressed: self.pressed.get(),
            };
            let failed = self.renderer.borrow_mut().draw(hdc, dirty, &scene).is_err();
            // The target can be lost, for example after a display change. Build a new one for the next paint.
            if failed && let Ok(r) = Renderer::new(self.scale.get()) {
                self.renderer.replace(r);
            }
        }
        let _ = unsafe { EndPaint(self.hwnd.get(), &ps) };
    }

    fn set_hover(&self, hit: Hit, frame: bool) {
        if self.hover.replace(hit) != hit {
            self.redraw(false);
        }
        if hit != Hit::Nothing {
            let flags = if frame { TME_LEAVE | TME_NONCLIENT } else { TME_LEAVE };
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: flags,
                hwndTrack: self.hwnd.get(),
                dwHoverTime: 0,
            };
            let _ = unsafe { TrackMouseEvent(&mut track) };
        }
    }

    fn set_pressed(&self, hit: Option<Hit>) {
        if self.pressed.replace(hit) != hit {
            self.redraw(false);
        }
    }

    fn click(&self, hit: Hit) {
        let state = self.state.borrow().clone();
        match hit {
            Hit::Back if state.can_go_back => self.emit(UiEvent::Command(Command::Back)),
            Hit::Forward if state.can_go_forward => self.emit(UiEvent::Command(Command::Forward)),
            Hit::Reload => self.emit(UiEvent::Command(if state.loading { Command::Stop } else { Command::Reload })),
            _ => {}
        }
    }

    /// Height of the part of a maximised window that hangs off the top of the screen.
    fn overhang(&self) -> i32 {
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd.get());
            GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
        }
    }

    fn frame_hit(&self, screen: POINT) -> u32 {
        let mut p = screen;
        let _ = unsafe { ScreenToClient(self.hwnd.get(), &mut p) };
        let edge = self.px(6.0);
        if !self.is_maximized() && p.y < edge {
            let corner = edge * 2;
            return if p.x < corner {
                HTTOPLEFT
            } else if p.x >= self.client().right - corner {
                HTTOPRIGHT
            } else {
                HTTOP
            };
        }
        match self.layout().hit(p.x, p.y) {
            Hit::Minimize => HTMINBUTTON,
            // Reporting the real maximise button is what makes Windows 11 offer snap layouts.
            Hit::Maximize => HTMAXBUTTON,
            Hit::Close => HTCLOSE,
            // Until tabs can be reordered, the only tab drags the window.
            Hit::Drag | Hit::Tab(_) => HTCAPTION,
            _ => HTCLIENT,
        }
    }

    /// `None` means: let Windows handle it.
    fn message(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let hwnd = self.hwnd.get();
        let caption_button = |code: usize| match code as u32 {
            HTMINBUTTON => Some(Hit::Minimize),
            HTMAXBUTTON => Some(Hit::Maximize),
            HTCLOSE => Some(Hit::Close),
            _ => None,
        };
        match m {
            WAKE => (self.on_wake)(),
            WM_NCCALCSIZE if wp.0 != 0 => unsafe {
                // Keep the normal side and bottom borders, but draw our own title bar.
                let params = lp.0 as *mut NCCALCSIZE_PARAMS;
                let top = (*params).rgrc[0].top;
                let r = DefWindowProcW(hwnd, m, wp, lp);
                if r.0 != 0 {
                    return Some(r);
                }
                (*params).rgrc[0].top = top + if self.is_maximized() { self.overhang() } else { 0 };
            },
            WM_NCHITTEST => {
                let default = unsafe { DefWindowProcW(hwnd, m, wp, lp) };
                if default.0 as u32 != HTCLIENT {
                    return Some(default);
                }
                return Some(LRESULT(self.frame_hit(lparam_point(lp)) as isize));
            }
            // -1 stops Windows drawing its own title bar over ours.
            WM_NCACTIVATE => {
                self.active.set(wp.0 != 0);
                self.redraw(false);
                return Some(unsafe { DefWindowProcW(hwnd, m, wp, LPARAM(-1)) });
            }
            // Clicking into the page moves focus without telling us, so note where it is on the way out.
            WM_ACTIVATE => {
                if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE {
                    self.focus_on_address.set(unsafe { GetFocus() } == self.edit.get());
                }
                return None;
            }
            WM_NCMOUSEMOVE => {
                self.set_hover(caption_button(wp.0).unwrap_or(Hit::Nothing), true);
                return None;
            }
            WM_NCMOUSELEAVE => {
                self.set_hover(Hit::Nothing, true);
                self.set_pressed(None);
            }
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => {
                let hit = caption_button(wp.0)?;
                self.set_pressed(Some(hit));
            }
            WM_NCLBUTTONUP => {
                let hit = caption_button(wp.0)?;
                let clicked = self.pressed.get() == Some(hit);
                self.set_pressed(None);
                if clicked {
                    let command = match hit {
                        Hit::Minimize => SC_MINIMIZE,
                        Hit::Maximize if self.is_maximized() => SC_RESTORE,
                        Hit::Maximize => SC_MAXIMIZE,
                        _ => SC_CLOSE,
                    };
                    let _ = unsafe { PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(command as usize), LPARAM(0)) };
                }
            }
            WM_MOUSEMOVE => {
                let p = lparam_point(lp);
                self.set_hover(self.layout().hit(p.x, p.y), false);
            }
            WM_MOUSELEAVE => self.set_hover(Hit::Nothing, false),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let p = lparam_point(lp);
                let hit = self.layout().hit(p.x, p.y);
                if hit == Hit::Address {
                    let _ = unsafe { SetFocus(Some(self.edit.get())) };
                } else {
                    self.set_pressed(Some(hit));
                    unsafe { SetCapture(hwnd) };
                }
            }
            WM_LBUTTONUP => {
                let p = lparam_point(lp);
                let hit = self.layout().hit(p.x, p.y);
                let pressed = self.pressed.get();
                let _ = unsafe { ReleaseCapture() };
                self.set_pressed(None);
                if pressed == Some(hit) {
                    self.click(hit);
                }
            }
            WM_CAPTURECHANGED => self.set_pressed(None),
            WM_PAINT => self.paint(),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_SIZE => {
                let minimized = wp.0 as u32 == SIZE_MINIMIZED;
                self.emit(UiEvent::Minimized(minimized));
                if !minimized {
                    self.place_edit();
                    self.redraw(true);
                    self.emit(UiEvent::Resized(self.page_rect()));
                    // Resize the page in step with the window instead of one message later.
                    (self.on_wake)();
                }
            }
            WM_MOVE => self.emit(UiEvent::Moved),
            WM_GETMINMAXINFO => {
                let info = lp.0 as *mut MINMAXINFO;
                unsafe { (*info).ptMinTrackSize = POINT { x: self.px(MIN_WIDTH), y: self.px(MIN_HEIGHT) } };
            }
            WM_DPICHANGED => {
                self.scale.set((wp.0 & 0xFFFF) as f32 / 96.0);
                let _ = self.renderer.borrow_mut().set_scale(self.scale.get());
                self.apply_font();
                let r = unsafe { *(lp.0 as *const RECT) };
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                let _ = unsafe { SetWindowPos(hwnd, None, r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
                self.place_edit();
                self.redraw(true);
                // Same pixel size at a new scale sends no WM_SIZE, but the page area still moves.
                self.emit(UiEvent::Resized(self.page_rect()));
            }
            WM_SETTINGCHANGE => {
                if theme::current() != self.theme.get() {
                    self.apply_theme();
                }
                return None;
            }
            WM_COMMAND if wp.0 & 0xFFFF == EDIT_ID => match (wp.0 >> 16) as u32 {
                EN_CHANGE => {
                    let empty = unsafe { GetWindowTextLengthW(self.edit.get()) } == 0;
                    if self.address_empty.replace(empty) != empty {
                        // The control only repaints its own text, so clear or draw the hint here.
                        let _ = unsafe { InvalidateRect(Some(self.edit.get()), None, true) };
                    }
                    if !self.setting_text.get() {
                        self.emit(UiEvent::AddressEdited);
                    }
                }
                EN_SETFOCUS => {
                    self.focus_on_address.set(true);
                    self.redraw(false);
                }
                EN_KILLFOCUS => self.redraw(false),
                _ => {}
            },
            WM_CTLCOLOREDIT => unsafe {
                let dc = HDC(wp.0 as _);
                SetTextColor(dc, colorref(self.theme.get().text));
                SetBkColor(dc, colorref(self.theme.get().field));
                return Some(LRESULT(self.edit_brush.get().0 as isize));
            },
            WM_SETFOCUS => {
                if self.focus_on_address.get() {
                    let _ = unsafe { SetFocus(Some(self.edit.get())) };
                } else {
                    self.emit(UiEvent::FocusPage);
                }
            }
            WM_CLOSE => self.emit(UiEvent::CloseRequested),
            WM_DESTROY => {
                self.waker.0.set(0);
                unsafe { PostQuitMessage(0) };
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

extern "system" fn wndproc(hwnd: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Inner;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, m, wp, lp);
        }
        if m == WM_NCDESTROY {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Rc::from_raw(ptr));
            return DefWindowProcW(hwnd, m, wp, lp);
        }
        // Hold a reference for the whole call, in case the window is destroyed inside it.
        Rc::increment_strong_count(ptr);
        let inner = Rc::from_raw(ptr);
        inner.message(m, wp, lp).unwrap_or_else(|| DefWindowProcW(hwnd, m, wp, lp))
    }
}

fn mods() -> Mods {
    let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0 as i32) } < 0;
    Mods { ctrl: down(VK_CONTROL), shift: down(VK_SHIFT), alt: down(VK_MENU) }
}

/// Runs until the window closes.
pub fn run(window: &Window) {
    let inner = window.0.clone();
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let ours = msg.hwnd == inner.hwnd.get() || msg.hwnd == inner.edit.get();
            if ours
                && matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN)
                && let Some(command) = command_for(msg.wParam.0 as u32, mods())
            {
                inner.emit(UiEvent::Command(command));
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

pub fn show_fatal_error(text: &str) {
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Browser"), MB_ICONERROR) };
}
