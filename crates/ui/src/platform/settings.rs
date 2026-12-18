//! The settings window. Every change counts at once; there is nothing to confirm.

use super::{Inner, mods, panel};
use crate::{SettingsState, UiEvent};
use browser_core::{
    commands::{ACTIONS, Command, Shortcut},
    input::ENGINES,
    layout::Mode,
    sites::Colors,
};
use std::cell::{Cell, RefCell};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::{DeleteObject, HFONT},
        UI::{Controls::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, PCWSTR, Result, w},
};

const LAYOUT: usize = 40;
/// Three in a row: as Windows, light, dark.
const COLORS: usize = 60;
const LAST_COLOR: usize = 62;
const BAR: usize = 42;
const ADS: usize = 43;
const SEARCHES: usize = 44;
const PASSWORDS: usize = 45;
const KEYS: usize = 46;
const CHANGE: usize = 47;
const NONE: usize = 48;
const USUAL: usize = 49;
const CLEAR: usize = 50;
const FORGET: usize = 51;
const ENGINE: usize = 52;
const AI_MODE: usize = 53;

/// In the order of the lists in the window.
const LAYOUTS: [Mode; 3] = [Mode::Top, Mode::Sidebar, Mode::SidebarNarrow];
const COLOR_CHOICES: [Colors; 3] = [Colors::FollowWindows, Colors::Light, Colors::Dark];
const HINT: &str = "Pick a command, then \u{201C}Change\u{201D} and press the new keys.";

#[derive(Default)]
pub struct Settings {
    hwnd: Cell<HWND>,
    font: Cell<HFONT>,
    /// "Appearance", what it applies to, "Tabs", how ad blocking is doing, "Keyboard shortcuts", what to do with those,
    /// and "Search engine".
    labels: Cell<[HWND; 7]>,
    colors: Cell<[HWND; 3]>,
    layout: Cell<HWND>,
    engine: Cell<HWND>,
    /// Bookmarks bar, ads, suggestions, AI Mode, passwords.
    checks: Cell<[HWND; 5]>,
    keys: Cell<HWND>,
    /// Change, no keys, usual keys, clear data, forget sites, close.
    buttons: Cell<[HWND; 6]>,
    shown: RefCell<SettingsState>,
    /// The command whose new keys are being waited for.
    waiting: Cell<Option<Command>>,
}

impl Settings {
    pub fn window(&self) -> Option<HWND> {
        Some(self.hwnd.get()).filter(|h| !h.is_invalid())
    }

    pub fn raise(&self) {
        if let Some(hwnd) = self.window() {
            let _ = unsafe { SetForegroundWindow(hwnd) };
        }
    }

    /// `None` closes it.
    pub fn set(&self, owner: &Inner, state: Option<SettingsState>) {
        match (state, self.window()) {
            (None, None) => {}
            (None, Some(hwnd)) => {
                let _ = unsafe { DestroyWindow(hwnd) };
            }
            (Some(state), open) => {
                if open.is_none() && self.open(owner).is_err() {
                    let half_made = self.hwnd.take();
                    let _ = unsafe { DestroyWindow(half_made) };
                    return owner.emit(UiEvent::SettingsClosed);
                }
                self.update(state, open.is_none());
                if open.is_none() {
                    panel::show(self.hwnd.get(), self.colors.get()[0]);
                }
            }
        }
    }

