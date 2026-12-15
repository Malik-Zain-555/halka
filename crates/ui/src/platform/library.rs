//! The history and bookmarks window. Only the rows scrolled to so far are in memory.

use super::{Inner, edit, panel};
use crate::{LibraryState, UiEvent};
use browser_core::{
    commands::Command,
    library::{Row, Shelf},
};
use std::cell::{Cell, RefCell};
use windows::{
    Win32::{
        Foundation::*,
        Globalization::*,
        Graphics::Gdi::{DeleteObject, HFONT, InvalidateRect},
        System::{
            SystemServices::SS_CENTER,
            Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
        },
        UI::{Controls::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, Result, w},
};

const HISTORY: usize = 20;
const BOOKMARKS: usize = 21;
const SEARCH: usize = 22;
const LIST: usize = 23;
const OPEN: usize = 24;
const REMOVE: usize = 25;
const CLEAR: usize = 26;
const IMPORT: usize = 27;
const EXPORT: usize = 28;
/// Ask for more rows when this close to the end.
const AHEAD: i32 = 50;

#[derive(Default)]
pub struct Library {
    hwnd: Cell<HWND>,
    font: Cell<HFONT>,
    shelves: Cell<[HWND; 2]>,
    search: Cell<HWND>,
    list: Cell<HWND>,
    empty: Cell<HWND>,
    /// Open, remove, clear, import, export.
    buttons: Cell<[HWND; 5]>,
    shown: RefCell<LibraryState>,
}

impl Library {
    pub fn window(&self) -> Option<HWND> {
        Some(self.hwnd.get()).filter(|h| !h.is_invalid())
    }

    /// `None` closes it.
    pub fn set(&self, owner: &Inner, state: Option<LibraryState>) {
        match (state, self.window()) {
            (None, None) => {}
            (None, Some(hwnd)) => {
                let _ = unsafe { DestroyWindow(hwnd) };
            }
            (Some(state), open) => {
                if open.is_none() && self.open(owner).is_err() {
                    let half_made = self.hwnd.take();
                    let _ = unsafe { DestroyWindow(half_made) };
                    return owner.emit(UiEvent::LibraryClosed);
                }
                self.update(state, open.is_none());
                if open.is_none() {
                    panel::show(self.hwnd.get(), self.search.get());
                }
            }
        }
    }

    pub fn raise(&self) {
        if let Some(hwnd) = self.window() {
            let _ = unsafe { SetForegroundWindow(hwnd) };
        }
    }

    fn open(&self, owner: &Inner) -> Result<()> {
        let controls = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_LISTVIEW_CLASSES };
        unsafe { InitCommonControlsEx(&controls) }.ok()?;
        let hwnd = panel::open(owner, w!("BrowserLibrary"), w!("History"), proc, (820.0, 560.0), true)?;
        self.hwnd.set(hwnd);
        let shelf = (BS_AUTORADIOBUTTON | BS_PUSHLIKE) as u32 | WS_TABSTOP.0;
        self.shelves.set([
            panel::child(hwnd, w!("BUTTON"), w!("&History"), shelf | WS_GROUP.0, HISTORY)?,
            panel::child(hwnd, w!("BUTTON"), w!("&Bookmarks"), shelf, BOOKMARKS)?,
        ]);
        let search = WS_TABSTOP.0 | WS_GROUP.0 | WS_BORDER.0 | ES_AUTOHSCROLL as u32;
        self.search.set(panel::child(hwnd, w!("EDIT"), w!(""), search, SEARCH)?);
        let list_style = LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | LVS_NOCOLUMNHEADER | LVS_OWNERDATA | WS_TABSTOP.0;
        self.list.set(panel::child(hwnd, w!("SysListView32"), w!("Pages"), list_style, LIST)?);
        self.empty.set(panel::child(hwnd, w!("STATIC"), w!(""), SS_CENTER.0, 0)?);
        let button = |text, id| panel::child(hwnd, w!("BUTTON"), text, WS_TABSTOP.0, id);
        self.buttons.set([
            button(w!("&Open"), OPEN)?,
            button(w!("&Remove"), REMOVE)?,
            button(w!("&Clear browsing data..."), CLEAR)?,
            button(w!("&Import..."), IMPORT)?,
            button(w!("&Export..."), EXPORT)?,
        ]);
        unsafe {
            let extra = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER;
            SendMessageW(self.list.get(), LVM_SETEXTENDEDLISTVIEWSTYLE, None, Some(LPARAM(extra as isize)));
            // Shown while the box is empty, even when it has the keyboard.
            SendMessageW(self.search.get(), EM_SETCUEBANNER, Some(WPARAM(1)), Some(LPARAM(w!("Search").as_ptr() as isize)));
        }
        panel::add_columns(self.list.get());
        self.shown.replace(LibraryState::default());
        panel::listen(hwnd, owner);
        self.apply_theme(owner);
        self.arrange();
        Ok(())
    }

    fn controls(&self) -> Vec<HWND> {
        let mut all = vec![self.search.get(), self.list.get(), self.empty.get()];
        all.extend(self.shelves.get());
        all.extend(self.buttons.get());
        all
    }

    pub fn apply_theme(&self, owner: &Inner) {
        let Some(hwnd) = self.window() else { return };
        panel::apply_theme(owner, hwnd, &self.controls());
        panel::apply_list_theme(owner, self.list.get());
    }

    fn arrange(&self) {
        let Some(hwnd) = self.window() else { return };
        let scale = panel::scale(hwnd);
        let px = |v: f32| (v * scale).round() as i32;
        panel::set_font(&self.font, scale, &self.controls());
        let mut c = RECT::default();
        let _ = unsafe { GetClientRect(hwnd, &mut c) };
        let (pad, row, gap) = (px(14.0), px(30.0), px(8.0));
        let width = c.right - pad * 2;

        let tab = px(96.0);
        let [history, bookmarks] = self.shelves.get();
        panel::place(history, pad, pad, tab, row);
        panel::place(bookmarks, pad + tab, pad, tab, row);
        let search_x = pad + tab * 2 + gap * 2;
        panel::place(self.search.get(), search_x, pad + px(3.0), c.right - pad - search_x, px(24.0));

        let button_top = c.bottom - pad - row;
        let list_top = pad + row + gap;
        let list_h = button_top - gap - list_top;
        panel::place(self.list.get(), pad, list_top, width, list_h);
        panel::place(self.empty.get(), pad, list_top + list_h / 3, width, px(24.0));
        let [open, remove, clear, import, export] = self.buttons.get();
        panel::place(open, pad, button_top, tab, row);
        panel::place(remove, pad + tab + gap, button_top, tab, row);
        let right = c.right - pad;
        panel::place(clear, right - px(170.0), button_top, px(170.0), row);
        panel::place(export, right - tab, button_top, tab, row);
        panel::place(import, right - tab * 2 - gap, button_top, tab, row);

        let last = px(150.0);
        let rest = (width - last - px(22.0)).max(px(100.0));
        for (i, w) in [rest * 55 / 100, rest * 45 / 100, last].into_iter().enumerate() {
            unsafe { SendMessageW(self.list.get(), LVM_SETCOLUMNWIDTH, Some(WPARAM(i)), Some(LPARAM(w as isize))) };
        }
    }

    fn update(&self, new: LibraryState, opening: bool) {
        if !opening && *self.shown.borrow() == new {
            return;
        }
        let old = self.shown.replace(new.clone());
        let list = self.list.get();
        let bookmarks = new.shelf == Shelf::Bookmarks;
        unsafe {
            if old.shelf != new.shelf || opening {
                let _ = SetWindowTextW(self.hwnd.get(), if bookmarks { w!("Bookmarks") } else { w!("History") });
                for (h, on) in self.shelves.get().into_iter().zip([!bookmarks, bookmarks]) {
                    SendMessageW(h, BM_SETCHECK, Some(WPARAM(on as usize)), None);
                }
                let [_, _, clear, import, export] = self.buttons.get();
                for (h, on) in [(clear, !bookmarks), (import, bookmarks), (export, bookmarks)] {
                    let _ = ShowWindow(h, if on { SW_SHOWNA } else { SW_HIDE });
                }
            }
            SendMessageW(list, LVM_SETITEMCOUNT, Some(WPARAM(new.rows.len())), Some(LPARAM(LVSICF_NOSCROLL as isize)));
            // Otherwise it is the same list, only longer or with a row gone: keep the place in it.
            if old.shelf != new.shelf || old.text != new.text || opening {
                let mask = LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0);
                let nothing = LVITEMW { stateMask: mask, ..Default::default() };
                SendMessageW(list, LVM_SETITEMSTATE, Some(WPARAM(usize::MAX)), Some(LPARAM(&nothing as *const _ as isize)));
                SendMessageW(list, LVM_ENSUREVISIBLE, Some(WPARAM(0)), None);
            }
            let why = if !new.rows.is_empty() || new.loading {
                ""
            } else if !new.text.trim().is_empty() {
                "Nothing found"
            } else if bookmarks {
                "No bookmarks yet. Click the star in the address bar to add one."
            } else {
                "No history yet"
            };
            let _ = SetWindowTextW(self.empty.get(), &HSTRING::from(why));
            let _ = ShowWindow(self.empty.get(), if why.is_empty() { SW_HIDE } else { SW_SHOWNA });
            let _ = SetWindowPos(self.empty.get(), Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            let _ = InvalidateRect(Some(list), None, false);
        }
        self.enable_buttons();
    }

    fn selected(&self) -> Option<Row> {
        let i = panel::selected_index(self.list.get())?;
        self.shown.borrow().rows.get(i).cloned()
    }

    fn enable_buttons(&self) {
        let on = self.selected().is_some();
        let [open, remove, ..] = self.buttons.get();
        unsafe {
            let _ = EnableWindow(open, on);
            let _ = EnableWindow(remove, on);
        }
    }

    /// The list asks for the text of each row it is about to draw.
    fn fill(&self, lp: LPARAM) {
        let item = unsafe { &mut (*(lp.0 as *mut NMLVDISPINFOW)).item };
        let shown = self.shown.borrow();
        let Some(row) = shown.rows.get(item.iItem as usize) else { return };
        if !item.mask.contains(LVIF_TEXT) || item.cchTextMax <= 0 {
            return;
        }
        let text = match item.iSubItem {
            0 if row.title.is_empty() => row.url.clone(),
            0 => row.title.clone(),
            1 => row.url.clone(),
            _ if shown.shelf == Shelf::Bookmarks => row.folder.clone(),
            _ => when(row.time),
        };
        let wide: Vec<u16> = text.encode_utf16().take(item.cchTextMax as usize - 1).chain([0]).collect();
        unsafe { std::ptr::copy_nonoverlapping(wide.as_ptr(), item.pszText.0, wide.len()) };
    }

    fn command(&self, owner: &Inner, id: usize, code: u32) {
        match id {
            panel::CANCEL => owner.emit(UiEvent::LibraryClosed),
            panel::ENTER | OPEN => {
                if let Some(row) = self.selected() {
                    owner.emit(UiEvent::LibraryOpen(row.url));
                }
            }
            REMOVE => self.remove(owner),
            CLEAR => owner.emit(UiEvent::Command(Command::ClearData)),
            IMPORT => owner.emit(UiEvent::ImportBookmarks),
            EXPORT => owner.emit(UiEvent::ExportBookmarks),
            HISTORY | BOOKMARKS if code == BN_CLICKED => {
                let shelf = if id == HISTORY { Shelf::History } else { Shelf::Bookmarks };
                if self.shown.borrow().shelf != shelf {
                    owner.emit(UiEvent::LibraryShelf(shelf));
                }
            }
            SEARCH if code == EN_CHANGE => owner.emit(UiEvent::LibrarySearched(edit::text(self.search.get()))),
            _ => {}
        }
    }

    fn remove(&self, owner: &Inner) {
        if let Some(row) = self.selected() {
            owner.emit(UiEvent::LibraryRemove(row.url));
        }
    }

    fn notify(&self, owner: &Inner, lp: LPARAM) {
        let header = unsafe { &*(lp.0 as *const NMHDR) };
        if header.idFrom != LIST {
            return;
        }
        match header.code {
            LVN_GETDISPINFOW => self.fill(lp),
            LVN_ODCACHEHINT => {
                let to = unsafe { (*(lp.0 as *const NMLVCACHEHINT)).iTo };
                if to + AHEAD >= self.shown.borrow().rows.len() as i32 {
                    owner.emit(UiEvent::LibraryMore);
                }
            }
            LVN_ITEMCHANGED => self.enable_buttons(),
            NM_DBLCLK => self.command(owner, OPEN, BN_CLICKED),
            LVN_KEYDOWN if unsafe { (*(lp.0 as *const NMLVKEYDOWN)).wVKey } == VK_DELETE.0 => self.remove(owner),
            _ => {}
        }
    }
}

