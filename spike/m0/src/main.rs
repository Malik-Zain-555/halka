//! Milestone 0: THROWAWAY feasibility spike. Not the browser.
//! Usage: m0-spike interactive | mem | compat | flicker
use std::{
    cell::RefCell, collections::VecDeque, path::PathBuf,
    sync::{Arc, atomic::{AtomicBool, Ordering::SeqCst}, mpsc},
    time::{Duration, Instant},
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{
        Foundation::*, Graphics::{Dwm::DwmFlush, Gdi::*},
        System::{Com::*, LibraryLoader::GetModuleHandleW, ProcessStatus::*, SystemInformation::*, Threading::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};

type Res<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const BAR: i32 = 44;
const SIDE: i32 = 240;
const CHROME: u32 = 0x0020_1818; // COLORREF is 0x00BBGGRR
const PAGE_BG: u32 = 0x0060_4020; // page #204060
const DIAG: u32 = 0x0000_FF00; // pure green: any exposed host area

thread_local! {
    static KEYS: RefCell<VecDeque<u32>> = const { RefCell::new(VecDeque::new()) };
    static HOST_BG: RefCell<u32> = const { RefCell::new(PAGE_BG) };
    static RESIZED: RefCell<bool> = const { RefCell::new(false) };
    static CLOSED: RefCell<bool> = const { RefCell::new(false) };
}

fn h(s: &str) -> HSTRING { HSTRING::from(s) }

extern "system" fn wndproc(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_SIZE => { RESIZED.with(|r| *r.borrow_mut() = true); LRESULT(0) }
            WM_ERASEBKGND => {
                let mut r = RECT::default();
                let _ = GetClientRect(w, &mut r);
                let b = CreateSolidBrush(COLORREF(HOST_BG.with(|c| *c.borrow())));
                FillRect(HDC(wp.0 as _), &r, b);
                let _ = DeleteObject(b.into());
                LRESULT(1)
            }
            WM_CLOSE => { CLOSED.with(|c| *c.borrow_mut() = true); LRESULT(0) }
            _ => DefWindowProcW(w, m, wp, lp),
        }
    }
}
extern "system" fn chromeproc(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_ERASEBKGND {
            let mut r = RECT::default();
            let _ = GetClientRect(w, &mut r);
            let b = CreateSolidBrush(COLORREF(CHROME));
            FillRect(HDC(wp.0 as _), &r, b);
            let _ = DeleteObject(b.into());
            return LRESULT(1);
        }
        DefWindowProcW(w, m, wp, lp)
    }
}

