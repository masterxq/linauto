//! From XRGB8888 pictures to the encoded stream.
//!
//! A picture is either drawn by the CPU into the pipeline's canvas or
//! comes as a DMA-BUF from elsewhere (a GPU or a client). With a V4L2
//! encoder and a V4L2 RGB converter, the converter reads the DMA-BUF (the
//! canvas is one, too) and its NV12 buffers go to the encoder as DMA-BUFs.
//! Otherwise the CPU converts the picture to NV12, unless the caller makes
//! NV12 itself (a GPU) in DMA-BUFs that the encoder imports.

use std::os::fd::RawFd;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use crate::convert::{self, V4l2Converter};
use crate::dmabuf::{DmaBuffer, ReadMapping};
use crate::v4l2::{FMT_H264, SourceLayout, SourceMemory, V4l2Encoder};
use crate::{Colorimetry, EncodedUnit, EncoderSettings, Nv12Frame, VideoEncoder, xrgb_to_nv12};

/// Memory the compositor draws into: XRGB8888, `stride` bytes per line.
/// Valid as long as the pipeline lives.
#[derive(Debug, Clone, Copy)]
pub struct Canvas {
    pub data: *mut u8,
    pub stride: usize,
    pub width: u32,
    pub height: u32,
}

/// Converter buffers in rotation: one with the encoder, one being written.
const HARDWARE_BUFFERS: u32 = 2;

/// DRM ARGB8888: XRGB8888 with alpha in the fourth byte.
pub const FMT_ARGB8888: u32 = crate::v4l2::fourcc(b"AR24");

/// A picture in a DMA-BUF (one plane, linear layout).
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub fd: RawFd,
    pub offset: u32,
    pub stride: u32,
    pub width: u32,
    pub height: u32,
    /// DRM fourcc.
    pub fourcc: u32,
}

/// Size and line pitch a [`Frame`] must have for the pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameLayout {
    pub width: u32,
    pub height: u32,
    /// Required line pitch; `None`: any.
    pub stride: Option<u32>,
}

struct Software {
    encoder: Box<dyn VideoEncoder>,
    canvas: Vec<u32>,
    width: u32,
    height: u32,
    y: Vec<u8>,
    uv: Vec<u8>,
}

struct Hardware {
    // Dropped in this order: the encoder releases the converter's buffers.
    encoder: V4l2Encoder,
    converter: V4l2Converter,
    /// Allocated when first asked for.
    canvas: Option<DmaBuffer>,
    stride: usize,
    width: u32,
    height: u32,
}

/// NV12 frames made by the caller in DMA-BUFs laid out as the encoder's
/// source layout, `buffers` of them in rotation.
struct Imported {
    encoder: V4l2Encoder,
    buffers: usize,
}

enum Route {
    Software(Software),
    Hardware(Box<Hardware>),
    Imported(Box<Imported>),
}

/// CPU time the calling thread has used.
pub fn thread_cpu_time() -> Duration {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: t is a valid timespec; the clock exists on Linux.
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) };
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

/// Time spent on one step of making pictures: wall clock time and CPU
/// time of the thread doing it (the difference is waiting, e.g. for a
/// device).
#[derive(Debug, Clone, Copy, Default)]
pub struct StepTime {
    pub count: u32,
    pub wall: Duration,
    pub cpu: Duration,
}

/// Start of a measured step.
#[derive(Clone, Copy)]
pub struct StepStart(Instant, Duration);

impl StepStart {
    pub fn now() -> Self {
        Self(Instant::now(), thread_cpu_time())
    }
}

impl StepTime {
    pub fn add(&mut self, start: StepStart) {
        self.count += 1;
        self.wall += start.0.elapsed();
        self.cpu += thread_cpu_time().saturating_sub(start.1);
    }
}

impl std::fmt::Display for StepTime {
    /// Mean per step in milliseconds, wall clock / CPU.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let n = self.count.max(1) as f64;
        write!(f, "{:.2}/{:.2} ms", self.wall.as_secs_f64() * 1e3 / n, self.cpu.as_secs_f64() * 1e3 / n)
    }
}

/// Times of the steps of a pipeline since they were last taken.
#[derive(Debug, Clone, Copy, Default)]
pub struct PipelineTimes {
    /// RGB to NV12, on the CPU or a converter.
    pub convert: StepTime,
    /// Encoding, including the copy into the encoder's buffers.
    pub encode: StepTime,
}

