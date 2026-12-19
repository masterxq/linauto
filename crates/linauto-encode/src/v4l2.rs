//! Stateful V4L2 memory-to-memory H.264 encoder (multi-planar API).
//!
//! Source frames go to the OUTPUT queue as NV12 (one plane, chroma after
//! luma) or NV12M (two planes), either copied into buffers of the encoder or
//! imported as DMA-BUFs; the CAPTURE queue returns the bitstream. One frame
//! is in flight at a time: the session paces the frames.

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::{Colorimetry, EncodedUnit, EncoderSettings, Matrix, Nv12Frame, VideoEncoder, nal_type, nal_units, split_parameter_sets};

pub(crate) const fn fourcc(s: &[u8; 4]) -> u32 {
    (s[0] as u32) | (s[1] as u32) << 8 | (s[2] as u32) << 16 | (s[3] as u32) << 24
}

pub const FMT_H264: u32 = fourcc(b"H264");
pub const FMT_NV12: u32 = fourcc(b"NV12");
pub const FMT_NV12M: u32 = fourcc(b"NM12");

pub(crate) const BUF_TYPE_CAPTURE_MPLANE: u32 = 9;
pub(crate) const BUF_TYPE_OUTPUT_MPLANE: u32 = 10;
pub(crate) const MEMORY_MMAP: u32 = 1;
pub(crate) const MEMORY_DMABUF: u32 = 4;
pub(crate) const CAP_VIDEO_M2M_MPLANE: u32 = 0x4000;
const CAP_VIDEO_CAPTURE_MPLANE: u32 = 0x1000;
const CAP_VIDEO_OUTPUT_MPLANE: u32 = 0x2000;

/// A multi-planar memory-to-memory device. Samsung's MFC driver (Exynos,
/// Google Tensor) reports both multi-planar queues instead of the M2M flag.
pub(crate) fn is_m2m_mplane(caps: u32) -> bool {
    caps & CAP_VIDEO_M2M_MPLANE != 0
        || caps & (CAP_VIDEO_CAPTURE_MPLANE | CAP_VIDEO_OUTPUT_MPLANE) == CAP_VIDEO_CAPTURE_MPLANE | CAP_VIDEO_OUTPUT_MPLANE
}
const CAP_DEVICE_CAPS: u32 = 0x8000_0000;
const BUF_FLAG_KEYFRAME: u32 = 0x8;
pub(crate) const BUF_FLAG_ERROR: u32 = 0x40;
pub(crate) const BUF_FLAG_TIMESTAMP_COPY: u32 = 0x4000;
pub(crate) const FIELD_NONE: u32 = 1;

pub(crate) const COLORSPACE_SMPTE170M: u32 = 1;
pub(crate) const COLORSPACE_REC709: u32 = 3;
pub(crate) const COLORSPACE_JPEG: u32 = 7;
pub(crate) const COLORSPACE_SRGB: u32 = 8;
pub(crate) const COLORSPACE_BT2020: u32 = 10;
pub(crate) const YCBCR_ENC_DEFAULT: u8 = 0;
pub(crate) const YCBCR_ENC_601: u8 = 1;
pub(crate) const YCBCR_ENC_709: u8 = 2;
pub(crate) const QUANTIZATION_FULL_RANGE: u8 = 1;
pub(crate) const QUANTIZATION_LIM_RANGE: u8 = 2;

const CID_CODEC_BASE: u32 = 0x0099_0900;
const CID_B_FRAMES: u32 = CID_CODEC_BASE + 202;
const CID_GOP_SIZE: u32 = CID_CODEC_BASE + 203;
const CID_BITRATE_MODE: u32 = CID_CODEC_BASE + 206;
const CID_BITRATE: u32 = CID_CODEC_BASE + 207;
const CID_FORCE_KEY_FRAME: u32 = CID_CODEC_BASE + 229;
const CID_H264_I_PERIOD: u32 = CID_CODEC_BASE + 358;
const CID_H264_LEVEL: u32 = CID_CODEC_BASE + 359;
const CID_H264_PROFILE: u32 = CID_CODEC_BASE + 363;
const CID_PREPEND_SPSPPS_TO_IDR: u32 = CID_CODEC_BASE + 644;
const BITRATE_MODE_CBR: i32 = 1;
const H264_PROFILE_BASELINE: i32 = 0;
const H264_PROFILE_CONSTRAINED_BASELINE: i32 = 1;

/// H.264 levels (Rec. ITU-T H.264 table A-1) as V4L2 menu value
/// (enum v4l2_mpeg_video_h264_level), name, MaxMBPS (macroblocks per
/// second), MaxFS (macroblocks per frame) and MaxBR (VCL, 1000 bit/s);
/// level 1b is left out.
const H264_LEVELS: [(i32, &str, u32, u32, u32); 15] = [
    (0, "1", 1485, 99, 64),
    (2, "1.1", 3000, 396, 192),
    (3, "1.2", 6000, 396, 384),
    (4, "1.3", 11880, 396, 768),
    (5, "2", 11880, 396, 2000),
    (6, "2.1", 19800, 792, 4000),
    (7, "2.2", 20250, 1620, 4000),
    (8, "3", 40500, 1620, 10000),
    (9, "3.1", 108000, 3600, 14000),
    (10, "3.2", 216000, 5120, 20000),
    (11, "4", 245760, 8192, 20000),
    (12, "4.1", 245760, 8192, 50000),
    (13, "4.2", 522240, 8704, 50000),
    (14, "5", 589824, 22080, 135000),
    (15, "5.1", 983040, 36864, 240000),
];

/// The lowest H.264 level that allows the picture size, rate and bit
/// rate. Encoders signal the level in the SPS and may limit their rate
/// control to it; decoders size their buffers by it.
fn h264_level(settings: &EncoderSettings) -> (i32, &'static str) {
    let (mbw, mbh) = (settings.width.div_ceil(16), settings.height.div_ceil(16));
    let fs = mbw * mbh;
    let mbps = fs * settings.fps.max(1);
    let fits = |&&(_, _, max_mbps, max_fs, max_br): &&(i32, &str, u32, u32, u32)| {
        // Frame width and height in macroblocks are limited to sqrt(8 * MaxFS).
        fs <= max_fs
            && mbw * mbw <= 8 * max_fs
            && mbh * mbh <= 8 * max_fs
            && mbps <= max_mbps
            && settings.bitrate as u64 <= max_br as u64 * 1000
    };
    let l = H264_LEVELS.iter().find(fits).unwrap_or(&H264_LEVELS[H264_LEVELS.len() - 1]);
    (l.0, l.1)
}

