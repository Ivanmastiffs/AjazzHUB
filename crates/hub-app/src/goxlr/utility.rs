//! What is asked of GoXLR Utility when it is running, on this PC only
//! (127.0.0.1): its settings, to start from the same ones, and to close.
//! Plain HTTP, as documented by the project
//! (github.com/GoXLR-on-Linux/goxlr-utility, checked with version 1.2.4).

use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where GoXLR Utility listens out of the box.
const PORT: u16 = 14564;
const TIMEOUT: Duration = Duration::from_secs(3);
/// Largest answer accepted; a real one is about 8 kB.
const LIMIT: u64 = 4 * 1024 * 1024;

/// The link its installer puts among the programs started by Windows, and
/// where it is kept while it is taken away from there.
const LINK: &str = "GoXLR Utility.lnk";

fn startup_folder() -> Option<PathBuf> {
    let roaming = std::env::var_os("APPDATA")?;
    Some(Path::new(&roaming).join(r"Microsoft\Windows\Start Menu\Programs\Startup"))
}

/// `None` if it never did, as far as the app knows.
pub fn starts_with_windows(folder: &Path) -> Option<bool> {
    link_state(&startup_folder()?, folder)
}

pub fn start_with_windows(folder: &Path, on: bool) -> std::io::Result<()> {
    let startup = startup_folder().ok_or(std::io::ErrorKind::NotFound)?;
    move_link(&startup, folder, on)
}

fn link_state(startup: &Path, kept: &Path) -> Option<bool> {
    if startup.join(LINK).exists() {
        Some(true)
    } else {
        kept.join(LINK).exists().then_some(false)
    }
}

fn move_link(startup: &Path, kept: &Path, on: bool) -> std::io::Result<()> {
    let (from, to) = if on { (kept, startup) } else { (startup, kept) };
    std::fs::rename(from.join(LINK), to.join(LINK))
}

/// The settings of the GoXLR Mini it is driving, if there is one.
pub fn settings() -> Result<Option<Value>, String> {
    let raw = request("GET", "/api/get-devices", None)?;
    let status: Value = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    Ok(find_mini(&status).cloned())
}

pub fn close() -> Result<(), String> {
    let body = json!({"Daemon": "StopDaemon"}).to_string();
    let raw = request("POST", "/api/command", Some(&body))?;
    outcome(&serde_json::from_slice(&raw).map_err(|e| e.to_string())?)
}

/// The first GoXLR Mini in the status. The full-size GoXLR has more
/// controls and is not tested: left out.
fn find_mini(status: &Value) -> Option<&Value> {
    status
        .get("mixers")?
        .as_object()?
        .values()
        .find(|m| m.pointer("/hardware/device_type").and_then(Value::as_str) == Some("Mini"))
}

/// `"Ok"`, or `{"Error": "why"}`.
fn outcome(answer: &Value) -> Result<(), String> {
    match answer.get("Error") {
        Some(e) => Err(e.as_str().map_or_else(|| e.to_string(), str::to_owned)),
        None => Ok(()),
    }
}

fn request(method: &str, path: &str, body: Option<&str>) -> Result<Vec<u8>, String> {
    let text = |e: std::io::Error| e.to_string();
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, PORT));
    let mut stream =
        TcpStream::connect_timeout(&address, Duration::from_millis(500)).map_err(text)?;
    stream.set_read_timeout(Some(TIMEOUT)).map_err(text)?;
    stream.set_write_timeout(Some(TIMEOUT)).map_err(text)?;
    let body = body.unwrap_or_default();
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost:{PORT}\r\nConnection: close\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(head.as_bytes()).map_err(text)?;
    let mut raw = Vec::new();
    stream.take(LIMIT).read_to_end(&mut raw).map_err(text)?;
    content(&raw).map(<[u8]>::to_vec)
}

/// The content of a complete `200` answer.
fn content(raw: &[u8]) -> Result<&[u8], String> {
    let end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("incomplete answer")?;
    let head = std::str::from_utf8(&raw[..end]).map_err(|e| e.to_string())?;
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap_or_default();
    if status.split(' ').nth(1) != Some("200") {
        return Err(format!("unexpected answer: {status}"));
    }
    let length = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse::<usize>().ok())
        .ok_or("answer without a length")?;
    raw[end + 4..]
        .get(..length)
        .ok_or_else(|| "incomplete answer".into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn its_start_up_link_goes_away_and_comes_back() {
        let root = std::env::temp_dir().join(format!("goxlr-link-{}", std::process::id()));
        let [startup, kept] = ["startup", "kept"].map(|n| root.join(n));
        std::fs::create_dir_all(&startup).unwrap();
        std::fs::create_dir_all(&kept).unwrap();
        assert_eq!(link_state(&startup, &kept), None);
        std::fs::write(startup.join(LINK), "link").unwrap();
        assert_eq!(link_state(&startup, &kept), Some(true));
        move_link(&startup, &kept, false).unwrap();
        assert_eq!(link_state(&startup, &kept), Some(false));
        move_link(&startup, &kept, true).unwrap();
        assert_eq!(std::fs::read(startup.join(LINK)).unwrap(), b"link");
        std::fs::remove_dir_all(&root).unwrap();
    }

    use super::*;

    #[test]
    fn a_complete_answer_gives_its_content() {
        let raw = b"HTTP/1.1 200 OK\r\ncontent-length: 4\r\n\r\n\"Ok\"";
        assert_eq!(content(raw), Ok(&b"\"Ok\""[..]));
    }

    #[test]
    fn errors_and_cut_answers_are_refused() {
        assert!(content(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n").is_err());
        assert!(content(b"HTTP/1.1 200 OK\r\ncontent-length: 9\r\n\r\n\"Ok\"").is_err());
        assert!(content(b"HTTP/1.1 200 OK\r\n").is_err());
        assert_eq!(outcome(&json!("Ok")), Ok(()));
        assert_eq!(outcome(&json!({"Error": "no"})), Err("no".into()));
    }

    #[test]
    fn only_the_mini_is_taken() {
        let status = json!({"mixers": {
            "FULL": {"hardware": {"device_type": "Full"}},
            "MINI": {"hardware": {"device_type": "Mini"}, "levels": {"bleep": -3}},
        }});
        assert_eq!(find_mini(&status).unwrap()["levels"]["bleep"], -3);
        assert!(find_mini(&json!({"mixers": {}})).is_none());
        assert!(find_mini(&json!({})).is_none());
    }
}
