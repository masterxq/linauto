//! Stateful V4L2 memory-to-memory H.264 encoder (multi-planar API).
//!
//! Source frames go to the OUTPUT queue as NV12 (one plane, chroma after
//! luma) or NV12M (two planes); the CAPTURE queue returns the bitstream.
//! One frame is in flight at a time: the session paces the frames.

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::{EncodedUnit, EncoderSettings, Nv12Frame, VideoEncoder, nal_type, nal_units, split_parameter_sets};

const fn fourcc(s: &[u8; 4]) -> u32 {
    (s[0] as u32) | (s[1] as u32) << 8 | (s[2] as u32) << 16 | (s[3] as u32) << 24
}

pub const FMT_H264: u32 = fourcc(b"H264");
const FMT_NV12: u32 = fourcc(b"NV12");
const FMT_NV12M: u32 = fourcc(b"NM12");

const BUF_TYPE_CAPTURE_MPLANE: u32 = 9;
const BUF_TYPE_OUTPUT_MPLANE: u32 = 10;
const MEMORY_MMAP: u32 = 1;
const CAP_VIDEO_M2M_MPLANE: u32 = 0x4000;
const CAP_DEVICE_CAPS: u32 = 0x8000_0000;
const BUF_FLAG_KEYFRAME: u32 = 0x8;
const BUF_FLAG_ERROR: u32 = 0x40;
const BUF_FLAG_TIMESTAMP_COPY: u32 = 0x4000;
const FIELD_NONE: u32 = 1;

const CID_CODEC_BASE: u32 = 0x0099_0900;
const CID_B_FRAMES: u32 = CID_CODEC_BASE + 202;
const CID_GOP_SIZE: u32 = CID_CODEC_BASE + 203;
const CID_BITRATE_MODE: u32 = CID_CODEC_BASE + 206;
const CID_BITRATE: u32 = CID_CODEC_BASE + 207;
const CID_FORCE_KEY_FRAME: u32 = CID_CODEC_BASE + 229;
const CID_H264_I_PERIOD: u32 = CID_CODEC_BASE + 358;
const CID_H264_PROFILE: u32 = CID_CODEC_BASE + 363;
const CID_PREPEND_SPSPPS_TO_IDR: u32 = CID_CODEC_BASE + 644;
const BITRATE_MODE_CBR: i32 = 1;
const H264_PROFILE_BASELINE: i32 = 0;
const H264_PROFILE_CONSTRAINED_BASELINE: i32 = 1;

#[repr(C)]
struct Capability {
    driver: [u8; 16],
    card: [u8; 32],
    bus_info: [u8; 32],
    version: u32,
    capabilities: u32,
    device_caps: u32,
    reserved: [u32; 3],
}

