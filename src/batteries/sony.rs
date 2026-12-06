//! Sony earbuds and headphones: their own protocol (the one Sony's phone app speaks), over a
//! Bluetooth serial (RFCOMM) service of theirs. Windows only hears one level from them (the
//! hands-free one, coarse and late); this protocol has the left bud's, the right one's and the
//! case's.
//!
//! The protocol is the one Gadgetbridge speaks (`devices/sony/headphones`):
//!
//! ```text
//! frame    3E <escaped: type, seq, length (4, big-endian), payload, checksum> 3C
//! escape   3C 3D 3E inside become 3D, byte & EF
//! checksum the sum of type, seq, length and payload, as a byte
//! types    01 ack (seq = 1 - the acked one's), 0C command
//! init     00 00                       → 01 <protocol info>
//! battery  v1: 10 <kind> → 11 <kind> …    v2: 22 <kind> → 23 <kind> …
//!          kind 00 single (level, charging), 01 the buds (L, Lc, R, Rc), 02 the case (level, charging)
//! ```
//!
//! Checked on a WF-1000XM6 (v2; `10 xx` is acked, never answered). Nothing says when a level
//! moves: while such a device is connected it is asked again on the receivers' poll, over a
//! connection opened for the asking (a second or so) and closed after.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows::core::GUID;
use windows::Win32::Devices::Properties::DEVPKEY_Device_ContainerId;
use windows::Win32::Networking::WinSock::{
    closesocket, connect, recv, send, setsockopt, socket, WSAStartup, SEND_RECV_FLAGS, SOCKADDR, SOCKET, SOCK_STREAM,
    SOL_SOCKET, SO_RCVTIMEO, WSADATA,
};

use crate::hub::{Battery, Buds, Part};

/// The service each protocol version listens on, the newer first, with its battery command.
const SERVICES: [Service; 2] = [
    Service { name: "v2", class: GUID::from_u128(0x956C_7B26_D49A_4BA8_B03F_B17D_393C_B6E2), battery: 0x22 },
    Service { name: "v1", class: GUID::from_u128(0x96CC_203E_5068_46AD_B32D_E316_F5E0_69BA), battery: 0x10 },
];

#[derive(Clone, Copy)]
struct Service {
    /// Named in the dev probe's output only.
    #[cfg_attr(not(feature = "dev"), allow(dead_code))]
    name: &'static str,
    class: GUID,
    /// Asks for a battery; the answer's code is the next one.
    battery: u8,
}

const SINGLE: u8 = 0x00;
const DUAL: u8 = 0x01;
const CASE: u8 = 0x02;

const AF_BTH: u16 = 32;
const BTHPROTO_RFCOMM: i32 = 3;

/// `SOCKADDR_BTH` (ws2bth.h, packed): a port of 0 lets Windows find the service's by its class.
#[repr(C, packed)]
struct SockaddrBth {
    family: u16,
    address: u64,
    service: GUID,
    port: u32,
}

const START: u8 = 0x3E;
const END: u8 = 0x3C;
const ESCAPE: u8 = 0x3D;
const ACK: u8 = 0x01;
const COMMAND: u8 = 0x0C;

/// How long one answer is waited for.
const ANSWER: Duration = Duration::from_millis(1500);
/// How long one read of the socket blocks, so a deadline is kept.
const READ_MS: u32 = 200;

/// What the last reads found, by device container: a read that fails (the device busy, a frame
/// lost) keeps the last levels while the device stays connected.
#[derive(Default)]
pub(super) struct Cache {
    last: HashMap<String, Reading>,
}

/// What one device said.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Reading {
    Buds(Buds),
    /// Headphones: one battery.
    Single(u8),
}

/// The Sony devices in `list` (connected, from the Bluetooth stack) get their levels as their own
/// protocol says them. Whether one is connected, so that they are asked again on the poll.
pub(super) fn read(list: &mut [Battery], cache: &mut Cache) -> bool {
    let mut asked = HashMap::new();
    for device in candidates() {
        let Some(battery) = list.iter_mut().find(|b| b.id.eq_ignore_ascii_case(&device.container)) else { continue };
        if asked.contains_key(&device.container) {
            continue;
        }
        let reading = unsafe { ask(device.address, device.service) }.or_else(|| cache.last.get(&device.container).copied());
        if let Some(reading) = reading {
            match reading {
                Reading::Buds(buds) => {
                    battery.level = buds.level();
                    battery.buds = Some(buds);
                }
                Reading::Single(level) => battery.level = level,
            }
        }
        asked.insert(device.container, reading);
    }
    let connected = !asked.is_empty();
    cache.last = asked.into_iter().filter_map(|(id, r)| Some((id, r?))).collect();
    connected
}

/// A device offering one of the services.
struct Candidate {
    address: u64,
    service: Service,
    container: String,
}