fn pump() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            if msg.message == WM_KEYDOWN && GetKeyState(VK_CONTROL.0 as i32) < 0 {
                KEYS.with(|k| k.borrow_mut().push_back(msg.wParam.0 as u32));
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
/// Pump messages until `rx` yields or time runs out. Sleeps on the queue, no busy loop.
fn wait<T>(rx: &mpsc::Receiver<T>, secs: f64) -> Res<T> {
    let end = Instant::now() + Duration::from_secs_f64(secs);
    loop {
        pump();
        if let Ok(v) = rx.try_recv() { return Ok(v); }
        if Instant::now() > end { return Err("timeout".into()); }
        unsafe { MsgWaitForMultipleObjects(None, false, 5, QS_ALLINPUT); }
    }
}
fn idle(secs: f64) {
    let (_tx, rx) = mpsc::channel::<()>();
    let _ = wait(&rx, secs);
}

struct View { ctl: ICoreWebView2Controller, wv: ICoreWebView2, msgs: mpsc::Receiver<String>, navs: mpsc::Receiver<bool> }

struct Host { hwnd: HWND, bar: HWND, side: HWND, env: ICoreWebView2Environment, sidebar: bool, t0: Instant }

impl Host {
    fn new(profile: &str) -> Res<Host> {
        let t0 = Instant::now();
        unsafe {
            let hi = GetModuleHandleW(None)?.into();
            for (name, p) in [(w!("m0host"), wndproc as _), (w!("m0chrome"), chromeproc as _)] {
                let wc = WNDCLASSW { lpfnWndProc: Some(p), hInstance: hi, lpszClassName: name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
                RegisterClassW(&wc);
            }
            let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), w!("m0host"), w!("M0 test window (throwaway)"), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, 60, 40, 1280, 800, None, None, Some(hi), None)?;
            let child = |x, y, cx, cy| CreateWindowExW(WINDOW_EX_STYLE(0), w!("m0chrome"), w!(""), WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, x, y, cx, cy, Some(hwnd), None, Some(hi), None);
            let bar = child(0, 0, 4000, BAR)?;
            let side = child(-SIDE, BAR, SIDE, 4000)?;
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = UpdateWindow(hwnd);
            println!("startup window_shown_ms {:.1}", ms(t0));
            let dir: PathBuf = std::env::current_dir()?.join(profile);
            let (tx, rx) = mpsc::channel();
            let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |e, env| { let _ = tx.send(e.map(|_| env)); Ok(()) }));
            CreateCoreWebView2EnvironmentWithOptions(None, &h(&dir.to_string_lossy()), None, &handler)?;
            let env = wait(&rx, 30.0)??.ok_or("no environment")?;
            println!("startup env_ready_ms {:.1}", ms(t0));
            let mut v = PWSTR::null();
            env.BrowserVersionString(&mut v)?;
            println!("runtime {}", take_pwstr(v));
            Ok(Host { hwnd, bar, side, env, sidebar: false, t0 })
        }
    }
    fn bounds(&self) -> RECT {
        let mut r = RECT::default();
        unsafe { let _ = GetClientRect(self.hwnd, &mut r); }
        r.top = BAR;
        if self.sidebar { r.left = SIDE; }
        r
    }
    fn view(&self) -> Res<View> {
        unsafe {
            let (tx, rx) = mpsc::channel();
            let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |e, c| { let _ = tx.send(e.map(|_| c)); Ok(()) }));
            self.env.CreateCoreWebView2Controller(self.hwnd, &handler)?;
            let ctl = wait(&rx, 30.0)??.ok_or("no controller")?;
            let wv = ctl.CoreWebView2()?;
            ctl.cast::<ICoreWebView2Controller2>()?.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: 0x20, G: 0x40, B: 0x60 })?;
            ctl.SetBounds(self.bounds())?;
            let pages = std::env::current_dir()?.join("pages");
            wv.cast::<ICoreWebView2_3>()?.SetVirtualHostNameToFolderMapping(w!("m0.test"), &h(&pages.to_string_lossy()), COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW)?;
            let mut tok = 0i64;
            let (mtx, msgs) = mpsc::channel();
            wv.add_WebMessageReceived(&WebMessageReceivedEventHandler::create(Box::new(move |_, a| {
                if let Some(a) = a { let mut s = PWSTR::null(); if a.TryGetWebMessageAsString(&mut s).is_ok() { let _ = mtx.send(take_pwstr(s)); } }
                Ok(())
            })), &mut tok)?;
            let (ntx, navs) = mpsc::channel();
            wv.add_NavigationCompleted(&NavigationCompletedEventHandler::create(Box::new(move |_, a| {
                if let Some(a) = a { let mut ok = BOOL(0); a.IsSuccess(&mut ok)?; if !ok.as_bool() { let mut st = COREWEBVIEW2_WEB_ERROR_STATUS(0); a.WebErrorStatus(&mut st)?; println!("nav_not_ok status {}", st.0); } let _ = ntx.send(ok.as_bool()); }
                Ok(())
            })), &mut tok)?;
            wv.add_ProcessFailed(&ProcessFailedEventHandler::create(Box::new(|_, a| {
                if let Some(a) = a { let mut k = COREWEBVIEW2_PROCESS_FAILED_KIND(0); a.ProcessFailedKind(&mut k)?; println!("PROCESS_FAILED kind {}", k.0); }
                Ok(())
            })), &mut tok)?;
            ctl.add_AcceleratorKeyPressed(&AcceleratorKeyPressedEventHandler::create(Box::new(|_, a| {
                if let Some(a) = a {
                    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND(0); a.KeyEventKind(&mut kind)?;
                    let mut vk = 0; a.VirtualKey(&mut vk)?;
                    if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && GetKeyState(VK_CONTROL.0 as i32) < 0 && [0x31, 0x32, 0x42].contains(&vk) {
                        a.SetHandled(true)?;
                        KEYS.with(|k| k.borrow_mut().push_back(vk));
                    }
                }
                Ok(())
            })), &mut tok)?;
            Ok(View { ctl, wv, msgs, navs })
        }
    }
    /// Toggle: slide the sidebar over (or keep it), then resize the page exactly once.
    fn toggle(&mut self, v: &View, animate: bool) {
        unsafe {
            let opening = !self.sidebar;
            let place = |x: i32| { let _ = SetWindowPos(self.side, Some(HWND_TOP), x, BAR, SIDE, 4000, SWP_NOACTIVATE); let _ = UpdateWindow(self.side); };
            if !opening { self.sidebar = false; let _ = v.ctl.SetBounds(self.bounds()); place(0); }
            if animate {
                for i in 1..=10 {
                    let p = 1.0 - (1.0 - i as f64 / 10.0).powi(3);
                    let x = (SIDE as f64 * p) as i32;
                    place(if opening { x - SIDE } else { -x });
                    pump();
                    let _ = DwmFlush();
                }
            } else { place(if opening { 0 } else { -SIDE }); }
            if opening { self.sidebar = true; let _ = v.ctl.SetBounds(self.bounds()); }
        }
    }
    fn mem(&self, label: &str) -> Res<Mem> {
        unsafe {
            let list = self.env.cast::<ICoreWebView2Environment8>()?.GetProcessInfos()?;
            let mut n = 0; list.Count(&mut n)?;
            let mut m = Mem { procs: n, ..Default::default() };
            for i in 0..n {
                let p = list.GetValueAtIndex(i)?;
                let mut pid = 0; p.ProcessId(&mut pid)?;
                let mut kind = COREWEBVIEW2_PROCESS_KIND(0); p.Kind(&mut kind)?;
                let (c, w, pw) = proc_mem(pid as u32)?;
                m.commit += c; m.ws += w; m.pws += pw;
                if kind == COREWEBVIEW2_PROCESS_KIND_RENDERER { m.renderers += 1; m.rend_pws += pw; m.rend_commit += c; }
            }
            let (c, _, pw) = proc_mem(GetCurrentProcessId())?;
            println!("mem {label} procs {} renderers {} engine_commit_mb {:.0} engine_private_ws_mb {:.0} engine_ws_mb {:.0} renderer_commit_mb {:.0} renderer_private_ws_mb {:.0} host_commit_mb {:.1} host_private_ws_mb {:.1} free_mb {}",
                m.procs, m.renderers, mb(m.commit), mb(m.pws), mb(m.ws), mb(m.rend_commit), mb(m.rend_pws), mb(c), mb(pw), free_mb());
            Ok(m)
        }
    }
}
#[derive(Default)]
struct Mem { procs: u32, renderers: u32, commit: usize, ws: usize, pws: usize, rend_pws: usize, rend_commit: usize }
fn mb(b: usize) -> f64 { b as f64 / 1048576.0 }
fn ms(t: Instant) -> f64 { t.elapsed().as_secs_f64() * 1000.0 }
fn free_mb() -> u64 {
    let mut s = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { let _ = GlobalMemoryStatusEx(&mut s); }
    s.ullAvailPhys >> 20
}
fn proc_mem(pid: u32) -> Res<(usize, usize, usize)> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?;
        let mut c = PROCESS_MEMORY_COUNTERS_EX2 { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
        let r = K32GetProcessMemoryInfo(p, &mut c as *mut _ as *mut _, c.cb);
        let _ = CloseHandle(p);
        r.ok()?;
        Ok((c.PrivateUsage, c.WorkingSetSize, c.PrivateWorkingSetSize))
    }
}