#[repr(C)]
struct FmtDesc {
    index: u32,
    type_: u32,
    flags: u32,
    description: [u8; 32],
    pixelformat: u32,
    mbus_code: u32,
    reserved: [u32; 3],
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct PlanePixFormat {
    sizeimage: u32,
    bytesperline: u32,
    reserved: [u16; 6],
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct PixFormatMplane {
    width: u32,
    height: u32,
    pixelformat: u32,
    field: u32,
    colorspace: u32,
    plane_fmt: [PlanePixFormat; 8],
    num_planes: u8,
    flags: u8,
    ycbcr_enc: u8,
    quantization: u8,
    xfer_func: u8,
    reserved: [u8; 7],
}

#[repr(C)]
union FormatUnion {
    pix_mp: PixFormatMplane,
    raw: [u8; 200],
    _align: [u64; 25],
}

#[repr(C)]
struct Format {
    type_: u32,
    fmt: FormatUnion,
}

#[repr(C)]
struct RequestBuffers {
    count: u32,
    type_: u32,
    memory: u32,
    capabilities: u32,
    flags: u8,
    reserved: [u8; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Plane {
    bytesused: u32,
    length: u32,
    m: u64,
    data_offset: u32,
    reserved: [u32; 11],
}

#[repr(C)]
struct Timecode {
    type_: u32,
    flags: u32,
    frames: u8,
    seconds: u8,
    minutes: u8,
    hours: u8,
    userbits: [u8; 4],
}

#[repr(C)]
struct Buffer {
    index: u32,
    type_: u32,
    bytesused: u32,
    flags: u32,
    field: u32,
    timestamp: libc::timeval,
    timecode: Timecode,
    sequence: u32,
    memory: u32,
    m: u64,
    length: u32,
    reserved2: u32,
    request_fd: i32,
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
struct Control {
    id: u32,
    value: i32,
}

const fn ioc(dir: u64, nr: u64, size: usize) -> u64 {
    (dir << 30) | ((size as u64) << 16) | ((b'V' as u64) << 8) | nr
}
const R: u64 = 2;
const W: u64 = 1;
const VIDIOC_QUERYCAP: u64 = ioc(R, 0, std::mem::size_of::<Capability>());
const VIDIOC_ENUM_FMT: u64 = ioc(R | W, 2, std::mem::size_of::<FmtDesc>());
const VIDIOC_S_FMT: u64 = ioc(R | W, 5, std::mem::size_of::<Format>());
const VIDIOC_REQBUFS: u64 = ioc(R | W, 8, std::mem::size_of::<RequestBuffers>());
const VIDIOC_QUERYBUF: u64 = ioc(R | W, 9, std::mem::size_of::<Buffer>());
const VIDIOC_QBUF: u64 = ioc(R | W, 15, std::mem::size_of::<Buffer>());
const VIDIOC_DQBUF: u64 = ioc(R | W, 17, std::mem::size_of::<Buffer>());
const VIDIOC_STREAMON: u64 = ioc(W, 18, 4);
const VIDIOC_STREAMOFF: u64 = ioc(W, 19, 4);
const VIDIOC_S_PARM: u64 = ioc(R | W, 22, std::mem::size_of::<StreamParm>());
const VIDIOC_S_CTRL: u64 = ioc(R | W, 28, std::mem::size_of::<Control>());

fn xioctl<T>(fd: RawFd, req: u64, arg: &mut T) -> io::Result<()> {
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

fn zeroed<T>() -> T {
    unsafe { std::mem::zeroed() }
}

fn formats(fd: RawFd, type_: u32) -> Vec<u32> {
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

fn device_caps(fd: RawFd) -> Option<(String, u32)> {
    let mut c: Capability = zeroed();
    xioctl(fd, VIDIOC_QUERYCAP, &mut c).ok()?;
    let caps = if c.capabilities & CAP_DEVICE_CAPS != 0 { c.device_caps } else { c.capabilities };
    let end = c.card.iter().position(|&b| b == 0).unwrap_or(c.card.len());
    Some((String::from_utf8_lossy(&c.card[..end]).into_owned(), caps))
}

/// Memory-to-memory devices that turn NV12 into `coded`.
pub fn find_devices(coded: u32) -> Vec<PathBuf> {
    let mut v = Vec::new();
    let Ok(rd) = std::fs::read_dir("/dev") else { return v };
    let mut nodes: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("video")))
        .collect();
    nodes.sort();
    for p in nodes {
        let Ok(f) = File::options().read(true).write(true).open(&p) else { continue };
        let fd = f.as_raw_fd();
        let Some((_, caps)) = device_caps(fd) else { continue };
        if caps & CAP_VIDEO_M2M_MPLANE == 0 {
            continue;
        }
        let out = formats(fd, BUF_TYPE_OUTPUT_MPLANE);
        if formats(fd, BUF_TYPE_CAPTURE_MPLANE).contains(&coded) && (out.contains(&FMT_NV12) || out.contains(&FMT_NV12M)) {
            v.push(p);
        }
    }
    v
}

struct Mapping {
    ptr: *mut u8,
    len: usize,
}

unsafe impl Send for Mapping {}

impl Mapping {
    fn new(fd: RawFd, offset: u64, len: usize) -> io::Result<Self> {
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
    planes: usize,
    /// Mappings per buffer and plane.
    buffers: Vec<Vec<Mapping>>,
    queued: Vec<bool>,
}

pub struct V4l2Encoder {
    file: File,
    card: String,
    coded: u32,
    width: u32,
    height: u32,
    /// Luma and chroma line pitch and the offset of the chroma plane
    /// (one-plane NV12) of the source buffers.
    pitch: [usize; 2],
    chroma_offset: usize,
    sizes: [usize; 2],
    output: Queue,
    capture: Queue,
    frame: u64,
    last_config: Vec<u8>,
    pending_config: Vec<u8>,
}

fn request(fd: RawFd, type_: u32, count: u32) -> io::Result<u32> {
    let mut r: RequestBuffers = zeroed();
    r.count = count;
    r.type_ = type_;
    r.memory = MEMORY_MMAP;
    xioctl(fd, VIDIOC_REQBUFS, &mut r)?;
    Ok(r.count)
}

fn map_queue(fd: RawFd, type_: u32, planes: usize, count: u32) -> Result<Queue> {
    let n = request(fd, type_, count).context("VIDIOC_REQBUFS")?;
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
    Ok(Queue { type_, planes, queued: vec![false; buffers.len()], buffers })
}

impl V4l2Encoder {
    /// Opens `device` (or the first suitable one) for `coded` output.
    pub fn new(device: Option<&Path>, settings: &EncoderSettings, coded: u32) -> Result<Self> {
        let path = match device {
            Some(p) => p.to_path_buf(),
            None => find_devices(coded).into_iter().next().context("no V4L2 encoder found")?,
        };
        let file = File::options()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&path)
            .with_context(|| format!("opening {}", path.display()))?;
        let fd = file.as_raw_fd();
        let (card, caps) = device_caps(fd).context("VIDIOC_QUERYCAP")?;
        anyhow::ensure!(caps & CAP_VIDEO_M2M_MPLANE != 0, "{} is no multi-planar memory-to-memory device", path.display());

        // Coded format first: it limits the source size.
        let mut f: Format = zeroed();
        f.type_ = BUF_TYPE_CAPTURE_MPLANE;
        {
            f.fmt.pix_mp.width = settings.width;
            f.fmt.pix_mp.height = settings.height;
            f.fmt.pix_mp.pixelformat = coded;
            f.fmt.pix_mp.field = FIELD_NONE;
            f.fmt.pix_mp.num_planes = 1;
        }
        xioctl(fd, VIDIOC_S_FMT, &mut f).context("setting the coded format")?;
        anyhow::ensure!(unsafe { f.fmt.pix_mp.pixelformat } == coded, "coded format refused");

        let source_formats = formats(fd, BUF_TYPE_OUTPUT_MPLANE);
        let src = if source_formats.contains(&FMT_NV12) { FMT_NV12 } else { FMT_NV12M };
        let mut f: Format = zeroed();
        f.type_ = BUF_TYPE_OUTPUT_MPLANE;
        {
            f.fmt.pix_mp.width = settings.width;
            f.fmt.pix_mp.height = settings.height;
            f.fmt.pix_mp.pixelformat = src;
            f.fmt.pix_mp.field = FIELD_NONE;
            f.fmt.pix_mp.num_planes = if src == FMT_NV12 { 1 } else { 2 };
        }
        xioctl(fd, VIDIOC_S_FMT, &mut f).context("setting the source format")?;
        let pm = unsafe { f.fmt.pix_mp };
        let (fw, fh, ffmt, np) = (pm.width, pm.height, pm.pixelformat, pm.num_planes as usize);
        anyhow::ensure!(ffmt == src, "source format refused");
        anyhow::ensure!(
            fw >= settings.width && fh >= settings.height,
            "encoder takes {fw}x{fh}, not {}x{}",
            settings.width,
            settings.height
        );
        let pf = pm.plane_fmt;
        let (bpl0, size0) = (pf[0].bytesperline as usize, pf[0].sizeimage as usize);
        let (pitch, chroma_offset, sizes) = if np == 1 {
            ([bpl0, bpl0], bpl0 * fh as usize, [size0, 0])
        } else {
            ([bpl0, pf[1].bytesperline as usize], 0, [size0, pf[1].sizeimage as usize])
        };
        anyhow::ensure!(pitch[0] >= settings.width as usize, "line pitch {} too small", pitch[0]);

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
        ctrl(CID_B_FRAMES, 0, "B frames");
        ctrl(CID_BITRATE_MODE, BITRATE_MODE_CBR, "bitrate mode");
        ctrl(CID_BITRATE, settings.bitrate as i32, "bitrate");
        let gop = (settings.fps * 10) as i32;
        ctrl(CID_GOP_SIZE, gop, "GOP size");
        ctrl(CID_H264_I_PERIOD, gop, "I period");
        ctrl(CID_PREPEND_SPSPPS_TO_IDR, 1, "parameter sets before IDR");

        let output = map_queue(fd, BUF_TYPE_OUTPUT_MPLANE, np, 2)?;
        let capture = map_queue(fd, BUF_TYPE_CAPTURE_MPLANE, 1, 4)?;
        let mut e = V4l2Encoder {
            file,
            card,
            coded,
            width: settings.width,
            height: settings.height,
            pitch,
            chroma_offset,
            sizes,
            output,
            capture,
            frame: 0,
            last_config: Vec::new(),
            pending_config: Vec::new(),
        };
        for i in 0..e.capture.buffers.len() {
            e.queue_capture(i)?;
        }
        for t in [BUF_TYPE_OUTPUT_MPLANE, BUF_TYPE_CAPTURE_MPLANE] {
            let mut t = t as i32;
            xioctl(fd, VIDIOC_STREAMON, &mut t).context("VIDIOC_STREAMON")?;
        }
        log::info!(
            "V4L2 encoder {} ({}): {}x{} source {} pitch {}",
            e.card,
            path.display(),
            fw,
            fh,
            if np == 1 { "NV12" } else { "NV12M" },
            pitch[0]
        );
        Ok(e)
    }

    fn fd(&self) -> RawFd {
        self.file.as_raw_fd()
    }

    fn queue_capture(&mut self, index: usize) -> Result<()> {
        let mut p = [zeroed::<Plane>(); 1];
        p[0].length = self.capture.buffers[index][0].len as u32;
        let mut b: Buffer = zeroed();
        b.index = index as u32;
        b.type_ = BUF_TYPE_CAPTURE_MPLANE;
        b.memory = MEMORY_MMAP;
        b.m = p.as_mut_ptr() as u64;
        b.length = 1;
        xioctl(self.fd(), VIDIOC_QBUF, &mut b).context("queueing a bitstream buffer")?;
        self.capture.queued[index] = true;
        Ok(())
    }

    /// Dequeues one buffer of `q`, if one is done.
    fn dequeue(fd: RawFd, q: &mut Queue) -> io::Result<Option<(usize, u32, u32)>> {
        let mut p = [zeroed::<Plane>(); 8];
        let mut b: Buffer = zeroed();
        b.type_ = q.type_;
        b.memory = MEMORY_MMAP;
        b.m = p.as_mut_ptr() as u64;
        b.length = q.planes as u32;
        match xioctl(fd, VIDIOC_DQBUF, &mut b) {
            Ok(()) => {
                q.queued[b.index as usize] = false;
                Ok(Some((b.index as usize, p[0].bytesused, b.flags)))
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn wait(&self, timeout: Duration) -> io::Result<bool> {
        let mut p = libc::pollfd { fd: self.fd(), events: libc::POLLIN, revents: 0 };
        let r = unsafe { libc::poll(&mut p, 1, timeout.as_millis() as i32) };
        if r < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(r > 0)
    }

    fn fill(&mut self, index: usize, f: &Nv12Frame<'_>) {
        let (w, h) = (self.width as usize, self.height as usize);
        let [p0, p1] = self.pitch;
        let off = self.chroma_offset;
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
    }
}

impl VideoEncoder for V4l2Encoder {
    fn name(&self) -> &'static str {
        "v4l2"
    }

    fn encode(&mut self, f: &Nv12Frame<'_>, force_keyframe: bool) -> Result<Option<EncodedUnit>> {
        anyhow::ensure!(f.width == self.width && f.height == self.height, "frame size changed");
        let fd = self.fd();
        while Self::dequeue(fd, &mut self.output)?.is_some() {}
        let Some(index) = self.output.queued.iter().position(|q| !q) else {
            log::warn!("encoder busy, frame dropped");
            return Ok(None);
        };
        if force_keyframe {
            let mut c = Control { id: CID_FORCE_KEY_FRAME, value: 0 };
            if let Err(e) = xioctl(fd, VIDIOC_S_CTRL, &mut c) {
                log::debug!("forcing a keyframe: {e}");
            }
        }
        self.fill(index, f);
        let mut p = [zeroed::<Plane>(); 2];
        for (k, pl) in p.iter_mut().enumerate().take(self.output.planes) {
            pl.bytesused = self.sizes[k] as u32;
            pl.length = self.output.buffers[index][k].len as u32;
        }
        let mut b: Buffer = zeroed();
        b.index = index as u32;
        b.type_ = BUF_TYPE_OUTPUT_MPLANE;
        b.memory = MEMORY_MMAP;
        b.m = p.as_mut_ptr() as u64;
        b.length = self.output.planes as u32;
        b.flags = BUF_FLAG_TIMESTAMP_COPY;
        b.field = FIELD_NONE;
        b.timestamp = libc::timeval { tv_sec: (self.frame / 1_000_000) as _, tv_usec: (self.frame % 1_000_000) as _ };
        self.frame += 1;
        xioctl(fd, VIDIOC_QBUF, &mut b).context("queueing a source buffer")?;
        self.output.queued[index] = true;

        // A capture buffer with only parameter sets may come first (header
        // mode "separate"); the picture follows in the next one.
        for _ in 0..3 {
            let got = loop {
                if let Some(d) = Self::dequeue(fd, &mut self.capture)? {
                    break Some(d);
                }
                if !self.wait(Duration::from_secs(1))? {
                    break None;
                }
            };
            let Some((ci, used, flags)) = got else {
                bail!("{}: no bitstream within 1 s", self.card);
            };
            let data = self.capture.buffers[ci][0].slice()[..used as usize].to_vec();
            self.queue_capture(ci)?;
            if flags & BUF_FLAG_ERROR != 0 {
                log::warn!("{}: frame with error flag", self.card);
                return Ok(None);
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

impl Drop for V4l2Encoder {
    fn drop(&mut self) {
        for t in [BUF_TYPE_OUTPUT_MPLANE, BUF_TYPE_CAPTURE_MPLANE] {
            let mut t = t as i32;
            let _ = xioctl(self.fd(), VIDIOC_STREAMOFF, &mut t);
        }
        self.output.buffers.clear();
        self.capture.buffers.clear();
        let _ = request(self.fd(), BUF_TYPE_OUTPUT_MPLANE, 0);
        let _ = request(self.fd(), BUF_TYPE_CAPTURE_MPLANE, 0);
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
        assert_eq!(std::mem::offset_of!(Format, fmt), 8);
        assert_eq!(VIDIOC_QBUF, 0xc058_560f);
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
