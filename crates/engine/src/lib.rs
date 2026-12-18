//! The only crate that knows WebView2.
//!
//! Every callback turns into an event handed to a [`Sink`]. A sink must only queue the event:
//! WebView2 calls back in the middle of other calls, so acting on it straight away would re-enter the app.

mod downloads;
mod memory;
mod page;
mod permission;

pub use downloads::{Downloads, downloads};
pub use memory::machine;
pub use page::PageFacts;
pub use permission::PermissionRequest;

use browser_core::{
    commands::{Command, Mods, command_for},
    history::{EngineList, Step},
    layout::Rect,
    library::Clearing,
    sites::{Look, Permission},
    memory::Report,
    popups::{is_same_owner, may_open, shown_link},
};
use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, IStream},
        UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyState, VK_CONTROL, VK_MBUTTON, VK_MENU, VK_SHIFT},
    },
    core::{BOOL, HSTRING, Interface, PWSTR, Result, w},
};

pub enum EngineEvent {
    Ready(Engine),
    Unavailable(String),
    Memory(Report),
    /// What [`View::clear_data`] was asked to delete is gone, or couldn't be deleted.
    DataCleared(bool),
    /// The ad blocker asked for with [`View::set_blocker`] is in place, or why not.
    BlockerSet(std::result::Result<(), String>),
}

/// Why a page was asked about itself. Handed back with the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// To keep the saved session up to date.
    Save,
    BeforeSuspending,
    BeforeClosing,
}

pub struct Snapshot {
    pub why: Why,
    /// `None` when the page didn't give a usable answer.
    pub page: Option<PageFacts>,
    pub history: Option<EngineList>,
}

pub enum ViewEvent {
    Created(View),
    CreateFailed(String),
    /// The page's address. `loaded` is false when the page changed it without loading anything.
    Source { url: String, loaded: bool },
    Title(String),
    /// PNG bytes, or `None` when the page has no icon.
    Icon(Option<Arc<[u8]>>),
    /// `again`: a reload, or a step back or forward. `redirected`: the same load going somewhere else.
    LoadStarted { url: String, again: bool, redirected: bool },
    /// New content replaced the old page; the view is safe to show. `error` means it is the engine's error page.
    ContentArrived { error: bool },
    LoadFinished,
    History { back: bool, forward: bool },
    Audible(bool),
    Downloading(bool),
    Snapshot(Snapshot),
    /// The page shows a message against ad blocking. Answers [`View::ask_objects`], only if so.
    Objects,
    /// Whether a suspend request was accepted. The engine refuses pages that are in use, such as calls.
    Suspended(bool),
    /// The engine's back/forward list now holds only the current page.
    HistoryCleared,
    Fullscreen(bool),
    /// Two fingers moved sideways and nothing on the page scrolls that way.
    Swiped(Step),
    /// In percent. Also sent after [`View::set_zoom`].
    Zoomed(u32),
    /// The page asks for something. It waits until this is answered or dropped.
    Permission(PermissionRequest),
    NewWindow(NewWindow),
    /// Right after opening a tab, the page tried to turn itself into this other site, and was stopped.
    Diverted(String),
    /// The page called `window.close()`.
    CloseRequested,
    Command(Command),
    /// Tab moved focus out of the page.
    FocusLeft,
    /// The page's process died; the view still exists and can reload.
    PageCrashed,
    /// The whole engine died. Every live view reports this, and none of them can be used again.
    EngineCrashed,
}

pub type Sink<E> = Rc<dyn Fn(E)>;

const MAX_ICON: usize = 64 * 1024;

/// Must be called once on the UI thread before anything else here.
pub fn init_thread() -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() }
}

pub struct Engine(ICoreWebView2Environment);

