//! Minimal zero-dependency pure-Rust D-Bus session bus wire client for Linux XDG Desktop Portals.
//!
//! Shared by:
//! - `file_dialog` (`org.freedesktop.portal.FileChooser.SaveFile`)
//! - `hotkey::linux` (`org.freedesktop.portal.GlobalShortcuts`)
//!
//! Wire encoding/decoding is unit-tested on all platforms; actual Unix socket transport compiles
//! only on Linux.

#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::io::Read;
#[cfg(target_os = "linux")]
use std::io::Write;
#[cfg(target_os = "linux")]
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(target_os = "linux")]
use std::time::Duration;

pub const BUS: &str = "org.freedesktop.DBus";
pub const BUS_PATH: &str = "/org/freedesktop/DBus";
pub const PORTAL_DEST: &str = "org.freedesktop.portal.Desktop";
pub const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
pub const PORTAL_REQUEST_IFACE: &str = "org.freedesktop.portal.Request";

#[cfg(target_os = "linux")]
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_PART: usize = 16 << 20;

static TOKEN_SEQ: AtomicU64 = AtomicU64::new(1);

/// Generates a unique D-Bus safe portal token (`[A-Za-z0-9_]+`).
pub fn next_token(prefix: &str) -> String {
    let pid = std::process::id();
    let seq = TOKEN_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}_{pid}_{seq}")
}

/// Converts a unique D-Bus connection name like `:1.42` into the sender segment `1_42` used in
/// XDG Desktop Portal request/session object paths.
pub fn sender_path_segment(unique_name: &str) -> String {
    unique_name.trim_start_matches(':').replace('.', "_")
}

#[derive(Debug, PartialEq, Eq)]
pub enum SocketAddrKind {
    Path(String),
    Abstract(String),
}

/// Parses the first `unix:path=...` or `unix:abstract=...` entry from `DBUS_SESSION_BUS_ADDRESS`.
pub fn parse_socket_address(address: &str) -> Option<SocketAddrKind> {
    address.split(';').find_map(|entry| {
        let options = entry.strip_prefix("unix:")?;
        options.split(',').find_map(|option| {
            let (key, value) = option.split_once('=')?;
            match key {
                "path" => Some(SocketAddrKind::Path(
                    String::from_utf8_lossy(&percent_decode(value)).into_owned(),
                )),
                "abstract" => Some(SocketAddrKind::Abstract(
                    String::from_utf8_lossy(&percent_decode(value)).into_owned(),
                )),
                _ => None,
            }
        })
    })
}

/// Decodes `%XX` escapes used in D-Bus addresses and `file://` URIs.
pub fn percent_decode(value: &str) -> Vec<u8> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let decoded = (bytes[i] == b'%')
            .then(|| {
                bytes
                    .get(i + 1..i + 3)
                    .and_then(|h| std::str::from_utf8(h).ok())
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
            })
            .flatten();
        if let Some(byte) = decoded {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

/// Extracts raw local path bytes from a `file://[host]/path` URI.
pub fn file_uri_to_path_bytes(uri: &str) -> Option<Vec<u8>> {
    let rest = uri.strip_prefix("file://")?;
    let at = rest.find('/')?;
    Some(percent_decode(&rest[at..]))
}

#[cfg(target_os = "linux")]
fn current_uid() -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").ok().map(|m| m.uid())
}

#[cfg(target_os = "linux")]
fn connect_abstract(name: &str) -> Option<UnixStream> {
    use std::os::linux::net::SocketAddrExt;
    let addr = std::os::unix::net::SocketAddr::from_abstract_name(name).ok()?;
    UnixStream::connect_addr(&addr).ok()
}

/// Connects to the user's D-Bus session bus and completes `AUTH EXTERNAL` + `BEGIN`.
#[cfg(target_os = "linux")]
pub fn connect_session_bus() -> Option<UnixStream> {
    let uid = current_uid()?;
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap_or_default();
    let mut bus = match parse_socket_address(&address) {
        Some(SocketAddrKind::Path(path)) => UnixStream::connect(path).ok()?,
        Some(SocketAddrKind::Abstract(name)) => connect_abstract(&name)?,
        None => {
            if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR")
                && let Ok(stream) = UnixStream::connect(format!("{runtime_dir}/bus"))
            {
                stream
            } else {
                UnixStream::connect(format!("/run/user/{uid}/bus")).ok()?
            }
        }
    };
    bus.set_read_timeout(Some(HANDSHAKE_TIMEOUT)).ok()?;
    bus.set_write_timeout(Some(HANDSHAKE_TIMEOUT)).ok()?;
    let uid_hex: String = uid.to_string().bytes().map(|b| format!("{b:02x}")).collect();
    bus.write_all(format!("\0AUTH EXTERNAL {uid_hex}\r\n").as_bytes())
        .ok()?;
    let mut reply = Vec::new();
    let mut byte = [0u8; 1];
    while !reply.ends_with(b"\r\n") && reply.len() < 256 {
        bus.read_exact(&mut byte).ok()?;
        reply.push(byte[0]);
    }
    if !reply.starts_with(b"OK") {
        return None;
    }
    bus.write_all(b"BEGIN\r\n").ok()?;
    Some(bus)
}