#[repr(C)]
pub(crate) struct Capability {
    pub(crate) driver: [u8; 16],
    pub(crate) card: [u8; 32],
    pub(crate) bus_info: [u8; 32],
    pub(crate) version: u32,
    pub(crate) capabilities: u32,
    pub(crate) device_caps: u32,
    pub(crate) reserved: [u32; 3],
}

#[repr(C)]
pub(crate) struct FmtDesc {
    pub(crate) index: u32,
    pub(crate) type_: u32,
    pub(crate) flags: u32,
    pub(crate) description: [u8; 32],
    pub(crate) pixelformat: u32,
    pub(crate) mbus_code: u32,
    pub(crate) reserved: [u32; 3],
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
pub(crate) struct PlanePixFormat {
    pub(crate) sizeimage: u32,
    pub(crate) bytesperline: u32,
    pub(crate) reserved: [u16; 6],
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
pub(crate) struct PixFormatMplane {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixelformat: u32,
    pub(crate) field: u32,
    pub(crate) colorspace: u32,
    pub(crate) plane_fmt: [PlanePixFormat; 8],
    pub(crate) num_planes: u8,
    pub(crate) flags: u8,
    pub(crate) ycbcr_enc: u8,
    pub(crate) quantization: u8,
    pub(crate) xfer_func: u8,
    pub(crate) reserved: [u8; 7],
}

#[repr(C)]
pub(crate) union FormatUnion {
    pub(crate) pix_mp: PixFormatMplane,
    pub(crate) raw: [u8; 200],
    pub(crate) _align: [u64; 25],
}

#[repr(C)]
pub(crate) struct Format {
    pub(crate) type_: u32,
    pub(crate) fmt: FormatUnion,
}

#[repr(C)]
pub(crate) struct RequestBuffers {
    pub(crate) count: u32,
    pub(crate) type_: u32,
    pub(crate) memory: u32,
    pub(crate) capabilities: u32,
    pub(crate) flags: u8,
    pub(crate) reserved: [u8; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Plane {
    pub(crate) bytesused: u32,
    pub(crate) length: u32,
    pub(crate) m: u64,
    pub(crate) data_offset: u32,
    pub(crate) reserved: [u32; 11],
}

#[repr(C)]
pub(crate) struct Timecode {
    pub(crate) type_: u32,
    pub(crate) flags: u32,
    pub(crate) frames: u8,
    pub(crate) seconds: u8,
    pub(crate) minutes: u8,
    pub(crate) hours: u8,
    pub(crate) userbits: [u8; 4],
}

#[repr(C)]
pub(crate) struct Buffer {
    pub(crate) index: u32,
    pub(crate) type_: u32,
    pub(crate) bytesused: u32,
    pub(crate) flags: u32,
    pub(crate) field: u32,
    pub(crate) timestamp: libc::timeval,
    pub(crate) timecode: Timecode,
    pub(crate) sequence: u32,
    pub(crate) memory: u32,
    pub(crate) m: u64,
    pub(crate) length: u32,
    pub(crate) reserved2: u32,
    pub(crate) request_fd: i32,
}

#[repr(C)]
struct Fract {
    numerator: u32,
    denominator: u32,
}

#[repr(C)]
struct OutputParm {
    capability: u32,
    outputmode: u32,
    timeperframe: Fract,
    extendedmode: u32,
    writebuffers: u32,
    reserved: [u32; 4],
}

#[repr(C)]
union ParmUnion {
    output: std::mem::ManuallyDrop<OutputParm>,
    raw: [u8; 200],
}

#[repr(C)]
struct StreamParm {
    type_: u32,
    parm: ParmUnion,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    left: i32,
    top: i32,
    width: u32,
    height: u32,
}

#[repr(C)]
struct Selection {
    type_: u32,
    target: u32,
    flags: u32,
    r: Rect,
    reserved: [u32; 9],
}

/// Selection target of the visible part of an encoder's source frames.
const SEL_TGT_CROP: u32 = 0;

#[repr(C)]
struct Control {
    id: u32,
    value: i32,
}

pub(crate) const fn ioc_type(dir: u64, ty: u8, nr: u64, size: usize) -> u64 {
    (dir << 30) | ((size as u64) << 16) | ((ty as u64) << 8) | nr
}
const fn ioc(dir: u64, nr: u64, size: usize) -> u64 {
    ioc_type(dir, b'V', nr, size)
}
pub(crate) const R: u64 = 2;
pub(crate) const W: u64 = 1;
#[repr(C)]
pub(crate) struct ExportBuffer {
    pub(crate) type_: u32,
    pub(crate) index: u32,
    pub(crate) plane: u32,
    pub(crate) flags: u32,
    pub(crate) fd: i32,
    pub(crate) reserved: [u32; 11],
}

pub(crate) const VIDIOC_QUERYCAP: u64 = ioc(R, 0, std::mem::size_of::<Capability>());
pub(crate) const VIDIOC_ENUM_FMT: u64 = ioc(R | W, 2, std::mem::size_of::<FmtDesc>());
pub(crate) const VIDIOC_S_FMT: u64 = ioc(R | W, 5, std::mem::size_of::<Format>());
pub(crate) const VIDIOC_REQBUFS: u64 = ioc(R | W, 8, std::mem::size_of::<RequestBuffers>());
pub(crate) const VIDIOC_QUERYBUF: u64 = ioc(R | W, 9, std::mem::size_of::<Buffer>());
pub(crate) const VIDIOC_QBUF: u64 = ioc(R | W, 15, std::mem::size_of::<Buffer>());
pub(crate) const VIDIOC_EXPBUF: u64 = ioc(R | W, 16, std::mem::size_of::<ExportBuffer>());
pub(crate) const VIDIOC_DQBUF: u64 = ioc(R | W, 17, std::mem::size_of::<Buffer>());
pub(crate) const VIDIOC_STREAMON: u64 = ioc(W, 18, 4);
pub(crate) const VIDIOC_STREAMOFF: u64 = ioc(W, 19, 4);
pub(crate) const VIDIOC_S_PARM: u64 = ioc(R | W, 22, std::mem::size_of::<StreamParm>());
pub(crate) const VIDIOC_S_CTRL: u64 = ioc(R | W, 28, std::mem::size_of::<Control>());
const VIDIOC_ENUM_FRAMESIZES: u64 = ioc(R | W, 74, std::mem::size_of::<FrameSizeEnum>());
const VIDIOC_S_SELECTION: u64 = ioc(R | W, 95, std::mem::size_of::<Selection>());

pub(crate) fn xioctl<T>(fd: RawFd, req: u64, arg: &mut T) -> io::Result<()> {
    loop {
        if unsafe { libc::ioctl(fd, req as _, arg as *mut T) } == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

pub(crate) fn zeroed<T>() -> T {
    unsafe { std::mem::zeroed() }
}

pub(crate) fn formats(fd: RawFd, type_: u32) -> Vec<u32> {
    let mut v = Vec::new();
    for index in 0..64 {
        let mut d: FmtDesc = zeroed();
        d.index = index;
        d.type_ = type_;
        if xioctl(fd, VIDIOC_ENUM_FMT, &mut d).is_err() {
            break;
        }
        v.push(d.pixelformat);
    }
    v
}

pub(crate) fn device_caps(fd: RawFd) -> Option<(String, u32)> {
    let mut c: Capability = zeroed();
    xioctl(fd, VIDIOC_QUERYCAP, &mut c).ok()?;
    let caps = if c.capabilities & CAP_DEVICE_CAPS != 0 { c.device_caps } else { c.capabilities };
    let end = c.card.iter().position(|&b| b == 0).unwrap_or(c.card.len());
    Some((String::from_utf8_lossy(&c.card[..end]).into_owned(), caps))
}

/// Multi-planar memory-to-memory devices whose OUTPUT and CAPTURE formats
/// pass `accept`, in node order.
pub(crate) fn find_m2m(accept: impl Fn(&[u32], &[u32]) -> bool) -> Vec<PathBuf> {
    let mut v = Vec::new();
    let Ok(rd) = std::fs::read_dir("/dev") else { return v };
    let mut nodes: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("video")))
        .collect();
    nodes.sort_by_key(|p| p.file_name().and_then(|n| n.to_str()?.strip_prefix("video")?.parse::<u32>().ok()));
    for p in nodes {
        let f = match File::options().read(true).write(true).open(&p) {
            Ok(f) => f,
            Err(e) => {
                // A device that is there but not for this user explains a
                // missing encoder or converter.
                if matches!(e.raw_os_error(), Some(libc::EACCES | libc::EPERM | libc::EBUSY)) {
                    log::info!("{} not looked at: {e}", p.display());
                }
                continue;
            }
        };
        let fd = f.as_raw_fd();
        let Some((_, caps)) = device_caps(fd) else { continue };
        if !is_m2m_mplane(caps) {
            continue;
        }
        if accept(&formats(fd, BUF_TYPE_OUTPUT_MPLANE), &formats(fd, BUF_TYPE_CAPTURE_MPLANE)) {
            v.push(p);
        }
    }
    v
}

/// Memory-to-memory devices that turn NV12 into `coded`.
pub fn find_devices(coded: u32) -> Vec<PathBuf> {
    find_m2m(|out, cap| cap.contains(&coded) && (out.contains(&FMT_NV12) || out.contains(&FMT_NV12M)))
}

#[repr(C)]
struct FrameSizeEnum {
    index: u32,
    pixel_format: u32,
    type_: u32,
    /// Discrete: width, height. Otherwise: min_width, max_width,
    /// step_width, min_height, max_height, step_height.
    sizes: [u32; 6],
    reserved: [u32; 2],
}

const FRMSIZE_TYPE_DISCRETE: u32 = 1;

/// The largest picture a V4L2 H.264 encoder says it takes: `device`, or
/// the first encoder found. `None`: no encoder, or it does not tell.
pub fn h264_size_limit(device: Option<&Path>) -> Option<(u32, u32)> {
    let path = match device {
        Some(p) => p.to_path_buf(),
        None => find_devices(FMT_H264).into_iter().next()?,
    };
    let file = open_device(&path).ok()?;
    let mut max: Option<(u32, u32)> = None;
    for index in 0..64 {
        let mut e: FrameSizeEnum = zeroed();
        e.index = index;
        e.pixel_format = FMT_H264;
        if xioctl(file.as_raw_fd(), VIDIOC_ENUM_FRAMESIZES, &mut e).is_err() {
            break;
        }
        let (w, h) = if e.type_ == FRMSIZE_TYPE_DISCRETE { (e.sizes[0], e.sizes[1]) } else { (e.sizes[1], e.sizes[4]) };
        if max.is_none_or(|m| w as u64 * h as u64 > m.0 as u64 * m.1 as u64) {
            max = Some((w, h));
        }
        if e.type_ != FRMSIZE_TYPE_DISCRETE {
            break;
        }
    }
    max.filter(|m| m.0 > 0 && m.1 > 0)
}

/// Opens a V4L2 device without blocking on DQBUF.
pub(crate) fn open_device(path: &Path) -> Result<File> {
    File::options()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))
}

pub(crate) fn poll(fd: RawFd, events: i16, timeout: Duration) -> io::Result<i16> {
    let mut p = libc::pollfd { fd, events, revents: 0 };
    let r = unsafe { libc::poll(&mut p, 1, timeout.as_millis() as i32) };
    if r < 0 {
        let e = io::Error::last_os_error();
        return if e.kind() == io::ErrorKind::Interrupted { Ok(0) } else { Err(e) };
    }
    Ok(if r > 0 { p.revents } else { 0 })
}

pub(crate) fn request(fd: RawFd, type_: u32, memory: u32, count: u32) -> io::Result<u32> {
    let mut r: RequestBuffers = zeroed();
    r.count = count;
    r.type_ = type_;
    r.memory = memory;
    xioctl(fd, VIDIOC_REQBUFS, &mut r)?;
    Ok(r.count)
}

pub(crate) fn stream(fd: RawFd, type_: u32, on: bool) -> io::Result<()> {
    let mut t = type_ as i32;
    xioctl(fd, if on { VIDIOC_STREAMON } else { VIDIOC_STREAMOFF }, &mut t)
}

/// Dequeues one buffer of a queue, if one is done: index, bytes used in
/// the first plane, flags.
pub(crate) fn dequeue_buffer(fd: RawFd, type_: u32, memory: u32, planes: usize) -> io::Result<Option<(usize, u32, u32)>> {
    let mut p = [zeroed::<Plane>(); 8];
    let mut b: Buffer = zeroed();
    b.type_ = type_;
    b.memory = memory;
    b.m = p.as_mut_ptr() as u64;
    b.length = planes as u32;
    match xioctl(fd, VIDIOC_DQBUF, &mut b) {
        Ok(()) => Ok(Some((b.index as usize, p[0].bytesused, b.flags))),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
        Err(e) => Err(e),
    }
}

/// Y'CbCr encoding a device reports for a format, with the defaults of
/// the V4L2 colorimetry rules filled in.
pub(crate) fn colorimetry_of(pix: &PixFormatMplane) -> Result<Colorimetry> {
    let matrix = match (pix.ycbcr_enc, pix.colorspace) {
        (YCBCR_ENC_601, _) => Matrix::Bt601,
        (YCBCR_ENC_709, _) => Matrix::Bt709,
        (YCBCR_ENC_DEFAULT, COLORSPACE_REC709) => Matrix::Bt709,
        (YCBCR_ENC_DEFAULT, COLORSPACE_BT2020) => bail!("BT.2020 Y'CbCr encoding is not supported"),
        (YCBCR_ENC_DEFAULT, _) => Matrix::Bt601,
        (other, _) => bail!("Y'CbCr encoding {other} is not supported"),
    };
    let full_range = match pix.quantization {
        QUANTIZATION_FULL_RANGE => true,
        QUANTIZATION_LIM_RANGE => false,
        _ => pix.colorspace == COLORSPACE_JPEG,
    };
    Ok(Colorimetry { matrix, full_range })
}

/// Sets the colorimetry fields of a Y'CbCr format.
pub(crate) fn set_colorimetry(pix: &mut PixFormatMplane, c: Colorimetry) {
    pix.colorspace = match c.matrix {
        Matrix::Bt601 => COLORSPACE_SMPTE170M,
        Matrix::Bt709 => COLORSPACE_REC709,
    };
    pix.ycbcr_enc = match c.matrix {
        Matrix::Bt601 => YCBCR_ENC_601,
        Matrix::Bt709 => YCBCR_ENC_709,
    };
    pix.quantization = if c.full_range { QUANTIZATION_FULL_RANGE } else { QUANTIZATION_LIM_RANGE };
    pix.xfer_func = 0;
}

pub(crate) struct Mapping {
    pub(crate) ptr: *mut u8,
    pub(crate) len: usize,
}

unsafe impl Send for Mapping {}

impl Mapping {
    pub(crate) fn new(fd: RawFd, offset: u64, len: usize) -> io::Result<Self> {
        let ptr = unsafe {
            libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, offset as libc::off_t)
        };
        if ptr == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Mapping { ptr: ptr as *mut u8, len })
    }

