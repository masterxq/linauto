//! USB host side of a car: switches a phone to accessory mode and moves
//! data over the bulk endpoints (Linux usbdevfs, no library).

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

const ACCESSORY_VID: u16 = 0x18d1;
const ACCESSORY_PIDS: [u16; 2] = [0x2d00, 0x2d01];

#[repr(C)]
struct CtrlTransfer {
    request_type: u8,
    request: u8,
    value: u16,
    index: u16,
    length: u16,
    timeout: u32,
    data: *mut libc::c_void,
}

#[repr(C)]
struct BulkTransfer {
    ep: libc::c_uint,
    len: libc::c_uint,
    timeout: libc::c_uint,
    data: *mut libc::c_void,
}

const fn ioc(dir: u64, nr: u64, size: usize) -> u64 {
    (dir << 30) | ((size as u64) << 16) | ((b'U' as u64) << 8) | nr
}
const USBDEVFS_CONTROL: u64 = ioc(3, 0, std::mem::size_of::<CtrlTransfer>());
const USBDEVFS_BULK: u64 = ioc(3, 2, std::mem::size_of::<BulkTransfer>());
const USBDEVFS_CLAIMINTERFACE: u64 = ioc(2, 15, 4);
const USBDEVFS_RESET: u64 = ioc(0, 20, 0);

#[derive(Debug, Clone)]
struct Device {
    sys: PathBuf,
    vid: u16,
    pid: u16,
}

fn hex(p: &Path) -> Option<u16> {
    u16::from_str_radix(std::fs::read_to_string(p).ok()?.trim(), 16).ok()
}

/// Only the device at this port path (e.g. "1-6"), also after it switched
/// to accessory mode.
static PORT: OnceLock<String> = OnceLock::new();

fn devices() -> Vec<Device> {
    let mut v = Vec::new();
    let Ok(rd) = std::fs::read_dir("/sys/bus/usb/devices") else { return v };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if name.contains(':') || PORT.get().is_some_and(|port| *port != name) {
            continue;
        }
        let (Some(vid), Some(pid)) = (hex(&p.join("idVendor")), hex(&p.join("idProduct"))) else { continue };
        if hex(&p.join("bDeviceClass")) == Some(9) {
            continue;
        }
        v.push(Device { sys: p, vid, pid });
    }
    v.sort_by(|a, b| a.sys.cmp(&b.sys));
    v
}

fn open(d: &Device) -> Result<File> {
    let num = |n: &str| -> Result<u32> { Ok(std::fs::read_to_string(d.sys.join(n))?.trim().parse()?) };
    let path = format!("/dev/bus/usb/{:03}/{:03}", num("busnum")?, num("devnum")?);
    File::options().read(true).write(true).open(&path).with_context(|| format!("opening {path}"))
}

fn control(f: &File, request_type: u8, request: u8, index: u16, data: &mut [u8]) -> io::Result<usize> {
    let mut t = CtrlTransfer {
        request_type,
        request,
        value: 0,
        index,
        length: data.len() as u16,
        timeout: 1000,
        data: data.as_mut_ptr() as *mut _,
    };
    let r = unsafe { libc::ioctl(f.as_raw_fd(), USBDEVFS_CONTROL as _, &mut t) };
    if r < 0 { Err(io::Error::last_os_error()) } else { Ok(r as usize) }
}

fn bulk(fd: i32, ep: u8, data: &mut [u8], timeout_ms: u32) -> io::Result<usize> {
    let mut t = BulkTransfer { ep: ep as _, len: data.len() as _, timeout: timeout_ms, data: data.as_mut_ptr() as *mut _ };
    let r = unsafe { libc::ioctl(fd, USBDEVFS_BULK as _, &mut t) };
    if r < 0 { Err(io::Error::last_os_error()) } else { Ok(r as usize) }
}

fn find_accessory() -> Option<Device> {
    devices().into_iter().find(|d| d.vid == ACCESSORY_VID && ACCESSORY_PIDS.contains(&d.pid))
}

