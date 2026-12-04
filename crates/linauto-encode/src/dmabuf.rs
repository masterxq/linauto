//! Memory that devices read as a DMA-BUF and the CPU writes through a
//! cached mapping.
//!
//! The buffer comes from the system DMA heap or, if that is not accessible,
//! from a sealed memfd turned into a DMA-BUF by udmabuf. CPU access is
//! bracketed with DMA_BUF_IOCTL_SYNC, which does the cache maintenance for
//! the devices.

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

use anyhow::{Context, Result};

use crate::v4l2::{R, W, ioc_type, xioctl};

#[repr(C)]
struct HeapAllocation {
    len: u64,
    fd: u32,
    fd_flags: u32,
    heap_flags: u64,
}

#[repr(C)]
struct UdmabufCreate {
    memfd: u32,
    flags: u32,
    offset: u64,
    size: u64,
}

#[repr(C)]
struct Sync {
    flags: u64,
}

const DMA_HEAP_IOCTL_ALLOC: u64 = ioc_type(R | W, b'H', 0, std::mem::size_of::<HeapAllocation>());
const UDMABUF_CREATE: u64 = ioc_type(W, b'u', 0x42, std::mem::size_of::<UdmabufCreate>());
const UDMABUF_FLAGS_CLOEXEC: u32 = 1;
const DMA_BUF_IOCTL_SYNC: u64 = ioc_type(W, b'b', 0, std::mem::size_of::<Sync>());
const DMA_BUF_SYNC_READ: u64 = 1;
const DMA_BUF_SYNC_RW: u64 = 3;
const DMA_BUF_SYNC_START: u64 = 0;
const DMA_BUF_SYNC_END: u64 = 4;

const HEAP: &str = "/dev/dma_heap/system";
const UDMABUF: &str = "/dev/udmabuf";

pub struct DmaBuffer {
    dmabuf: OwnedFd,
    /// Backing memfd of a udmabuf buffer.
    _memfd: Option<OwnedFd>,
    ptr: *mut u8,
    len: usize,
    origin: &'static str,
}

// SAFETY: the mapping belongs to this value alone.
unsafe impl Send for DmaBuffer {}

fn map(fd: RawFd, len: usize) -> io::Result<*mut u8> {
    let ptr = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, 0) };
    if ptr == libc::MAP_FAILED {
        return Err(io::Error::last_os_error());
    }
    Ok(ptr as *mut u8)
}

impl DmaBuffer {
    /// Allocates at least `len` bytes, zero filled.
    pub fn allocate(len: usize) -> Result<Self> {
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as usize;
        let len = len.div_ceil(page) * page;
        match Self::from_heap(len) {
            Ok(b) => Ok(b),
            Err(heap) => Self::from_udmabuf(len).map_err(|e| anyhow::anyhow!("{HEAP}: {heap:#}; {UDMABUF}: {e:#}")),
        }
    }

    fn from_heap(len: usize) -> Result<Self> {
        let heap = File::options().read(true).write(true).open(HEAP)?;
        let mut a = HeapAllocation { len: len as u64, fd: 0, fd_flags: (libc::O_RDWR | libc::O_CLOEXEC) as u32, heap_flags: 0 };
        xioctl(heap.as_raw_fd(), DMA_HEAP_IOCTL_ALLOC, &mut a).context("DMA_HEAP_IOCTL_ALLOC")?;
        // SAFETY: the kernel returned a new descriptor.
        let dmabuf = unsafe { OwnedFd::from_raw_fd(a.fd as RawFd) };
        let ptr = map(dmabuf.as_raw_fd(), len).context("mapping the DMA-BUF")?;
        Ok(Self { dmabuf, _memfd: None, ptr, len, origin: "DMA heap" })
    }