    fn slice(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.ptr as *mut _, self.len) };
    }
}

struct Queue {
    type_: u32,
    memory: u32,
    planes: usize,
    /// Mappings per buffer and plane (own buffers only).
    buffers: Vec<Vec<Mapping>>,
    /// DMA-BUFs per buffer and plane, when the own buffers come from a
    /// dma-heap (encoders that take no MMAP buffers, such as Samsung's MFC).
    fds: Vec<Vec<OwnedFd>>,
    queued: Vec<bool>,
}

const DMA_HEAP_IOCTL_ALLOC: libc::c_ulong = 0xC018_4800;
const DMA_BUF_IOCTL_SYNC: libc::c_ulong = 0x4008_6200;
const SYNC_READ: u64 = 1;
const SYNC_WRITE: u64 = 2;
const SYNC_END: u64 = 4;
/// Heaps tried in order; "video_system" is the one of the video chips on
/// Google Tensor.
const HEAPS: [&str; 2] = ["video_system", "system"];

#[repr(C)]
struct HeapAlloc {
    len: u64,
    fd: u32,
    fd_flags: u32,
    heap_flags: u64,
}

fn heap_alloc(len: usize) -> io::Result<OwnedFd> {
    let mut last = io::Error::from(io::ErrorKind::NotFound);
    for h in HEAPS {
        let heap = match File::open(format!("/dev/dma_heap/{h}")) {
            Ok(f) => f,
            Err(e) => {
                last = e;
                continue;
            }
        };
        let mut a = HeapAlloc { len: len as u64, fd: 0, fd_flags: (libc::O_RDWR | libc::O_CLOEXEC) as u32, heap_flags: 0 };
        if unsafe { libc::ioctl(heap.as_raw_fd(), DMA_HEAP_IOCTL_ALLOC as _, &mut a) } < 0 {
            last = io::Error::last_os_error();
            continue;
        }
        return Ok(unsafe { OwnedFd::from_raw_fd(a.fd as RawFd) });
    }
    Err(last)
}

