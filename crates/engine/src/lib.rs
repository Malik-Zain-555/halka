//! The only crate that knows WebView2.
//!
//! Every callback turns into an [`Event`] handed to the [`Sink`]. A sink must only queue the event:
//! WebView2 calls back in the middle of other calls, so acting on it straight away would re-enter the app.

use browser_core::{commands::{Command, Mods, command_for}, layout::Rect};
use std::{cell::Cell, path::Path, rc::Rc};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
        UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT},
    },
    core::{BOOL, HSTRING, PWSTR, Result},
};

pub enum Event {
    Ready(Engine),
    ViewCreated(View),
    /// The engine could not start or could not create a page view.
    Unavailable(String),
    Source(String),
    Title(String),
    LoadStarted,
    /// New content replaced the old page; the view is safe to show.
    ContentArrived,
    LoadFinished,
    History { back: bool, forward: bool },
    Command(Command),
    /// Tab moved focus out of the page.
    FocusLeft,
    /// The page's process died; the view still exists and can reload.
    PageCrashed,
    /// The whole engine died; the view and engine must be created again.
    EngineCrashed,
}

pub type Sink = Rc<dyn Fn(Event)>;

/// Must be called once on the UI thread before anything else here.
pub fn init_thread() -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() }
}

pub struct Engine(ICoreWebView2Environment);

impl Engine {
    /// Ends in [`Event::Ready`] or [`Event::Unavailable`].
    pub fn start(user_data: &Path, sink: Sink) {
        let done = sink.clone();
        let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, env| {
            done(match (result, env) {
                (Ok(()), Some(env)) => Event::Ready(Engine(env)),
                (result, _) => Event::Unavailable(describe(result.err())),
            });
            Ok(())
        }));
        let dir = HSTRING::from(user_data.as_os_str());
        if let Err(e) = unsafe { CreateCoreWebView2EnvironmentWithOptions(None, &dir, None, &handler) } {
            sink(Event::Unavailable(describe(Some(e))));
        }
    }

    /// Ends in [`Event::ViewCreated`] or [`Event::Unavailable`]. The view starts hidden.
    pub fn create_view(&self, parent: isize, sink: Sink) {
        let done = sink.clone();
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |result, controller| {
            let view = result.and_then(|()| View::new(controller.ok_or_else(windows::core::Error::empty)?, &done));
            done(match view {
                Ok(view) => Event::ViewCreated(view),
                Err(e) => Event::Unavailable(describe(Some(e))),
            });
            Ok(())
        }));
        if let Err(e) = unsafe { self.0.CreateCoreWebView2Controller(HWND(parent as _), &handler) } {
            sink(Event::Unavailable(describe(Some(e))));
        }
    }
}

fn describe(e: Option<windows::core::Error>) -> String {
    e.map_or_else(|| "unknown error".into(), |e| format!("{} ({:#010X})", e.message(), e.code().0))
}

/// One live page. Dropping it closes the page and frees its memory.
pub struct View {
    controller: ICoreWebView2Controller,
    page: ICoreWebView2,
}

impl Drop for View {
    fn drop(&mut self) {
        let _ = unsafe { self.controller.Close() };
    }
}

impl View {
    fn new(controller: ICoreWebView2Controller, sink: &Sink) -> Result<View> {
        // Built first so that an error below still closes the controller.
        let view = View { page: unsafe { controller.CoreWebView2()? }, controller };
        unsafe {
            view.controller.SetIsVisible(false)?;
            let settings = view.page.Settings()?;
            settings.SetAreHostObjectsAllowed(false)?;
            settings.SetIsWebMessageEnabled(false)?;
            settings.SetIsStatusBarEnabled(true)?;
            view.listen(sink)?;
        }
        Ok(view)
    }