impl View {
    fn go(&self, url: &str, secs: f64) -> Res<bool> {
        while self.navs.try_recv().is_ok() {}
        unsafe { self.wv.Navigate(&h(url))?; }
        wait(&self.navs, secs)
    }
    fn js(&self, code: &str) -> Res<String> {
        let (tx, rx) = mpsc::channel();
        unsafe { self.wv.ExecuteScript(&h(code), &ExecuteScriptCompletedHandler::create(Box::new(move |e, s| { let _ = tx.send(e.map(|_| s)); Ok(()) })))?; }
        Ok(wait(&rx, 20.0)??)
    }
    /// Run async JS; it must produce a string.
    fn js_async(&self, body: &str, secs: f64) -> Res<String> {
        while self.msgs.try_recv().is_ok() {}
        self.js(&format!("(async()=>{{try{{const r=await(async()=>{{{body}}})();chrome.webview.postMessage('R:'+r)}}catch(e){{chrome.webview.postMessage('R:ERR '+e)}}}})();0"))?;
        let end = Instant::now() + Duration::from_secs_f64(secs);
        while Instant::now() < end {
            let m = wait(&self.msgs, secs)?;
            if let Some(r) = m.strip_prefix("R:") { return Ok(r.into()); }
        }
        Err("timeout".into())
    }
    fn painted(&self) -> Res<()> {
        self.js_async("await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));return 'ok'", 20.0).map(|_| ())
    }
    fn show(&self, on: bool) -> Res<()> { unsafe { self.ctl.SetIsVisible(on)?; } Ok(()) }
    fn mute(&self) -> Res<()> { unsafe { self.wv.cast::<ICoreWebView2_8>()?.SetIsMuted(true)?; } Ok(()) }
    fn suspend(&self) -> Res<bool> {
        let (tx, rx) = mpsc::channel();
        unsafe { self.wv.cast::<ICoreWebView2_3>()?.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(move |e, ok| { let _ = tx.send(e.map(|_| ok)); Ok(()) })))?; }
        Ok(wait(&rx, 20.0)??)
    }
    fn close(self) { unsafe { let _ = self.ctl.Close(); } }
}

