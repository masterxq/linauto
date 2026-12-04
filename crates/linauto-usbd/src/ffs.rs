//! FunctionFS: descriptor blobs, ep0 events and control transfers.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::path::Path;

const DESCRIPTORS_MAGIC_V2: u32 = 3;
const STRINGS_MAGIC: u32 = 2;

pub const HAS_FS_DESC: u32 = 1;
pub const HAS_HS_DESC: u32 = 2;
pub const HAS_SS_DESC: u32 = 4;
/// Pass control requests of every recipient (device, other) to the function.
pub const ALL_CTRL_RECIP: u32 = 64;
/// Pass control requests also before the host selected a configuration.
pub const CONFIG0_SETUP: u32 = 128;

const DT_INTERFACE: u8 = 4;
const DT_ENDPOINT: u8 = 5;
const DT_SS_ENDPOINT_COMP: u8 = 0x30;
const XFER_BULK: u8 = 2;

pub const DIR_IN: u8 = 0x80;

/// Interface with optional bulk IN and OUT endpoints.
#[derive(Debug, Clone, Copy)]
pub struct Interface {
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
    pub bulk: bool,
}

fn interface(out: &mut Vec<u8>, i: &Interface) {
    let eps = if i.bulk { 2 } else { 0 };
    out.extend_from_slice(&[9, DT_INTERFACE, 0, 0, eps, i.class, i.subclass, i.protocol, 1]);
}

fn endpoint(out: &mut Vec<u8>, addr: u8, max_packet: u16) {
    out.extend_from_slice(&[7, DT_ENDPOINT, addr, XFER_BULK]);
    out.extend_from_slice(&max_packet.to_le_bytes());
    out.push(0);
}

/// Descriptor blob for ep0 (full, high and super speed sets). Endpoint 1
/// is bulk IN, endpoint 2 bulk OUT; FunctionFS names their files `ep1` and
/// `ep2` in this order.
pub fn descriptors(i: &Interface, flags: u32) -> Vec<u8> {
    let mut sets: Vec<(Vec<u8>, u32)> = Vec::new();
    for (max, ss) in [(64u16, false), (512, false), (1024, true)] {
        let mut d = Vec::new();
        interface(&mut d, i);
        let mut n = 1;
        if i.bulk {
            for addr in [1 | DIR_IN, 2] {
                endpoint(&mut d, addr, max);
                n += 1;
                if ss {
                    d.extend_from_slice(&[6, DT_SS_ENDPOINT_COMP, 0, 0, 0, 0]);
                    n += 1;
                }
            }
        }
        sets.push((d, n));
    }
    let flags = flags | HAS_FS_DESC | HAS_HS_DESC | HAS_SS_DESC;
    let mut out = Vec::new();
    out.extend_from_slice(&DESCRIPTORS_MAGIC_V2.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    for (_, n) in &sets {
        out.extend_from_slice(&n.to_le_bytes());
    }
    for (d, _) in &sets {
        out.extend_from_slice(d);
    }
    let len = out.len() as u32;
    out[4..8].copy_from_slice(&len.to_le_bytes());
    out
}

/// String blob for ep0: one string (the interface name), US English.
pub fn strings(name: &str) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&STRINGS_MAGIC.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&0x0409u16.to_le_bytes());
    out.extend(name.bytes().filter(|&b| b != 0));
    out.push(0);
    let len = out.len() as u32;
    out[4..8].copy_from_slice(&len.to_le_bytes());
    out
}

/// `FUNCTIONFS_ENDPOINT_ENABLE_ZLP`: `_IOW('g', 134, __u32)`.
const ENDPOINT_ENABLE_ZLP: u64 = (1 << 30) | (4 << 16) | ((b'g' as u64) << 8) | 134;

/// Ends transfers whose length is a multiple of the packet size with a
/// zero-length packet, so that a host reading with a larger buffer sees
/// the end of each frame (as the Android accessory function does).
pub fn enable_zlp(ep_in: &File) {
    let on: u32 = 1;
    if unsafe { libc::ioctl(ep_in.as_raw_fd(), ENDPOINT_ENABLE_ZLP as _, &on) } != 0 {
        log::warn!(
            "zero-length packets not available ({}); hosts may wait on frames of a multiple of the packet size",
            io::Error::last_os_error()
        );
    }
}

/// A USB control request as delivered with a SETUP event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setup {
    pub request_type: u8,
    pub request: u8,
    pub value: u16,
    pub index: u16,
    pub length: u16,
}

/// As the kernel tracer prints it: type, request, value, index, length.
impl std::fmt::Display for Setup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "setup {:02x} {:02x} {:04x} {:04x} {:04x}", self.request_type, self.request, self.value, self.index, self.length)
    }
}