/// Brackets CPU access to a DMA-BUF of a cached heap.
fn dmabuf_sync(fd: RawFd, flags: u64) {
    let f = flags;
    unsafe { libc::ioctl(fd, DMA_BUF_IOCTL_SYNC as _, &f) };
}

/// Buffers of our own for a queue that takes only DMA-BUFs: from a dma-heap,
/// mapped for the CPU. `sizes` per plane.
fn heap_queue(fd: RawFd, type_: u32, sizes: &[usize], count: u32) -> Result<Queue> {
    let n = request(fd, type_, MEMORY_DMABUF, count).context("VIDIOC_REQBUFS (DMA-BUF)")?;
    anyhow::ensure!(n > 0, "no buffers");
    let (mut buffers, mut fds) = (Vec::new(), Vec::new());
    for _ in 0..n {
        let (mut maps, mut owned) = (Vec::new(), Vec::new());
        for &len in sizes {
            let b = heap_alloc(len).context("allocating from a dma-heap")?;
            maps.push(Mapping::new(b.as_raw_fd(), 0, len).context("mapping a dma-heap buffer")?);
            owned.push(b);
        }
        buffers.push(maps);
        fds.push(owned);
    }
    Ok(Queue { type_, memory: MEMORY_DMABUF, planes: sizes.len(), queued: vec![false; buffers.len()], buffers, fds })
}

impl Queue {
    fn dequeue(&mut self, fd: RawFd) -> io::Result<Option<(usize, u32, u32)>> {
        let d = dequeue_buffer(fd, self.type_, self.memory, self.planes)?;
        if let Some((index, _, _)) = d {
            self.queued[index] = false;
        }
        Ok(d)
    }
}

fn map_queue(fd: RawFd, type_: u32, planes: usize, count: u32) -> Result<Queue> {
    let n = request(fd, type_, MEMORY_MMAP, count).context("VIDIOC_REQBUFS")?;
    anyhow::ensure!(n > 0, "no buffers");
    let mut buffers = Vec::new();
    for index in 0..n {
        let mut p = [zeroed::<Plane>(); 8];
        let mut b: Buffer = zeroed();
        b.index = index;
        b.type_ = type_;
        b.memory = MEMORY_MMAP;
        b.m = p.as_mut_ptr() as u64;
        b.length = planes as u32;
        xioctl(fd, VIDIOC_QUERYBUF, &mut b).context("VIDIOC_QUERYBUF")?;
        let mut maps = Vec::new();
        for pl in p.iter().take(planes) {
            maps.push(Mapping::new(fd, pl.m, pl.length as usize).context("mapping a buffer")?);
        }
        buffers.push(maps);
    }
    Ok(Queue { type_, memory: MEMORY_MMAP, planes, queued: vec![false; buffers.len()], buffers, fds: Vec::new() })
}

