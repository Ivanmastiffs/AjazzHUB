//! HTTPS requests through Windows itself (WinHTTP): its certificates and its
//! proxy settings, no library of our own. Used only by [`crate::updates`].

use std::ptr::{null, null_mut};
use windows_sys::Win32::Networking::WinHttp::*;

/// Nothing about the PC, the user or the app's version.
const USER_AGENT: &str = "AJAZZ-HUB";

pub struct Response {
    pub status: u32,
    pub body: Vec<u8>,
}

struct Handle(*mut core::ffi::c_void);

impl Handle {
    fn new(raw: *mut core::ffi::c_void) -> Result<Self, String> {
        if raw.is_null() {
            Err(last_error())
        } else {
            Ok(Self(raw))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a non-null handle we own, closed once.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn last_error() -> String {
    std::io::Error::last_os_error().to_string()
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// `https://host[:port]/path` in its parts. Only https.
fn split(url: &str) -> Option<(&str, u16, String)> {
    let rest = url.strip_prefix("https://")?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (authority, 443),
    };
    (!host.is_empty()).then(|| (host, port, format!("/{path}")))
}

pub fn get(url: &str, limit: usize, progress: impl FnMut(usize)) -> Result<Response, String> {
    request("GET", url, "", None, limit, progress)
}

pub fn post_json(url: &str, body: &str, limit: usize) -> Result<Response, String> {
    request(
        "POST",
        url,
        "Content-Type: application/json",
        Some(body),
        limit,
        |_| {},
    )
}

/// One request; `progress` gets the bytes received so far. Redirects are
/// followed, never from https to http (WinHTTP's own rule).
fn request(
    verb: &str,
    url: &str,
    headers: &str,
    body: Option<&str>,
    limit: usize,
    mut progress: impl FnMut(usize),
) -> Result<Response, String> {
    let (host, port, path) = split(url).ok_or("invalid address")?;
    let (agent, host, verb, path, headers) = (
        wide(USER_AGENT),
        wide(host),
        wide(verb),
        wide(&path),
        wide(headers),
    );
    let body = body.unwrap_or_default().as_bytes();
    // SAFETY: NUL-terminated strings and buffers that outlive the calls;
    // every handle is closed by its `Handle`, the request first.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 30_000);
        let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), port, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let (header_ptr, header_len) = if headers.len() > 1 {
            (headers.as_ptr(), u32::MAX)
        } else {
            (null(), 0)
        };
        let body_ptr = if body.is_empty() {
            null()
        } else {
            body.as_ptr().cast()
        };
        if WinHttpSendRequest(
            request.0,
            header_ptr,
            header_len,
            body_ptr,
            body.len() as u32,
            body.len() as u32,
            0,
        ) == 0
            || WinHttpReceiveResponse(request.0, null_mut()) == 0
        {
            return Err(last_error());
        }
        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut size,
            null_mut(),
        ) == 0
        {
            return Err(last_error());
        }
        let mut out = Vec::new();
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0u32;
            if WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut read,
            ) == 0
            {
                return Err(last_error());
            }
            if read == 0 {
                break;
            }
            out.extend_from_slice(&chunk[..read as usize]);
            if out.len() > limit {
                return Err("response too large".into());
            }
            progress(out.len());
        }
        Ok(Response { status, body: out })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_split_and_only_https_is_accepted() {
        assert_eq!(split("https://a.b/c/d"), Some(("a.b", 443, "/c/d".into())));
        assert_eq!(
            split("https://a.b:3816/x"),
            Some(("a.b", 3816, "/x".into()))
        );
        assert_eq!(split("https://a.b"), Some(("a.b", 443, "/".into())));
        assert_eq!(split("http://a.b/c"), None);
        assert_eq!(split("https:///c"), None);
    }
}
