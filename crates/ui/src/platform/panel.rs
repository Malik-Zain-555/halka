//! What the small extra windows (resource monitor, history, clear data) have in common.

use super::{Inner, colorref, theme};
use std::cell::Cell;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::*, Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
    },
    core::{BOOL, PCWSTR, PWSTR, Result, w},
};

/// What Windows sends when Enter or Esc is pressed in a dialog-style window.
pub const ENTER: usize = 1;
pub const CANCEL: usize = 2;

pub type Proc = extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

/// Makes a hidden window over the main one. It gets messages only after [`listen`].
pub fn open(owner: &Inner, class: PCWSTR, title: PCWSTR, proc: Proc, size: (f32, f32), resizable: bool) -> Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        // Fails harmlessly from the second time on.
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: super::own_icon(instance),
            ..Default::default()
        });
        let main = owner.hwnd.get();
        let mut around = RECT::default();
        let _ = GetWindowRect(main, &mut around);
        let (w, h) = (owner.px(size.0), owner.px(size.1));
        let (x, y) = (around.left + (around.right - around.left - w) / 2, around.top + owner.px(90.0));
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | if resizable { WS_THICKFRAME } else { WINDOW_STYLE(0) };
        CreateWindowExW(WS_EX_CONTROLPARENT, class, title, style, x, y, w, h, Some(main), None, Some(instance), None)
    }
}

pub fn child(parent: HWND, class: PCWSTR, text: PCWSTR, style: u32, id: usize) -> Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style);
        CreateWindowExW(WINDOW_EX_STYLE(0), class, text, style, 0, 0, 0, 0, Some(parent), Some(HMENU(id as _)), Some(instance), None)
    }
}

/// The main window owns these windows and outlives them, so a plain pointer stays valid.
pub fn listen(hwnd: HWND, owner: &Inner) {
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, owner as *const Inner as isize) };
}

/// The main window's state, once [`listen`] was called and until the window is gone.
///
/// # Safety
/// `hwnd` must be a window made by [`open`].
pub unsafe fn owner<'a>(hwnd: HWND) -> Option<&'a Inner> {
    unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Inner).as_ref() }
}

pub fn show(hwnd: HWND, focus: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetFocus(Some(focus));
    }
}

pub fn scale(hwnd: HWND) -> f32 {
    theme::dpi(hwnd) as f32 / 96.0
}

/// Gives the controls a font of the right size and frees the old one.
pub fn set_font(slot: &Cell<HFONT>, scale: f32, controls: &[HWND]) {
    unsafe {
        let height = -(13.0 * scale).round() as i32;
        let font = CreateFontW(
            height, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY, 0, w!("Segoe UI"),
        );
        for h in controls {
            SendMessageW(*h, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        }
        let _ = DeleteObject(slot.replace(font).into());
    }
}

pub fn apply_theme(owner: &Inner, hwnd: HWND, controls: &[HWND]) {
    let dark = owner.theme.get().dark;
    unsafe {
        let on = BOOL::from(dark);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as _, 4);
        let look = if dark { w!("DarkMode_Explorer") } else { w!("Explorer") };
        for h in controls {
            let _ = SetWindowTheme(*h, look, None);
        }
        let _ = InvalidateRect(Some(hwnd), None, true);
    }
}

/// Checkboxes and lists to pick one thing from need looks of their own.
pub fn apply_choice_theme(owner: &Inner, checks: &[HWND], pickers: &[HWND]) {
    let dark = owner.theme.get().dark;
    unsafe {
        for h in pickers {
            let _ = SetWindowTheme(*h, if dark { w!("DarkMode_CFD") } else { w!("CFD") }, None);
        }
        // With its usual look a checkbox ignores our text colour, which is unreadable on a dark background.
        for h in checks {
            let _ = if dark { SetWindowTheme(*h, w!(""), w!("")) } else { SetWindowTheme(*h, w!("Explorer"), None) };
        }
    }
}

/// A list to pick one thing from.
pub fn picker(parent: HWND, texts: &[PCWSTR], selected: usize, id: usize) -> Result<HWND> {
    let h = child(parent, w!("COMBOBOX"), w!(""), CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0 | WS_VSCROLL.0, id)?;
    for text in texts {
        unsafe { SendMessageW(h, CB_ADDSTRING, None, Some(LPARAM(text.as_ptr() as isize))) };
    }
    unsafe { SendMessageW(h, CB_SETCURSEL, Some(WPARAM(selected)), None) };
    Ok(h)
}