    unsafe fn listen(&self, sink: &Sink) -> Result<()> {
        let mut token = 0i64;
        unsafe {
            let s = sink.clone();
            self.page.add_SourceChanged(&SourceChangedEventHandler::create(Box::new(move |page, _| {
                if let Some(page) = page {
                    s(Event::Source(read(|out| page.Source(out))?));
                }
                Ok(())
            })), &mut token)?;

            let s = sink.clone();
            self.page.add_DocumentTitleChanged(&DocumentTitleChangedEventHandler::create(Box::new(move |page, _| {
                if let Some(page) = page {
                    s(Event::Title(read(|out| page.DocumentTitle(out))?));
                }
                Ok(())
            })), &mut token)?;

            let s = sink.clone();
            self.page.add_HistoryChanged(&HistoryChangedEventHandler::create(Box::new(move |page, _| {
                if let Some(page) = page {
                    let (mut back, mut forward) = (BOOL(0), BOOL(0));
                    page.CanGoBack(&mut back)?;
                    page.CanGoForward(&mut forward)?;
                    s(Event::History { back: back.as_bool(), forward: forward.as_bool() });
                }
                Ok(())
            })), &mut token)?;

            // A new navigation cancels the previous one, whose "completed" then arrives late.
            // Only the newest may end the loading state.
            let newest = Rc::new(Cell::new(0u64));
            let (s, id) = (sink.clone(), newest.clone());
            self.page.add_NavigationStarting(&NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut n = 0;
                    args.NavigationId(&mut n)?;
                    id.set(n);
                    s(Event::LoadStarted);
                }
                Ok(())
            })), &mut token)?;
            let s = sink.clone();
            self.page.add_ContentLoading(&ContentLoadingEventHandler::create(Box::new(move |_, _| {
                s(Event::ContentArrived);
                Ok(())
            })), &mut token)?;
            let s = sink.clone();
            self.page.add_NavigationCompleted(&NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut n = 0;
                    args.NavigationId(&mut n)?;
                    if n == newest.get() {
                        s(Event::LoadFinished);
                    }
                }
                Ok(())
            })), &mut token)?;

            let s = sink.clone();
            self.page.add_ProcessFailed(&ProcessFailedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND(0);
                    args.ProcessFailedKind(&mut kind)?;
                    match kind {
                        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => s(Event::EngineCrashed),
                        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => s(Event::PageCrashed),
                        // GPU, audio and other helpers restart by themselves; an unresponsive page may recover.
                        _ => {}
                    }
                }
                Ok(())
            })), &mut token)?;

            let s = sink.clone();
            self.controller.add_AcceleratorKeyPressed(&AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND(0);
                    args.KeyEventKind(&mut kind)?;
                    if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN {
                        return Ok(());
                    }
                    let mut key = 0;
                    args.VirtualKey(&mut key)?;
                    if let Some(command) = command_for(key, mods()) {
                        args.SetHandled(true)?;
                        s(Event::Command(command));
                    }
                }
                Ok(())
            })), &mut token)?;

            let s = sink.clone();
            self.controller.add_MoveFocusRequested(&MoveFocusRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    args.SetHandled(true)?;
                }
                s(Event::FocusLeft);
                Ok(())
            })), &mut token)?;
        }
        Ok(())
    }

    pub fn navigate(&self, url: &str) -> bool {
        unsafe { self.page.Navigate(&HSTRING::from(url)) }.is_ok()
    }
    pub fn back(&self) {
        let _ = unsafe { self.page.GoBack() };
    }
    pub fn forward(&self) {
        let _ = unsafe { self.page.GoForward() };
    }
    pub fn reload(&self) {
        let _ = unsafe { self.page.Reload() };
    }
    /// Reload without using the cache.
    pub fn hard_reload(&self) {
        let none = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
        let args = HSTRING::from(r#"{"ignoreCache":true}"#);
        let _ = unsafe { self.page.CallDevToolsProtocolMethod(windows::core::w!("Page.reload"), &args, &none) };
    }
    pub fn stop(&self) {
        let _ = unsafe { self.page.Stop() };
    }
    pub fn set_bounds(&self, r: Rect) {
        let _ = unsafe { self.controller.SetBounds(RECT { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h }) };
    }
    /// Pop-up lists and dialogs are positioned from the last known window position.
    pub fn window_moved(&self) {
        let _ = unsafe { self.controller.NotifyParentWindowPositionChanged() };
    }
    pub fn set_visible(&self, on: bool) {
        let _ = unsafe { self.controller.SetIsVisible(on) };
    }
    pub fn focus(&self) {
        let _ = unsafe { self.controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
    }
}

fn mods() -> Mods {
    let down = |key: u16| unsafe { GetKeyState(key as i32) } < 0;
    Mods { ctrl: down(VK_CONTROL.0), shift: down(VK_SHIFT.0), alt: down(VK_MENU.0) }
}

fn read(get: impl FnOnce(*mut PWSTR) -> Result<()>) -> Result<String> {
    let mut s = PWSTR::null();
    get(&mut s)?;
    Ok(take_pwstr(s))
}