impl Setup {
    pub fn is_in(&self) -> bool {
        self.request_type & DIR_IN != 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Bind,
    Unbind,
    Enable,
    Disable,
    Setup(Setup),
    Suspend,
    Resume,
}

const EVENT_SIZE: usize = 12;

pub fn parse_event(b: &[u8; EVENT_SIZE]) -> Option<Event> {
    let u16le = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    Some(match b[8] {
        0 => Event::Bind,
        1 => Event::Unbind,
        2 => Event::Enable,
        3 => Event::Disable,
        4 => Event::Setup(Setup { request_type: b[0], request: b[1], value: u16le(2), index: u16le(4), length: u16le(6) }),
        5 => Event::Suspend,
        6 => Event::Resume,
        _ => return None,
    })
}

/// The control endpoint file of a mounted FunctionFS instance.
pub struct Ep0 {
    file: File,
}

impl Ep0 {
    /// Opens `ep0` below `mount` and writes descriptors and strings; after
    /// that the function is ready and its endpoint files exist.
    pub fn open(mount: &Path, descs: &[u8], strs: &[u8]) -> io::Result<Self> {
        let mut file = File::options().read(true).write(true).open(mount.join("ep0"))?;
        file.write_all(descs)?;
        file.write_all(strs)?;
        Ok(Ep0 { file })
    }

    /// Waits until an event is pending (`true`) or `stop` becomes readable
    /// (`false`).
    pub fn wait(&self, stop: std::os::fd::RawFd) -> io::Result<bool> {
        let mut p = [
            libc::pollfd { fd: self.file.as_raw_fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: stop, events: libc::POLLIN, revents: 0 },
        ];
        loop {
            if unsafe { libc::poll(p.as_mut_ptr(), 2, -1) } < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(e);
            }
            if p[1].revents != 0 {
                return Ok(false);
            }
            if p[0].revents != 0 {
                return Ok(true);
            }
        }
    }

    /// Waits for the next event.
    pub fn event(&self) -> io::Result<Event> {
        let mut b = [0u8; EVENT_SIZE];
        let n = (&self.file).read(&mut b)?;
        if n != EVENT_SIZE {
            return Err(io::Error::new(io::ErrorKind::InvalidData, format!("event of {n} bytes")));
        }
        parse_event(&b).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, format!("event type {}", b[8])))
    }

    /// Data stage of a device-to-host request.
    pub fn reply(&self, s: &Setup, data: &[u8]) -> io::Result<()> {
        let n = data.len().min(s.length as usize);
        (&self.file).write_all(&data[..n])
    }

    /// Data stage of a host-to-device request.
    pub fn receive(&self, s: &Setup) -> io::Result<Vec<u8>> {
        let mut b = vec![0u8; s.length as usize];
        let n = (&self.file).read(&mut b)?;
        b.truncate(n);
        Ok(b)
    }

    /// Status stage of a host-to-device request without data.
    pub fn ack(&self) -> io::Result<()> {
        let mut b = [0u8; 1];
        // A zero-length read completes the status stage.
        if unsafe { libc::read(self.file.as_raw_fd(), b.as_mut_ptr() as *mut _, 0) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Rejects the pending request: a transfer against its direction
    /// halts ep0 (FunctionFS answers it with EL2HLT).
    pub fn stall(&self, s: &Setup) {
        let r = if s.is_in() { (&self.file).read(&mut [0u8; 1]).map(|_| ()) } else { (&self.file).write(&[0u8]).map(|_| ()) };
        match r {
            Err(e) if e.raw_os_error() == Some(libc::EL2HLT) => {}
            Err(e) => log::debug!("ep0 stall: {e}"),
            Ok(()) => log::debug!("ep0 stall did not halt"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_blob_layout() {
        let d = descriptors(&Interface { class: 0xff, subclass: 0xff, protocol: 0, bulk: true }, 0);
        assert_eq!(u32::from_le_bytes(d[4..8].try_into().unwrap()) as usize, d.len());
        assert_eq!(&d[12..24], &[3, 0, 0, 0, 3, 0, 0, 0, 5, 0, 0, 0]);
        // 3 interfaces, 6 endpoints, 2 companions
        assert_eq!(d.len(), 24 + 3 * 9 + 6 * 7 + 2 * 6);
        // high speed IN endpoint: 512 byte packets
        let hs = 24 + (9 + 2 * 7) + 9;
        assert_eq!(&d[hs..hs + 7], &[7, 5, 0x81, 2, 0, 2, 0]);
        let p = descriptors(&Interface { class: 0xff, subclass: 0, protocol: 0, bulk: false }, ALL_CTRL_RECIP | CONFIG0_SETUP);
        assert_eq!(u32::from_le_bytes(p[8..12].try_into().unwrap()), 7 | 64 | 128);
        assert_eq!(p.len(), 24 + 27);
    }

    #[test]
    fn string_blob_layout() {
        let s = strings("probe");
        assert_eq!(s, [2, 0, 0, 0, 24, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 9, 4, b'p', b'r', b'o', b'b', b'e', 0]);
    }

    #[test]
    fn events() {
        let mut b = [0u8; 12];
        b[..8].copy_from_slice(&[0xc0, 51, 0, 0, 0, 0, 2, 0]);
        b[8] = 4;
        assert_eq!(
            parse_event(&b),
            Some(Event::Setup(Setup { request_type: 0xc0, request: 51, value: 0, index: 0, length: 2 }))
        );
        b[8] = 2;
        assert_eq!(parse_event(&b), Some(Event::Enable));
        b[8] = 9;
        assert_eq!(parse_event(&b), None);
    }
}