const SITES: [&str; 3] = ["https://github.com/servo/servo", "https://en.wikipedia.org/wiki/Web_browser", "https://www.youtube.com/watch?v=aqz-KE-bpKQ"];

fn run_mem() -> Res<()> {
    let host = Host::new("profile-bench")?;
    println!("total_free_before_mb {}", free_mb());
    let blank = host.view()?;
    blank.go("about:blank", 20.0)?;
    println!("startup first_blank_page_ms {:.1}", ms(host.t0));
    idle(5.0);
    host.mem("blank_only")?;
    let mut v = vec![blank];
    for _ in 0..2 { let x = host.view()?; x.show(false)?; v.push(x); }
    // Load each while visible, as a user would.
    for i in 0..3 {
        for (j, x) in v.iter().enumerate() { x.show(i == j)?; }
        v[i].mute()?;
        let t = Instant::now();
        let ok = v[i].go(SITES[i], 60.0).map(|b| b.to_string()).unwrap_or_else(|e| e.to_string());
        println!("load {} ok {} ms {:.0}", SITES[i], ok, ms(t));
        idle(8.0);
    }
    // YouTube keeps playing in the background: pause it so it can suspend.
    println!("pause {}", v[2].js("document.querySelector('video')?.pause();'ok'")?);
    v[2].show(false)?; v[1].show(false)?; v[0].show(true)?;
    idle(10.0);
    host.mem("1active_2hidden_notsuspended")?;
    for i in 0..5 {
        for x in [1usize, 2] {
            v[0].show(false)?; let t = Instant::now(); v[x].show(true)?; v[x].painted()?;
            println!("switch hidden_live site{x} run{i} ms {:.1}", ms(t));
            idle(0.5); v[x].show(false)?; v[0].show(true)?; idle(0.5);
        }
    }
    println!("suspend site1 {} site2 {}", v[1].suspend()?, v[2].suspend()?);
    idle(5.0); host.mem("1active_2suspended_5s")?;
    idle(25.0); host.mem("1active_2suspended_30s")?;
    for i in 0..5 {
        for x in [1usize, 2] {
            v[0].show(false)?; let t = Instant::now(); v[x].show(true)?; v[x].painted()?;
            println!("switch suspended site{x} run{i} ms {:.1}", ms(t));
            idle(1.0); v[x].show(false)?; v[0].show(true)?;
            println!("resuspend {}", v[x].suspend()?); idle(4.0);
        }
    }
    idle(20.0); host.mem("1active_2suspended_again")?;
    let yt = v.pop().unwrap(); yt.close(); idle(8.0); host.mem("1active_1suspended")?;
    let wk = v.pop().unwrap(); wk.close(); idle(8.0); host.mem("1active_0suspended")?;
    for x in [1usize, 2] {
        for i in 0..3 {
            v[0].show(false)?;
            let t = Instant::now();
            let n = host.view()?; n.mute()?;
            let created = ms(t);
            let ok = n.go(SITES[x], 60.0).unwrap_or(false);
            let done = ms(t);
            let fcp = n.js("performance.getEntriesByName('first-contentful-paint')[0]?.startTime??-1")?;
            println!("switch discarded site{x} run{i} view_created_ms {created:.0} fcp_after_nav_ms {fcp} load_done_ms {done:.0} ok {ok}");
            n.close(); v[0].show(true)?; idle(3.0);
        }
    }
    idle(8.0); host.mem("after_restore_and_discard_cycles")?;
    v.pop().unwrap().close();
    Ok(())
}

