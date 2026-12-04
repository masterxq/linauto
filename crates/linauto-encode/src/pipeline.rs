//! From the compositor canvas (XRGB8888) to the encoded stream.
//!
//! With a V4L2 encoder and a V4L2 RGB converter, the canvas is a DMA-BUF
//! that the converter reads; the converter's NV12 buffers go to the
//! encoder as DMA-BUFs. Otherwise the CPU converts the canvas to NV12.

use std::path::Path;

use anyhow::{Context, Result};

use crate::convert::V4l2Converter;
use crate::dmabuf::DmaBuffer;
use crate::v4l2::{FMT_H264, SourceMemory, V4l2Encoder};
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
    canvas: DmaBuffer,
    stride: usize,
    width: u32,
    height: u32,
}

enum Route {
    Software(Software),
    Hardware(Box<Hardware>),
}

pub struct Pipeline {
    route: Route,
    description: String,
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
    /// `cpu`, `v4l2` or `v4l2:/dev/videoN`.
    pub fn new(encoder: &str, converter: &str, settings: &EncoderSettings) -> Result<Self> {
        let wanted = device_choice(converter, "cpu", "converter")?;
        let encoder_device = device_choice(encoder, "software", "encoder")?;
        if let Some(conv) = wanted {
            match encoder_device {
                Some(enc) => match Self::hardware(enc, conv, settings) {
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
        })
    }

    fn hardware(encoder: Option<&Path>, converter: Option<&Path>, settings: &EncoderSettings) -> Result<Self> {
        // Look for a converter first: without one the encoder is not needed.
        let converter_path = match converter {
            Some(p) => p.to_path_buf(),
            None => crate::convert::find_devices().into_iter().next().context("no V4L2 RGB converter found")?,
        };
        let enc = V4l2Encoder::open(encoder, settings, FMT_H264, SourceMemory::Dmabuf { buffers: HARDWARE_BUFFERS })?;
        let layout = enc.source_layout();
        let colorimetry = enc.colorimetry();
        let conv = V4l2Converter::new(Some(&converter_path), &layout, colorimetry, HARDWARE_BUFFERS)?;
        let (stride, size) = conv.source_layout();
        let canvas = DmaBuffer::allocate(size).context("canvas memory")?;
        let description = format!(
            "{} ({}) -> {}, {colorimetry}, canvas from {}",
            conv.card(),
            conv.path().display(),
            enc.card(),
            canvas.origin()
        );
        Ok(Self {
            route: Route::Hardware(Box::new(Hardware {
                encoder: enc,
                converter: conv,
                canvas,
                stride,
                width: layout.width,
                height: layout.height,
            })),
            description,
        })
    }

    /// Converter and encoder in use.
    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn hardware_conversion(&self) -> bool {
        matches!(self.route, Route::Hardware(_))
    }

    pub fn canvas(&mut self) -> Canvas {
        match &mut self.route {
            Route::Software(s) => {
                Canvas { data: s.canvas.as_mut_ptr() as *mut u8, stride: s.width as usize * 4, width: s.width, height: s.height }
            }
            Route::Hardware(h) => Canvas { data: h.canvas.as_mut_ptr(), stride: h.stride, width: h.width, height: h.height },
        }
    }

    /// Call before the CPU reads or writes the canvas.
    pub fn begin_cpu_access(&mut self) -> Result<()> {
        if let Route::Hardware(h) = &self.route {
            h.canvas.begin_cpu_access().context("DMA_BUF_IOCTL_SYNC start")?;
        }
        Ok(())
    }

    /// Call after the CPU wrote the canvas.
    pub fn end_cpu_access(&mut self) -> Result<()> {
        if let Route::Hardware(h) = &self.route {
            h.canvas.end_cpu_access().context("DMA_BUF_IOCTL_SYNC end")?;
        }
        Ok(())
    }

    /// Encodes the current canvas. `None`: the encoder dropped the frame.
    pub fn encode(&mut self, force_keyframe: bool) -> Result<Option<EncodedUnit>> {
        match &mut self.route {
            Route::Software(s) => {
                let w = s.width as usize;
                // SAFETY: the canvas holds w * height pixels.
                let src = unsafe { std::slice::from_raw_parts(s.canvas.as_ptr() as *const u8, s.canvas.len() * 4) };
                xrgb_to_nv12(src, w * 4, s.width, s.height, &mut s.y, w, &mut s.uv, w, s.encoder.colorimetry());
                let f = Nv12Frame { width: s.width, height: s.height, y: &s.y, y_stride: w, uv: &s.uv, uv_stride: w };
                s.encoder.encode(&f, force_keyframe)
            }
            Route::Hardware(h) => {
                h.encoder.reclaim()?;
                let Some(index) = (0..h.converter.buffers()).find(|&i| !h.encoder.source_busy(i)) else {
                    log::warn!("encoder busy, frame dropped");
                    return Ok(None);
                };
                h.converter.convert(h.canvas.fd(), h.canvas.len(), index)?;
                h.encoder.encode_dmabuf(index, &h.converter.target(index), force_keyframe)
            }
        }
    }

    pub fn colorimetry(&self) -> Colorimetry {
        match &self.route {
            Route::Software(s) => s.encoder.colorimetry(),
            Route::Hardware(h) => h.encoder.colorimetry(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn software_pipeline() {
        let s = EncoderSettings { width: 64, height: 48, fps: 30, bitrate: 500_000 };
        let mut p = Pipeline::new("software", "auto", &s).unwrap();
        assert!(!p.hardware_conversion());
        let c = p.canvas();
        assert_eq!((c.width, c.height, c.stride), (64, 48, 256));
        p.begin_cpu_access().unwrap();
        // SAFETY: the canvas holds stride * height bytes.
        unsafe { std::ptr::write_bytes(c.data, 0xff, c.stride * c.height as usize) };
        p.end_cpu_access().unwrap();
        let u = p.encode(true).unwrap().unwrap();
        assert!(u.keyframe);
        assert!(Pipeline::new("software", "v4l2", &s).is_err());
        assert!(Pipeline::new("software", "gpu", &s).is_err());
        assert!(Pipeline::new("software", "cpu", &s).is_ok());
    }
}