impl Engine {
    /// Whether this PC has the engine at all.
    pub fn is_installed() -> bool {
        let mut version = windows::core::PWSTR::null();
        let found = unsafe { GetAvailableCoreWebView2BrowserVersionString(None, &mut version) }.is_ok() && !version.is_null();
        unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(version.0 as _)) };
        found
    }

    pub fn start(user_data: &Path, sink: Sink<EngineEvent>) {
        let done = sink.clone();
        let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, env| {
            done(match (result, env) {
                (Ok(()), Some(env)) => EngineEvent::Ready(Engine(env)),
                (result, _) => EngineEvent::Unavailable(describe(result.err())),
            });
            Ok(())
        }));
        let dir = HSTRING::from(user_data.as_os_str());
        let options = CoreWebView2EnvironmentOptions::default();
        unsafe {
            // Darkening can only be switched on for the whole engine, at start. Each page is then told whether to use it.
            options.set_additional_browser_arguments("--enable-features=WebContentsForceDark".into());
            // For the built-in ad blocking, which is a list of rules packed as an extension.
            options.set_are_browser_extensions_enabled(true);
        }
        let options = ICoreWebView2EnvironmentOptions::from(options);
        if let Err(e) = unsafe { CreateCoreWebView2EnvironmentWithOptions(None, &dir, &options, &handler) } {
            sink(EngineEvent::Unavailable(describe(Some(e))));
        }
    }

    /// Ends in [`ViewEvent::Created`] or [`ViewEvent::CreateFailed`]. The view starts hidden.
    pub fn create_view(&self, parent: isize, sink: Sink<ViewEvent>) {
        let done = sink.clone();
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |result, controller| {
            let view = result.and_then(|()| View::new(controller.ok_or_else(windows::core::Error::empty)?, &done));
            done(match view {
                Ok(view) => ViewEvent::Created(view),
                Err(e) => ViewEvent::CreateFailed(describe(Some(e))),
            });
            Ok(())
        }));
        if let Err(e) = unsafe { self.0.CreateCoreWebView2Controller(HWND(parent as _), &handler) } {
            sink(ViewEvent::CreateFailed(describe(Some(e))));
        }
    }
}

fn describe(e: Option<windows::core::Error>) -> String {
    e.map_or_else(|| "unknown error".into(), |e| format!("{} ({:#010X})", e.message(), e.code().0))
}

/// A page asked for a new window. The page waits until this is attached to a view or dropped;
/// dropping it without attaching means "blocked", and `window.open` returns null.
pub struct NewWindow {
    args: ICoreWebView2NewWindowRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
    pub url: String,
    pub user_initiated: bool,
    /// Ctrl+click or middle-click.
    pub background: bool,
    /// The address of the link the mouse was last on, as the engine shows it. Pages can't write this.
    pub pointed_at: String,
}

impl NewWindow {
    fn from(args: ICoreWebView2NewWindowRequestedEventArgs, pointed_at: String) -> Result<NewWindow> {
        unsafe {
            // Without this the engine would open a bare window of its own.
            args.SetHandled(true)?;
            let mut user = BOOL(0);
            args.IsUserInitiated(&mut user)?;
            // The click itself went to the page, so ask what the mouse and keyboard did just now.
            // The low bit means "pressed since this was last asked".
            let middle = GetAsyncKeyState(VK_MBUTTON.0 as i32) as u16 & 0x8001 != 0;
            Ok(NewWindow {
                url: read(|out| args.Uri(out))?,
                user_initiated: user.as_bool(),
                background: middle || mods().ctrl,
                pointed_at,
                deferral: args.GetDeferral()?,
                args,
            })
        }
    }

    /// Makes a fresh view, with nothing loaded in it yet, the window the page asked for.
    pub fn attach(self, view: &View) -> bool {
        unsafe { self.args.SetNewWindow(&view.page) }.is_ok()
    }
}

impl Drop for NewWindow {
    fn drop(&mut self) {
        let _ = unsafe { self.deferral.Complete() };
    }
}

/// One live page. Dropping it closes the page and frees its memory.
pub struct View {
    controller: ICoreWebView2Controller,
    page: ICoreWebView2,
    /// The engine's name for the script that removes video ads, while it is added.
    video_ads: Rc<RefCell<Option<HSTRING>>>,
    clicks: Rc<Clicks>,
}

/// What is needed to tell a link from an advertisement opened by a click.
#[derive(Default)]
struct Clicks {
    pointed_at: RefCell<String>,
    /// When the page last opened a tab.
    opened: Cell<Option<Instant>>,
    strict: Cell<bool>,
}

/// How long after opening a tab a page may not turn into another site.
const DIVERSION: Duration = Duration::from_millis(1500);

impl Drop for View {
    fn drop(&mut self) {
        let _ = unsafe { self.controller.Close() };
    }
}

/// Registers an event handler that gets the sender (or the arguments) and the view's sink.
macro_rules! on {
    ($source:expr, $add:ident, $handler:ident, $sink:expr, |$a:ident, $b:ident, $s:ident| $body:block) => {{
        let $s = $sink.clone();
        let mut token = 0i64;
        $source.$add(&$handler::create(Box::new(move |$a, $b| { $body Ok(()) })), &mut token)?;
    }};
}