fn run_compat() -> Res<()> {
    let host = Host::new("profile-bench")?;
    let v = host.view()?;
    v.mute()?;
    v.go("https://m0.test/webgl.html", 60.0)?;
    println!("codecs {}", v.js_async("const e=document.createElement('video');const d=async(c,t)=>{const r=await navigator.mediaCapabilities.decodingInfo({type:'media-source',video:{contentType:c,width:1920,height:1080,bitrate:5e6,framerate:t}});return c+' supported='+r.supported+' smooth='+r.smooth+' hw='+r.powerEfficient};return [e.canPlayType('audio/mp4; codecs=\"mp4a.40.2\"'),await d('video/mp4; codecs=\"avc1.640028\"',30),await d('video/webm; codecs=\"vp09.00.40.08\"',30),await d('video/mp4; codecs=\"av01.0.08M.08\"',30)].join(' | ')", 20.0).unwrap_or_else(|e| e.to_string()));
    println!("webgl {}", v.js_async("return await window.run(10)", 60.0).unwrap_or_else(|e| e.to_string()));
    let ok = v.go("https://threejs.org/examples/webgl_animation_keyframes.html", 60.0).unwrap_or(false);
    idle(8.0);
    println!("threejs_example loaded {ok} {}", v.js_async("let n=0,s=performance.now();await new Promise(r=>{const f=()=>{n++;performance.now()-s>5000?r():requestAnimationFrame(f)};f()});return 'fps='+(n/5).toFixed(1)+' canvas='+document.querySelectorAll('canvas').length", 20.0).unwrap_or_else(|e| e.to_string()));
    let ok = v.go(SITES[2], 60.0).unwrap_or(false);
    idle(6.0);
    println!("youtube loaded {ok} {}", v.js_async("const x=document.querySelector('video');if(!x)return 'no video: '+document.title;await x.play().catch(()=>{});const p=document.getElementById('movie_player');p?.setPlaybackQualityRange?.('hd1080','hd1080');await new Promise(r=>setTimeout(r,8000));const q0=x.getVideoPlaybackQuality(),t0=x.currentTime;await new Promise(r=>setTimeout(r,15000));const q=x.getVideoPlaybackQuality();return 'advanced_s='+(x.currentTime-t0).toFixed(1)+' of 15 size='+x.videoWidth+'x'+x.videoHeight+' frames='+(q.totalVideoFrames-q0.totalVideoFrames)+' dropped='+(q.droppedVideoFrames-q0.droppedVideoFrames)+' ad='+!!document.querySelector('.ad-showing')", 60.0).unwrap_or_else(|e| e.to_string()));
    let ok = v.go("https://m0.test/drm.html", 60.0).unwrap_or(false);
    println!("drm loaded {ok} {}", v.js_async("return await window.run()", 60.0).unwrap_or_else(|e| e.to_string()));
    println!("client_hints {}", v.js("JSON.stringify(navigator.userAgentData?.brands)+' '+navigator.userAgent")?);
    v.close();
    Ok(())
}

