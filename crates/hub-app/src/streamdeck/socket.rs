//! What the plugins talk through: the requests of a browser and the
//! messages of a WebSocket (RFC 6455), as little as is needed on this PC.

use std::io::{self, BufRead, Read};

/// Longer ones are not of a plugin.
const HEAD: u64 = 32 * 1024;
const LONGEST: usize = 32 * 1024 * 1024;

pub fn sha1(bytes: &[u8]) -> [u8; 20] {
    let mut h = [
        0x6745_2301_u32,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let mut all = bytes.to_vec();
    all.push(0x80);
    while all.len() % 64 != 56 {
        all.push(0);
    }
    all.extend((bytes.len() as u64 * 8).to_be_bytes());
    for block in all.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for (w, b) in w.iter_mut().zip(block.as_chunks::<4>().0) {
            *w = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, w) in w.into_iter().enumerate() {
            let (f, k) = match i {
                0..20 => ((b & c) | (!b & d), 0x5A82_7999),
                20..40 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..60 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6_u32),
            };
            let t = (a.rotate_left(5))
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(w);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, t);
        }
        for (h, v) in h.iter_mut().zip([a, b, c, d, e]) {
            *h = h.wrapping_add(v);
        }
    }
    let mut out = [0; 20];
    for (out, h) in out.as_chunks_mut::<4>().0.iter_mut().zip(h) {
        out.copy_from_slice(&h.to_be_bytes());
    }
    out
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let n = part.iter().fold(0, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - part.len()));
        for i in 0..4 {
            if i <= part.len() {
                out.push(LETTERS[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// `None` if something in it is not base64; spaces are passed over.
pub fn unbase64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut n) = (0u32, 0);
    for b in text.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b if b.is_ascii_whitespace() => continue,
            _ => return None,
        };
        bits = bits << 6 | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

/// `%20` and the like, as in addresses.
pub fn unescape(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let two = bytes.get(i + 1..i + 3).and_then(|t| {
            let t = std::str::from_utf8(t).ok()?;
            u8::from_str_radix(t, 16).ok()
        });
        match two {
            Some(b) if bytes[i] == b'%' => {
                out.push(b);
                i += 3;
            }
            _ => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    out
}

/// The first lines a browser or a plugin sends.
#[derive(Debug, Default)]
pub struct Request {
    pub method: String,
    /// Without what follows `?`.
    pub path: String,
    headers: Vec<(String, String)>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        let is = |(n, _): &&(String, String)| n.eq_ignore_ascii_case(name);
        self.headers.iter().find(is).map(|(_, v)| v.as_str())
    }

    /// The answer that opens a WebSocket, if that is what it asks.
    pub fn accept(&self) -> Option<String> {
        let upgrade = self.header("Upgrade")?;
        if !upgrade.eq_ignore_ascii_case("websocket") {
            return None;
        }
        let key = self.header("Sec-WebSocket-Key")?;
        let sum = sha1(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes());
        Some(format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\
             Connection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
            base64(&sum)
        ))
    }
}

pub fn read_request(from: &mut impl BufRead) -> Option<Request> {
    let mut from = from.take(HEAD);
    let mut line = String::new();
    let mut next = || {
        line.clear();
        let n = from.read_line(&mut line).ok()?;
        (n > 0 && line.ends_with('\n')).then(|| line.trim_end().to_owned())
    };
    let first = next()?;
    let mut words = first.split(' ');
    let (method, path) = (words.next()?, words.next()?);
    let mut request = Request {
        method: method.to_owned(),
        path: path.split(['?', '#']).next()?.to_owned(),
        headers: Vec::new(),
    };
    loop {
        let line = next()?;
        if line.is_empty() {
            return Some(request);
        }
        let (name, value) = line.split_once(':')?;
        let header = (name.trim().to_owned(), value.trim().to_owned());
        request.headers.push(header);
    }
}

pub const TEXT: u8 = 1;
pub const CLOSE: u8 = 8;
const PING: u8 = 9;
pub const PONG: u8 = 10;

#[derive(Debug, PartialEq, Eq)]
pub enum Message {
    Text(String),
    /// To be answered with the same bytes.
    Ping(Vec<u8>),
    Close,
}

/// A message ready to be sent.
pub fn frame(kind: u8, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 10);
    out.push(0x80 | kind);
    match bytes.len() {
        n @ 0..126 => out.push(n as u8),
        n @ 126..0x1_0000 => {
            out.push(126);
            out.extend((n as u16).to_be_bytes());
        }
        n => {
            out.push(127);
            out.extend((n as u64).to_be_bytes());
        }
    }
    out.extend(bytes);
    out
}

