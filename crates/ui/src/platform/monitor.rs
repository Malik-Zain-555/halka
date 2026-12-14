//! The resource monitor: a small window listing every tab with its state and memory.

use super::{Inner, panel::{self, place}};
use crate::{MonitorState, UiEvent};
use browser_core::tabs::TabId;
use std::cell::{Cell, RefCell};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{Controls::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, PWSTR, Result, w},
};

const UNLOAD: usize = 10;
const CLOSE_TAB: usize = 11;
const LIST: usize = 12;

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
        let controls = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_LISTVIEW_CLASSES };
        unsafe { InitCommonControlsEx(&controls) }.ok()?;
        let hwnd = panel::open(owner, w!("BrowserMonitor"), w!("Resource monitor"), proc, (520.0, 420.0), true)?;
        self.hwnd.set(hwnd);
        self.summary.set(panel::child(hwnd, w!("STATIC"), w!(""), 0, 0)?);
        let list_style = LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | LVS_NOCOLUMNHEADER | WS_TABSTOP.0;
        self.list.set(panel::child(hwnd, w!("SysListView32"), w!("Tabs"), list_style, LIST)?);
        self.buttons.set([
            panel::child(hwnd, w!("BUTTON"), w!("&Unload tab"), WS_TABSTOP.0, UNLOAD)?,
            panel::child(hwnd, w!("BUTTON"), w!("&Close tab"), WS_TABSTOP.0, CLOSE_TAB)?,
        ]);
        let extra = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER;
        unsafe { SendMessageW(self.list.get(), LVM_SETEXTENDEDLISTVIEWSTYLE, None, Some(LPARAM(extra as isize))) };
        panel::add_columns(self.list.get());
        self.shown.replace(MonitorState::default());
        panel::listen(hwnd, owner);
        self.apply_theme(owner);
        self.arrange();
        Ok(())
    }

    pub fn apply_theme(&self, owner: &Inner) {
        let Some(hwnd) = self.window() else { return };
        let [unload, close] = self.buttons.get();
        panel::apply_theme(owner, hwnd, &[self.list.get(), unload, close]);
        panel::apply_list_theme(owner, self.list.get());
    }

    fn arrange(&self) {
        let Some(hwnd) = self.window() else { return };
        unsafe {
            let scale = panel::scale(hwnd);
            let px = |v: f32| (v * scale).round() as i32;
            let [unload, close] = self.buttons.get();
            panel::set_font(&self.font, scale, &[self.summary.get(), self.list.get(), unload, close]);

            let mut c = RECT::default();
            let _ = GetClientRect(hwnd, &mut c);
            let pad = px(14.0);
            let width = (c.right - pad * 2).max(0);
            place(self.summary.get(), pad, pad, width, px(38.0));
            let button_top = c.bottom - pad - px(30.0);
            let list_top = pad + px(46.0);
            place(self.list.get(), pad, list_top, width, button_top - px(10.0) - list_top);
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
        panel::selected_index(self.list.get())
    }

    fn selected(&self) -> Option<TabId> {
        self.selected_index().and_then(|i| self.shown.borrow().rows.get(i).map(|r| r.id))
    }
}

extern "system" fn proc(hwnd: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let Some(owner) = panel::owner(hwnd) else { return DefWindowProcW(hwnd, m, wp, lp) };
        let monitor = &owner.monitor;
        if let Some(r) = panel::common(owner, hwnd, m, wp, lp) {
            return r;
        }
        match m {
            WM_SIZE | WM_DPICHANGED => monitor.arrange(),
            WM_GETMINMAXINFO => {
                let info = lp.0 as *mut MINMAXINFO;
                (*info).ptMinTrackSize = POINT { x: owner.px(380.0), y: owner.px(260.0) };
            }
            WM_COMMAND => match (wp.0 & 0xFFFF, monitor.selected()) {
                (panel::CANCEL, _) => owner.emit(UiEvent::MonitorClosed),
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