/// Samples one pixel row across the page while `f` runs; counts frames with exposed host or white areas.
fn watch<R>(hwnd: HWND, f: impl FnOnce() -> R) -> (R, usize, usize, usize, i32) {
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let mut o = POINT { x: 0, y: 400 };
    let mut r = RECT::default();
    unsafe { let _ = ClientToScreen(hwnd, &mut o); let _ = GetClientRect(hwnd, &mut r); }
    let wid = r.right.max(1);
    let t = std::thread::spawn(move || unsafe {
        let (mut n, mut green, mut white, mut widest) = (0, 0, 0, 0);
        let scr = GetDC(None); let mem = CreateCompatibleDC(Some(scr));
        let bmp = CreateCompatibleBitmap(scr, wid, 1); let old = SelectObject(mem, bmp.into());
        let mut bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: wid, biHeight: -1, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut px = vec![0u32; wid as usize];
        while !s2.load(SeqCst) {
            let _ = BitBlt(mem, 0, 0, wid, 1, Some(scr), o.x, o.y, SRCCOPY);
            GetDIBits(mem, bmp, 0, 1, Some(px.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
            let g = px.iter().filter(|p| **p & 0xFFFFFF == 0x00FF00).count() as i32;
            let w = px.iter().filter(|p| **p & 0xFFFFFF == 0xFFFFFF).count() as i32;
            n += 1; if g > 2 { green += 1; widest = widest.max(g); } if w > 8 { white += 1; widest = widest.max(w); }
            std::thread::sleep(Duration::from_millis(2));
        }
        SelectObject(mem, old); let _ = DeleteObject(bmp.into()); let _ = DeleteDC(mem); ReleaseDC(None, scr);
        (n, green, white, widest)
    });
    let out = f();
    stop.store(true, SeqCst);
    let (n, g, w, x) = t.join().unwrap();
    (out, n, g, w, x)
}

fn run_flicker() -> Res<()> {
    let mut host = Host::new("profile-bench")?;
    let v = host.view()?;
    v.go("https://m0.test/flat.html", 30.0)?;
    v.painted()?;
    unsafe { let _ = SetWindowPos(host.hwnd, Some(HWND_TOPMOST), 60, 40, 1280, 800, SWP_SHOWWINDOW); }
    idle(1.0);
    for (name, bg) in [("exposed_marked_green", DIAG), ("exposed_painted_page_colour", PAGE_BG)] {
        HOST_BG.with(|c| *c.borrow_mut() = bg);
        // The host surface keeps stale pixels under the page, so repaint ALL of it with the page hidden.
        v.show(false)?;
        unsafe { let _ = InvalidateRect(Some(host.hwnd), None, true); let _ = UpdateWindow(host.hwnd); }
        let hw = host.hwnd;
        let (_, n, g, w, x) = watch(hw, || idle(0.5));
        println!("flicker CONTROL page_hidden {name} samples {n} green_samples {g} white_samples {w} widest_px {x}");
        v.show(true)?; v.painted()?; idle(0.5);
        for animate in [false, true] {
            let hw = host.hwnd;
            let (_, n, g, w, x) = watch(hw, || for _ in 0..20 { host.toggle(&v, animate); idle(0.35); });
            println!("flicker toggle20 {name} animated {animate} samples {n} green_samples {g} white_samples {w} widest_px {x}");
        }
        let hw = host.hwnd;
        let (_, n, g, w, x) = watch(hw, || for i in 0..120i32 {
            let d = if i < 60 { i } else { 120 - i } * 6;
            unsafe { let _ = SetWindowPos(hw, None, 0, 0, 1280 - d, 800, SWP_NOMOVE | SWP_NOZORDER); let _ = v.ctl.SetBounds(host.bounds()); pump(); let _ = DwmFlush(); }
        });
        println!("flicker window_resize120 {name} samples {n} green_samples {g} white_samples {w} widest_px {x} (samples right of a shrunk window can see the desktop)");
        idle(0.5);
    }
    v.close();
    Ok(())
}

fn run_interactive(urls: Vec<String>) -> Res<()> {
    let mut host = Host::new("profile-user")?;
    let urls = if urls.is_empty() { vec!["https://accounts.google.com/".into(), "https://www.youtube.com/".into()] } else { urls };
    let mut views = vec![];
    for (i, u) in urls.iter().take(2).enumerate() { let v = host.view()?; unsafe { v.wv.Navigate(&h(u))?; } v.show(i == 0)?; views.push(v); }
    let mut cur = 0usize;
    let title = |i: usize| unsafe { let _ = SetWindowTextW(host.hwnd, &h(&format!("M0 test window - view {} (Ctrl+1 / Ctrl+2 switch, Ctrl+B layout)", i + 1))); };
    title(0);
    let hwnd = host.hwnd;
    loop {
        pump();
        if CLOSED.with(|c| *c.borrow()) { break; }
        if RESIZED.with(|r| r.replace(false)) { for v in &views { unsafe { v.ctl.SetBounds(host.bounds())?; } } }
        while let Some(k) = KEYS.with(|k| k.borrow_mut().pop_front()) {
            match k {
                0x31 | 0x32 if ((k - 0x31) as usize) < views.len() => {
                    let n = (k - 0x31) as usize;
                    if n != cur { views[n].show(true)?; views[cur].show(false)?; cur = n;
                        unsafe { let _ = SetWindowTextW(hwnd, &h(&format!("M0 test window - view {} (Ctrl+1 / Ctrl+2 switch, Ctrl+B layout)", n + 1))); } }
                }
                0x42 => { host.toggle(&views[cur], true); let b = host.bounds(); for v in &views { unsafe { v.ctl.SetBounds(b)?; } } }
                _ => {}
            }
        }
        unsafe { MsgWaitForMultipleObjects(None, false, INFINITE, QS_ALLINPUT); }
    }
    for v in views { v.close(); }
    Ok(())
}

fn main() -> Res<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }
    let a: Vec<String> = std::env::args().skip(1).collect();
    let r = match a.first().map(String::as_str) {
        Some("mem") => run_mem(),
        Some("compat") => run_compat(),
        Some("flicker") => run_flicker(),
        _ => run_interactive(a.into_iter().skip(1).collect()),
    };
    if let Err(e) = &r { println!("FAILED {e}"); }
    r
}