/// Sends `org.freedesktop.DBus.Hello` (serial 1) and returns the connection's unique bus name.
#[cfg(target_os = "linux")]
pub fn hello(bus: &mut UnixStream) -> Option<String> {
    let msg = call(1, BUS, BUS_PATH, BUS, "Hello", "", Writer::default());
    bus.write_all(&msg).ok()?;
    loop {
        let reply = Message::read(bus)?;
        if reply.reply_to == Some(1) {
            if reply.kind != Kind::Return {
                return None;
            }
            return Body::new(&reply.body, reply.big)
                .string()
                .map(str::to_owned);
        }
    }
}

/// Registers a D-Bus signal match rule without waiting for its reply.
#[cfg(target_os = "linux")]
pub fn add_match(bus: &mut impl Write, serial: u32, rule: &str) -> Option<()> {
    let mut body = Writer::default();
    body.string(rule);
    let msg = call(serial, BUS, BUS_PATH, BUS, "AddMatch", "s", body);
    bus.write_all(&msg).ok()
}

/// Little-endian D-Bus wire writer.
#[derive(Default)]
pub struct Writer(Vec<u8>);

impl Writer {
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }

    fn align(&mut self, to: usize) {
        while !self.0.len().is_multiple_of(to) {
            self.0.push(0);
        }
    }

    pub fn u32(&mut self, value: u32) {
        self.align(4);
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub fn bool(&mut self, value: bool) {
        self.u32(u32::from(value));
    }

    pub fn string(&mut self, text: &str) {
        self.u32(text.len() as u32);
        self.0.extend_from_slice(text.as_bytes());
        self.0.push(0);
    }

    pub fn object_path(&mut self, path: &str) {
        self.string(path);
    }

    pub fn signature(&mut self, sig: &str) {
        self.0.push(sig.len() as u8);
        self.0.extend_from_slice(sig.as_bytes());
        self.0.push(0);
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        self.u32(bytes.len() as u32);
        self.0.extend_from_slice(bytes);
    }

    pub fn array(&mut self, alignment: usize, elements: impl FnOnce(&mut Writer)) {
        self.u32(0);
        let len_end = self.0.len();
        self.align(alignment);
        let start = self.0.len();
        elements(self);
        let length = (self.0.len() - start) as u32;
        self.0[len_end - 4..len_end].copy_from_slice(&length.to_le_bytes());
    }

    pub fn structure(&mut self, fields: impl FnOnce(&mut Writer)) {
        self.align(8);
        fields(self);
    }

    pub fn entry(&mut self, key: &str, signature: &str, value: impl FnOnce(&mut Writer)) {
        self.structure(|w| {
            w.string(key);
            w.signature(signature);
            value(w);
        });
    }

    fn header_field(&mut self, code: u8, kind: &str, value: &str) {
        self.align(8);
        self.0.push(code);
        self.signature(kind);
        if kind == "g" {
            self.signature(value);
        } else {
            self.string(value);
        }
    }
}

/// Builds a complete little-endian D-Bus `METHOD_CALL` message.
pub fn call(
    serial: u32,
    destination: &str,
    path: &str,
    interface: &str,
    member: &str,
    signature: &str,
    body: Writer,
) -> Vec<u8> {
    let mut msg = Writer::default();
    msg.0.extend_from_slice(&[b'l', 1, 0, 1]);
    msg.u32(body.0.len() as u32);
    msg.u32(serial);
    msg.u32(0);
    let fields_start = msg.0.len();
    msg.header_field(1, "o", path);
    msg.header_field(2, "s", interface);
    msg.header_field(3, "s", member);
    msg.header_field(6, "s", destination);
    if !signature.is_empty() {
        msg.header_field(8, "g", signature);
    }
    let fields_len = (msg.0.len() - fields_start) as u32;
    msg.0[fields_start - 4..fields_start].copy_from_slice(&fields_len.to_le_bytes());
    msg.align(8);
    msg.0.extend_from_slice(&body.0);
    msg.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Return,
    Error,
    Signal,
    Other,
}

#[derive(Debug)]
pub struct Message {
    pub kind: Kind,
    pub big: bool,
    pub reply_to: Option<u32>,
    pub path: Option<String>,
    pub interface: Option<String>,
    pub member: Option<String>,
    pub sender: Option<String>,
    pub body: Vec<u8>,
}

