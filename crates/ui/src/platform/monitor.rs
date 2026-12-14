//! The resource monitor: a small window listing every tab with its state and memory.

use super::{Inner, colorref};
use crate::{MonitorState, UiEvent};
use browser_core::tabs::TabId;
use std::cell::{Cell, RefCell};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::*, HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{BOOL, HSTRING, PWSTR, Result, w},
};

const UNLOAD: usize = 10;
const CLOSE_TAB: usize = 11;
const LIST: usize = 12;
/// What Windows sends when Esc is pressed in a dialog-style window.
const CANCEL: usize = 2;

#[derive(Default)]
pub struct Monitor {
    hwnd: Cell<HWND>,
    summary: Cell<HWND>,
    list: Cell<HWND>,
    buttons: Cell<[HWND; 2]>,
    font: Cell<HFONT>,
    shown: RefCell<MonitorState>,
}

impl Monitor {
    pub fn window(&self) -> Option<HWND> {
        Some(self.hwnd.get()).filter(|h| !h.is_invalid())
    }

    /// `None` closes it.
    pub fn set(&self, owner: &Inner, state: Option<MonitorState>) {
        match (state, self.window()) {
            (None, None) => {}
            (None, Some(hwnd)) => {
                let _ = unsafe { DestroyWindow(hwnd) };
            }
            (Some(state), open) => {
                if open.is_none() && self.open(owner).is_err() {
                    let half_made = self.hwnd.take();
                    let _ = unsafe { DestroyWindow(half_made) };
                    return owner.emit(UiEvent::MonitorClosed);
                }
                self.update(state);
                if open.is_none() {
                    unsafe {
                        let _ = ShowWindow(self.hwnd.get(), SW_SHOW);
                        let _ = SetFocus(Some(self.list.get()));
                    }
                }
            }
        }
    }