/// Who converts the pictures to NV12, the cheapest way last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Conversion {
    Cpu,
    Gpu,
    /// A V4L2 converter.
    Device,
}

pub struct Pipeline {
    route: Route,
    description: String,
    times: PipelineTimes,
}

/// Device choice of an option value: `None` = not wanted (`off`),
/// `Some(None)` = first suitable device, `Some(Some(path))` = this device.
fn device_choice<'a>(value: &'a str, off: &str, what: &str) -> Result<Option<Option<&'a Path>>> {
    Ok(match value {
        "auto" | "v4l2" => Some(None),
        v if v == off => None,
        other => match other.strip_prefix("v4l2:") {
            Some(dev) => Some(Some(Path::new(dev))),
            None => anyhow::bail!("unknown {what} '{other}'"),
        },
    })
}

impl Pipeline {
    /// `encoder`: see [`crate::create`]. `converter`: `auto` (a V4L2 RGB
    /// converter if one works together with a V4L2 encoder, else the CPU),
    /// `cpu`, `v4l2` or `v4l2:/dev/videoN`. `source_pitch`: line pitch of
    /// the pictures for a converter (default: four bytes per pixel).
    pub fn new(encoder: &str, converter: &str, settings: &EncoderSettings, source_pitch: Option<usize>) -> Result<Self> {
        let wanted = device_choice(converter, "cpu", "converter")?;
        let encoder_device = device_choice(encoder, "software", "encoder")?;
        if let Some(conv) = wanted {
            match encoder_device {
                Some(enc) => match Self::hardware(enc, conv, settings, source_pitch) {
                    Ok(p) => return Ok(p),
                    Err(e) if converter == "auto" => log::info!("no hardware conversion ({e:#}), converting on the CPU"),
                    Err(e) => return Err(e),
                },
                None if converter == "auto" => {}
                None => anyhow::bail!("the V4L2 converter needs a V4L2 encoder"),
            }
        }
        Self::software(encoder, settings)
    }

    fn software(encoder: &str, settings: &EncoderSettings) -> Result<Self> {
        let encoder = crate::create(encoder, settings)?;
        let (w, h) = (settings.width, settings.height);
        let n = (w * h) as usize;
        let description = format!("CPU conversion, encoder {} ({})", encoder.name(), encoder.colorimetry());
        Ok(Self {
            route: Route::Software(Software {
                encoder,
                canvas: vec![0; n],
                width: w,
                height: h,
                y: vec![16; n],
                uv: vec![128; n / 2],
            }),
            description,
            times: PipelineTimes::default(),
        })
    }

    fn hardware(
        encoder: Option<&Path>,
        converter: Option<&Path>,
        settings: &EncoderSettings,
        source_pitch: Option<usize>,
    ) -> Result<Self> {
        // Look for a converter first: without one the encoder is not needed.
        let converter_path = match converter {
            Some(p) => p.to_path_buf(),
            None => crate::convert::find_devices().into_iter().next().context("no V4L2 RGB converter found")?,
        };
        let enc = V4l2Encoder::open(encoder, settings, FMT_H264, SourceMemory::Dmabuf { buffers: HARDWARE_BUFFERS })?;
        let layout = enc.source_layout();
        let colorimetry = enc.colorimetry();
        let conv = V4l2Converter::new(Some(&converter_path), &layout, colorimetry, HARDWARE_BUFFERS, source_pitch)?;
        let (stride, _) = conv.source_layout();
        let description = format!("{} ({}) -> {}, {colorimetry}", conv.card(), conv.path().display(), enc.card());
        Ok(Self {
            route: Route::Hardware(Box::new(Hardware {
                encoder: enc,
                converter: conv,
                canvas: None,
                stride,
                width: layout.width,
                height: layout.height,
            })),
            description,
            times: PipelineTimes::default(),
        })
    }