    fn open(&self, owner: &Inner) -> Result<()> {
        let controls = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_LISTVIEW_CLASSES };
        unsafe { InitCommonControlsEx(&controls) }.ok()?;
        let hwnd = panel::open(owner, w!("BrowserSettings"), w!("Settings"), proc, (600.0, 780.0), true)?;
        self.hwnd.set(hwnd);
        let label = |text| panel::child(hwnd, w!("STATIC"), text, 0, 0);
        let check = |text, id| panel::child(hwnd, w!("BUTTON"), text, BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, id);
        let button = |text, id| panel::child(hwnd, w!("BUTTON"), text, WS_TABSTOP.0, id);
        // Made in the order in which Tab goes through them.
        let appearance = label(w!("Overall &appearance"))?;
        let color = |text, id, first: bool| {
            let style = (BS_AUTORADIOBUTTON | BS_PUSHLIKE) as u32 | if first { WS_TABSTOP.0 | WS_GROUP.0 } else { 0 };
            panel::child(hwnd, w!("BUTTON"), text, style, id)
        };
        self.colors.set([
            color(w!("\u{1F4BB}  System"), COLORS, true)?,
            color(w!("\u{2600}  Light"), COLORS + 1, false)?,
            color(w!("\u{263E}  Dark"), LAST_COLOR, false)?,
        ]);
        let applies = panel::child(hwnd, w!("STATIC"), w!("For websites, this browser, its windows and menus"), WS_GROUP.0, 0)?;
        let tabs = label(w!("&Tabs"))?;
        let layout = panel::picker(hwnd, &[w!("On top"), w!("At the side"), w!("At the side, only icons")], 0, LAYOUT)?;
        self.layout.set(layout);
        let bar = check(w!("Show the &bookmarks bar"), BAR)?;
        let ads = check(w!("Bloc&k ads and trackers"), ADS)?;
        let blocking = label(w!(""))?;
        let search = label(w!("Search &engine"))?;
        let names: Vec<HSTRING> = ENGINES.iter().map(|e| HSTRING::from(e.name())).collect();
        let names: Vec<PCWSTR> = names.iter().map(|n| PCWSTR(n.as_ptr())).collect();
        self.engine.set(panel::picker(hwnd, &names, 0, ENGINE)?);
        let searches = check(w!("&Suggest searches while typing (sends what you type to the search engine)"), SEARCHES)?;
        let ai = check(w!("Show Google AI &Mode in the address bar"), AI_MODE)?;
        let passwords = check(w!("Offer to save &passwords"), PASSWORDS)?;
        self.checks.set([bar, ads, searches, ai, passwords]);
        let shortcuts = label(w!("Keyboard sho&rtcuts"))?;
        let list_style = LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | LVS_NOCOLUMNHEADER | WS_TABSTOP.0;
        self.keys.set(panel::child(hwnd, w!("SysListView32"), w!("Keyboard shortcuts"), list_style, KEYS)?);
        let extra = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER;
        unsafe { SendMessageW(self.keys.get(), LVM_SETEXTENDEDLISTVIEWSTYLE, None, Some(LPARAM(extra as isize))) };
        panel::add_columns(self.keys.get());
        let hint = label(w!(""))?;
        self.labels.set([appearance, applies, tabs, blocking, shortcuts, hint, search]);
        self.buttons.set([
            button(w!("C&hange..."), CHANGE)?,
            button(w!("&No keys"), NONE)?,
            button(w!("&Usual keys"), USUAL)?,
            button(w!("C&lear browsing data..."), CLEAR)?,
            button(w!("&Forget choices for sites"), FORGET)?,
            button(w!("Close"), panel::CANCEL)?,
        ]);
        self.shown.replace(SettingsState::default());
        self.waiting.set(None);
        panel::listen(hwnd, owner);
        self.apply_theme(owner);
        self.arrange();
        self.say(HINT);
        Ok(())
    }

    pub fn apply_theme(&self, owner: &Inner) {
        let Some(hwnd) = self.window() else { return };
        panel::apply_theme(owner, hwnd, &[&self.buttons.get()[..], &self.colors.get(), &[self.keys.get()]].concat());
        panel::apply_choice_theme(owner, &self.checks.get(), &[self.layout.get(), self.engine.get()]);
        panel::apply_list_theme(owner, self.keys.get());
    }

    fn arrange(&self) {
        let Some(hwnd) = self.window() else { return };
        let scale = panel::scale(hwnd);
        let px = |v: f32| (v * scale).round() as i32;
        let all = [&self.labels.get()[..], &self.colors.get(), &self.checks.get(), &self.buttons.get(), &[self.keys.get(), self.layout.get(), self.engine.get()]].concat();
        panel::set_font(&self.font, scale, &all);
        let mut c = RECT::default();
        let _ = unsafe { GetClientRect(hwnd, &mut c) };
        let pad = px(18.0);
        let width = c.right - pad * 2;
        let [appearance, applies, tabs, blocking, shortcuts, hint, search] = self.labels.get();
        let mut y = pad;
        let field = pad + px(136.0);
        panel::place(appearance, pad, y + px(8.0), px(130.0), px(22.0));
        for (i, h) in self.colors.get().into_iter().enumerate() {
            panel::place(h, field + px(112.0) * i as i32, y, px(112.0), px(34.0));
        }
        panel::place(applies, field, y + px(40.0), width - px(136.0), px(20.0));
        y += px(70.0);
        panel::place(tabs, pad, y + px(4.0), px(130.0), px(22.0));
        // The height is that of the opened list.
        panel::place(self.layout.get(), field, y, px(230.0), px(200.0));
        y += px(38.0);
        for (i, check) in self.checks.get().into_iter().enumerate() {
            panel::place(check, pad, y, width, px(24.0));
            y += px(26.0);
            if i == 1 {
                panel::place(blocking, pad + px(18.0), y, width - px(18.0), px(20.0));
                y += px(34.0);
                panel::place(search, pad, y + px(4.0), px(130.0), px(22.0));
                panel::place(self.engine.get(), field, y, px(230.0), px(200.0));
                y += px(38.0);
            }
        }
        y += px(10.0);
        panel::place(shortcuts, pad, y, width, px(20.0));
        y += px(24.0);
        let (row, gap) = (px(30.0), px(8.0));
        let bottom = c.bottom - pad - row;
        let key_buttons = bottom - px(14.0) - row;
        let hint_y = key_buttons - px(26.0);
        panel::place(self.keys.get(), pad, y, width, hint_y - px(6.0) - y);
        panel::place(hint, pad, hint_y, width, px(20.0));
        let [change, none, usual, clear, forget, close] = self.buttons.get();
        let w = px(130.0);
        for (i, h) in [change, none, usual].into_iter().enumerate() {
            panel::place(h, pad + (w + gap) * i as i32, key_buttons, w, row);
        }
        panel::place(clear, pad, bottom, px(170.0), row);
        panel::place(forget, pad + px(170.0) + gap, bottom, px(190.0), row);
        panel::place(close, c.right - pad - px(96.0), bottom, px(96.0), row);
        let (keys, mark) = (px(190.0), px(80.0));
        for (i, w) in [(width - keys - mark - px(22.0)).max(px(120.0)), keys, mark].into_iter().enumerate() {
            unsafe { SendMessageW(self.keys.get(), LVM_SETCOLUMNWIDTH, Some(WPARAM(i)), Some(LPARAM(w as isize))) };
        }
    }

    fn update(&self, new: SettingsState, opening: bool) {
        let old = self.shown.replace(new.clone());
        if old == new && !opening {
            return;
        }
        let layout = LAYOUTS.iter().position(|l| *l == new.layout).unwrap_or(0);
        unsafe { SendMessageW(self.layout.get(), CB_SETCURSEL, Some(WPARAM(layout)), None) };
        for (h, c) in self.colors.get().into_iter().zip(COLOR_CHOICES) {
            panel::set_checked(h, c == new.settings.colors);
        }
        let s = new.settings;
        let engine = ENGINES.iter().position(|e| *e == s.engine).unwrap_or(0);
        unsafe { SendMessageW(self.engine.get(), CB_SETCURSEL, Some(WPARAM(engine)), None) };
        for (h, on) in self.checks.get().into_iter().zip([s.bar, s.block_ads, s.search_suggestions, s.ai_mode, s.passwords]) {
            panel::set_checked(h, on);
        }
        if old.blocking != new.blocking || opening {
            let _ = unsafe { SetWindowTextW(self.labels.get()[3], &HSTRING::from(&new.blocking)) };
        }
        if old.keys != new.keys || opening {
            for (i, a) in ACTIONS.iter().enumerate() {
                let keys: Vec<String> = new.keys.keys(a.command).into_iter().filter_map(Shortcut::label).collect();
                panel::set_cell(self.keys.get(), i, 0, a.label);
                panel::set_cell(self.keys.get(), i, 1, &keys.join(", "));
                panel::set_cell(self.keys.get(), i, 2, if new.keys.is_changed(a.command) { "changed" } else { "" });
            }
        }
        let _ = unsafe { EnableWindow(self.buttons.get()[4], new.sites > 0) };
        self.enable_buttons();
    }

    fn selected(&self) -> Option<Command> {
        ACTIONS.get(panel::selected_index(self.keys.get())?).map(|a| a.command)
    }

    fn enable_buttons(&self) {
        let chosen = self.selected();
        let [change, none, usual, ..] = self.buttons.get();
        let keys = self.shown.borrow().keys.clone();
        unsafe {
            let _ = EnableWindow(change, chosen.is_some());
            let _ = EnableWindow(none, chosen.is_some_and(|c| !keys.keys(c).is_empty()));
            let _ = EnableWindow(usual, chosen.is_some_and(|c| keys.is_changed(c)));
        }
    }

    fn say(&self, text: &str) {
        let _ = unsafe { SetWindowTextW(self.labels.get()[5], &HSTRING::from(text)) };
    }

    fn wait_for_keys(&self, command: Option<Command>) {
        self.waiting.set(command);
        if let Some(a) = command.and_then(|c| ACTIONS.iter().find(|a| a.command == c)) {
            self.say(&format!("Press the new keys for \u{201C}{}\u{201D}. Esc leaves them as they are.", a.label));
            let _ = unsafe { SetFocus(Some(self.keys.get())) };
        } else {
            self.say(HINT);
        }
    }

    /// Takes key presses while new keys are waited for. Returns whether the message was one.
    pub fn capture(&self, owner: &Inner, msg: &MSG) -> bool {
        let (Some(command), Some(hwnd)) = (self.waiting.get(), self.window()) else { return false };
        let ours = msg.hwnd == hwnd || unsafe { IsChild(hwnd, msg.hwnd) }.as_bool();
        if !ours || !matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP | WM_CHAR | WM_SYSCHAR) {
            return false;
        }
        let key = VIRTUAL_KEY(msg.wParam.0 as u16);
        let only_held = matches!(key, VK_CONTROL | VK_SHIFT | VK_MENU | VK_LWIN | VK_RWIN | VK_CAPITAL);
        if !matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN) || only_held {
            return true;
        }
        let wanted = Shortcut { key: key.0 as u32, mods: mods() };
        if wanted.mods == Default::default() && key == VK_ESCAPE {
            self.wait_for_keys(None);
            return true;
        }
        if let Some(why) = wanted.trouble() {
            self.say(&format!("{why} Press others, or Esc."));
            return true;
        }
        let other = self.shown.borrow().keys.find(wanted).filter(|c| *c != command);
        let other = other.and_then(|c| ACTIONS.iter().find(|a| a.command == c)).map(|a| a.label);
        self.wait_for_keys(None);
        let free = other.is_none_or(|other| {
            let text = format!("{} is used for \u{201C}{other}\u{201D}. Use it here instead?", wanted.label().unwrap_or_default());
            unsafe { MessageBoxW(Some(hwnd), &HSTRING::from(text), w!("Settings"), MB_YESNO | MB_ICONQUESTION) == IDYES }
        });
        if free {
            owner.emit(UiEvent::KeysChosen(command, Some(wanted)));
        }
        true
    }

    fn command(&self, owner: &Inner, id: usize, code: u32) {
        match id {
            panel::CANCEL => owner.emit(UiEvent::SettingsClosed),
            LAYOUT if code == CBN_SELCHANGE => {
                if let Some(mode) = panel::picked(self.layout.get()).and_then(|i| LAYOUTS.get(i)) {
                    owner.emit(UiEvent::LayoutChosen(*mode));
                }
            }
            COLORS..=LAST_COLOR if code == BN_CLICKED && self.shown.borrow().settings.colors != COLOR_CHOICES[id - COLORS] => {
                owner.emit(UiEvent::AppearanceChosen(COLOR_CHOICES[id - COLORS]));
            }
            BAR | ADS | SEARCHES | AI_MODE | PASSWORDS => {
                let [bar, block_ads, search_suggestions, ai_mode, passwords] = self.checks.get().map(panel::is_checked);
                let old = self.shown.borrow().settings;
                let new = browser_core::bar::Settings { bar, passwords, block_ads, search_suggestions, ai_mode, ..old };
                owner.emit(UiEvent::SettingsChanged(new));
            }
            ENGINE if code == CBN_SELCHANGE => {
                if let Some(engine) = panel::picked(self.engine.get()).and_then(|i| ENGINES.get(i)) {
                    let old = self.shown.borrow().settings;
                    owner.emit(UiEvent::SettingsChanged(browser_core::bar::Settings { engine: *engine, ..old }));
                }
            }
            CHANGE => self.wait_for_keys(self.selected()),
            NONE => {
                if let Some(c) = self.selected() {
                    owner.emit(UiEvent::KeysChosen(c, None));
                }
            }
            USUAL => {
                if let Some(c) = self.selected() {
                    owner.emit(UiEvent::KeysReset(c));
                }
            }
            CLEAR => owner.emit(UiEvent::Command(Command::ClearData)),
            FORGET => owner.emit(UiEvent::ForgetSites),
            _ => {}
        }
    }
}