impl View {
    fn new(controller: ICoreWebView2Controller, sink: &Sink<ViewEvent>) -> Result<View> {
        // Built first so that an error below still closes the controller.
        let view = View { page: unsafe { controller.CoreWebView2()? }, controller, video_ads: Default::default(), clicks: Default::default() };
        unsafe {
            view.controller.SetIsVisible(false)?;
            let settings = view.page.Settings()?;
            settings.SetAreHostObjectsAllowed(false)?;
            settings.SetIsWebMessageEnabled(false)?;
            settings.SetIsStatusBarEnabled(true)?;
            view.listen(sink)?;
            let added = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(())));
            view.page.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(page::tracker()), &added)?;
            view.watch_swipes(sink)?;
        }
        Ok(view)
    }

    unsafe fn watch_swipes(&self, sink: &Sink<ViewEvent>) -> Result<()> {
        unsafe {
            let said = self.page.GetDevToolsProtocolEventReceiver(w!("Runtime.bindingCalled"))?;
            on!(said, add_DevToolsProtocolEventReceived, DevToolsProtocolEventReceivedEventHandler, sink, |_p, args, s| {
                if let Some(args) = args
                    && let Some(step) = page::read_swipe(&read(|out| args.ParameterObjectAsJson(out))?)
                {
                    s(ViewEvent::Swiped(step));
                }
            });
            let world = page::swipe_world();
            for (method, args) in [
                (w!("Page.enable"), serde_json::json!({})),
                (w!("Page.addScriptToEvaluateOnNewDocument"), serde_json::json!({ "source": page::swipe(), "worldName": world })),
            ] {
                let none = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
                self.page.CallDevToolsProtocolMethod(method, &HSTRING::from(args.to_string()), &none)?;
            }
            // Only reaches pages that are there already. It would reach later ones too after "Runtime.enable", but sites
            // can notice that and take the user for a robot.
            on!(self.page.cast::<ICoreWebView2_2>()?, add_DOMContentLoaded, DOMContentLoadedEventHandler, sink, |page, _a, _s| {
                if let Some(page) = page {
                    let args = serde_json::json!({ "name": page::swipe_world(), "executionContextName": page::swipe_world() });
                    let none = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
                    page.CallDevToolsProtocolMethod(w!("Runtime.addBinding"), &HSTRING::from(args.to_string()), &none)?;
                }
            });
        }
        Ok(())
    }

    unsafe fn listen(&self, sink: &Sink<ViewEvent>) -> Result<()> {
        unsafe {
            on!(self.page, add_SourceChanged, SourceChangedEventHandler, sink, |page, args, s| {
                if let (Some(page), Some(args)) = (page, args) {
                    let loaded = flag(|b| args.IsNewDocument(b))?;
                    s(ViewEvent::Source { url: read(|out| page.Source(out))?, loaded });
                }
            });
            on!(self.page, add_DocumentTitleChanged, DocumentTitleChangedEventHandler, sink, |page, _a, s| {
                if let Some(page) = page {
                    s(ViewEvent::Title(read(|out| page.DocumentTitle(out))?));
                }
            });
            on!(self.page, add_HistoryChanged, HistoryChangedEventHandler, sink, |page, _a, s| {
                if let Some(page) = page {
                    let (back, forward) = (flag(|b| page.CanGoBack(b))?, flag(|b| page.CanGoForward(b))?);
                    s(ViewEvent::History { back, forward });
                }
            });

            // A new navigation cancels the previous one, whose "completed" then arrives late.
            // Only the newest may end the loading state.
            let newest = Rc::new(Cell::new(0u64));
            let id = newest.clone();
            let clicks = self.clicks.clone();
            on!(self.page, add_NavigationStarting, NavigationStartingEventHandler, sink, |page, args, s| {
                if let Some(args) = args {
                    if clicks.strict.get() && clicks.opened.get().is_some_and(|t| t.elapsed() < DIVERSION) && let Some(page) = &page {
                        let (here, url) = (read(|out| page.Source(out))?, read(|out| args.Uri(out))?);
                        if !may_open(&here, &clicks.pointed_at.borrow(), &url) {
                            args.SetCancel(true)?;
                            s(ViewEvent::Diverted(url));
                            return Ok(());
                        }
                    }
                    let mut n = 0;
                    args.NavigationId(&mut n)?;
                    id.set(n);
                    let mut kind = COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT;
                    args.cast::<ICoreWebView2NavigationStartingEventArgs3>()?.NavigationKind(&mut kind)?;
                    let again = kind != COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT;
                    let url = read(|out| args.Uri(out))?;
                    s(ViewEvent::LoadStarted { url, again, redirected: flag(|b| args.IsRedirected(b))? });
                }
            });
            on!(self.page, add_ContentLoading, ContentLoadingEventHandler, sink, |_p, args, s| {
                let error = args.is_some_and(|a| flag(|b| a.IsErrorPage(b)).unwrap_or(false));
                s(ViewEvent::ContentArrived { error });
            });
            on!(self.page, add_NavigationCompleted, NavigationCompletedEventHandler, sink, |_p, args, s| {
                if let Some(args) = args {
                    let mut n = 0;
                    args.NavigationId(&mut n)?;
                    if n == newest.get() {
                        s(ViewEvent::LoadFinished);
                    }
                }
            });

            on!(self.page, add_ProcessFailed, ProcessFailedEventHandler, sink, |_p, args, s| {
                if let Some(args) = args {
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND(0);
                    args.ProcessFailedKind(&mut kind)?;
                    match kind {
                        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => s(ViewEvent::EngineCrashed),
                        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => s(ViewEvent::PageCrashed),
                        // GPU, audio and other helpers restart by themselves; an unresponsive page may recover.
                        _ => {}
                    }
                }
            });
            let clicks = self.clicks.clone();
            on!(self.page.cast::<ICoreWebView2_12>()?, add_StatusBarTextChanged, StatusBarTextChangedEventHandler, sink, |page, _a, _s| {
                if let Some(page) = page {
                    let text = read(|out| page.cast::<ICoreWebView2_12>()?.StatusBarText(out))?;
                    // It is empty off a link. The last one is kept for "Open link in new tab" in the menu.
                    if !text.is_empty() {
                        clicks.pointed_at.replace(shown_link(&text));
                    }
                }
            });
            let clicks = self.clicks.clone();
            on!(self.page, add_NewWindowRequested, NewWindowRequestedEventHandler, sink, |_p, args, s| {
                if let Some(args) = args {
                    let mut new = NewWindow::from(args, clicks.pointed_at.borrow().clone())?;
                    // A script that opens something uses the click up, and the link itself then no longer counts as clicked.
                    let just_clicked = clicks.opened.get().is_some_and(|t| t.elapsed() < Duration::from_secs(1));
                    new.user_initiated |= just_clicked && is_same_owner(&new.pointed_at, &new.url);
                    if new.user_initiated {
                        clicks.opened.set(Some(Instant::now()));
                    }
                    s(ViewEvent::NewWindow(new));
                }
            });
            on!(self.page, add_WindowCloseRequested, WindowCloseRequestedEventHandler, sink, |_p, _a, s| {
                s(ViewEvent::CloseRequested);
            });
            on!(
                self.page,
                add_ContainsFullScreenElementChanged,
                ContainsFullScreenElementChangedEventHandler,
                sink,
                |page, _a, s| {
                    if let Some(page) = page {
                        s(ViewEvent::Fullscreen(flag(|b| page.ContainsFullScreenElement(b))?));
                    }
                }
            );
            let audio: ICoreWebView2_8 = self.page.cast()?;
            on!(
                audio,
                add_IsDocumentPlayingAudioChanged,
                IsDocumentPlayingAudioChangedEventHandler,
                sink,
                |page, _a, s| {
                    if let Some(page) = page {
                        let page: ICoreWebView2_8 = page.cast()?;
                        s(ViewEvent::Audible(flag(|b| page.IsDocumentPlayingAudio(b))?));
                    }
                }
            );
            let downloads: ICoreWebView2_4 = self.page.cast()?;
            let running = Rc::new(Cell::new(0u32));
            on!(downloads, add_DownloadStarting, DownloadStartingEventHandler, sink, |_p, args, s| {
                if let Some(args) = args {
                    let operation = args.DownloadOperation()?;
                    running.set(running.get() + 1);
                    let (count, tell, done) = (running.clone(), s.clone(), Cell::new(false));
                    let ended: Rc<dyn Fn()> = Rc::new(move || {
                        if !done.replace(true) {
                            count.set(count.get().saturating_sub(1));
                            tell(ViewEvent::Downloading(count.get() > 0));
                        }
                    });
                    downloads::follow(&operation, read(|out| operation.Uri(out))?, ended.clone());
                    s(ViewEvent::Downloading(true));
                    let mut token = 0i64;
                    let changed = StateChangedEventHandler::create(Box::new(move |operation, _| {
                        let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                        if let Some(o) = operation {
                            o.State(&mut state)?;
                        }
                        if state != COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
                            ended();
                        }
                        Ok(())
                    }));
                    operation.add_StateChanged(&changed, &mut token)?;
                }
            });
            on!(self.page, add_PermissionRequested, PermissionRequestedEventHandler, sink, |_p, args, s| {
                if let Some(args) = args
                    && let Some(request) = PermissionRequest::from(args)?
                {
                    s(ViewEvent::Permission(request));
                }
            });
            on!(self.controller, add_ZoomFactorChanged, ZoomFactorChangedEventHandler, sink, |controller, _a, s| {
                if let Some(controller) = controller {
                    let mut factor = 1.0;
                    controller.ZoomFactor(&mut factor)?;
                    s(ViewEvent::Zoomed((factor * 100.0).round() as u32));
                }
            });
            let icons: ICoreWebView2_15 = self.page.cast()?;
            on!(icons, add_FaviconChanged, FaviconChangedEventHandler, sink, |page, _a, s| {
                if let Some(page) = page {
                    let page: ICoreWebView2_15 = page.cast()?;
                    let s = s.clone();
                    let done = GetFaviconCompletedHandler::create(Box::new(move |result, stream| {
                        s(ViewEvent::Icon(result.ok().and(stream).and_then(|s| read_icon(&s))));
                        Ok(())
                    }));
                    page.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &done)?;
                }
            });

            on!(
                self.controller,
                add_AcceleratorKeyPressed,
                AcceleratorKeyPressedEventHandler,
                sink,
                |_c, args, s| {
                    if let Some(args) = args {
                        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND(0);
                        args.KeyEventKind(&mut kind)?;
                        let down = kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                            || kind == COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN;
                        let mut key = 0;
                        args.VirtualKey(&mut key)?;
                        if down && let Some(command) = command_for(key, mods()) {
                            args.SetHandled(true)?;
                            s(ViewEvent::Command(command));
                        }
                    }
                }
            );
            on!(self.controller, add_MoveFocusRequested, MoveFocusRequestedEventHandler, sink, |_c, args, s| {
                if let Some(args) = args {
                    args.SetHandled(true)?;
                }
                s(ViewEvent::FocusLeft);
            });
        }
        Ok(())
    }

    /// Whether clicks may only open what was clicked. See [`browser_core::popups`].
    pub fn set_strict(&self, on: bool) {
        self.clicks.strict.set(on);
    }

    pub fn navigate(&self, url: &str) -> bool {
        // This is the user's doing, not the page's.
        self.clicks.opened.set(None);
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
        let args = w!(r#"{"ignoreCache":true}"#);
        let _ = unsafe { self.page.CallDevToolsProtocolMethod(w!("Page.reload"), args, &none) };
    }
    pub fn stop(&self) {
        let _ = unsafe { self.page.Stop() };
    }
    pub fn set_muted(&self, on: bool) {
        let _ = unsafe { self.page.cast::<ICoreWebView2_8>().and_then(|p| p.SetIsMuted(on)) };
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
    /// Ends in [`ViewEvent::Snapshot`], unless the page is stuck.
    pub fn ask(&self, why: Why, sink: Sink<ViewEvent>) {
        let view = self.page.clone();
        let answered = ExecuteScriptCompletedHandler::create(Box::new(move |result, json| {
            let page = result.ok().and_then(|()| page::read_answer(&json));
            let listed = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, json| {
                let history = result.ok().and_then(|()| page::read_history(&json));
                sink(ViewEvent::Snapshot(Snapshot { why, page, history }));
                Ok(())
            }));
            unsafe { view.CallDevToolsProtocolMethod(w!("Page.getNavigationHistory"), w!("{}"), &listed) }
        }));
        let _ = unsafe { self.page.ExecuteScript(&HSTRING::from(page::question()), &answered) };
    }

    /// Whether the page is telling the user to turn off ad blocking. Ends in [`ViewEvent::Objects`] if it is.
    pub fn ask_objects(&self, sink: Sink<ViewEvent>) {
        let answered = ExecuteScriptCompletedHandler::create(Box::new(move |result, json| {
            if result.is_ok() && json == "true" {
                sink(ViewEvent::Objects);
            }
            Ok(())
        }));
        let _ = unsafe { self.page.ExecuteScript(&HSTRING::from(page::OBJECTS), &answered) };
    }

    /// Ends in [`ViewEvent::Suspended`]. The view must be hidden; showing it wakes it up.
    pub fn suspend(&self, sink: Sink<ViewEvent>) {
        let refused = sink.clone();
        let done = TrySuspendCompletedHandler::create(Box::new(move |result, ok| {
            sink(ViewEvent::Suspended(result.is_ok() && ok));
            Ok(())
        }));
        if unsafe { self.page.cast::<ICoreWebView2_3>().and_then(|p| p.TrySuspend(&done)) }.is_err() {
            refused(ViewEvent::Suspended(false));
        }
    }

    /// In percent. Lasts until changed, also on the next pages.
    pub fn set_zoom(&self, percent: u32) {
        let _ = unsafe { self.controller.SetZoomFactor(percent as f64 / 100.0) };
    }

    /// Opens the engine's own bar for finding text in the page.
    pub fn find(&self) {
        let started = || unsafe {
            let env: ICoreWebView2Environment15 = self.page.cast::<ICoreWebView2_2>()?.Environment()?.cast()?;
            let options = env.CreateFindOptions()?;
            let done = FindStartCompletedHandler::create(Box::new(|_| Ok(())));
            self.page.cast::<ICoreWebView2_28>()?.Find()?.Start(&options, &done)
        };
        let _ = started();
    }

    /// Opens or closes the engine's own list of downloads, which covers all tabs.
    pub fn toggle_downloads(&self) {
        let toggle = || unsafe {
            let page: ICoreWebView2_9 = self.page.cast()?;
            if flag(|b| page.IsDefaultDownloadDialogOpen(b))? { page.CloseDefaultDownloadDialog() } else { page.OpenDefaultDownloadDialog() }
        };
        let _: Result<()> = toggle();
    }

    /// What pages of this origin may do from now on. `None`: ask.
    pub fn set_permission(&self, origin: &str, p: Permission, may: Option<bool>) {
        let Some(kind) = permission::kind(p) else { return };
        let set = || unsafe {
            let profile: ICoreWebView2Profile4 = self.page.cast::<ICoreWebView2_13>()?.Profile()?.cast()?;
            let done = SetPermissionStateCompletedHandler::create(Box::new(|_| Ok(())));
            profile.SetPermissionState(kind, &HSTRING::from(origin), permission::state(may), &done)
        };
        let _ = set();
    }

    /// Changes what the engine has on record for every origin of this site (or of all), for one permission (or all).
    pub fn change_permissions(&self, site: Option<String>, which: Option<Permission>, may: Option<bool>) {
        let change = || unsafe {
            let profile: ICoreWebView2Profile4 = self.page.cast::<ICoreWebView2_13>()?.Profile()?.cast()?;
            let listed = profile.clone();
            let found = GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(move |result, list| {
                if let (Ok(()), Some(list)) = (result, list) {
                    permission::change(&profile, &list, site.as_deref(), which, may)?;
                }
                Ok(())
            }));
            listed.GetNonDefaultPermissionSettings(&found)
        };
        let _ = change();
    }

    /// Whether the engine offers to save passwords typed into this page, and fills in saved ones.
    pub fn set_passwords(&self, on: bool) {
        let _ = unsafe { self.page.Settings().and_then(|s| s.cast::<ICoreWebView2Settings4>()).and_then(|s| s.SetIsPasswordAutosaveEnabled(on)) };
    }

    /// How this page is drawn. Takes effect at once and lasts until changed, across pages.
    pub fn set_look(&self, look: Look) {
        let darken = if look.darken { w!(r#"{"enabled":true}"#) } else { w!(r#"{"enabled":false}"#) };
        let scheme = if look.prefer_dark {
            w!(r#"{"features":[{"name":"prefers-color-scheme","value":"dark"}]}"#)
        } else {
            w!(r#"{"features":[{"name":"prefers-color-scheme","value":"light"}]}"#)
        };
        for (method, args) in [(w!("Emulation.setAutoDarkModeOverride"), darken), (w!("Emulation.setEmulatedMedia"), scheme)] {
            let none = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
            let _ = unsafe { self.page.CallDevToolsProtocolMethod(method, args, &none) };
        }
    }

    /// Puts the ad blocker in `folder` in place of the one there was, or with `None` removes it. With `keep`,
    /// one already in place is left as it is. Ends in [`EngineEvent::BlockerSet`].
    pub fn set_blocker(&self, folder: Option<&Path>, keep: bool, sink: Sink<EngineEvent>) {
        let failed = sink.clone();
        let folder = folder.map(|f| HSTRING::from(f.as_os_str()));
        let found = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |result, list| {
            let profile = match profile_of(&list) {
                Some(p) => p,
                None => {
                    sink(EngineEvent::BlockerSet(result.map_err(|e| e.message()).and(Err("no profile".into()))));
                    return Ok(());
                }
            };
            let ours = list.map(|l| ours(&l)).unwrap_or_default();
            if keep && !ours.is_empty() && folder.is_some() {
                sink(EngineEvent::BlockerSet(Ok(())));
                return Ok(());
            }
            // The new one first. Otherwise nothing would be blocked for a moment, and pages just loading would get their ads.
            add(&profile, folder, ours, sink);
            Ok(())
        }));
        let asked = unsafe { self.profile().and_then(|p| p.GetBrowserExtensions(&found)) };
        if let Err(e) = asked {
            failed(EngineEvent::BlockerSet(Err(e.message())));
        }
        // The list doesn't say which profile it belongs to, so it is kept here for the steps after.
        PROFILE.with(|p| *p.borrow_mut() = self.profile().ok());
    }

    fn profile(&self) -> Result<ICoreWebView2Profile7> {
        unsafe { self.page.cast::<ICoreWebView2_13>()?.Profile()?.cast() }
    }

    /// Asks the page to use less memory while it keeps running.
    pub fn set_reduced(&self, on: bool) {
        let level = if on { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
        let _ = unsafe { self.page.cast::<ICoreWebView2_19>().and_then(|p| p.SetMemoryUsageTargetLevel(level)) };
    }

    /// Ends in [`ViewEvent::HistoryCleared`].
    pub fn clear_history(&self, sink: Sink<ViewEvent>) {
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |_, _| {
            sink(ViewEvent::HistoryCleared);
            Ok(())
        }));
        let _ = unsafe { self.page.CallDevToolsProtocolMethod(w!("Page.resetNavigationHistory"), w!("{}"), &done) };
    }

    /// Deletes what the engine has stored for all tabs. Ends in [`EngineEvent::DataCleared`].
    pub fn clear_data(&self, what: Clearing, sink: Sink<EngineEvent>) {
        let mut kinds = COREWEBVIEW2_BROWSING_DATA_KINDS(0);
        for (on, kind) in [
            // The engine keeps its own lists, which it uses to colour visited links.
            (what.history, COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY | COREWEBVIEW2_BROWSING_DATA_KINDS_DOWNLOAD_HISTORY),
            (what.cookies, COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_SITE),
            (what.cache, COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE),
            (what.passwords, COREWEBVIEW2_BROWSING_DATA_KINDS_PASSWORD_AUTOSAVE),
        ] {
            if on {
                kinds |= kind;
            }
        }
        let refused = sink.clone();
        let done = ClearBrowsingDataCompletedHandler::create(Box::new(move |result| {
            sink(EngineEvent::DataCleared(result.is_ok()));
            Ok(())
        }));
        let clear = || unsafe {
            let profile: ICoreWebView2Profile2 = self.page.cast::<ICoreWebView2_13>()?.Profile()?.cast()?;
            match what.past {
                None => profile.ClearBrowsingData(kinds, &done),
                Some(seconds) => {
                    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
                    profile.ClearBrowsingDataInTimeRange(kinds, now - seconds as f64, now, &done)
                }
            }
        };
        if clear().is_err() {
            refused(EngineEvent::DataCleared(false));
        }
    }

    pub fn scroll_to(&self, y: u32) {
        self.run(&page::scroll_to(y));
    }

    /// Takes the ads out of YouTube videos, in pages opened from now on.
    pub fn set_video_ads_blocked(&self, on: bool) {
        let added = self.video_ads.take();
        if !on {
            if let Some(id) = added {
                let _ = unsafe { self.page.RemoveScriptToExecuteOnDocumentCreated(&id) };
            }
        } else if added.is_some() {
            self.video_ads.replace(added);
        } else {
            let id = self.video_ads.clone();
            let done = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |result, name| {
                if result.is_ok() {
                    id.replace(Some(HSTRING::from(name)));
                }
                Ok(())
            }));
            let _ = unsafe { self.page.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(page::VIDEO_ADS), &done) };
        }
    }

    /// For a page that should be dark: see [`page::DARKEN`].
    pub fn darken_if_light(&self) {
        self.run(page::DARKEN);
    }

    /// Adds styles to the page that is open now.
    pub fn add_css(&self, css: &str) {
        self.run(&page::add_css(css));
    }

    fn run(&self, script: &str) {
        let done = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
        let _ = unsafe { self.page.ExecuteScript(&HSTRING::from(script), &done) };
    }

    /// Identifies this view in memory reports.
    pub fn frame_id(&self) -> Option<u32> {
        let mut id = 0;
        unsafe { self.page.cast::<ICoreWebView2_20>().and_then(|p| p.FrameId(&mut id)) }.ok()?;
        Some(id)
    }

    pub fn focus(&self) {
        let _ = unsafe { self.controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
    }
}