    /// A pipeline without conversion: the caller makes NV12 frames in
    /// `buffers` DMA-BUFs laid out as [`Self::import_layout`] and passes
    /// them to [`Self::encode_import`]. `encoder` must name a V4L2 encoder
    /// (see [`crate::create`]).
    /// `source` names the maker of the frames in the description.
    pub fn imported(encoder: &str, settings: &EncoderSettings, buffers: u32, source: &str) -> Result<Self> {
        let Some(device) = device_choice(encoder, "software", "encoder")? else {
            anyhow::bail!("imported NV12 frames need a V4L2 encoder");
        };
        let enc = V4l2Encoder::open(device, settings, FMT_H264, SourceMemory::Dmabuf { buffers })?;
        let description = format!("{source} -> {}, {}", enc.card(), enc.colorimetry());
        Ok(Self {
            route: Route::Imported(Box::new(Imported { encoder: enc, buffers: buffers as usize })),
            description,
            times: PipelineTimes::default(),
        })
    }

    /// Layout of the NV12 frames the caller makes, for an imported route.
    pub fn import_layout(&self) -> Option<SourceLayout> {
        match &self.route {
            Route::Imported(i) => Some(i.encoder.source_layout()),
            _ => None,
        }
    }

    /// An import buffer the encoder is done with, for an imported route.
    pub fn free_import(&mut self) -> Result<Option<usize>> {
        let Route::Imported(i) = &mut self.route else { anyhow::bail!("the pipeline converts itself") };
        i.encoder.reclaim()?;
        Ok((0..i.buffers).find(|&k| !i.encoder.source_busy(k)))
    }

    /// Encodes the NV12 frame in import buffer `index`: per plane of
    /// [`Self::import_layout`] the DMA-BUF and its length. The frame must
    /// be complete (GPU work finished) and stay until the encoder is done
    /// with it (see [`Self::free_import`]).
    pub fn encode_import(&mut self, index: usize, planes: &[(RawFd, u32)], force_keyframe: bool) -> Result<Option<EncodedUnit>> {
        let Route::Imported(i) = &mut self.route else { anyhow::bail!("the pipeline converts itself") };
        anyhow::ensure!(index < i.buffers, "import buffer {index} of {}", i.buffers);
        let t = StepStart::now();
        let r = i.encoder.encode_dmabuf(index, planes, force_keyframe);
        self.times.encode.add(t);
        r
    }

    /// Converter and encoder in use.
    pub fn description(&self) -> &str {
        &self.description
    }

    /// Times of the steps since the last call.
    pub fn take_times(&mut self) -> PipelineTimes {
        std::mem::take(&mut self.times)
    }

    pub fn hardware_conversion(&self) -> bool {
        matches!(self.route, Route::Hardware(_))
    }

    /// Who converts the pictures to NV12.
    pub fn conversion(&self) -> Conversion {
        match self.route {
            Route::Software(_) => Conversion::Cpu,
            Route::Imported(_) => Conversion::Gpu,
            Route::Hardware(_) => Conversion::Device,
        }
    }

    /// Whether a hardware encoder makes the stream.
    pub fn hardware_encoder(&self) -> bool {
        match &self.route {
            Route::Software(s) => s.encoder.name() == "v4l2",
            Route::Imported(_) | Route::Hardware(_) => true,
        }
    }

    /// Memory for pictures drawn by the CPU, allocated on the first call.
    pub fn canvas(&mut self) -> Result<Canvas> {
        Ok(match &mut self.route {
            Route::Software(s) => {
                Canvas { data: s.canvas.as_mut_ptr() as *mut u8, stride: s.width as usize * 4, width: s.width, height: s.height }
            }
            Route::Imported(_) => anyhow::bail!("the caller makes NV12 frames"),
            Route::Hardware(h) => {
                if h.canvas.is_none() {
                    let size = h.converter.source_layout().1;
                    let c = DmaBuffer::allocate(size).context("canvas memory")?;
                    log::info!("canvas from {}", c.origin());
                    h.canvas = Some(c);
                }
                let c = h.canvas.as_ref().expect("allocated above");
                Canvas { data: c.as_mut_ptr(), stride: h.stride, width: h.width, height: h.height }
            }
        })
    }

    /// Call before the CPU reads or writes the canvas.
    pub fn begin_cpu_access(&mut self) -> Result<()> {
        if let Route::Hardware(h) = &self.route {
            if let Some(c) = &h.canvas {
                c.begin_cpu_access().context("DMA_BUF_IOCTL_SYNC start")?;
            }
        }
        Ok(())
    }

