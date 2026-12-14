//! The list of suggestions under the address bar. It never takes the keyboard.

use super::{Inner, lparam_point};
use crate::{UiEvent, render::Part};
use browser_core::layout::{ChromeLayout, Rect};
use std::cell::Cell;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{Result, w},
};

const ROW: f32 = 34.0;
const PAD: f32 = 5.0;

#[derive(Default)]
pub struct List {
    hwnd: Cell<HWND>,
    pub hover: Cell<Option<usize>>,
    pressed: Cell<Option<usize>>,
}

/// Where the list is in the main window.
pub fn area(layout: &ChromeLayout, rows: usize, scale: f32) -> Rect {
    let px = |v: f32| (v * scale).round() as i32;
    let a = layout.address;
    Rect { x: a.x, y: a.y + a.h + px(4.0), w: a.w, h: px(ROW) * rows as i32 + px(PAD) * 2 }
}

pub fn row(area: Rect, index: usize, scale: f32) -> Rect {
    let px = |v: f32| (v * scale).round() as i32;
    let pad = px(PAD);
    Rect { x: area.x + pad, y: area.y + pad + px(ROW) * index as i32, w: area.w - pad * 2, h: px(ROW) }
}

impl List {
    pub(super) fn create(&self, owner: &Inner) -> Result<()> {
        unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance,
                lpszClassName: w!("BrowserList"),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(windows::core::Error::from_thread());
            }
            let (parent, style) = (Some(owner.hwnd.get()), WS_CHILD | WS_CLIPSIBLINGS);
            let name = w!("Suggestions");
            let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), w!("BrowserList"), name, style, 0, 0, 0, 0, parent, None, Some(instance), None)?;
            self.hwnd.set(hwnd);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, owner as *const Inner as isize);
        }
        Ok(())
    }
}

impl Inner {
    /// Shows, hides or resizes the list to match the state.
    pub(super) fn place_list(&self) {
        let hwnd = self.list.hwnd.get();
        let rows = self.state.borrow().list.len();
        unsafe {
            if rows == 0 {
                self.list.hover.set(None);
                let _ = ShowWindow(hwnd, SW_HIDE);
                return;
            }
            let r = area(&self.layout(), rows, self.scale.get());
            // Pages are created later than this window and would otherwise cover it.
            let _ = SetWindowPos(hwnd, Some(HWND_TOP), r.x, r.y, r.w, r.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }

    fn list_mouse(&self, m: u32, at: POINT) {
        let hwnd = self.list.hwnd.get();
        let rows = self.state.borrow().list.len();
        let area = area(&self.layout(), rows, self.scale.get());
        let over = (0..rows).find(|i| row(area, *i, self.scale.get()).contains(at.x + area.x, at.y + area.y));
        let over = over.filter(|_| m != WM_MOUSELEAVE);
        if self.list.hover.replace(over) != over {
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
        }
        match m {
            WM_MOUSEMOVE => {
                let size = size_of::<TRACKMOUSEEVENT>() as u32;
                let mut track = TRACKMOUSEEVENT { cbSize: size, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = unsafe { TrackMouseEvent(&mut track) };
            }
            WM_LBUTTONDOWN => self.list.pressed.set(over),
            WM_LBUTTONUP => {
                if let Some(i) = self.list.pressed.take().filter(|p| Some(*p) == over) {
                    self.emit(UiEvent::ListChosen(i));
                }
            }
            _ => {}
        }
    }
}

extern "system" fn proc(hwnd: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let Some(owner) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Inner).as_ref() else {
            return DefWindowProcW(hwnd, m, wp, lp);
        };
        match m {
            WM_PAINT => owner.paint_part(hwnd, Part::List, owner.layout()),
            WM_ERASEBKGND => return LRESULT(1),
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSELEAVE => owner.list_mouse(m, lparam_point(lp)),
            _ => return DefWindowProcW(hwnd, m, wp, lp),
        }
        LRESULT(0)
    }
}