    fn open(&self, owner: &Inner) -> Result<()> {
        unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance,
                lpszClassName: w!("BrowserMonitor"),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            };
            let controls = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_LISTVIEW_CLASSES };
            InitCommonControlsEx(&controls).ok()?;
            // Fails harmlessly from the second time on.
            RegisterClassW(&class);
            let main = owner.hwnd.get();
            let mut around = RECT::default();
            let _ = GetWindowRect(main, &mut around);
            let (w, h) = (owner.px(520.0), owner.px(420.0));
            let (x, y) = (around.left + (around.right - around.left - w) / 2, around.top + owner.px(90.0));
            let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME;
            let title = w!("Resource monitor");
            let hwnd =
                CreateWindowExW(WS_EX_CONTROLPARENT, w!("BrowserMonitor"), title, style, x, y, w, h, Some(main), None, Some(instance), None)?;
            let child = |class, text, style: u32, id: usize| {
                let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style);
                CreateWindowExW(WINDOW_EX_STYLE(0), class, text, style, 0, 0, 0, 0, Some(hwnd), Some(HMENU(id as _)), Some(instance), None)
            };
            self.hwnd.set(hwnd);
            self.summary.set(child(w!("STATIC"), w!(""), 0, 0)?);
            let list_style = LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | LVS_NOCOLUMNHEADER | WS_TABSTOP.0;
            self.list.set(child(w!("SysListView32"), w!("Tabs"), list_style, LIST)?);
            self.buttons.set([
                child(w!("BUTTON"), w!("&Unload tab"), WS_TABSTOP.0, UNLOAD)?,
                child(w!("BUTTON"), w!("&Close tab"), WS_TABSTOP.0, CLOSE_TAB)?,
            ]);
            let extra = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER;
            SendMessageW(self.list.get(), LVM_SETEXTENDEDLISTVIEWSTYLE, None, Some(LPARAM(extra as isize)));
            for i in 0..3 {
                let column = LVCOLUMNW { mask: LVCF_FMT, fmt: if i == 2 { LVCFMT_RIGHT } else { LVCFMT_LEFT }, ..Default::default() };
                SendMessageW(self.list.get(), LVM_INSERTCOLUMNW, Some(WPARAM(i)), Some(LPARAM(&column as *const _ as isize)));
            }
            self.shown.replace(MonitorState::default());
            // Messages are handled from here on. The main window owns this one and outlives it.
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, owner as *const Inner as isize);
            self.apply_theme(owner);
            self.arrange();
        }
        Ok(())
    }

    pub fn apply_theme(&self, owner: &Inner) {
        let Some(hwnd) = self.window() else { return };
        let t = owner.theme.get();
        unsafe {
            let dark = BOOL::from(t.dark);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
            let look = if t.dark { w!("DarkMode_Explorer") } else { w!("Explorer") };
            for h in [self.list.get()].into_iter().chain(self.buttons.get()) {
                let _ = SetWindowTheme(h, look, None);
            }
            for (message, rgb) in [(LVM_SETBKCOLOR, t.bar), (LVM_SETTEXTBKCOLOR, t.bar), (LVM_SETTEXTCOLOR, t.text)] {
                SendMessageW(self.list.get(), message, None, Some(LPARAM(colorref(rgb).0 as isize)));
            }
            let _ = InvalidateRect(Some(hwnd), None, true);
        }
    }

    fn arrange(&self) {
        let Some(hwnd) = self.window() else { return };
        unsafe {
            let scale = GetDpiForWindow(hwnd) as f32 / 96.0;
            let px = |v: f32| (v * scale).round() as i32;
            let font = CreateFontW(
                -px(13.0), 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY, 0, w!("Segoe UI"),
            );
            for h in [self.summary.get(), self.list.get()].into_iter().chain(self.buttons.get()) {
                SendMessageW(h, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
            }
            let _ = DeleteObject(self.font.replace(font).into());

            let mut c = RECT::default();
            let _ = GetClientRect(hwnd, &mut c);
            let pad = px(14.0);
            let width = (c.right - pad * 2).max(0);
            let place = |h: HWND, x, y, w, t| {
                let _ = SetWindowPos(h, None, x, y, w, t, SWP_NOZORDER | SWP_NOACTIVATE);
            };
            place(self.summary.get(), pad, pad, width, px(38.0));
            let button_top = c.bottom - pad - px(30.0);
            let list_top = pad + px(46.0);
            place(self.list.get(), pad, list_top, width, (button_top - px(10.0) - list_top).max(0));
            let [unload, close] = self.buttons.get();
            place(unload, pad, button_top, px(110.0), px(30.0));
            place(close, pad + px(118.0), button_top, px(110.0), px(30.0));

            let scrollbar = px(22.0);
            let (state, memory) = (px(100.0), px(120.0));
            for (i, w) in [(width - state - memory - scrollbar).max(px(80.0)), state, memory].into_iter().enumerate() {
                SendMessageW(self.list.get(), LVM_SETCOLUMNWIDTH, Some(WPARAM(i)), Some(LPARAM(w as isize)));
            }
        }
    }

    /// Touches only what changed, so the list keeps its selection and doesn't flicker.
    fn update(&self, new: MonitorState) {
        let old = self.shown.replace(new.clone());
        let list = self.list.get();
        let send = |m: u32, w: usize, l: isize| unsafe { SendMessageW(list, m, Some(WPARAM(w)), Some(LPARAM(l))).0 };
        if old.summary != new.summary {
            let _ = unsafe { SetWindowTextW(self.summary.get(), &HSTRING::from(&new.summary)) };
        }
        let selected = self.selected_index().and_then(|i| old.rows.get(i)).map(|r| r.id);
        for _ in new.rows.len()..old.rows.len() {
            send(LVM_DELETEITEM, new.rows.len(), 0);
        }
        for (i, row) in new.rows.iter().enumerate() {
            let before = old.rows.get(i);
            if before.is_none() {
                let item = LVITEMW { iItem: i as i32, ..Default::default() };
                send(LVM_INSERTITEMW, 0, &item as *const _ as isize);
            }
            let cells = [&row.title, &row.state, &row.memory];
            let previous = before.map(|b| [&b.title, &b.state, &b.memory]);
            for (column, text) in cells.into_iter().enumerate() {
                if previous.is_some_and(|p| p[column] == text) {
                    continue;
                }
                let mut wide: Vec<u16> = text.encode_utf16().take(250).chain([0]).collect();
                let item = LVITEMW { iSubItem: column as i32, pszText: PWSTR(wide.as_mut_ptr()), ..Default::default() };
                send(LVM_SETITEMTEXTW, i, &item as *const _ as isize);
            }
        }
        // Rows can shift when tabs are closed or moved; keep the same tab selected, not the same row.
        let wanted = selected.and_then(|id| new.rows.iter().position(|r| r.id == id));
        if wanted != self.selected_index() {
            let mask = LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0);
            let item = |on: bool| LVITEMW { state: if on { mask } else { Default::default() }, stateMask: mask, ..Default::default() };
            send(LVM_SETITEMSTATE, usize::MAX, &item(false) as *const _ as isize);
            if let Some(i) = wanted {
                send(LVM_SETITEMSTATE, i, &item(true) as *const _ as isize);
            }
        }
        self.enable_buttons();
    }

    fn enable_buttons(&self) {
        let can_unload = self.selected_index().is_some_and(|i| self.shown.borrow().rows.get(i).is_some_and(|r| r.can_unload));
        let [unload, close] = self.buttons.get();
        unsafe {
            let _ = EnableWindow(unload, can_unload);
            let _ = EnableWindow(close, self.selected_index().is_some());
        }
    }

    fn selected_index(&self) -> Option<usize> {
        let next = unsafe {
            SendMessageW(self.list.get(), LVM_GETNEXTITEM, Some(WPARAM(usize::MAX)), Some(LPARAM(LVNI_SELECTED as isize))).0
        };
        usize::try_from(next).ok()
    }

    fn selected(&self) -> Option<TabId> {
        self.selected_index().and_then(|i| self.shown.borrow().rows.get(i).map(|r| r.id))
    }
}