#[derive(Debug)]
pub enum ReadOutcome {
    Message(Message),
    Timeout,
    Closed,
}

impl Message {
    /// Reads one D-Bus message, distinguishing a socket read timeout from EOF/protocol failure.
    pub fn read_outcome(bus: &mut impl Read) -> ReadOutcome {
        let mut fixed = [0u8; 16];
        match bus.read_exact(&mut fixed) {
            Ok(()) => {}
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                return ReadOutcome::Timeout;
            }
            Err(_) => return ReadOutcome::Closed,
        }
        match Self::read_after_fixed(bus, fixed) {
            Some(msg) => ReadOutcome::Message(msg),
            None => ReadOutcome::Closed,
        }
    }

    pub fn read(bus: &mut impl Read) -> Option<Message> {
        let mut fixed = [0u8; 16];
        bus.read_exact(&mut fixed).ok()?;
        Self::read_after_fixed(bus, fixed)
    }

    fn read_after_fixed(bus: &mut impl Read, fixed: [u8; 16]) -> Option<Message> {
        let big = match fixed[0] {
            b'l' => false,
            b'B' => true,
            _ => return None,
        };
        let word = |at: usize| {
            let bytes = [fixed[at], fixed[at + 1], fixed[at + 2], fixed[at + 3]];
            if big {
                u32::from_be_bytes(bytes)
            } else {
                u32::from_le_bytes(bytes)
            }
        };
        let body_len = word(4) as usize;
        let fields_len = word(12) as usize;
        if body_len > MAX_PART || fields_len > MAX_PART {
            return None;
        }
        let mut fields = vec![0u8; fields_len.next_multiple_of(8)];
        bus.read_exact(&mut fields).ok()?;
        let mut body = vec![0u8; body_len];
        bus.read_exact(&mut body).ok()?;
        let kind = match fixed[1] {
            2 => Kind::Return,
            3 => Kind::Error,
            4 => Kind::Signal,
            _ => Kind::Other,
        };
        let mut message = Message {
            kind,
            big,
            reply_to: None,
            path: None,
            interface: None,
            member: None,
            sender: None,
            body,
        };
        message.parse_fields(&fields[..fields_len])?;
        Some(message)
    }

    fn parse_fields(&mut self, fields: &[u8]) -> Option<()> {
        let mut reader = Body::new(fields, self.big);
        while reader.at < fields.len() {
            reader.align(8);
            let code = reader.byte()?;
            let kind = reader.signature()?;
            match (code, kind) {
                (1, "o") => self.path = Some(reader.string()?.to_owned()),
                (2, "s") => self.interface = Some(reader.string()?.to_owned()),
                (3, "s") => self.member = Some(reader.string()?.to_owned()),
                (5, "u") => self.reply_to = Some(reader.u32()?),
                (7, "s") => self.sender = Some(reader.string()?.to_owned()),
                _ => reader.skip(kind)?,
            }
        }
        Some(())
    }
}

pub struct Body<'a> {
    bytes: &'a [u8],
    at: usize,
    big: bool,
}

impl<'a> Body<'a> {
    pub fn new(bytes: &'a [u8], big: bool) -> Self {
        Self { bytes, at: 0, big }
    }

    pub fn align(&mut self, to: usize) {
        self.at = self.at.next_multiple_of(to);
    }

    pub fn byte(&mut self) -> Option<u8> {
        let b = *self.bytes.get(self.at)?;
        self.at += 1;
        Some(b)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.align(4);
        let bytes: [u8; 4] = self.bytes.get(self.at..self.at + 4)?.try_into().ok()?;
        self.at += 4;
        Some(if self.big {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        })
    }

    pub fn u64(&mut self) -> Option<u64> {
        self.align(8);
        let bytes: [u8; 8] = self.bytes.get(self.at..self.at + 8)?.try_into().ok()?;
        self.at += 8;
        Some(if self.big {
            u64::from_be_bytes(bytes)
        } else {
            u64::from_le_bytes(bytes)
        })
    }