/// Date and time in the user's own format.
fn when(time: i64) -> String {
    const FROM_1601_TO_1970: i64 = 11_644_473_600;
    let ticks = time.saturating_add(FROM_1601_TO_1970).max(0) as u64 * 10_000_000;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let (mut date, mut clock) = ([0u16; 40], [0u16; 40]);
    unsafe {
        if FileTimeToSystemTime(&file, &mut utc).is_err() || SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_err() {
            return String::new();
        }
        let d = GetDateFormatEx(None, DATE_SHORTDATE, Some(&local), None, Some(&mut date), None);
        let t = GetTimeFormatEx(None, TIME_NOSECONDS, Some(&local), None, Some(&mut clock));
        let text = |buffer: &[u16], n: i32| String::from_utf16_lossy(&buffer[..(n - 1).max(0) as usize]);
        format!("{}  {}", text(&date, d), text(&clock, t))
    }
}

extern "system" fn proc(hwnd: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let Some(owner) = panel::owner(hwnd) else { return DefWindowProcW(hwnd, m, wp, lp) };
        let library = &owner.library;
        if let Some(r) = panel::common(owner, hwnd, m, wp, lp) {
            return r;
        }
        match m {
            WM_SIZE | WM_DPICHANGED => library.arrange(),
            WM_GETMINMAXINFO => {
                let info = lp.0 as *mut MINMAXINFO;
                (*info).ptMinTrackSize = POINT { x: owner.px(480.0), y: owner.px(300.0) };
            }
            WM_COMMAND => library.command(owner, wp.0 & 0xFFFF, (wp.0 >> 16) as u32),
            WM_NOTIFY => library.notify(owner, lp),
            WM_CLOSE => owner.emit(UiEvent::LibraryClosed),
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                library.hwnd.set(HWND::default());
                library.shown.replace(LibraryState::default());
                let _ = DeleteObject(library.font.take().into());
                return DefWindowProcW(hwnd, m, wp, lp);
            }
            _ => return DefWindowProcW(hwnd, m, wp, lp),
        }
        LRESULT(0)
    }
}
