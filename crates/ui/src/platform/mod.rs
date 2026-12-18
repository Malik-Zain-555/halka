//! Window, message loop, title-bar behaviour and input.
//!
//! Win32 can call `wndproc` again from inside almost any call made here. So: state lives in cells, and no
//! `RefCell` borrow is held across a call that can send messages.

mod clear;
mod edit;
pub mod instance;
mod library;
pub mod list;
mod menu;
mod monitor;
mod panel;
mod settings;
pub mod setup;
mod sidebar;
pub mod theme;
mod tip;

use crate::{
    ChromeState, Instance, LibraryState, MonitorState, SettingsState, UiEvent,
    render::{Dragged, NOT_SECURE, Part, Renderer, Scene},
};
use browser_core::{
    bar::BarItem,
    commands::{Command, Mods, command_for},
    layout::{ChromeInput, ChromeLayout, Hit, Mode, Rect, TabShape, chrome_layout},
    sites::Colors,
    tabs::TabId,
};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};
use theme::Theme;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            Controls::*,
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            Shell::{Common::COMDLG_FILTERSPEC, FileOpenDialog, FileSaveDialog, IFileDialog, SIGDN_FILESYSPATH, ShellExecuteW},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, Result, w},
};

const WAKE: u32 = WM_APP + 1;
const EDIT_ID: usize = 100;
const TIMER: usize = 1;
const MIN_WIDTH: f32 = 420.0;
const MIN_HEIGHT: f32 = 300.0;
/// A page could ask something just as the user is about to click there, so early clicks don't count.
const ASK_SETTLES: Duration = Duration::from_millis(600);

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

/// The same for another thread.
#[derive(Clone, Copy)]
pub struct RemoteWaker(isize);

impl RemoteWaker {
    pub fn wake(&self) {
        // Once the window is gone this fails, and nobody is waiting any more.
        let _ = unsafe { PostMessageW(Some(HWND(self.0 as _)), WAKE, WPARAM(0), LPARAM(0)) };
    }
}

pub struct Window(Rc<Inner>);

/// The mouse went down on a tab and is still held.
#[derive(Clone, Copy)]
struct Drag {
    id: TabId,
    /// Positions run along the tabs: across the top, or down the sidebar.
    start: i32,
    /// Distance from the tab's near edge to the mouse.
    grab: i32,
    at: i32,
    /// It has moved far enough to be a drag and not a click.
    moving: bool,
}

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
    drag: Cell<Option<Drag>>,
    scroll: Cell<i32>,
    /// How wide each item on the bookmarks bar would like to be.
    bar_widths: RefCell<Vec<i32>>,
    /// The same for the buttons on the bar that asks something, and when the question appeared.
    ask_widths: RefCell<Vec<i32>>,
    ask_since: Cell<Instant>,
    /// Where to return to when fullscreen ends.
    windowed: Cell<Option<(WINDOWPLACEMENT, i32)>>,
    instance: HSTRING,
    active: Cell<bool>,
    /// Which side gets the keyboard back when the window is activated again.
    focus_on_address: Cell<bool>,
    monitor: monitor::Monitor,
    library: library::Library,
    clear: clear::Clear,
    settings: settings::Settings,
    list: list::List,
    sidebar: sidebar::Sidebar,
    tip: tip::Tip,
    /// The window the mouse was last seen in.
    mouse_in: Cell<HWND>,
    timer: Cell<Option<u32>>,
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

/// The picture the program was built with. Windows picks the right size for the title bar and the taskbar.
fn own_icon(instance: HINSTANCE) -> HICON {
    unsafe { LoadIconW(Some(instance), windows::core::PCWSTR(1 as _)) }.unwrap_or_default()
}

