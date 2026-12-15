//! Downloads for the browser itself (filter lists, search suggestions), through Windows' own HTTP library.
//! Pages never use this; they load through the engine. Calls block, so run them on a thread of their own.

use std::ffi::c_void;
use windows::{
    Win32::Networking::WinHttp::*,
    core::{HSTRING, PCWSTR, w},
};

/// Closes a WinHTTP handle when dropped.
struct Handle(*mut c_void);

impl Handle {
    fn new(h: *mut c_void) -> Result<Handle, String> {
        if h.is_null() { Err(windows::core::Error::from_thread().message()) } else { Ok(Handle(h)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn error(e: windows::core::Error) -> String {
    e.message()
}

/// Fetches an `https` address and returns the body if the server answered 200. Refuses bodies larger than `limit`.
pub fn get(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let rest = url.strip_prefix("https://").ok_or("only https addresses are fetched")?;
    let (host, path) = rest.find('/').map_or((rest, "/"), |i| (&rest[..i], &rest[i..]));
    unsafe {
        // The system's proxy settings apply, as for other programs.
        let session = Handle::new(WinHttpOpen(w!("Browser"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 20_000).map_err(error)?;
        let connection = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &HSTRING::from(path),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(error)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(error)?;
        let (mut status, mut size, mut index) = (0u32, 4u32, 0u32);
        let flags = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        WinHttpQueryHeaders(request.0, flags, PCWSTR::null(), Some(&mut status as *mut u32 as _), &mut size, &mut index)
            .map_err(error)?;
        if status != 200 {
            return Err(format!("the server answered {status}"));
        }
        let mut body = Vec::new();
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0u32;
            WinHttpReadData(request.0, chunk.as_mut_ptr() as _, chunk.len() as u32, &mut read).map_err(error)?;
            if read == 0 {
                return Ok(body);
            }
            body.extend_from_slice(&chunk[..read as usize]);
            if body.len() > limit {
                return Err("the answer was larger than expected".into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_is_fetched() {
        assert!(get("http://example.com/", 10).is_err());
        assert!(get("file:///C:/x", 10).is_err());
    }

    /// Run with: cargo test -p browser-net -- --ignored
    #[test]
    #[ignore = "needs the internet"]
    fn fetches_a_page() {
        let body = get("https://example.com/", 1 << 20).unwrap();
        assert!(String::from_utf8_lossy(&body).contains("Example Domain"));
        assert!(get("https://example.com/", 10).is_err());
        assert!(get("https://example.com/no-such-page-here", 1 << 20).is_err());
    }
}