/// Where the encoder reads its source frames from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceMemory {
    /// Buffers of the encoder, filled by copying.
    Mmap,
    /// DMA-BUFs imported per frame; `buffers` distinct buffers in rotation.
    Dmabuf { buffers: u32 },
}

/// Layout of the source frames the encoder reads.
#[derive(Debug, Clone, Copy)]
pub struct SourceLayout {
    /// Visible picture: the encoded size.
    pub width: u32,
    pub height: u32,
    /// `FMT_NV12` (chroma after luma in one plane) or `FMT_NV12M`.
    pub fourcc: u32,
    pub planes: usize,
    /// Line pitch of the luma and chroma plane.
    pub pitch: [usize; 2],
    /// Bytes of each plane (one-plane NV12: the whole frame).
    pub sizes: [usize; 2],
    /// Offset of the chroma plane in a one-plane NV12 frame: the luma
    /// plane has the lines of the format height, which encoders may round
    /// up from the visible height.
    pub chroma_offset: usize,
}

pub struct V4l2Encoder {
    file: File,
    card: String,
    coded: u32,
    width: u32,
    height: u32,
    layout: SourceLayout,
    colorimetry: Colorimetry,
    output: Queue,
    capture: Queue,
    frame: u64,
    /// Picture period in microseconds.
    period_us: u64,
    last_config: Vec<u8>,
    pending_config: Vec<u8>,
    /// Pictures in a row with the error flag, and when they were last
    /// reported.
    failed: u32,
    failed_reported: Option<std::time::Instant>,
}

/// Pictures in a row with the error flag after which encoding fails with
/// [`crate::EncoderFailing`] (three seconds at 30 pictures per second).
const FAILED_PICTURES_LIMIT: u32 = 90;

/// Colorimetry requested from encoders: what the stream signals in its VUI.
const REQUESTED_COLORIMETRY: Colorimetry = Colorimetry::BT601_LIMITED;

impl V4l2Encoder {
    /// Opens `device` (or the first suitable one) for `coded` output with
    /// source frames copied into its own buffers.
    pub fn new(device: Option<&Path>, settings: &EncoderSettings, coded: u32) -> Result<Self> {
        Self::open(device, settings, coded, SourceMemory::Mmap)
    }