    fn from_udmabuf(len: usize) -> Result<Self> {
        let dev = File::options().read(true).write(true).open(UDMABUF)?;
        let fd = unsafe { libc::memfd_create(c"linauto-canvas".as_ptr(), libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING) };
        if fd < 0 {
            return Err(io::Error::last_os_error()).context("memfd_create");
        }
        // SAFETY: memfd_create returned a new descriptor.
        let memfd = unsafe { OwnedFd::from_raw_fd(fd) };
        if unsafe { libc::ftruncate(fd, len as libc::off_t) } < 0 {
            return Err(io::Error::last_os_error()).context("sizing the memfd");
        }
        // udmabuf takes only memfds that cannot shrink.
        if unsafe { libc::fcntl(fd, libc::F_ADD_SEALS, libc::F_SEAL_SHRINK) } < 0 {
            return Err(io::Error::last_os_error()).context("sealing the memfd");
        }
        let mut c = UdmabufCreate { memfd: fd as u32, flags: UDMABUF_FLAGS_CLOEXEC, offset: 0, size: len as u64 };
        let r = unsafe { libc::ioctl(dev.as_raw_fd(), UDMABUF_CREATE as _, &mut c) };
        if r < 0 {
            return Err(io::Error::last_os_error()).context("UDMABUF_CREATE");
        }
        // SAFETY: UDMABUF_CREATE returns a new descriptor.
        let dmabuf = unsafe { OwnedFd::from_raw_fd(r) };
        let ptr = map(fd, len).context("mapping the memfd")?;
        Ok(Self { dmabuf, _memfd: Some(memfd), ptr, len, origin: "udmabuf" })
    }

    pub fn fd(&self) -> RawFd {
        self.dmabuf.as_raw_fd()
    }

    pub fn as_mut_ptr(&self) -> *mut u8 {
        self.ptr
    }

    /// Where the memory comes from.
    pub fn origin(&self) -> &'static str {
        self.origin
    }

    fn sync(&self, flags: u64) -> io::Result<()> {
        let mut s = Sync { flags: flags | DMA_BUF_SYNC_RW };
        xioctl(self.fd(), DMA_BUF_IOCTL_SYNC, &mut s)
    }

    /// Starts CPU access (reads and writes).
    pub fn begin_cpu_access(&self) -> io::Result<()> {
        self.sync(DMA_BUF_SYNC_START)
    }

    /// Ends CPU access; devices see the writes afterwards.
    pub fn end_cpu_access(&self) -> io::Result<()> {
        self.sync(DMA_BUF_SYNC_END)
    }
}

impl Drop for DmaBuffer {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.ptr as *mut _, self.len) };
    }
}

/// Read-only CPU view of a DMA-BUF, with the access bracketed by
/// DMA_BUF_IOCTL_SYNC (ignored for other memory, such as a memfd).
pub struct ReadMapping {
    fd: RawFd,
    ptr: *const u8,
    len: usize,
}

impl ReadMapping {
    /// Maps the first `len` bytes of `fd`.
    pub fn new(fd: RawFd, len: usize) -> io::Result<Self> {
        let ptr = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_SHARED, fd, 0) };
        if ptr == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let m = Self { fd, ptr: ptr as *const u8, len };
        m.sync(DMA_BUF_SYNC_START);
        Ok(m)
    }

    fn sync(&self, flags: u64) {
        let mut s = Sync { flags: flags | DMA_BUF_SYNC_READ };
        if let Err(e) = xioctl(self.fd, DMA_BUF_IOCTL_SYNC, &mut s) {
            log::trace!("DMA_BUF_IOCTL_SYNC: {e}");
        }
    }

    pub fn bytes(&self) -> &[u8] {
        // SAFETY: the mapping covers len bytes while self lives.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl Drop for ReadMapping {
    fn drop(&mut self) {
        self.sync(DMA_BUF_SYNC_END);
        unsafe { libc::munmap(self.ptr as *mut _, self.len) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ioctl_numbers() {
        assert_eq!(DMA_HEAP_IOCTL_ALLOC, 0xc018_4800);
        assert_eq!(UDMABUF_CREATE, 0x4018_7542);
        assert_eq!(DMA_BUF_IOCTL_SYNC, 0x4008_6200);
    }
}