thread_local!(static PROFILE: std::cell::RefCell<Option<ICoreWebView2Profile7>> = const { std::cell::RefCell::new(None) });

fn profile_of(_list: &Option<ICoreWebView2BrowserExtensionList>) -> Option<ICoreWebView2Profile7> {
    PROFILE.with(|p| p.borrow().clone())
}

/// The browser's own blockers in the list, by name.
fn ours(list: &ICoreWebView2BrowserExtensionList) -> Vec<ICoreWebView2BrowserExtension> {
    let mut out = Vec::new();
    let mut count = 0;
    if unsafe { list.Count(&mut count) }.is_ok() {
        for i in 0..count {
            if let Ok(e) = unsafe { list.GetValueAtIndex(i) }
                && read(|out| unsafe { e.Name(out) }).is_ok_and(|n| n == browser_core::adblock::NAME)
            {
                out.push(e);
            }
        }
    }
    out
}

/// Removes the extensions one after the other, then carries on.
fn remove_all(mut left: Vec<ICoreWebView2BrowserExtension>, then: Box<dyn FnOnce()>) {
    let Some(next) = left.pop() else { return then() };
    let then = std::cell::Cell::new(Some((left, then)));
    let done = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |_| {
        if let Some((left, then)) = then.take() {
            remove_all(left, then);
        }
        Ok(())
    }));
    // On an error `done` is never called; nothing can be done about this one then.
    let _ = unsafe { next.Remove(&done) };
}