pub fn picked(picker: HWND) -> Option<usize> {
    usize::try_from(unsafe { SendMessageW(picker, CB_GETCURSEL, None, None).0 }).ok()
}

pub fn is_checked(h: HWND) -> bool {
    unsafe { SendMessageW(h, BM_GETCHECK, None, None).0 == 1 }
}

pub fn set_checked(h: HWND, on: bool) {
    unsafe { SendMessageW(h, BM_SETCHECK, Some(WPARAM(on as usize)), None) };
}

/// Puts text in a row and column of a list, adding the row if it isn't there yet.
pub fn set_cell(list: HWND, row: usize, column: usize, text: &str) {
    let mut wide: Vec<u16> = text.encode_utf16().take(250).chain([0]).collect();
    let item = LVITEMW { iItem: row as i32, iSubItem: column as i32, pszText: PWSTR(wide.as_mut_ptr()), ..Default::default() };
    let at = Some(LPARAM(&item as *const _ as isize));
    unsafe {
        if SendMessageW(list, LVM_GETITEMCOUNT, None, None).0 <= row as isize {
            let empty = LVITEMW { iItem: row as i32, ..Default::default() };
            SendMessageW(list, LVM_INSERTITEMW, None, Some(LPARAM(&empty as *const _ as isize)));
        }
        SendMessageW(list, LVM_SETITEMTEXTW, Some(WPARAM(row)), at);
    }
}

pub fn apply_list_theme(owner: &Inner, list: HWND) {
    let t = owner.theme.get();
    for (message, rgb) in [(LVM_SETBKCOLOR, t.bar), (LVM_SETTEXTBKCOLOR, t.bar), (LVM_SETTEXTCOLOR, t.text)] {
        unsafe { SendMessageW(list, message, None, Some(LPARAM(colorref(rgb).0 as isize))) };
    }
}

/// Adds three columns, the last one aligned right. Widths are set when the window is arranged.
pub fn add_columns(list: HWND) {
    for i in 0..3 {
        let column = LVCOLUMNW { mask: LVCF_FMT, fmt: if i == 2 { LVCFMT_RIGHT } else { LVCFMT_LEFT }, ..Default::default() };
        unsafe { SendMessageW(list, LVM_INSERTCOLUMNW, Some(WPARAM(i)), Some(LPARAM(&column as *const _ as isize))) };
    }
}

pub fn place(h: HWND, x: i32, y: i32, w: i32, t: i32) {
    let _ = unsafe { SetWindowPos(h, None, x, y, w.max(0), t.max(0), SWP_NOZORDER | SWP_NOACTIVATE) };
}

pub fn selected_index(list: HWND) -> Option<usize> {
    let next = unsafe { SendMessageW(list, LVM_GETNEXTITEM, Some(WPARAM(usize::MAX)), Some(LPARAM(LVNI_SELECTED as isize))).0 };
    usize::try_from(next).ok()
}

/// Messages that all of these windows answer the same way. `None` means it was something else.
pub fn common(owner: &Inner, hwnd: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    let t = owner.theme.get();
    // DC_BRUSH takes its colour from the DC, so there is nothing to free.
    let paint = |back: u32| unsafe {
        let dc = HDC(wp.0 as _);
        SetTextColor(dc, colorref(t.text));
        SetBkColor(dc, colorref(back));
        SetDCBrushColor(dc, colorref(back));
        Some(LRESULT(GetStockObject(DC_BRUSH).0 as isize))
    };
    match m {
        WM_ERASEBKGND => unsafe {
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            let brush = CreateSolidBrush(colorref(t.bar));
            FillRect(HDC(wp.0 as _), &r, brush);
            let _ = DeleteObject(brush.into());
            Some(LRESULT(1))
        },
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => paint(t.bar),
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => paint(t.field),
        WM_DPICHANGED => unsafe {
            let r = *(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            // The window still has to rearrange itself.
            None
        },
        _ => None,
    }
}