    /// Call after the CPU wrote the canvas.
    pub fn end_cpu_access(&mut self) -> Result<()> {
        if let Route::Hardware(h) = &self.route {
            if let Some(c) = &h.canvas {
                c.end_cpu_access().context("DMA_BUF_IOCTL_SYNC end")?;
            }
        }
        Ok(())
    }

    /// Size and line pitch of the pictures the pipeline takes as DMA-BUF.
    pub fn frame_layout(&self) -> FrameLayout {
        match &self.route {
            Route::Software(s) => FrameLayout { width: s.width, height: s.height, stride: None },
            Route::Hardware(h) => FrameLayout { width: h.width, height: h.height, stride: Some(h.stride as u32) },
            Route::Imported(i) => {
                let l = i.encoder.source_layout();
                FrameLayout { width: l.width, height: l.height, stride: None }
            }
        }
    }

    /// Whether `frame` can be encoded without a copy into the canvas.
    pub fn accepts(&self, frame: &Frame) -> bool {
        if matches!(self.route, Route::Imported(_)) {
            return false;
        }
        let l = self.frame_layout();
        (frame.fourcc == convert::FMT_XRGB8888 || frame.fourcc == FMT_ARGB8888)
            && frame.width == l.width
            && frame.height == l.height
            && frame.stride >= frame.width * 4
            && l.stride.is_none_or(|s| s == frame.stride)
            && frame.offset % 16 == 0
    }

    /// Encodes the picture in `frame` (see [`Self::accepts`]); alpha is
    /// ignored. The frame must not change until this returns.
    pub fn encode_frame(&mut self, frame: &Frame, force_keyframe: bool) -> Result<Option<EncodedUnit>> {
        anyhow::ensure!(self.accepts(frame), "picture {frame:?} does not fit {:?}", self.frame_layout());
        match &mut self.route {
            Route::Software(s) => {
                let w = s.width as usize;
                let len = frame.offset as usize + frame.stride as usize * frame.height as usize;
                let t = StepStart::now();
                let map = ReadMapping::new(frame.fd, len).context("mapping a picture")?;
                let src = &map.bytes()[frame.offset as usize..];
                xrgb_to_nv12(src, frame.stride as usize, s.width, s.height, &mut s.y, w, &mut s.uv, w, s.encoder.colorimetry());
                drop(map);
                self.times.convert.add(t);
                Self::encode_software(s, &mut self.times, force_keyframe)
            }
            Route::Hardware(h) => Self::encode_hardware(h, &mut self.times, convert::Source { fd: frame.fd, offset: frame.offset }, force_keyframe),
            Route::Imported(_) => anyhow::bail!("the caller makes NV12 frames"),
        }
    }

    /// Encodes an XRGB8888 picture in memory, `stride` bytes per line, of
    /// the size of [`Self::frame_layout`]; with a converter, the picture
    /// must come as a DMA-BUF instead.
    pub fn encode_pixels(&mut self, data: &[u8], stride: usize, force_keyframe: bool) -> Result<Option<EncodedUnit>> {
        let Route::Software(s) = &mut self.route else { anyhow::bail!("the converter reads DMA-BUFs only") };
        let w = s.width as usize;
        anyhow::ensure!(stride >= w * 4 && data.len() >= stride * (s.height as usize - 1) + w * 4, "picture too small");
        let t = StepStart::now();
        xrgb_to_nv12(data, stride, s.width, s.height, &mut s.y, w, &mut s.uv, w, s.encoder.colorimetry());
        self.times.convert.add(t);
        Self::encode_software(s, &mut self.times, force_keyframe)
    }

    fn encode_software(s: &mut Software, times: &mut PipelineTimes, force_keyframe: bool) -> Result<Option<EncodedUnit>> {
        let w = s.width as usize;
        let f = Nv12Frame { width: s.width, height: s.height, y: &s.y, y_stride: w, uv: &s.uv, uv_stride: w };
        let t = StepStart::now();
        let r = s.encoder.encode(&f, force_keyframe);
        times.encode.add(t);
        r
    }

