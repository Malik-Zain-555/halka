//! The "Clear browsing data" window.

use super::{Inner, panel};
use crate::UiEvent;
use browser_core::library::Clearing;
use std::cell::Cell;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::{DeleteObject, HFONT},
        UI::{Controls::*, WindowsAndMessaging::*},
    },
    core::{Result, w},
};

const HOUR: i64 = 60 * 60;
/// In the order of the list in the window.
const PASTS: [Option<i64>; 5] = [Some(HOUR), Some(24 * HOUR), Some(7 * 24 * HOUR), Some(28 * 24 * HOUR), None];

#[derive(Default)]
pub struct Clear {
    hwnd: Cell<HWND>,
    font: Cell<HFONT>,
    range: Cell<HWND>,
    /// The label, then history, cookies, cache and passwords, then the two buttons.
    controls: Cell<[HWND; 7]>,
}

impl Clear {
    pub fn window(&self) -> Option<HWND> {
        Some(self.hwnd.get()).filter(|h| !h.is_invalid())
    }

    pub fn open(&self, owner: &Inner) {
        if let Some(hwnd) = self.window() {
            let _ = unsafe { SetForegroundWindow(hwnd) };
        } else if self.make(owner).is_err() {
            let _ = unsafe { DestroyWindow(self.hwnd.take()) };
        } else {
            panel::show(self.hwnd.get(), self.range.get());
        }
    }

    fn make(&self, owner: &Inner) -> Result<()> {
        let hwnd = panel::open(owner, w!("BrowserClear"), w!("Clear browsing data"), proc, (440.0, 300.0), false)?;
        self.hwnd.set(hwnd);
        let label = panel::child(hwnd, w!("STATIC"), w!("&Time range"), 0, 0)?;
        self.range.set(panel::child(hwnd, w!("COMBOBOX"), w!(""), CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0 | WS_VSCROLL.0, 0)?);
        for text in [w!("Last hour"), w!("Last 24 hours"), w!("Last 7 days"), w!("Last 4 weeks"), w!("All time")] {
            unsafe { SendMessageW(self.range.get(), CB_ADDSTRING, None, Some(LPARAM(text.as_ptr() as isize))) };
        }
        unsafe { SendMessageW(self.range.get(), CB_SETCURSEL, Some(WPARAM(0)), None) };
        let check = |text| panel::child(hwnd, w!("BUTTON"), text, BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, 0);
        let history = check(w!("&History, closed tabs and Back lists"))?;
        let cookies = check(w!("&Cookies and site data (signs you out of sites)"))?;
        let cache = check(w!("Cached &files"))?;
        let passwords = check(w!("Saved &passwords"))?;
        // Cookies are left for the user to choose, because clearing them signs out of everything.
        for h in [history, cache] {
            unsafe { SendMessageW(h, BM_SETCHECK, Some(WPARAM(1)), None) };
        }
        let clear = panel::child(hwnd, w!("BUTTON"), w!("Clear"), BS_DEFPUSHBUTTON as u32 | WS_TABSTOP.0, panel::ENTER)?;
        let cancel = panel::child(hwnd, w!("BUTTON"), w!("Cancel"), WS_TABSTOP.0, panel::CANCEL)?;
        self.controls.set([label, history, cookies, cache, passwords, clear, cancel]);
        panel::listen(hwnd, owner);
        self.apply_theme(owner);
        self.arrange();
        Ok(())
    }

    pub fn apply_theme(&self, owner: &Inner) {
        let Some(hwnd) = self.window() else { return };
        let [_, history, cookies, cache, passwords, clear, cancel] = self.controls.get();
        panel::apply_theme(owner, hwnd, &[clear, cancel]);
        unsafe {
            let dark = owner.theme.get().dark;
            let _ = SetWindowTheme(self.range.get(), if dark { w!("DarkMode_CFD") } else { w!("CFD") }, None);
            // With its usual look a checkbox ignores our text colour, which is unreadable on a dark background.
            for h in [history, cookies, cache, passwords] {
                let _ = if dark { SetWindowTheme(h, w!(""), w!("")) } else { SetWindowTheme(h, w!("Explorer"), None) };
            }
        }
    }

    fn arrange(&self) {
        let Some(hwnd) = self.window() else { return };
        let scale = panel::scale(hwnd);
        let px = |v: f32| (v * scale).round() as i32;
        let controls = self.controls.get();
        panel::set_font(&self.font, scale, &[&controls[..], &[self.range.get()]].concat());
        let [label, history, cookies, cache, passwords, clear, cancel] = controls;
        let mut c = RECT::default();
        let _ = unsafe { GetClientRect(hwnd, &mut c) };
        let pad = px(18.0);
        panel::place(label, pad, pad + px(4.0), px(90.0), px(22.0));
        // The height is that of the opened list.
        panel::place(self.range.get(), pad + px(96.0), pad, px(180.0), px(200.0));
        for (i, h) in [history, cookies, cache, passwords].into_iter().enumerate() {
            panel::place(h, pad, pad + px(42.0 + 30.0 * i as f32), c.right - pad * 2, px(24.0));
        }
        let (w, h) = (px(96.0), px(30.0));
        panel::place(cancel, c.right - pad - w, c.bottom - pad - h, w, h);
        panel::place(clear, c.right - pad - w * 2 - px(8.0), c.bottom - pad - h, w, h);
    }

    fn close(&self) {
        let _ = unsafe { DestroyWindow(self.hwnd.get()) };
    }

    fn submit(&self, owner: &Inner) {
        let ask = |h: HWND, m: u32| unsafe { SendMessageW(h, m, None, None).0 };
        let [_, history, cookies, cache, passwords, ..] = self.controls.get();
        let on = |h| ask(h, BM_GETCHECK) == 1;
        let past = usize::try_from(ask(self.range.get(), CB_GETCURSEL)).ok().and_then(|i| PASTS.get(i));
        // If the choice can't be read, clear the least.
        let what = Clearing { past: past.copied().unwrap_or(PASTS[0]), history: on(history), cookies: on(cookies), cache: on(cache), passwords: on(passwords) };
        self.close();
        if what.history || what.cookies || what.cache || what.passwords {
            owner.emit(UiEvent::ClearData(what));
        }
    }
}

extern "system" fn proc(hwnd: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let Some(owner) = panel::owner(hwnd) else { return DefWindowProcW(hwnd, m, wp, lp) };
        let this = &owner.clear;
        if let Some(r) = panel::common(owner, hwnd, m, wp, lp) {
            return r;
        }
        match m {
            WM_DPICHANGED => this.arrange(),
            WM_COMMAND if wp.0 & 0xFFFF == panel::ENTER => this.submit(owner),
            WM_COMMAND if wp.0 & 0xFFFF == panel::CANCEL => this.close(),
            WM_CLOSE => this.close(),
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                this.hwnd.set(HWND::default());
                let _ = DeleteObject(this.font.take().into());
                return DefWindowProcW(hwnd, m, wp, lp);
            }
            _ => return DefWindowProcW(hwnd, m, wp, lp),
        }
        LRESULT(0)
    }
}