/// Switches `target` ("auto" = the first device that is not a hub,
/// "VID:PID", or "port:PATH" = the device at this port path) to accessory
/// mode unless an accessory is present already.
pub fn switch(target: &str, strings: &[&str; 6]) -> Result<()> {
    if let Some(port) = target.strip_prefix("port:") {
        let _ = PORT.set(port.to_string());
    }
    if find_accessory().is_some() {
        return Ok(());
    }
    let want = if target == "auto" || target.starts_with("port:") {
        None
    } else {
        let (v, p) = target.split_once(':').context("--usb takes auto, VID:PID or port:PATH")?;
        Some((u16::from_str_radix(v, 16)?, u16::from_str_radix(p, 16)?))
    };
    let deadline = Instant::now() + Duration::from_secs(20);
    let dev = loop {
        if let Some(d) = devices().into_iter().find(|d| want.is_none_or(|w| (d.vid, d.pid) == w)) {
            break d;
        }
        if Instant::now() > deadline {
            bail!("no USB device {target}");
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    log::info!("asking {:04x}:{:04x} ({}) for accessory mode", dev.vid, dev.pid, dev.sys.display());
    let f = open(&dev)?;
    let mut v = [0u8; 2];
    control(&f, 0xc0, 51, 0, &mut v).context("accessory protocol request refused")?;
    let version = u16::from_le_bytes(v);
    log::info!("accessory protocol version {version}");
    anyhow::ensure!(version >= 1, "device does not support accessory mode");
    for (i, s) in strings.iter().enumerate() {
        let mut d = s.as_bytes().to_vec();
        d.push(0);
        control(&f, 0x40, 52, i as u16, &mut d).with_context(|| format!("sending string {i}"))?;
    }
    control(&f, 0x40, 53, 0, &mut []).context("start request")?;
    drop(f);
    Ok(())
}

/// Bulk link to a device in accessory mode.
pub struct Link {
    fd: File,
    ep_in: u8,
    ep_out: u8,
    rx: mpsc::Receiver<io::Result<Vec<u8>>>,
    pending: Vec<u8>,
    sys: PathBuf,
    devnum: String,
    reading: Arc<AtomicBool>,
}

impl Link {
    pub fn open(timeout: Duration) -> Result<Link> {
        let deadline = Instant::now() + timeout;
        let dev = loop {
            if let Some(d) = find_accessory() {
                break d;
            }
            if Instant::now() > deadline {
                bail!("no accessory appeared");
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        // udev-less systems: the device node may lag behind sysfs
        let fd = loop {
            match open(&dev) {
                Ok(f) => break f,
                Err(e) if Instant::now() < deadline => {
                    log::debug!("{e:#}");
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(e) => return Err(e),
            }
        };
        let intf = dev.sys.join(format!("{}:1.0", dev.sys.file_name().unwrap().to_string_lossy()));
        let (mut ep_in, mut ep_out) = (0u8, 0u8);
        for e in std::fs::read_dir(&intf).with_context(|| format!("reading {}", intf.display()))?.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(a) = name.strip_prefix("ep_").and_then(|a| u8::from_str_radix(a, 16).ok()) else { continue };
            if std::fs::read_to_string(e.path().join("type")).unwrap_or_default().trim() != "Bulk" {
                continue;
            }
            if a & 0x80 != 0 { ep_in = a } else { ep_out = a }
        }
        anyhow::ensure!(ep_in != 0 && ep_out != 0, "accessory interface without bulk endpoints");
        let n: libc::c_uint = 0;
        if unsafe { libc::ioctl(fd.as_raw_fd(), USBDEVFS_CLAIMINTERFACE as _, &n) } < 0 {
            return Err(io::Error::last_os_error()).context("claiming interface 0");
        }
        log::info!("accessory {:04x}:{:04x}, endpoints in 0x{ep_in:02x} out 0x{ep_out:02x}", dev.vid, dev.pid);
        let (tx, rx) = mpsc::channel();
        let raw = fd.as_raw_fd();
        let reading = Arc::new(AtomicBool::new(true));
        let r = reading.clone();
        std::thread::spawn(move || {
            let mut buf = vec![0u8; 16 * 1024 + 64];
            loop {
                if !r.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                match bulk(raw, ep_in, &mut buf, 1000) {
                    Ok(n) => {
                        if tx.send(Ok(buf[..n].to_vec())).is_err() {
                            return;
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::TimedOut => {}
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                }
            }
        });
        let devnum = std::fs::read_to_string(dev.sys.join("devnum")).unwrap_or_default();
        Ok(Link { fd, ep_in, ep_out, rx, pending: Vec::new(), sys: dev.sys, devnum, reading })
    }

    /// Stops or resumes reading the IN endpoint (a head unit whose software
    /// hangs reads nothing).
    pub fn set_reading(&self, on: bool) {
        self.reading.store(on, Ordering::Relaxed);
    }

    /// The device is still the one that was opened (not gone or enumerated
    /// again).
    pub fn present(&self) -> bool {
        std::fs::read_to_string(self.sys.join("devnum")).is_ok_and(|n| n == self.devnum)
    }

    /// Resets the port, as a head unit that starts again does. A device
    /// that leaves during the reset (the phone left accessory mode) counts
    /// as reset.
    pub fn reset(&self) -> io::Result<()> {
        if unsafe { libc::ioctl(self.fd.as_raw_fd(), USBDEVFS_RESET as _) } < 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() != Some(libc::ENODEV) {
                return Err(e);
            }
        }
        Ok(())
    }

    /// Reads what arrived within `wait`; 0 if nothing.
    pub fn read(&mut self, buf: &mut [u8], wait: Duration) -> io::Result<usize> {
        if self.pending.is_empty() {
            match self.rx.recv_timeout(wait) {
                Ok(Ok(d)) => self.pending = d,
                Ok(Err(e)) => return Err(e),
                Err(mpsc::RecvTimeoutError::Timeout) => return Ok(0),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(io::ErrorKind::BrokenPipe.into()),
            }
        }
        let n = buf.len().min(self.pending.len());
        buf[..n].copy_from_slice(&self.pending[..n]);
        self.pending.drain(..n);
        Ok(n)
    }

    pub fn write_all(&mut self, data: &[u8]) -> io::Result<()> {
        let mut off = 0;
        while off < data.len() {
            let end = data.len().min(off + 16 * 1024);
            let mut chunk = data[off..end].to_vec();
            off += bulk(self.fd.as_raw_fd(), self.ep_out, &mut chunk, 2000)?;
        }
        Ok(())
    }

    pub fn endpoints(&self) -> (u8, u8) {
        (self.ep_in, self.ep_out)
    }
}