/// Every Bluetooth device that offers one of the services, the newer first, from the service nodes
/// Windows made for them: `BTHENUM\{service}_…\…&<address>_C00000000`.
fn candidates() -> Vec<Candidate> {
    let mut out = Vec::new();
    let ids = super::present_ids().unwrap_or_default();
    for service in SERVICES {
        let prefix = format!("BTHENUM\\{}", super::guid_string(&service.class));
        for id in &ids {
            let text = String::from_utf16_lossy(id).to_ascii_uppercase();
            if !text.starts_with(&prefix) {
                continue;
            }
            let tail = text.rsplit('&').next().unwrap_or("");
            let Ok(address) = u64::from_str_radix(tail.split('_').next().unwrap_or(""), 16) else { continue };
            let Some(devinst) = crate::win::devnode(id) else { continue };
            let Some(container) = crate::win::devnode_guid(devinst, &DEVPKEY_Device_ContainerId) else { continue };
            out.push(Candidate { address, service, container: super::guid_string(&container) });
        }
    }
    out
}

/// Ask a device for its buds and case, or (headphones) its one battery.
unsafe fn ask(address: u64, service: Service) -> Option<Reading> {
    let mut link = Link::open(address, service.class).ok()?;
    link.request(&[0x00, 0x00], 0x01)?;
    let answer = service.battery + 1;
    if let Some(p) = link.request(&[service.battery, DUAL], answer) {
        if let Some(buds) = buds(&p) {
            // The case's level is what the buds last heard in it: with them out, its charging flag
            // can hold long after it was unplugged (a WF-1000XM6 said `5F 01` on a case left alone).
            let case = link.request(&[service.battery, CASE], answer).and_then(|p| one(&p, CASE)).map(|c| Part { charging: false, ..c });
            return Some(Reading::Buds(Buds { case, ..buds }));
        }
    }
    let p = link.request(&[service.battery, SINGLE], answer)?;
    one(&p, SINGLE).map(|part| Reading::Single(part.level))
}

/// The buds, from an answer to `DUAL`: `<code> 01 L Lc R Rc`.
fn buds(p: &[u8]) -> Option<Buds> {
    match p {
        [_, DUAL, l, lc, r, rc, ..] if *l <= 100 && *r <= 100 => Some(Buds {
            left: Part { level: *l, charging: *lc == 1 },
            right: Part { level: *r, charging: *rc == 1 },
            case: None,
        }),
        _ => None,
    }
}

/// One battery, from an answer to `SINGLE` or `CASE`: `<code> <kind> level charging`.
fn one(p: &[u8], kind: u8) -> Option<Part> {
    match p {
        [_, k, level, charging, ..] if *k == kind && *level <= 100 => Some(Part { level: *level, charging: *charging == 1 }),
        _ => None,
    }
}

/// One frame's content, escaped and wrapped.
fn frame(kind: u8, seq: u8, payload: &[u8]) -> Vec<u8> {
    let mut content = vec![kind, seq];
    content.extend((payload.len() as u32).to_be_bytes());
    content.extend(payload);
    content.push(content.iter().fold(0u8, |sum, b| sum.wrapping_add(*b)));
    let mut out = vec![START];
    for b in content {
        if matches!(b, START | END | ESCAPE) {
            out.extend([ESCAPE, b & 0xEF]);
        } else {
            out.push(b);
        }
    }
    out.push(END);
    out
}

/// A frame received, its checksum held.
#[derive(Debug)]
struct Frame {
    kind: u8,
    seq: u8,
    payload: Vec<u8>,
}

/// Every whole frame at the front of `buf`, taken out of it; a damaged one is dropped.
fn frames(buf: &mut Vec<u8>) -> Vec<Frame> {
    let mut out = Vec::new();
    loop {
        let Some(start) = buf.iter().position(|&b| b == START) else {
            buf.clear();
            return out;
        };
        let Some(len) = buf[start..].iter().position(|&b| b == END) else {
            buf.drain(..start);
            return out;
        };
        let raw: Vec<u8> = buf.drain(..start + len + 1).skip(start + 1).collect();
        let mut content = Vec::new();
        let mut bytes = raw[..raw.len() - 1].iter();
        while let Some(&b) = bytes.next() {
            content.push(if b == ESCAPE { bytes.next().map_or(0, |n| n | 0x10) } else { b });
        }
        if content.len() < 7 {
            continue;
        }
        let (body, sum) = content.split_at(content.len() - 1);
        if body.iter().fold(0u8, |s, b| s.wrapping_add(*b)) == sum[0] {
            out.push(Frame { kind: body[0], seq: body[1], payload: body[6..].to_vec() });
        }
    }
}

/// Windows Sockets, started once for the process.
fn startup() -> bool {
    static STARTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *STARTED.get_or_init(|| {
        let mut data = WSADATA::default();
        unsafe { WSAStartup(0x0202, &mut data) == 0 }
    })
}