extern "system" fn proc(hwnd: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Inner;
        let Some(owner) = ptr.as_ref() else { return DefWindowProcW(hwnd, m, wp, lp) };
        let monitor = &owner.monitor;
        match m {
            WM_SIZE => monitor.arrange(),
            WM_DPICHANGED => {
                let r = *(lp.0 as *const RECT);
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                monitor.arrange();
            }
            WM_GETMINMAXINFO => {
                let info = lp.0 as *mut MINMAXINFO;
                (*info).ptMinTrackSize = POINT { x: owner.px(380.0), y: owner.px(260.0) };
            }
            WM_ERASEBKGND => {
                let mut r = RECT::default();
                let _ = GetClientRect(hwnd, &mut r);
                let brush = CreateSolidBrush(colorref(owner.theme.get().bar));
                FillRect(HDC(wp.0 as _), &r, brush);
                let _ = DeleteObject(brush.into());
                return LRESULT(1);
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                let dc = HDC(wp.0 as _);
                SetTextColor(dc, colorref(owner.theme.get().text));
                SetBkMode(dc, TRANSPARENT);
                // DC_BRUSH takes its colour from the DC, so there is nothing to free.
                SetDCBrushColor(dc, colorref(owner.theme.get().bar));
                return LRESULT(GetStockObject(DC_BRUSH).0 as isize);
            }
            WM_COMMAND => match (wp.0 & 0xFFFF, monitor.selected()) {
                (CANCEL, _) => owner.emit(UiEvent::MonitorClosed),
                (UNLOAD, Some(id)) => owner.emit(UiEvent::TabUnloaded(id)),
                (CLOSE_TAB, Some(id)) => owner.emit(UiEvent::TabClosed(id)),
                _ => {}
            },
            WM_NOTIFY => {
                let header = &*(lp.0 as *const NMHDR);
                if header.idFrom == LIST {
                    if header.code == NM_DBLCLK
                        && let Some(id) = monitor.selected()
                    {
                        owner.emit(UiEvent::TabSelected(id));
                    } else if header.code == LVN_ITEMCHANGED {
                        monitor.enable_buttons();
                    }
                }
            }
            WM_CLOSE => owner.emit(UiEvent::MonitorClosed),
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                monitor.hwnd.set(HWND::default());
                let _ = DeleteObject(monitor.font.take().into());
                return DefWindowProcW(hwnd, m, wp, lp);
            }
            _ => return DefWindowProcW(hwnd, m, wp, lp),
        }
        LRESULT(0)
    }
}