fn wrong(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

/// The next message, its parts put together. `held` keeps those of a
/// message another one came in the middle of.
pub fn read_message(from: &mut impl Read, held: &mut Vec<u8>) -> io::Result<Message> {
    loop {
        let mut head = [0; 2];
        from.read_exact(&mut head)?;
        let (last, kind) = (head[0] & 0x80 != 0, head[0] & 0x0F);
        if head[0] & 0x70 != 0 {
            return Err(wrong("an extension nobody asked for"));
        }
        let length = match head[1] & 0x7F {
            126 => {
                let mut n = [0; 2];
                from.read_exact(&mut n)?;
                usize::from(u16::from_be_bytes(n))
            }
            127 => {
                let mut n = [0; 8];
                from.read_exact(&mut n)?;
                usize::try_from(u64::from_be_bytes(n)).unwrap_or(usize::MAX)
            }
            n => usize::from(n),
        };
        if length > LONGEST || held.len() + length > LONGEST {
            return Err(wrong("message too long"));
        }
        let mut mask = [0; 4];
        if head[1] & 0x80 != 0 {
            from.read_exact(&mut mask)?;
        }
        let mut bytes = vec![0; length];
        from.read_exact(&mut bytes)?;
        for (b, m) in bytes.iter_mut().zip(mask.iter().cycle()) {
            *b ^= m;
        }
        match kind {
            CLOSE => return Ok(Message::Close),
            PING => return Ok(Message::Ping(bytes)),
            PONG => {}
            // Text, bytes, or more of the one before.
            0..=2 => {
                held.append(&mut bytes);
                if last {
                    let text = String::from_utf8(std::mem::take(held));
                    return text.map(Message::Text).map_err(|_| wrong("not text"));
                }
            }
            _ => return Err(wrong("unknown message")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn sums_are_those_of_the_standard() {
        assert_eq!(
            hex(&sha1(b"abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        let long = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        assert_eq!(hex(&sha1(long)), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
    }

    #[test]
    fn letters_go_and_come_back() {
        for (plain, coded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(plain.as_bytes()), coded);
            assert_eq!(unbase64(coded).unwrap(), plain.as_bytes());
        }
        assert_eq!(unbase64("Zm9v\r\nYmFy").unwrap(), b"foobar");
        assert!(unbase64("a*b").is_none());
        assert_eq!(unescape("a%20b%C3%A8%zz"), "a bè%zz".as_bytes());
    }

    #[test]
    fn a_socket_is_opened_as_the_standard_says() {
        let text = "GET /chat?x=1 HTTP/1.1\r\nHost: a\r\nupgrade: WebSocket\r\n\
                    Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\nrest";
        let request = read_request(&mut text.as_bytes()).unwrap();
        assert_eq!(
            (request.method.as_str(), request.path.as_str()),
            ("GET", "/chat")
        );
        let answer = request.accept().unwrap();
        assert!(answer.contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="));
        assert!(read_request(&mut "GET / HTTP/1.1\r\nHost".as_bytes()).is_none());
    }

    #[test]
    fn messages_are_put_together() {
        // "Hello" in the examples of the standard: masked, then in two parts
        // with a ping between them.
        let mut bytes = vec![
            0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58,
        ];
        bytes.extend([0x01, 0x03, 0x48, 0x65, 0x6c]);
        bytes.extend(frame(PING, b"?"));
        bytes.extend([0x80, 0x02, 0x6c, 0x6f]);
        bytes.extend(frame(CLOSE, &[]));
        let (mut from, mut held) = (bytes.as_slice(), Vec::new());
        let mut next = || read_message(&mut from, &mut held).unwrap();
        assert_eq!(next(), Message::Text("Hello".into()));
        assert_eq!(next(), Message::Ping(b"?".into()));
        assert_eq!(next(), Message::Text("Hello".into()));
        assert_eq!(next(), Message::Close);
        for n in [125, 126, 70_000] {
            let long = "x".repeat(n);
            let framed = frame(TEXT, long.as_bytes());
            let back = read_message(&mut framed.as_slice(), &mut Vec::new()).unwrap();
            assert_eq!(back, Message::Text(long));
        }
        let huge = [0x81, 127, 0x7F, 0, 0, 0, 0, 0, 0, 0];
        assert!(read_message(&mut huge.as_slice(), &mut Vec::new()).is_err());
    }
}