/// Adds the blocker in `folder`, if any, then removes the `old` ones.
fn add(profile: &ICoreWebView2Profile7, folder: Option<HSTRING>, old: Vec<ICoreWebView2BrowserExtension>, sink: Sink<EngineEvent>) {
    let finish = move |old, sink: Sink<EngineEvent>| remove_all(old, Box::new(move || sink(EngineEvent::BlockerSet(Ok(())))));
    let Some(folder) = folder else { return finish(old, sink) };
    let failed = sink.clone();
    let done = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |result, added| {
        if let Err(e) = result {
            sink(EngineEvent::BlockerSet(Err(e.message())));
            return Ok(());
        }
        // The same folder again is the same extension, which must stay.
        let id = |e: &ICoreWebView2BrowserExtension| read(|out| unsafe { e.Id(out) }).ok();
        let new = added.as_ref().and_then(id);
        finish(old.iter().filter(|e| id(e) != new).cloned().collect(), sink.clone());
        Ok(())
    }));
    if let Err(e) = unsafe { profile.AddBrowserExtension(&folder, &done) } {
        failed(EngineEvent::BlockerSet(Err(e.message())));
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

fn flag(get: impl FnOnce(*mut BOOL) -> Result<()>) -> Result<bool> {
    let mut b = BOOL(0);
    get(&mut b)?;
    Ok(b.as_bool())
}

/// `None` for empty or oversized icons.
fn read_icon(stream: &IStream) -> Option<Arc<[u8]>> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let mut n = 0u32;
        unsafe { stream.Read(chunk.as_mut_ptr() as _, chunk.len() as u32, Some(&mut n)) }.ok().ok()?;
        if n == 0 {
            return (!out.is_empty()).then(|| out.into());
        }
        out.extend_from_slice(&chunk[..n as usize]);
        if out.len() > MAX_ICON {
            return None;
        }
    }
}