extern "system" fn proc(hwnd: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let Some(owner) = panel::owner(hwnd) else { return DefWindowProcW(hwnd, m, wp, lp) };
        let this = &owner.settings;
        if let Some(r) = panel::common(owner, hwnd, m, wp, lp) {
            return r;
        }
        match m {
            WM_SIZE | WM_DPICHANGED => this.arrange(),
            WM_GETMINMAXINFO => {
                let info = lp.0 as *mut MINMAXINFO;
                (*info).ptMinTrackSize = POINT { x: owner.px(520.0), y: owner.px(540.0) };
            }
            WM_COMMAND => this.command(owner, wp.0 & 0xFFFF, (wp.0 >> 16) as u32),
            WM_ACTIVATE if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE && this.waiting.get().is_some() => this.wait_for_keys(None),
            WM_NOTIFY => {
                let header = &*(lp.0 as *const NMHDR);
                if header.idFrom == KEYS && header.code == NM_DBLCLK {
                    this.wait_for_keys(this.selected());
                } else if header.idFrom == KEYS && header.code == LVN_ITEMCHANGED {
                    this.enable_buttons();
                }
            }
            WM_CLOSE => owner.emit(UiEvent::SettingsClosed),
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                this.hwnd.set(HWND::default());
                this.waiting.set(None);
                let _ = DeleteObject(this.font.take().into());
                return DefWindowProcW(hwnd, m, wp, lp);
            }
            _ => return DefWindowProcW(hwnd, m, wp, lp),
        }
        LRESULT(0)
    }
}