    /// Opens `device` (or the first suitable one) for `coded` output.
    pub fn open(device: Option<&Path>, settings: &EncoderSettings, coded: u32, memory: SourceMemory) -> Result<Self> {
        let path = match device {
            Some(p) => p.to_path_buf(),
            None => find_devices(coded).into_iter().next().context("no V4L2 encoder found")?,
        };
        let file = open_device(&path)?;
        let fd = file.as_raw_fd();
        let (card, caps) = device_caps(fd).context("VIDIOC_QUERYCAP")?;
        anyhow::ensure!(is_m2m_mplane(caps), "{} is no multi-planar memory-to-memory device", path.display());

        // Coded format first: it limits the source size. Samsung's MFC
        // refuses it until the source format is set, and takes the size of
        // the bitstream buffers from the request; so then the other way,
        // with a size. Returns the buffer size the driver names.
        let set_coded = |size: u32| -> Result<u32> {
            let mut f: Format = zeroed();
            f.type_ = BUF_TYPE_CAPTURE_MPLANE;
            {
                f.fmt.pix_mp.width = settings.width;
                f.fmt.pix_mp.height = settings.height;
                f.fmt.pix_mp.pixelformat = coded;
                f.fmt.pix_mp.field = FIELD_NONE;
                f.fmt.pix_mp.num_planes = 1;
                unsafe { f.fmt.pix_mp.plane_fmt[0].sizeimage = size };
            }
            xioctl(fd, VIDIOC_S_FMT, &mut f).context("setting the coded format")?;
            anyhow::ensure!(unsafe { f.fmt.pix_mp.pixelformat } == coded, "coded format refused");
            Ok(unsafe { f.fmt.pix_mp.plane_fmt[0].sizeimage })
        };
        let coded_first = set_coded(0);

        // Imported frames come from a converter that writes NV12M without
        // a copy; the encoder's own buffers are filled best in one plane.
        let source_formats = formats(fd, BUF_TYPE_OUTPUT_MPLANE);
        let preferred = match memory {
            SourceMemory::Mmap => [FMT_NV12, FMT_NV12M],
            SourceMemory::Dmabuf { .. } => [FMT_NV12M, FMT_NV12],
        };
        let src = *preferred.iter().find(|f| source_formats.contains(f)).context("encoder takes no NV12 source")?;
        let mut f: Format = zeroed();
        f.type_ = BUF_TYPE_OUTPUT_MPLANE;
        // SAFETY: pix_mp is the active member for multi-planar types.
        unsafe {
            f.fmt.pix_mp.width = settings.width;
            f.fmt.pix_mp.height = settings.height;
            f.fmt.pix_mp.pixelformat = src;
            f.fmt.pix_mp.field = FIELD_NONE;
            f.fmt.pix_mp.num_planes = if src == FMT_NV12 { 1 } else { 2 };
            set_colorimetry(&mut f.fmt.pix_mp, REQUESTED_COLORIMETRY);
        }
        xioctl(fd, VIDIOC_S_FMT, &mut f).context("setting the source format")?;
        let bitstream_size = (settings.width * settings.height).max(1 << 20);
        let bitstream_size = match coded_first {
            Ok(size) => size,
            Err(e) => {
                log::info!("{card}: {e:#}; set again after the source format");
                set_coded(bitstream_size)?
            }
        }
        .max(bitstream_size) as usize;
        let pm = unsafe { f.fmt.pix_mp };
        let (fw, fh, ffmt, np) = (pm.width, pm.height, pm.pixelformat, pm.num_planes as usize);
        anyhow::ensure!(ffmt == src, "source format refused");
        anyhow::ensure!(
            fw >= settings.width && fh >= settings.height,
            "encoder takes {fw}x{fh}, not {}x{}",
            settings.width,
            settings.height
        );
        let colorimetry = colorimetry_of(&pm)?;
        let mut pf = pm.plane_fmt;
        // Samsung's MFC leaves pitch and size at 0: tightly packed planes.
        if pf[0].bytesperline == 0 {
            let (w, h) = (fw, fh);
            log::info!("{card}: no plane layout given, using {w} bytes per line");
            pf[0].bytesperline = w;
            pf[1].bytesperline = w;
            // It reads up to 256 bytes past the picture in each plane.
            if np == 1 {
                pf[0].sizeimage = w * h * 3 / 2 + 4096;
            } else {
                pf[0].sizeimage = w * h + 4096;
                pf[1].sizeimage = w * h / 2 + 4096;
            }
        }
        let (bpl0, size0) = (pf[0].bytesperline as usize, pf[0].sizeimage as usize);
        let (pitch, chroma_offset, sizes) = if np == 1 {
            ([bpl0, bpl0], bpl0 * fh as usize, [size0, 0])
        } else {
            ([bpl0, pf[1].bytesperline as usize], 0, [size0, pf[1].sizeimage as usize])
        };
        anyhow::ensure!(pitch[0] >= settings.width as usize, "line pitch {} too small", pitch[0]);
        // Encoders may round the source format up to their alignment (venus:
        // width to 128, height to 32 pixels) and encode the whole format
        // unless the visible part is cropped.
        if (fw, fh) != (settings.width, settings.height) {
            let mut s: Selection = zeroed();
            s.type_ = BUF_TYPE_OUTPUT_MPLANE;
            s.target = SEL_TGT_CROP;
            s.r = Rect { left: 0, top: 0, width: settings.width, height: settings.height };
            xioctl(fd, VIDIOC_S_SELECTION, &mut s)
                .with_context(|| format!("cropping the {fw}x{fh} source to {}x{}", settings.width, settings.height))?;
            let r = s.r;
            anyhow::ensure!(
                (r.left, r.top, r.width, r.height) == (0, 0, settings.width, settings.height),
                "encoder crops to {}x{}+{}+{}, not {}x{}",
                r.width,
                r.height,
                r.left,
                r.top,
                settings.width,
                settings.height
            );
        }
        let layout =
            SourceLayout { width: settings.width, height: settings.height, fourcc: src, planes: np, pitch, sizes, chroma_offset };

        let mut p: StreamParm = zeroed();
        p.type_ = BUF_TYPE_OUTPUT_MPLANE;
        unsafe {
            (*p.parm.output).timeperframe = Fract { numerator: 1, denominator: settings.fps.max(1) };
        }
        if let Err(e) = xioctl(fd, VIDIOC_S_PARM, &mut p) {
            log::debug!("frame rate not set: {e}");
        }

        let ctrl = |id: u32, value: i32, what: &str| {
            let mut c = Control { id, value };
            let r = xioctl(fd, VIDIOC_S_CTRL, &mut c);
            if let Err(e) = &r {
                log::debug!("{what} = {value}: {e}");
            }
            r.is_ok()
        };
        if coded == FMT_H264
            && !ctrl(CID_H264_PROFILE, H264_PROFILE_CONSTRAINED_BASELINE, "profile")
            && !ctrl(CID_H264_PROFILE, H264_PROFILE_BASELINE, "profile")
        {
            log::warn!("{card}: baseline profile not selectable");
        }
        if coded == FMT_H264 {
            let (level, name) = h264_level(settings);
            if !ctrl(CID_H264_LEVEL, level, "level") {
                log::warn!("{card}: H.264 level {name} not selectable");
            }
        }
        ctrl(CID_B_FRAMES, 0, "B frames");
        ctrl(CID_BITRATE_MODE, BITRATE_MODE_CBR, "bitrate mode");
        ctrl(CID_BITRATE, settings.bitrate as i32, "bitrate");
        let gop = (settings.fps * 10) as i32;
        ctrl(CID_GOP_SIZE, gop, "GOP size");
        ctrl(CID_H264_I_PERIOD, gop, "I period");
        ctrl(CID_PREPEND_SPSPPS_TO_IDR, 1, "parameter sets before IDR");

        let output = match memory {
            SourceMemory::Mmap => match map_queue(fd, BUF_TYPE_OUTPUT_MPLANE, np, 2) {
                Ok(q) => q,
                Err(e) => {
                    log::info!("{card}: {e:#}; source buffers from a dma-heap");
                    heap_queue(fd, BUF_TYPE_OUTPUT_MPLANE, &sizes[..np], 2)?
                }
            },
            SourceMemory::Dmabuf { buffers } => {
                let n = request(fd, BUF_TYPE_OUTPUT_MPLANE, MEMORY_DMABUF, buffers).context("VIDIOC_REQBUFS (DMA-BUF)")?;
                anyhow::ensure!(n >= buffers, "encoder takes {n} source buffers, not {buffers}");
                Queue { type_: BUF_TYPE_OUTPUT_MPLANE, memory: MEMORY_DMABUF, planes: np, buffers: Vec::new(), fds: Vec::new(), queued: vec![false; n as usize] }
            }
        };
        let capture = match map_queue(fd, BUF_TYPE_CAPTURE_MPLANE, 1, 4) {
            Ok(q) => q,
            Err(e) => {
                log::info!("{card}: {e:#}; bitstream buffers from a dma-heap");
                heap_queue(fd, BUF_TYPE_CAPTURE_MPLANE, &[bitstream_size], 4)?
            }
        };
        let mut e = V4l2Encoder {
            file,
            card,
            coded,
            width: settings.width,
            height: settings.height,
            layout,
            colorimetry,
            output,
            capture,
            frame: 0,
            period_us: 1_000_000 / settings.fps.max(1) as u64,
            last_config: Vec::new(),
            pending_config: Vec::new(),
            failed: 0,
            failed_reported: None,
        };
        for i in 0..e.capture.buffers.len() {
            e.queue_capture(i)?;
        }
        for t in [BUF_TYPE_OUTPUT_MPLANE, BUF_TYPE_CAPTURE_MPLANE] {
            stream(fd, t, true).context("VIDIOC_STREAMON")?;
        }
        log::info!(
            "V4L2 encoder {} ({}): {}x{} of {}x{} source {} pitch {} from {}, {}",
            e.card,
            path.display(),
            settings.width,
            settings.height,
            fw,
            fh,
            if np == 1 { "NV12" } else { "NV12M" },
            pitch[0],
            if memory == SourceMemory::Mmap { "own buffers" } else { "imported DMA-BUFs" },
            colorimetry
        );
        Ok(e)
    }

    fn fd(&self) -> RawFd {
        self.file.as_raw_fd()
    }

    pub fn card(&self) -> &str {
        &self.card
    }

    /// Layout of the source frames.
    pub fn source_layout(&self) -> SourceLayout {
        self.layout
    }