    fn text(&mut self, len: usize) -> Option<&'a str> {
        let end = self.at.checked_add(len)?;
        let s = self.bytes.get(self.at..end)?;
        if *self.bytes.get(end)? != 0 {
            return None;
        }
        self.at = end + 1;
        std::str::from_utf8(s).ok()
    }

    pub fn string(&mut self) -> Option<&'a str> {
        let len = self.u32()? as usize;
        self.text(len)
    }

    pub fn signature(&mut self) -> Option<&'a str> {
        let len = usize::from(self.byte()?);
        self.text(len)
    }

    pub fn array(&mut self, alignment: usize) -> Option<usize> {
        let len = self.u32()? as usize;
        self.align(alignment);
        let end = self.at.checked_add(len).filter(|&e| e <= self.bytes.len())?;
        Some(end)
    }

    pub fn before(&self, end: usize) -> bool {
        self.at < end
    }

    pub fn entries(
        &mut self,
        mut each: impl FnMut(&mut Self, &'a str, &'a str) -> Option<()>,
    ) -> Option<()> {
        let end = self.array(8)?;
        while self.before(end) {
            self.align(8);
            let key = self.string()?;
            let sig = self.signature()?;
            each(self, key, sig)?;
        }
        Some(())
    }

    pub fn skip(&mut self, signature: &str) -> Option<()> {
        self.skip_types(signature.as_bytes(), 0)
    }

    fn skip_types(&mut self, mut sig: &[u8], depth: u8) -> Option<()> {
        if depth > 64 {
            return None;
        }
        while let Some(&code) = sig.first() {
            let len = complete_type(sig)?;
            match code {
                b'y' => drop(self.byte()?),
                b'n' | b'q' => {
                    self.align(2);
                    self.at = self.at.checked_add(2)?;
                }
                b'b' | b'i' | b'u' | b'h' => drop(self.u32()?),
                b'x' | b't' | b'd' => drop(self.u64()?),
                b's' | b'o' => drop(self.string()?),
                b'g' => drop(self.signature()?),
                b'v' => {
                    let inner = self.signature()?;
                    self.skip_types(inner.as_bytes(), depth + 1)?;
                }
                b'a' => self.at = self.array(alignment(*sig.get(1)?))?,
                b'(' | b'{' => {
                    self.align(8);
                    self.skip_types(&sig[1..len - 1], depth + 1)?;
                }
                _ => return None,
            }
            sig = &sig[len..];
        }
        (self.at <= self.bytes.len()).then_some(())
    }
}

fn complete_type(sig: &[u8]) -> Option<usize> {
    match *sig.first()? {
        b'a' => Some(1 + complete_type(&sig[1..])?),
        open @ (b'(' | b'{') => {
            let close = if open == b'(' { b')' } else { b'}' };
            let mut at = 1;
            while *sig.get(at)? != close {
                at += complete_type(&sig[at..])?;
            }
            Some(at + 1)
        }
        _ => Some(1),
    }
}

fn alignment(code: u8) -> usize {
    match code {
        b'y' | b'g' | b'v' => 1,
        b'n' | b'q' => 2,
        b'x' | b't' | b'd' | b'(' | b'{' => 8,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dbus_socket_addresses_and_file_uris() {
        assert_eq!(
            parse_socket_address("unix:path=/run/user/1000/bus"),
            Some(SocketAddrKind::Path("/run/user/1000/bus".into()))
        );
        assert_eq!(
            parse_socket_address("unix:abstract=/tmp/dbus-abc%201"),
            Some(SocketAddrKind::Abstract("/tmp/dbus-abc 1".into()))
        );
        assert_eq!(
            file_uri_to_path_bytes("file:///home/user/My%20Pictures/shot.png"),
            Some(b"/home/user/My Pictures/shot.png".to_vec())
        );
        assert_eq!(
            file_uri_to_path_bytes("file://localhost/tmp/%E6%88%AA%E5%9B%BE.png"),
            Some("/tmp/截图.png".as_bytes().to_vec())
        );
    }

    #[test]
    fn roundtrips_dbus_call_and_body_entries() {
        let mut body = Writer::default();
        body.u32(0);
        body.array(8, |dict| {
            dict.entry("uris", "as", |w| {
                w.array(4, |arr| {
                    arr.string("file:///tmp/out.png");
                });
            });
            dict.entry("extra", "u", |w| w.u32(42));
        });
        let raw = call(
            7,
            PORTAL_DEST,
            PORTAL_PATH,
            PORTAL_REQUEST_IFACE,
            "Response",
            "ua{sv}",
            body,
        );
        let mut cursor = std::io::Cursor::new(raw);
        let msg = Message::read(&mut cursor).expect("valid D-Bus message");
        assert_eq!(msg.path.as_deref(), Some(PORTAL_PATH));
        assert_eq!(msg.interface.as_deref(), Some(PORTAL_REQUEST_IFACE));
        assert_eq!(msg.member.as_deref(), Some("Response"));

        let mut reader = Body::new(&msg.body, msg.big);
        assert_eq!(reader.u32(), Some(0));
        let mut found_uri = None;
        reader
            .entries(|b, k, sig| {
                if (k, sig) == ("uris", "as") {
                    let end = b.array(4)?;
                    while b.before(end) {
                        found_uri = Some(b.string()?.to_owned());
                    }
                    Some(())
                } else {
                    b.skip(sig)
                }
            })
            .expect("entries parse");
        assert_eq!(found_uri.as_deref(), Some("file:///tmp/out.png"));
    }
}