    fn encode_hardware(
        h: &mut Hardware,
        times: &mut PipelineTimes,
        source: convert::Source,
        force_keyframe: bool,
    ) -> Result<Option<EncodedUnit>> {
        h.encoder.reclaim()?;
        let Some(index) = (0..h.converter.buffers()).find(|&i| !h.encoder.source_busy(i)) else {
            log::warn!("encoder busy, frame dropped");
            return Ok(None);
        };
        let t = StepStart::now();
        h.converter.convert(source, index)?;
        times.convert.add(t);
        let t = StepStart::now();
        let r = h.encoder.encode_dmabuf(index, &h.converter.target(index), force_keyframe);
        times.encode.add(t);
        r
    }

    /// Encodes the current canvas. `None`: the encoder dropped the frame.
    pub fn encode(&mut self, force_keyframe: bool) -> Result<Option<EncodedUnit>> {
        match &mut self.route {
            Route::Software(s) => {
                let w = s.width as usize;
                let t = StepStart::now();
                // SAFETY: the canvas holds w * height pixels.
                let src = unsafe { std::slice::from_raw_parts(s.canvas.as_ptr() as *const u8, s.canvas.len() * 4) };
                xrgb_to_nv12(src, w * 4, s.width, s.height, &mut s.y, w, &mut s.uv, w, s.encoder.colorimetry());
                self.times.convert.add(t);
                Self::encode_software(s, &mut self.times, force_keyframe)
            }
            Route::Imported(_) => anyhow::bail!("the caller makes NV12 frames"),
            Route::Hardware(h) => {
                let canvas = h.canvas.as_ref().context("no canvas allocated")?;
                let source = convert::Source { fd: canvas.fd(), offset: 0 };
                Self::encode_hardware(h, &mut self.times, source, force_keyframe)
            }
        }
    }

    pub fn colorimetry(&self) -> Colorimetry {
        match &self.route {
            Route::Software(s) => s.encoder.colorimetry(),
            Route::Hardware(h) => h.encoder.colorimetry(),
            Route::Imported(i) => i.encoder.colorimetry(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn software_pipeline() {
        let s = EncoderSettings { width: 64, height: 48, fps: 30, bitrate: 500_000 };
        let mut p = Pipeline::new("software", "auto", &s, None).unwrap();
        assert!(!p.hardware_conversion());
        let c = p.canvas().unwrap();
        assert_eq!((c.width, c.height, c.stride), (64, 48, 256));
        p.begin_cpu_access().unwrap();
        // SAFETY: the canvas holds stride * height bytes.
        unsafe { std::ptr::write_bytes(c.data, 0xff, c.stride * c.height as usize) };
        p.end_cpu_access().unwrap();
        let u = p.encode(true).unwrap().unwrap();
        assert!(u.keyframe);
        assert!(Pipeline::new("software", "v4l2", &s, None).is_err());
        assert!(Pipeline::new("software", "gpu", &s, None).is_err());
        assert!(Pipeline::new("software", "cpu", &s, None).is_ok());
    }

    /// A picture in a memfd, as a DMA-BUF would come, with an offset and a
    /// line pitch larger than the width.
    #[test]
    fn software_pipeline_frame() {
        let s = EncoderSettings { width: 64, height: 48, fps: 30, bitrate: 500_000 };
        let mut p = Pipeline::new("software", "cpu", &s, None).unwrap();
        let (stride, offset) = (320usize, 64usize);
        let len = offset + stride * 48;
        let fd = unsafe { libc::memfd_create(c"frame".as_ptr(), libc::MFD_CLOEXEC) };
        assert!(fd >= 0);
        let mut data = vec![0u8; len];
        for row in 0..48 {
            for x in 0..64 {
                data[offset + row * stride + x * 4..][..4].copy_from_slice(&[255, 255, 255, 0]);
            }
        }
        assert_eq!(unsafe { libc::write(fd, data.as_ptr() as *const _, len) }, len as isize);
        let f = Frame { fd, offset: offset as u32, stride: stride as u32, width: 64, height: 48, fourcc: FMT_ARGB8888 };
        assert!(p.accepts(&f));
        assert!(!p.accepts(&Frame { width: 32, ..f }));
        let u = p.encode_frame(&f, true).unwrap().unwrap();
        assert!(u.keyframe);
        if let Route::Software(sw) = &p.route {
            assert!(sw.y.iter().all(|&v| v == 235));
        }
        unsafe { libc::close(fd) };
    }
}