/// An open RFCOMM connection, closed on drop.
struct Link {
    socket: SOCKET,
    buf: Vec<u8>,
    seq: u8,
    /// Dev: print every frame.
    verbose: bool,
}

impl Drop for Link {
    fn drop(&mut self) {
        unsafe {
            closesocket(self.socket);
        }
    }
}

impl Link {
    unsafe fn open(address: u64, service: GUID) -> Result<Link, String> {
        if !startup() {
            return Err("WSAStartup failed".into());
        }
        let s = socket(AF_BTH as i32, SOCK_STREAM, BTHPROTO_RFCOMM).map_err(|e| format!("socket: {e}"))?;
        let link = Link { socket: s, buf: Vec::new(), seq: 0, verbose: false };
        let to = SockaddrBth { family: AF_BTH, address, service, port: 0 };
        if connect(s, &to as *const _ as *const SOCKADDR, size_of::<SockaddrBth>() as i32) != 0 {
            return Err(format!("connect: {}", windows::Win32::Foundation::GetLastError().to_hresult().message()));
        }
        setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, Some(&READ_MS.to_le_bytes()));
        Ok(link)
    }

    unsafe fn write(&self, bytes: &[u8]) -> bool {
        send(self.socket, bytes, SEND_RECV_FLAGS(0)) == bytes.len() as i32
    }

    /// Send `payload` as a command, and wait for the device's command answering with `answer`
    /// (its payload's first byte); every other frame is acked and passed over.
    unsafe fn request(&mut self, payload: &[u8], answer: u8) -> Option<Vec<u8>> {
        if self.verbose {
            println!("  → {:02X} seq {}: {}", COMMAND, self.seq, hex(payload));
        }
        if !self.write(&frame(COMMAND, self.seq, payload)) {
            return None;
        }
        let until = Instant::now() + ANSWER;
        let mut chunk = [0u8; 512];
        while Instant::now() < until {
            let n = recv(self.socket, &mut chunk, SEND_RECV_FLAGS(0));
            if n == 0 {
                return None;
            }
            if n < 0 {
                continue;
            }
            self.buf.extend_from_slice(&chunk[..n as usize]);
            for f in frames(&mut self.buf) {
                if self.verbose {
                    println!("  ← {:02X} seq {}: {}", f.kind, f.seq, hex(&f.payload));
                }
                if f.kind == ACK {
                    self.seq = f.seq;
                    continue;
                }
                self.write(&frame(ACK, 1u8.wrapping_sub(f.seq), &[]));
                if f.payload.first() == Some(&answer) {
                    return Some(f.payload);
                }
            }
        }
        None
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
}

/// `--sony-battery`: for each device with one of the services, every frame of asking for each kind
/// of battery, both versions' way, then what the source makes of it.
#[cfg(feature = "dev")]
pub fn probe() {
    let found = candidates();
    if found.is_empty() {
        println!("no device offers Sony's service (is it connected?)");
    }
    for device in found {
        println!("{:012X} {} {} container {}", device.address, device.service.name, super::guid_string(&device.service.class), device.container);
        let mut link = match unsafe { Link::open(device.address, device.service.class) } {
            Ok(link) => link,
            Err(e) => {
                println!("  {e}");
                continue;
            }
        };
        link.verbose = true;
        unsafe {
            link.request(&[0x00, 0x00], 0x01);
            for service in SERVICES {
                for kind in [SINGLE, DUAL, CASE] {
                    link.request(&[service.battery, kind], service.battery + 1);
                }
            }
        }
        drop(link);
        println!("  read: {:?}", unsafe { ask(device.address, device.service) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_reads_back_through_its_escapes() {
        let mut buf = frame(COMMAND, 1, &[0x3C, 0x22, 0x3E]);
        assert_eq!(buf.iter().filter(|&&b| b == START || b == END).count(), 2);
        let got = frames(&mut buf);
        assert_eq!((got[0].kind, got[0].seq, got[0].payload.as_slice()), (COMMAND, 1, &[0x3C, 0x22, 0x3E][..]));
    }

    /// The WF-1000XM6's answers, as heard.
    #[test]
    fn the_answers_read_as_buds_and_case() {
        let buds = buds(&[0x23, 0x01, 0x18, 0x00, 0x1A, 0x00]).unwrap();
        assert_eq!((buds.left.level, buds.right.level, buds.level()), (24, 26, 24));
        assert_eq!(one(&[0x23, 0x02, 0x34, 0x00], CASE), Some(Part { level: 52, charging: false }));
        assert_eq!(one(&[0x23, 0x00, 0x1A, 0x00], CASE), None, "another kind's answer");
    }

    /// A bud charging in the case while the other is worn: the pair reads as the worn one.
    #[test]
    fn a_bud_in_the_case_is_left_out_of_the_level() {
        let buds = Buds { left: Part { level: 10, charging: true }, right: Part { level: 70, charging: false }, case: None };
        assert_eq!(buds.level(), 70);
    }
}
