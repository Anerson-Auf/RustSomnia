//! Windows SSPI handles the NTLM exchange. The handle is never shared with other requests.
use super::*;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::Win32::Networking::WinHttp::*;

const ERROR: &str = "Windows authentication failed";
struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Result<Self> {
        if raw.is_null() {
            Err(ERROR)
        } else {
            Ok(Self(raw))
        }
    }
    fn set(&self, key: u32, value: u32) -> Result<()> {
        // SAFETY: this synchronous call copies a DWORD while the handle remains open.
        ok(unsafe { WinHttpSetOption(self.0, key, (&value as *const u32).cast(), 4) })
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: each successful WinHTTP open has one owner. Children drop before parents.
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn ok(value: i32) -> Result<()> {
    if value == 0 { Err(ERROR) } else { Ok(()) }
}
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

pub(super) fn send(
    call: &Call,
    fields: &[String],
    limit: Duration,
    cancel: Cancel,
) -> Result<Reply> {
    let deadline = Instant::now() + limit.clamp(Duration::from_secs(1), Duration::from_secs(120));
    let check = || {
        if cancel.stopped() {
            return Err("Cancelled");
        }
        if Instant::now() >= deadline {
            return Err("Request timed out");
        }
        Ok(())
    };
    let host = wide(call.url.host_str().ok_or(ERROR)?);
    let path = wide(&call.url[url::Position::BeforePath..]);
    let method = wide(call.method);
    let port = call.url.port_or_known_default().ok_or(ERROR)?;
    let flags = WINHTTP_FLAG_ESCAPE_DISABLE
        | if call.url.scheme() == "https" {
            WINHTTP_FLAG_SECURE
        } else {
            0
        };
    let body = call.body.as_deref().unwrap_or("").as_bytes();
    let data = if body.is_empty() {
        null()
    } else {
        body.as_ptr().cast()
    };
    let len = u32::try_from(body.len()).map_err(|_| ERROR)?;
    let username = wide(&fields[0]);
    let password = wide(&fields[1]);
    // SAFETY: WinHTTP is synchronous. UTF-16 inputs are NUL terminated, requests hold
    // the body until the response is consumed, output buffer lengths match their allocations.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            null(),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            null(),
            null(),
            0,
        ))?;
        let ms = limit.as_millis().clamp(1000, 10000) as i32;
        ok(WinHttpSetTimeouts(session.0, ms, ms, ms, ms))?;
        let conn = Handle::new(WinHttpConnect(session.0, host.as_ptr(), port, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            conn.0,
            method.as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            flags,
        ))?;
        req.set(
            WINHTTP_OPTION_AUTOLOGON_POLICY,
            WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH,
        )?;
        req.set(
            WINHTTP_OPTION_DISABLE_FEATURE,
            WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS,
        )?;
        for h in &call.headers {
            let value = wide(h);
            ok(WinHttpAddRequestHeaders(
                req.0,
                value.as_ptr(),
                u32::MAX,
                WINHTTP_ADDREQ_FLAG_ADD,
            ))?;
        }
        let credentials = || {
            ok(WinHttpSetCredentials(
                req.0,
                WINHTTP_AUTH_TARGET_SERVER,
                WINHTTP_AUTH_SCHEME_NTLM,
                username.as_ptr(),
                password.as_ptr(),
                null_mut(),
            ))
        };
        credentials()?;
        let mut status = 0u32;
        for attempt in 0..2 {
            check()?;
            ok(WinHttpSendRequest(req.0, null(), 0, data, len, len, 0))?;
            ok(WinHttpReceiveResponse(req.0, null_mut()))?;
            let mut size = 4;
            ok(WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast(),
                &mut size,
                null_mut(),
            ))?;
            if status != 401 || attempt != 0 {
                break;
            }
            let (mut schemes, mut first, mut target) = (0, 0, 0);
            if WinHttpQueryAuthSchemes(req.0, &mut schemes, &mut first, &mut target) == 0
                || target != WINHTTP_AUTH_TARGET_SERVER
                || schemes & WINHTTP_AUTH_SCHEME_NTLM == 0
            {
                break;
            }
            credentials()?;
        }
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            check()?;
            let mut n = 0;
            ok(WinHttpReadData(
                req.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut n,
            ))?;
            if n == 0 {
                break;
            }
            if n as usize > LIMIT - bytes.len() {
                return Err("Response exceeds 1 MiB");
            }
            bytes.extend_from_slice(&chunk[..n as usize]);
        }
        Ok(Reply {
            status,
            text: String::from_utf8(bytes).map_err(|_| "Response is not UTF-8")?,
        })
    }
}
