//! The address bar: a native edit control, so input methods and screen readers work.

use super::{Inner, colorref};
use crate::UiEvent;
use std::rc::Rc;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{
            Controls::*,
            Input::KeyboardAndMouse::*,
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
    core::{Result, w},
};

const SUBCLASS: usize = 1;

pub fn attach(edit: HWND, inner: &Rc<Inner>) -> Result<()> {
    // The window owns `Inner` and outlives this child, so a plain pointer stays valid.
    unsafe { SetWindowSubclass(edit, Some(proc), SUBCLASS, Rc::as_ptr(inner) as usize) }.ok()
}

pub fn text(edit: HWND) -> String {
    unsafe {
        let mut buf = vec![0u16; GetWindowTextLengthW(edit) as usize + 1];
        let n = GetWindowTextW(edit, &mut buf);
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

extern "system" fn proc(hwnd: HWND, m: u32, wp: WPARAM, lp: LPARAM, _: usize, data: usize) -> LRESULT {
    let inner = unsafe { &*(data as *const Inner) };
    match m {
        WM_KEYDOWN => {
            let event = match VIRTUAL_KEY(wp.0 as u16) {
                VK_RETURN => Some(UiEvent::AddressSubmitted(text(hwnd))),
                VK_ESCAPE => Some(UiEvent::AddressCancelled),
                VK_TAB => Some(UiEvent::FocusPage),
                VK_DOWN => Some(UiEvent::ListStep(1)),
                VK_UP => Some(UiEvent::ListStep(-1)),
                _ => None,
            };
            if let Some(event) = event {
                inner.emit(event);
                return LRESULT(0);
            }
        }
        // Handled above; passing them on makes the control beep.
        WM_CHAR if matches!(wp.0, 0x0D | 0x1B | 0x09) => return LRESULT(0),
        // Ctrl+Backspace arrives as DEL, which the control would insert as a box.
        WM_CHAR if wp.0 == 0x7F => {
            delete_word(hwnd);
            return LRESULT(0);
        }
        // The first click selects everything; the next one places the cursor.
        WM_LBUTTONDOWN if unsafe { GetFocus() } != hwnd => unsafe {
            let _ = SetFocus(Some(hwnd));
            SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            if text(hwnd).is_empty() {
                inner.emit(UiEvent::AddressClicked);
            }
            return LRESULT(0);
        },
        WM_LBUTTONDOWN if text(hwnd).is_empty() => inner.emit(UiEvent::AddressClicked),
        WM_PAINT => {
            let r = unsafe { DefSubclassProc(hwnd, m, wp, lp) };
            if inner.address_empty.get() {
                draw_hint(hwnd, inner);
            }
            return r;
        }
        WM_NCDESTROY => {
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(proc), SUBCLASS) };
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, m, wp, lp) }
}

/// The control's built-in hint uses a fixed grey that is too faint in dark mode.
fn draw_hint(edit: HWND, inner: &Inner) {
    let text: Vec<u16> = "Search or enter address".encode_utf16().collect();
    unsafe {
        let _ = HideCaret(Some(edit));
        let dc = GetDC(Some(edit));
        let font = SelectObject(dc, inner.edit_font.get().into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, colorref(inner.theme.get().muted));
        let _ = TextOutW(dc, 0, 0, &text);
        SelectObject(dc, font);
        ReleaseDC(Some(edit), dc);
        let _ = ShowCaret(Some(edit));
    }
}

fn delete_word(edit: HWND) {
    unsafe {
        let (mut start, mut end) = (0u32, 0u32);
        let (s, e) = (&mut start as *mut u32 as usize, &mut end as *mut u32 as isize);
        SendMessageW(edit, EM_GETSEL, Some(WPARAM(s)), Some(LPARAM(e)));
        if start == end {
            let chars: Vec<u16> = text(edit).encode_utf16().collect();
            let separator = |c: u16| char::from_u32(c as u32).is_some_and(|c| c.is_whitespace() || "/.:?&=#-".contains(c));
            let mut i = (start as usize).min(chars.len());
            while i > 0 && separator(chars[i - 1]) {
                i -= 1;
            }
            while i > 0 && !separator(chars[i - 1]) {
                i -= 1;
            }
            SendMessageW(edit, EM_SETSEL, Some(WPARAM(i)), Some(LPARAM(end as isize)));
        }
        SendMessageW(edit, EM_REPLACESEL, Some(WPARAM(1)), Some(LPARAM(w!("").as_ptr() as isize)));
    }
}
