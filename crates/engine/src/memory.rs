//! How much memory the machine has left, and what the browser is using.

use crate::{Engine, EngineEvent, Sink, flag};
use browser_core::{
    memory::{Machine, Process, Report},
    tabs::TabId,
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{
        Foundation::CloseHandle,
        System::{ProcessStatus::*, SystemInformation::*, Threading::*},
    },
    core::{Interface, Result},
};

pub fn machine() -> Machine {
    let mut s = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut s) }.is_err() {
        return Machine::default();
    }
    Machine {
        total: s.ullTotalPhys,
        available: s.ullAvailPhys,
        commit_limit: s.ullTotalPageFile,
        commit_free: s.ullAvailPageFile,
        ..Machine::default()
    }
}

impl Engine {
    /// Ends in [`EngineEvent::Memory`]. `frames` pairs each tab with its view's frame id.
    pub fn measure(&self, frames: Vec<(TabId, u32)>, sink: Sink<EngineEvent>) {
        let handler = GetProcessExtendedInfosCompletedHandler::create(Box::new(move |result, list| {
            let mut report = Report { processes: vec![sizes(std::process::id())] };
            if result.is_ok()
                && let Some(list) = list
            {
                // Processes can exit while being counted, so a failure skips one and keeps the rest.
                let _ = unsafe { collect(&list, &frames, &mut report) };
            }
            sink(EngineEvent::Memory(report));
            Ok(())
        }));
        let _ = self.0.cast::<ICoreWebView2Environment13>().and_then(|e| unsafe { e.GetProcessExtendedInfos(&handler) });
    }
}

unsafe fn collect(list: &ICoreWebView2ProcessExtendedInfoCollection, frames: &[(TabId, u32)], out: &mut Report) -> Result<()> {
    unsafe {
        let mut count = 0;
        list.Count(&mut count)?;
        for i in 0..count {
            let item = list.GetValueAtIndex(i)?;
            let mut pid = 0;
            item.ProcessInfo()?.ProcessId(&mut pid)?;
            let mut process = sizes(pid as u32);
            let _ = add_tabs(&item, frames, &mut process.tabs);
            out.processes.push(process);
        }
    }
    Ok(())
}

unsafe fn add_tabs(item: &ICoreWebView2ProcessExtendedInfo, frames: &[(TabId, u32)], tabs: &mut Vec<TabId>) -> Result<()> {
    unsafe {
        // `all` must outlive `each`: the iterator doesn't keep the collection alive.
        let all = item.AssociatedFrameInfos()?;
        let each = all.GetIterator()?;
        while flag(|b| each.HasCurrent(b))? {
            let root = top_frame(each.GetCurrent()?)?;
            if let Some((tab, _)) = frames.iter().find(|(_, id)| *id == root)
                && !tabs.contains(tab)
            {
                tabs.push(*tab);
            }
            flag(|b| each.MoveNext(b))?;
        }
    }
    Ok(())
}

/// An embedded frame belongs to the tab of its outermost page.
unsafe fn top_frame(frame: ICoreWebView2FrameInfo) -> Result<u32> {
    unsafe {
        let mut frame: ICoreWebView2FrameInfo2 = frame.cast()?;
        while let Ok(parent) = frame.ParentFrameInfo() {
            frame = parent.cast()?;
        }
        let mut id = 0;
        frame.FrameId(&mut id)?;
        Ok(id)
    }
}

/// Zeros if the process is gone.
fn sizes(pid: u32) -> Process {
    let mut c = PROCESS_MEMORY_COUNTERS_EX2 { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let _ = GetProcessMemoryInfo(p, &mut c as *mut _ as *mut _, c.cb);
            let _ = CloseHandle(p);
        }
    }
    Process { physical: c.PrivateWorkingSetSize as u64, committed: c.PrivateUsage as u64, tabs: Vec::new() }
}