    fn queue_capture(&mut self, index: usize) -> Result<()> {
        let mut p = [zeroed::<Plane>(); 1];
        p[0].length = self.capture.buffers[index][0].len as u32;
        if let Some(f) = self.capture.fds.get(index) {
            p[0].m = f[0].as_raw_fd() as u32 as u64;
        }
        let mut b: Buffer = zeroed();
        b.index = index as u32;
        b.type_ = BUF_TYPE_CAPTURE_MPLANE;
        b.memory = self.capture.memory;
        b.m = p.as_mut_ptr() as u64;
        b.length = 1;
        xioctl(self.fd(), VIDIOC_QBUF, &mut b).context("queueing a bitstream buffer")?;
        self.capture.queued[index] = true;
        Ok(())
    }

    fn wait(&self, timeout: Duration) -> io::Result<bool> {
        Ok(poll(self.fd(), libc::POLLIN, timeout)? != 0)
    }

    /// Takes back the source buffers the encoder has finished with.
    pub fn reclaim(&mut self) -> Result<()> {
        let fd = self.fd();
        while self.output.dequeue(fd)?.is_some() {}
        Ok(())
    }

    /// Whether source buffer `index` is still with the encoder.
    pub fn source_busy(&self, index: usize) -> bool {
        self.output.queued.get(index).copied().unwrap_or(true)
    }

    fn fill(&mut self, index: usize, f: &Nv12Frame<'_>) {
        let (w, h) = (self.width as usize, self.height as usize);
        let [p0, p1] = self.layout.pitch;
        let off = self.layout.chroma_offset;
        let fds: Vec<RawFd> = self.output.fds.get(index).map(|v| v.iter().map(|f| f.as_raw_fd()).collect()).unwrap_or_default();
        for &d in &fds {
            dmabuf_sync(d, SYNC_WRITE);
        }
        let maps = &mut self.output.buffers[index];
        {
            let y = maps[0].slice();
            for row in 0..h {
                y[row * p0..row * p0 + w].copy_from_slice(&f.y[row * f.y_stride..row * f.y_stride + w]);
            }
        }
        let uv = if maps.len() == 1 { &mut maps[0].slice()[off..] } else { maps[1].slice() };
        for row in 0..h / 2 {
            uv[row * p1..row * p1 + w].copy_from_slice(&f.uv[row * f.uv_stride..row * f.uv_stride + w]);
        }
        for &d in &fds {
            dmabuf_sync(d, SYNC_WRITE | SYNC_END);
        }
    }

    fn force_keyframe(&self) {
        let mut c = Control { id: CID_FORCE_KEY_FRAME, value: 0 };
        if let Err(e) = xioctl(self.fd(), VIDIOC_S_CTRL, &mut c) {
            log::debug!("forcing a keyframe: {e}");
        }
    }

    /// Queues source buffer `index`; `planes` holds per plane the DMA-BUF
    /// (none for own buffers) and the buffer length.
    fn queue_source(&mut self, index: usize, planes: &[(Option<RawFd>, u32)]) -> Result<()> {
        let mut p = [zeroed::<Plane>(); 2];
        for (k, pl) in p.iter_mut().enumerate().take(self.output.planes) {
            pl.bytesused = self.layout.sizes[k] as u32;
            pl.length = planes[k].1;
            if let Some(fd) = planes[k].0 {
                pl.m = fd as u32 as u64;
            } else if let Some(f) = self.output.fds.get(index) {
                pl.m = f[k].as_raw_fd() as u32 as u64;
            }
        }
        let mut b: Buffer = zeroed();
        b.index = index as u32;
        b.type_ = BUF_TYPE_OUTPUT_MPLANE;
        b.memory = self.output.memory;
        b.m = p.as_mut_ptr() as u64;
        b.length = self.output.planes as u32;
        b.flags = BUF_FLAG_TIMESTAMP_COPY;
        b.field = FIELD_NONE;
        // One picture period apart: some encoders (Samsung's MFC) derive
        // the picture rate of their rate control from the timestamps, and
        // pictures come only when something changed.
        let t = self.frame * self.period_us;
        b.timestamp = libc::timeval { tv_sec: (t / 1_000_000) as _, tv_usec: (t % 1_000_000) as _ };
        self.frame += 1;
        xioctl(self.fd(), VIDIOC_QBUF, &mut b).context("queueing a source buffer")?;
        self.output.queued[index] = true;
        Ok(())
    }

    /// Encodes the frame in the DMA-BUFs `planes` (descriptor and length
    /// per plane, laid out as [`Self::source_layout`]). `index` names the
    /// buffer: the same buffers must come with the same index.
    pub fn encode_dmabuf(&mut self, index: usize, planes: &[(RawFd, u32)], force_keyframe: bool) -> Result<Option<EncodedUnit>> {
        anyhow::ensure!(self.output.buffers.is_empty(), "encoder reads its own buffers");
        anyhow::ensure!(planes.len() == self.output.planes, "{} planes, encoder takes {}", planes.len(), self.output.planes);
        self.reclaim()?;
        if self.source_busy(index) {
            log::warn!("encoder busy, frame dropped");
            return Ok(None);
        }
        if force_keyframe {
            self.force_keyframe();
        }
        let planes: Vec<(Option<RawFd>, u32)> = planes.iter().map(|&(fd, len)| (Some(fd), len)).collect();
        self.queue_source(index, &planes)?;
        self.collect()
    }

    /// Waits for the bitstream of the queued frame.
    fn collect(&mut self) -> Result<Option<EncodedUnit>> {
        let fd = self.fd();
        // A capture buffer with only parameter sets may come first (header
        // mode "separate"); the picture follows in the next one.
        for _ in 0..3 {
            let got = loop {
                if let Some(d) = self.capture.dequeue(fd)? {
                    break Some(d);
                }
                if !self.wait(Duration::from_secs(1))? {
                    break None;
                }
            };
            let Some((ci, used, flags)) = got else {
                bail!("{}: no bitstream within 1 s", self.card);
            };
            let cfd = self.capture.fds.get(ci).map(|f| f[0].as_raw_fd());
            if let Some(d) = cfd {
                dmabuf_sync(d, SYNC_READ);
            }
            let data = self.capture.buffers[ci][0].slice()[..used as usize].to_vec();
            if let Some(d) = cfd {
                dmabuf_sync(d, SYNC_READ | SYNC_END);
            }
            self.queue_capture(ci)?;
            if flags & BUF_FLAG_ERROR != 0 {
                self.failed += 1;
                if self.failed_reported.is_none_or(|t| t.elapsed() >= Duration::from_secs(5)) {
                    log::warn!("{}: frame with error flag ({} in a row)", self.card, self.failed);
                    self.failed_reported = Some(std::time::Instant::now());
                }
                if self.failed >= FAILED_PICTURES_LIMIT {
                    return Err(crate::EncoderFailing { card: self.card.clone(), pictures: self.failed }.into());
                }
                return Ok(None);
            }
            if self.failed > 0 {
                log::info!("{}: encoding again after {} frames with error flag", self.card, self.failed);
                self.failed = 0;
                self.failed_reported = None;
            }
            if self.coded != FMT_H264 {
                return Ok(Some(EncodedUnit { config: None, data, keyframe: flags & BUF_FLAG_KEYFRAME != 0 }));
            }
            let (config, rest) = split_parameter_sets(&data);
            if !config.is_empty() {
                self.pending_config = config;
            }
            let vcl = nal_units(&rest).iter().any(|n| matches!(nal_type(n), Some(1) | Some(5)));
            if !vcl {
                continue;
            }
            let keyframe = flags & BUF_FLAG_KEYFRAME != 0 || nal_units(&rest).iter().any(|n| nal_type(n) == Some(5));
            let config = if !self.pending_config.is_empty() && self.pending_config != self.last_config {
                self.last_config = std::mem::take(&mut self.pending_config);
                Some(self.last_config.clone())
            } else {
                self.pending_config.clear();
                None
            };
            return Ok(Some(EncodedUnit { config, data: rest, keyframe }));
        }
        bail!("{}: no picture in the bitstream", self.card)
    }
}