impl Window {
    /// `on_event` must only queue; `on_wake` is where queued work is done.
    pub fn new(profile: &Instance, waker: Waker, on_event: OnEvent, on_wake: OnWake) -> Result<Window> {
        unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                lpszClassName: w!("BrowserWindow"),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hIcon: own_icon(instance),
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
                drag: Cell::new(None),
                scroll: Cell::new(0),
                bar_widths: RefCell::default(),
                ask_widths: RefCell::default(),
                ask_since: Cell::new(Instant::now()),
                windowed: Cell::new(None),
                instance: profile.name.clone(),
                active: Cell::new(true),
                focus_on_address: Cell::new(true),
                monitor: Default::default(),
                library: Default::default(),
                clear: Default::default(),
                settings: Default::default(),
                list: Default::default(),
                sidebar: Default::default(),
                tip: Default::default(),
                mouse_in: Cell::default(),
                timer: Cell::new(None),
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
            inner.scale.set(theme::dpi(hwnd) as f32 / 96.0);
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
            inner.sidebar.create(&inner)?;
            inner.list.create(&inner)?;
            inner.tip.create(&inner);
            inner.apply_theme();
            inner.apply_font();

            inner.waker.0.set(hwnd.0 as isize);
            // Later launches look for this mark. Set last, once messages can be handled.
            SetPropW(hwnd, &inner.instance, Some(HANDLE(hwnd.0)))?;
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

    pub fn remote_waker(&self) -> RemoteWaker {
        RemoteWaker(self.handle())
    }

    pub fn page_rect(&self) -> Rect {
        self.0.page_rect()
    }

    pub fn set_state(&self, new: ChromeState) {
        let old = self.0.state.replace(new.clone());
        if old == new {
            return;
        }
        if old.window_title() != new.window_title() {
            let _ = unsafe { SetWindowTextW(self.0.hwnd.get(), &HSTRING::from(new.window_title())) };
        }
        if old.insecure != new.insecure
            || old.blocked_popup.is_some() != new.blocked_popup.is_some()
            || old.starred.is_some() != new.starred.is_some()
            || old.site.is_some() != new.site.is_some()
            || old.zoom.is_some() != new.zoom.is_some()
            || old.ads_allowed != new.ads_allowed
            || old.downloads.is_some() != new.downloads.is_some()
        {
            self.0.place_edit();
        }
        // Don't fight the user's own scrolling: only jump when the selection or the tabs changed.
        if old.active_tab().map(|t| t.id) != new.active_tab().map(|t| t.id) || old.tabs.len() != new.tabs.len() {
            self.0.show_active_tab();
        }
        if old.layout != new.layout {
            self.0.change_layout(old.layout);
        }
        self.0.redraw(old.notice != new.notice || old.page_color != new.page_color);
        if old.page_color != new.page_color {
            self.0.back_page();
        }
        if old.bar != new.bar {
            self.0.measure_bar();
        }
        if old.ask.as_ref().map(|a| a.id) != new.ask.as_ref().map(|a| a.id) {
            self.0.ask_since.set(Instant::now());
        }
        if old.ask != new.ask {
            self.0.measure_ask();
        }
        if old.bar.is_some() != new.bar.is_some() || old.ask.is_some() != new.ask.is_some() {
            self.0.chrome_resized();
        }
        if old.list != new.list || old.list_selected != new.list_selected || (!new.list.is_empty() && old.layout != new.layout) {
            self.0.place_list();
        }
    }

    /// `typing` leaves the cursor at the end, ready to go on. `filled_from` selects from there to the end: the part
    /// the browser filled in, which the next letter types over.
    pub fn set_address(&self, text: &str, typing: bool, filled_from: Option<usize>) {
        if edit::text(self.0.edit.get()) == text {
            return;
        }
        self.0.setting_text.set(true);
        let _ = unsafe { SetWindowTextW(self.0.edit.get(), &HSTRING::from(text)) };
        self.0.setting_text.set(false);
        if typing {
            // -1 to -1 only drops the selection, so the position is given twice.
            let end = unsafe { GetWindowTextLengthW(self.0.edit.get()) } as usize;
            let start = filled_from.unwrap_or(end).min(end);
            unsafe { SendMessageW(self.0.edit.get(), EM_SETSEL, Some(WPARAM(start)), Some(LPARAM(end as isize))) };
        }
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

    /// Sends [`UiEvent::Tick`] this often, or never.
    pub fn set_timer(&self, every_ms: Option<u32>) {
        if self.0.timer.replace(every_ms) != every_ms {
            unsafe {
                match every_ms {
                    Some(ms) => {
                        SetTimer(Some(self.0.hwnd.get()), TIMER, ms, None);
                    }
                    None => {
                        let _ = KillTimer(Some(self.0.hwnd.get()), TIMER);
                    }
                }
            }
        }
    }

    /// Light, dark or as Windows, for this window and all others, menus included.
    pub fn set_appearance(&self, colors: Colors) {
        theme::choose(colors);
        if theme::current() != self.0.theme.get() {
            self.0.apply_theme();
        }
    }

    /// Opens or updates the resource monitor; `None` closes it.
    pub fn set_monitor(&self, state: Option<MonitorState>) {
        self.0.monitor.set(&self.0, state);
    }

    /// Opens or updates the history and bookmarks window; `None` closes it.
    pub fn set_library(&self, state: Option<LibraryState>) {
        self.0.library.set(&self.0, state);
    }
    pub fn raise_library(&self) {
        self.0.library.raise();
    }

    /// Opens or updates the settings window; `None` closes it.
    pub fn set_settings(&self, state: Option<SettingsState>) {
        self.0.settings.set(&self.0, state);
    }
    pub fn raise_settings(&self) {
        self.0.settings.raise();
    }

    /// Offers the answers of the bar above the page as a menu, which the keyboard and screen readers can use.
    pub fn answer_from_menu(&self) {
        let inner = &self.0;
        let ask = inner.state.borrow().ask.clone();
        if let (Some(ask), Some(row)) = (ask, inner.layout().ask) {
            let mut at = POINT { x: row.x + inner.px(16.0), y: row.y + row.h };
            let _ = unsafe { ClientToScreen(inner.hwnd.get(), &mut at) };
            if let Some(event) = menu::show_ask(inner.hwnd.get(), at, &ask) {
                inner.emit(event);
            }
        }
    }

    /// Asks what to clear. Ends in [`UiEvent::ClearData`] unless the user changes their mind.
    pub fn ask_what_to_clear(&self) {
        self.0.clear.open(&self.0);
    }

    /// Asks for an HTML file to read or write. `None` if the user changed their mind.
    pub fn pick_bookmark_file(&self, saving: bool) -> Option<PathBuf> {
        let class = if saving { &FileSaveDialog } else { &FileOpenDialog };
        let kinds = [COMDLG_FILTERSPEC { pszName: w!("Bookmarks (HTML)"), pszSpec: w!("*.html;*.htm") }];
        unsafe {
            let dialog: IFileDialog = CoCreateInstance(class, None, CLSCTX_INPROC_SERVER).ok()?;
            dialog.SetFileTypes(&kinds).ok()?;
            if saving {
                dialog.SetFileName(w!("bookmarks.html")).ok()?;
                dialog.SetDefaultExtension(w!("html")).ok()?;
            }
            let over = self.0.front();
            dialog.Show(Some(over)).ok()?;
            let name = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let path = name.to_hstring();
            CoTaskMemFree(Some(name.0 as _));
            Some(path.to_os_string().into())
        }
    }

    pub fn inform(&self, text: &str) {
        let over = self.0.front();
        unsafe { MessageBoxW(Some(over), &HSTRING::from(text), w!("Halka"), MB_ICONINFORMATION) };
    }

    /// A yes/no question where "no" is the safe answer.
    pub fn confirm(&self, text: &str) -> bool {
        let style = MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2;
        unsafe { MessageBoxW(Some(self.0.front()), &HSTRING::from(text), w!("Halka"), style) == IDYES }
    }

    /// Fills the monitor with the page alone, or goes back.
    pub fn set_fullscreen(&self, on: bool) {
        self.0.set_fullscreen(on);
    }

    /// Brings the window forward for a launch handed over by another process.
    pub fn raise(&self) {
        unsafe {
            let hwnd = self.0.hwnd.get();
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }

    pub fn close(&self) {
        let _ = unsafe { DestroyWindow(self.0.hwnd.get()) };
    }
}

impl Inner {
    /// What a question should appear over: the small window being used, or the main one.
    fn front(&self) -> HWND {
        let active = unsafe { GetActiveWindow() };
        let small = [self.library.window(), self.settings.window(), self.monitor.window()];
        small.into_iter().flatten().find(|w| *w == active).unwrap_or(self.hwnd.get())
    }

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
        self.layout_for(self.state.borrow().layout)
    }

    fn layout_for(&self, mode: Mode) -> ChromeLayout {
        let state = self.state.borrow();
        let widths = self.bar_widths.borrow();
        let ask_widths = self.ask_widths.borrow();
        let shapes: Vec<TabShape> =
            state.tabs.iter().map(|t| TabShape { pinned: t.pinned, audio: t.audible || t.muted }).collect();
        chrome_layout(&ChromeInput {
            mode,
            width: self.client().right,
            height: self.client().bottom,
            scale: self.scale.get(),
            tabs: &shapes,
            active: state.active,
            hovered: match self.hover.get() {
                Hit::Tab(i) | Hit::TabClose(i) if !self.drag.get().is_some_and(|d| d.moving) => Some(i),
                _ => None,
            },
            scroll: self.scroll.get(),
            blocked_popup: state.blocked_popup.is_some(),
            star: state.starred.is_some(),
            ai_mode: state.settings.ai_mode,
            site: state.site.is_some(),
            zoom: state.zoom.is_some(),
            ads_allowed: state.ads_allowed,
            downloads: state.downloads.is_some(),
            bar: state.bar.is_some().then_some(&widths[..]),
            ask: state.ask.is_some().then_some(&ask_widths[..]),
        })
    }

    fn measure_bar(&self) {
        let renderer = self.renderer.borrow();
        let state = self.state.borrow();
        let measured: Vec<i32> = state.bar.iter().flatten().map(|item| {
            let text = renderer.text_width(item.label()).unwrap_or(0.0).ceil() as i32;
            // Padding, icon, gap, text, padding.
            self.px(8.0 + 16.0 + 6.0 + 10.0) + text
        }).collect();
        self.bar_widths.replace(measured);
    }

    fn measure_ask(&self) {
        let renderer = self.renderer.borrow();
        let state = self.state.borrow();
        let width = |text: &String| renderer.text_width(text).unwrap_or(0.0).ceil() as i32 + self.px(28.0);
        self.ask_widths.replace(state.ask.iter().flat_map(|a| &a.buttons).map(width).collect());
    }

    fn answer(&self, button: Option<usize>) {
        let Some(ask) = self.state.borrow().ask.as_ref().map(|a| a.id) else { return };
        if button.is_none() || self.ask_since.get().elapsed() >= ASK_SETTLES {
            self.emit(UiEvent::Answered { ask, button });
        }
    }

    /// The area above the page grew or shrank.
    fn chrome_resized(&self) {
        self.place_edit();
        self.place_sidebar();
        self.place_list();
        self.redraw(true);
        self.emit(UiEvent::Resized(self.page_rect()));
        self.back_page();
    }

    /// Clicks on the bookmarks bar. `button` is 'L', 'M' or 'R'.
    fn bar_click(&self, hit: Hit, button: char) {
        let layout = self.layout();
        let items = self.state.borrow().bar.clone().unwrap_or_default();
        let below = |r: Rect| {
            let mut at = POINT { x: r.x, y: r.y + r.h };
            let _ = unsafe { ClientToScreen(self.hwnd.get(), &mut at) };
            at
        };
        let open = |url: String, new_tab: bool| self.emit(UiEvent::BarOpen { url, new_tab });
        match hit {
            Hit::BarMore if button == 'L' => {
                let rest = &items[layout.bar_items.len().min(items.len())..];
                if let Some(url) = layout.bar_more.and_then(|r| menu::show_pages(self.hwnd.get(), below(r), rest)) {
                    open(url, false);
                }
            }
            Hit::BarItem(i) => match (items.get(i), button) {
                (Some(BarItem::Page(p)), 'L') => open(p.url.clone(), false),
                (Some(BarItem::Page(p)), 'M') => open(p.url.clone(), true),
                (Some(BarItem::Page(p)), 'R') => {
                    let mut at = POINT::default();
                    let _ = unsafe { GetCursorPos(&mut at) };
                    if let Some(event) = menu::show_bookmark(self.hwnd.get(), at, &p.url) {
                        self.emit(event);
                    }
                }
                (Some(folder @ BarItem::Folder { .. }), 'L') => {
                    if let Some(url) = menu::show_pages(self.hwnd.get(), below(layout.bar_items[i]), std::slice::from_ref(folder)) {
                        open(url, false);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn page_rect(&self) -> Rect {
        if self.is_fullscreen() {
            let c = self.client();
            return Rect { x: 0, y: 0, w: c.right, h: c.bottom };
        }
        self.layout_for(self.sidebar.page_mode()).page
    }

    fn redraw(&self, page_area_too: bool) {
        let mut r = self.client();
        if !page_area_too {
            r.bottom = r.bottom.min(self.layout().height);
        }
        let _ = unsafe { InvalidateRect(Some(self.hwnd.get()), Some(&r), false) };
        self.sidebar.redraw();
    }

    fn is_fullscreen(&self) -> bool {
        self.windowed.get().is_some()
    }

    fn set_fullscreen(&self, on: bool) {
        if on == self.is_fullscreen() {
            return;
        }
        let hwnd = self.hwnd.get();
        unsafe {
            if on {
                let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                let _ = GetWindowPlacement(hwnd, &mut place);
                let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut monitor);
                let style = GetWindowLongW(hwnd, GWL_STYLE);
                self.windowed.set(Some((place, style)));
                let _ = ShowWindow(self.edit.get(), SW_HIDE);
                SetWindowLongW(hwnd, GWL_STYLE, style & !(WS_OVERLAPPEDWINDOW.0 | WS_MAXIMIZE.0) as i32);
                let r = monitor.rcMonitor;
                let flags = SWP_NOOWNERZORDER | SWP_FRAMECHANGED;
                let _ = SetWindowPos(hwnd, Some(HWND_TOP), r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
            } else if let Some((place, style)) = self.windowed.take() {
                SetWindowLongW(hwnd, GWL_STYLE, style);
                let _ = SetWindowPlacement(hwnd, &place);
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED;
                let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, flags);
                let _ = ShowWindow(self.edit.get(), SW_SHOWNA);
            }
        }
        self.place_edit();
        self.end_slide();
        self.redraw(true);
        self.emit(UiEvent::Resized(self.page_rect()));
        self.back_page();
    }

    fn show_active_tab(&self) {
        let active = self.state.borrow().active;
        self.scroll.set(self.layout().scroll_to_show(active));
    }

    fn tab_id(&self, index: usize) -> Option<TabId> {
        self.state.borrow().tabs.get(index).map(|t| t.id)
    }

    fn drag_to(&self, p: POINT) {
        let Some(mut d) = self.drag.get() else { return };
        let layout = self.layout();
        d.at = if layout.mode.is_sidebar() { p.y } else { p.x };
        d.moving |= (d.at - d.start).abs() > self.px(6.0);
        self.drag.set(Some(d));
        if !d.moving {
            return;
        }
        self.redraw(false);
        let Some(from) = self.state.borrow().tabs.iter().position(|t| t.id == d.id) else { return };
        let (start, end) = layout.along(layout.tabs[from].rect);
        let to = layout.drop_index(from, d.at - d.grab + (end - start) / 2);
        if to != from {
            self.emit(UiEvent::TabMoved { id: d.id, index: to });
        }
    }

    fn main_menu(&self) {
        let state = self.state.borrow().clone();
        let button = self.layout().menu;
        let mut at = POINT { x: button.right(), y: button.y + button.h };
        let _ = unsafe { ClientToScreen(self.hwnd.get(), &mut at) };
        if let Some(event) = menu::show_main(self.hwnd.get(), at, &state) {
            self.emit(event);
        }
    }

    fn tab_menu(&self, client: POINT) {
        let (Hit::Tab(i) | Hit::TabClose(i) | Hit::TabAudio(i)) = self.layout().hit(client.x, client.y) else { return };
        let state = self.state.borrow().clone();
        let mut at = client;
        let _ = unsafe { ClientToScreen(self.hwnd.get(), &mut at) };
        if let Some(event) = state.tabs.get(i).and_then(|tab| menu::show(self.hwnd.get(), at, tab, &state)) {
            self.emit(event);
        }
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
        theme::set_menus(t.dark);
        unsafe {
            let dark = windows::core::BOOL::from(t.dark);
            let _ = DwmSetWindowAttribute(self.hwnd.get(), DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
            let old = self.edit_brush.replace(CreateSolidBrush(colorref(t.field)));
            let _ = DeleteObject(old.into());
            let _ = InvalidateRect(Some(self.edit.get()), None, true);
        }
        self.redraw(true);
        self.monitor.apply_theme(self);
        self.library.apply_theme(self);
        self.clear.apply_theme(self);
        self.settings.apply_theme(self);
        self.tip.apply_theme(t.dark);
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
        let layout = self.layout();
        let a = layout.address;
        let pad = self.px(12.0);
        let buttons = [layout.blocked_popup, layout.ads_allowed, layout.zoom, layout.ai_mode, layout.star].into_iter().flatten().map(|r| r.w).sum::<i32>();
        let site = layout.site.map_or(0, |r| r.w - pad / 2);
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
        let (x, w) = (a.x + pad + site + label, (a.w - pad * 2 - site - label - buttons).max(0));
        let y = a.y + (a.h - height) / 2;
        let _ = unsafe { SetWindowPos(self.edit.get(), None, x, y, w, height, SWP_NOZORDER | SWP_NOACTIVATE) };
    }

    fn paint(&self) {
        self.paint_part(self.hwnd.get(), Part::Frame, self.layout());
    }

    fn paint_sidebar(&self) {
        let mode = self.sidebar.drawn_mode(self.state.borrow().layout);
        self.paint_part(self.sidebar.hwnd.get(), Part::Sidebar, self.layout_for(mode));
    }

    fn paint_part(&self, hwnd: HWND, part: Part, layout: ChromeLayout) {
        let mut ps = PAINTSTRUCT::default();
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        let c = self.client();
        let dirty = ps.rcPaint;
        if dirty.right > dirty.left && dirty.bottom > dirty.top {
            let dragged = self.drag.get().filter(|d| d.moving).and_then(|d| {
                let index = self.state.borrow().tabs.iter().position(|t| t.id == d.id)?;
                let (first, last) = layout.along(layout.strip);
                let (start, end) = layout.along(layout.tabs.get(index)?.rect);
                let most = (last - (end - start)).max(first);
                Some(Dragged { index, shift: (d.at - d.grab).clamp(first, most) - start })
            });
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
                dragged,
                list: list::area(&layout, state.list.len(), self.scale.get()),
                list_hover: self.list.hover.get(),
                fullscreen: self.is_fullscreen(),
                page: self.page_rect(),
                page_fill: self.page_fill(),
            };
            let failed = self.renderer.borrow_mut().draw(hdc, dirty, part, &scene).is_err();
            // The target can be lost, for example after a display change. Build a new one for the next paint.
            if failed && let Ok(r) = Renderer::new(self.scale.get()) {
                self.renderer.replace(r);
            }
        }
        let _ = unsafe { EndPaint(hwnd, &ps) };
    }

    fn set_hover(&self, hit: Hit, frame: bool) {
        if self.hover.replace(hit) != hit {
            self.redraw(false);
            self.tip.restart();
        }
        if hit != Hit::Nothing {
            let flags = if frame { TME_LEAVE | TME_NONCLIENT } else { TME_LEAVE };
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: flags,
                hwndTrack: if frame { self.hwnd.get() } else { self.mouse_in.get() },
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
        let tab = |i: usize| state.tabs.get(i);
        match hit {
            Hit::NewTab => self.emit(UiEvent::Command(Command::NewTab)),
            Hit::ToggleLayout => self.emit(UiEvent::Command(Command::ToggleLayout)),
            Hit::ToggleSidebar => self.emit(UiEvent::Command(Command::ToggleSidebar)),
            Hit::BlockedPopup => {
                if let (Some(site), Some(r)) = (&state.blocked_popup, self.layout().blocked_popup) {
                    let mut at = POINT { x: r.x, y: r.y + r.h };
                    let _ = unsafe { ClientToScreen(self.hwnd.get(), &mut at) };
                    if let Some(event) = menu::show_blocked(self.hwnd.get(), at, site) {
                        self.emit(event);
                    }
                }
            }
            Hit::AskButton(i) => self.answer(Some(i)),
            Hit::AskClose => self.answer(None),
            Hit::Star => self.emit(UiEvent::Command(Command::BookmarkPage)),
            Hit::AiMode => self.emit(UiEvent::Command(Command::AiMode)),
            Hit::Zoom => self.emit(UiEvent::Command(Command::ZoomReset)),
            Hit::AdsAllowed => self.emit(UiEvent::SiteAds(true)),
            Hit::Downloads => self.emit(UiEvent::Command(Command::Downloads)),
            Hit::Menu => self.main_menu(),
            Hit::Site => {
                let state = self.state.borrow().clone();
                if let (Some(site), Some(r)) = (&state.site, self.layout().site) {
                    let mut at = POINT { x: r.x, y: r.y + r.h };
                    let _ = unsafe { ClientToScreen(self.hwnd.get(), &mut at) };
                    if let Some(event) = menu::show_site(self.hwnd.get(), at, site, state.settings.block_ads) {
                        self.emit(event);
                    }
                }
            }
            Hit::BarItem(_) | Hit::BarMore => self.bar_click(hit, 'L'),
            Hit::TabClose(i) => {
                if let Some(t) = tab(i) {
                    self.emit(UiEvent::TabClosed(t.id));
                }
            }
            Hit::TabAudio(i) => {
                if let Some(t) = tab(i) {
                    self.emit(UiEvent::TabMuted(t.id, !t.muted));
                }
            }
            Hit::Back if state.can_go_back => self.emit(UiEvent::Command(Command::Back)),
            Hit::Forward if state.can_go_forward => self.emit(UiEvent::Command(Command::Forward)),
            Hit::Reload => self.emit(UiEvent::Command(if state.loading() { Command::Stop } else { Command::Reload })),
            _ => {}
        }
    }

    /// Height of the part of a maximised window that hangs off the top of the screen.
    fn overhang(&self) -> i32 {
        unsafe {
            let dpi = theme::dpi(self.hwnd.get());
            GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
        }
    }

    fn frame_hit(&self, screen: POINT) -> u32 {
        if self.is_fullscreen() {
            return HTCLIENT;
        }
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
            Hit::Drag => HTCAPTION,
            _ => HTCLIENT,
        }
    }

    /// Mouse input from `source`, the main window or the sidebar, in main-window coordinates.
    fn mouse(&self, source: HWND, m: u32, _wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let hwnd = self.hwnd.get();
        let p = lparam_point(lp);
        let layout = self.layout();
        let hit = layout.hit(p.x, p.y);
        match m {
            WM_MOUSEMOVE => {
                self.mouse_in.set(source);
                self.set_hover(hit, false);
                self.drag_to(p);
            }
            // Moving between the two windows: the old one's "left" arrives after the new one's "moved".
            WM_MOUSELEAVE if self.mouse_in.get() == source => self.set_hover(Hit::Nothing, false),
            WM_LBUTTONDOWN => {
                if hit == Hit::Address {
                    let _ = unsafe { SetFocus(Some(self.edit.get())) };
                    return Some(LRESULT(0));
                }
                if let Hit::Tab(i) = hit
                    && let Some(id) = self.tab_id(i)
                {
                    let at = if layout.mode.is_sidebar() { p.y } else { p.x };
                    let grab = at - layout.along(layout.tabs[i].rect).0;
                    self.drag.set(Some(Drag { id, start: at, grab, at, moving: false }));
                    self.emit(UiEvent::TabSelected(id));
                }
                self.set_pressed(Some(hit));
                unsafe { SetCapture(hwnd) };
            }
            WM_LBUTTONUP => {
                let pressed = self.pressed.get();
                let _ = unsafe { ReleaseCapture() };
                self.set_pressed(None);
                if pressed == Some(hit) {
                    self.click(hit);
                }
            }
            WM_MBUTTONUP if matches!(hit, Hit::BarItem(_)) => self.bar_click(hit, 'M'),
            WM_RBUTTONUP if matches!(hit, Hit::BarItem(_)) => self.bar_click(hit, 'R'),
            WM_MBUTTONUP => {
                if let Hit::Tab(i) | Hit::TabClose(i) | Hit::TabAudio(i) = hit
                    && let Some(id) = self.tab_id(i)
                {
                    self.emit(UiEvent::TabClosed(id));
                }
            }
            WM_RBUTTONUP => self.tab_menu(p),
            _ => {}
        }
        Some(LRESULT(0))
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
            sidebar::SLIDE => self.slide_step(),
            WM_NOTIFY if unsafe { (*(lp.0 as *const NMHDR)).code } == TTN_GETDISPINFOW => self.tip.fill(self, lp),
            WM_NCCALCSIZE if wp.0 != 0 => unsafe {
                // Keep the normal side and bottom borders, but draw our own title bar.
                let params = lp.0 as *mut NCCALCSIZE_PARAMS;
                let top = (*params).rgrc[0].top;
                let r = DefWindowProcW(hwnd, m, wp, lp);
                if r.0 != 0 {
                    return Some(r);
                }
                (*params).rgrc[0].top = top + if self.is_maximized() && !self.is_fullscreen() { self.overhang() } else { 0 };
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
            WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MBUTTONUP | WM_RBUTTONUP => {
                return self.mouse(hwnd, m, wp, lp);
            }
            WM_MOUSEWHEEL => {
                let mut p = lparam_point(lp);
                let _ = unsafe { ScreenToClient(hwnd, &mut p) };
                let layout = self.layout();
                let over_tabs = if layout.mode.is_sidebar() { layout.strip.contains(p.x, p.y) } else { p.y < layout.strip_height };
                if !over_tabs || self.is_fullscreen() {
                    return None;
                }
                let notches = (wp.0 >> 16) as i16 as f32 / 120.0;
                let to = (layout.scroll - (notches * self.px(120.0) as f32) as i32).clamp(0, layout.max_scroll);
                if self.scroll.replace(to) != to {
                    self.redraw(false);
                }
            }
            WM_CAPTURECHANGED => {
                self.set_pressed(None);
                if self.drag.take().is_some_and(|d| d.moving) {
                    self.redraw(false);
                }
            }
            WM_COPYDATA => {
                let text = instance::received(lp)?;
                self.emit(UiEvent::OpenExternal(text));
                return Some(LRESULT(1));
            }
            WM_PAINT => self.paint(),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_SIZE => {
                let minimized = wp.0 as u32 == SIZE_MINIMIZED;
                self.emit(UiEvent::Minimized(minimized));
                if !minimized {
                    self.show_active_tab();
                    self.place_edit();
                    self.end_slide();
                    self.place_list();
                    self.redraw(true);
                    self.emit(UiEvent::Resized(self.page_rect()));
                    // Resize the page in step with the window instead of one message later.
                    (self.on_wake)();
                    self.back_page();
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
                self.measure_bar();
                self.measure_ask();
                let r = unsafe { *(lp.0 as *const RECT) };
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                let _ = unsafe { SetWindowPos(hwnd, None, r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
                self.place_edit();
                self.end_slide();
                self.redraw(true);
                // Same pixel size at a new scale sends no WM_SIZE, but the page area still moves.
                self.emit(UiEvent::Resized(self.page_rect()));
            }
            WM_SETTINGCHANGE => {
                if theme::current() != self.theme.get() {
                    self.apply_theme();
                    self.emit(UiEvent::ThemeChanged);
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
                        self.emit(UiEvent::AddressEdited(edit::text(self.edit.get())));
                    }
                }
                EN_SETFOCUS => {
                    self.focus_on_address.set(true);
                    self.redraw(false);
                }
                EN_KILLFOCUS => {
                    self.redraw(false);
                    self.emit(UiEvent::AddressLeft);
                }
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
            WM_TIMER if wp.0 == TIMER => self.emit(UiEvent::Tick),
            WM_CLOSE => self.emit(UiEvent::CloseRequested),
            WM_DESTROY => {
                let _ = unsafe { RemovePropW(hwnd, &self.instance) };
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
            // Gives the small windows Tab, arrow keys, Enter and Esc, as in any dialog.
            if inner.settings.capture(&inner, &msg) {
                continue;
            }
            let dialogs = [inner.monitor.window(), inner.library.window(), inner.clear.window(), inner.settings.window()];
            if dialogs.into_iter().flatten().any(|d| IsDialogMessageW(d, &msg).as_bool()) {
                continue;
            }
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

/// The folder downloads go to, in Explorer.
pub fn open_downloads_folder() {
    unsafe { ShellExecuteW(None, w!("open"), w!("shell:Downloads"), None, None, SW_SHOWNORMAL) };
}

pub fn show_warning(window: &Window, text: &str) {
    unsafe { MessageBoxW(Some(window.0.hwnd.get()), &HSTRING::from(text), w!("Halka"), MB_ICONWARNING) };
}

pub fn show_fatal_error(text: &str) {
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Halka"), MB_ICONERROR) };
}