impl VideoEncoder for V4l2Encoder {
    fn name(&self) -> &'static str {
        "v4l2"
    }

    fn colorimetry(&self) -> Colorimetry {
        self.colorimetry
    }

    fn encode(&mut self, f: &Nv12Frame<'_>, force_keyframe: bool) -> Result<Option<EncodedUnit>> {
        anyhow::ensure!(f.width == self.width && f.height == self.height, "frame size changed");
        anyhow::ensure!(!self.output.buffers.is_empty(), "encoder imports its source frames");
        self.reclaim()?;
        let Some(index) = self.output.queued.iter().position(|q| !q) else {
            log::warn!("encoder busy, frame dropped");
            return Ok(None);
        };
        if force_keyframe {
            self.force_keyframe();
        }
        self.fill(index, f);
        let planes: Vec<(Option<RawFd>, u32)> = self.output.buffers[index].iter().map(|m| (None, m.len as u32)).collect();
        self.queue_source(index, &planes)?;
        self.collect()
    }
}

impl Drop for V4l2Encoder {
    fn drop(&mut self) {
        for t in [BUF_TYPE_OUTPUT_MPLANE, BUF_TYPE_CAPTURE_MPLANE] {
            let _ = stream(self.fd(), t, false);
        }
        self.output.buffers.clear();
        self.capture.buffers.clear();
        let _ = request(self.fd(), BUF_TYPE_OUTPUT_MPLANE, self.output.memory, 0);
        let _ = request(self.fd(), BUF_TYPE_CAPTURE_MPLANE, self.capture.memory, 0);
        self.output.fds.clear();
        self.capture.fds.clear();
    }
}
use std::os::unix::fs::OpenOptionsExt;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn struct_layout() {
        assert_eq!(std::mem::size_of::<Capability>(), 104);
        assert_eq!(std::mem::size_of::<FmtDesc>(), 64);
        assert_eq!(std::mem::size_of::<Format>(), 208);
        assert_eq!(std::mem::size_of::<PixFormatMplane>(), 192);
        assert_eq!(std::mem::size_of::<RequestBuffers>(), 20);
        assert_eq!(std::mem::size_of::<Buffer>(), 88);
        assert_eq!(std::mem::offset_of!(Buffer, m), 64);
        assert_eq!(std::mem::offset_of!(Buffer, length), 72);
        assert_eq!(std::mem::size_of::<Plane>(), 64);
        assert_eq!(std::mem::offset_of!(Plane, data_offset), 16);
        assert_eq!(std::mem::size_of::<StreamParm>(), 204);
        assert_eq!(std::mem::size_of::<Selection>(), 64);
        assert_eq!(VIDIOC_S_SELECTION, 0xc040_565f);
        assert_eq!(VIDIOC_ENUM_FRAMESIZES, 0xc02c_564a);
        assert_eq!(std::mem::offset_of!(Format, fmt), 8);
        assert_eq!(VIDIOC_QBUF, 0xc058_560f);
    }

    #[test]
    fn levels() {
        let level = |width, height, fps, bitrate| h264_level(&EncoderSettings { width, height, fps, bitrate }).1;
        assert_eq!(level(800, 480, 30, 800 * 480 * 30 / 8), "3.1");
        assert_eq!(level(1280, 720, 30, 1280 * 720 * 30 / 8), "3.1");
        assert_eq!(level(1920, 1080, 30, 1920 * 1080 * 30 / 8), "4");
        assert_eq!(level(1920, 1080, 60, 4_000_000), "4.2");
        assert_eq!(level(176, 144, 15, 64_000), "1");
        assert_eq!(level(800, 480, 30, 30_000_000), "4.1");
    }

    /// Runs against a real device: LINAUTO_V4L2_DEVICE=/dev/videoN and
    /// LINAUTO_V4L2_FOURCC (default H264), e.g. the vicodec test driver
    /// (multiplanar=1) with FWHT.
    #[test]
    fn encode_on_device() {
        let Ok(dev) = std::env::var("LINAUTO_V4L2_DEVICE") else { return };
        let four = std::env::var("LINAUTO_V4L2_FOURCC").unwrap_or_else(|_| "H264".into());
        let b = four.as_bytes();
        let coded = fourcc(&[b[0], b[1], b[2], b[3]]);
        let s = EncoderSettings { width: 800, height: 480, fps: 30, bitrate: 4_000_000 };
        let mut e = V4l2Encoder::new(Some(Path::new(&dev)), &s, coded).unwrap();
        let mut y = vec![16u8; 800 * 480];
        let uv = vec![128u8; 800 * 240];
        let mut units = 0;
        let mut bytes = 0;
        let mut keys = 0;
        for i in 0..60 {
            for (k, p) in y.iter_mut().enumerate() {
                *p = ((k + i * 7) % 220 + 16) as u8;
            }
            let f = Nv12Frame { width: 800, height: 480, y: &y, y_stride: 800, uv: &uv, uv_stride: 800 };
            if let Some(u) = e.encode(&f, i == 30).unwrap() {
                units += 1;
                bytes += u.data.len();
                keys += u.keyframe as u32;
            }
        }
        eprintln!("{units} units, {bytes} bytes, {keys} keyframes");
        assert_eq!(units, 60);
        assert!(bytes > 0);
    }
}
