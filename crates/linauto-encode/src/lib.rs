//! Video encoders for the car display stream.
//!
//! The car expects H.264 constrained baseline, with the parameter sets
//! (SPS/PPS) delivered separately before the first picture. Encoders take
//! NV12 frames, the format hardware encoders consume directly.

mod software;
pub mod v4l2;

use anyhow::Result;

pub use software::SoftwareEncoder;

/// A frame in NV12 layout (full resolution Y plane, interleaved half
/// resolution CbCr plane).
pub struct Nv12Frame<'a> {
    pub width: u32,
    pub height: u32,
    pub y: &'a [u8],
    pub y_stride: usize,
    pub uv: &'a [u8],
    pub uv_stride: usize,
}

/// Output of one encoded picture.
#[derive(Debug, Clone, Default)]
pub struct EncodedUnit {
    /// Parameter sets, present when they changed (always with the first
    /// picture).
    pub config: Option<Vec<u8>>,
    /// Remaining NAL units of the picture, Annex B.
    pub data: Vec<u8>,
    pub keyframe: bool,
}

#[derive(Debug, Clone)]
pub struct EncoderSettings {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u32,
}

pub trait VideoEncoder: Send {
    fn name(&self) -> &'static str;
    /// Encodes one frame. Returns `None` if the encoder dropped the frame.
    fn encode(&mut self, frame: &Nv12Frame<'_>, force_keyframe: bool) -> Result<Option<EncodedUnit>>;
}

/// Encoder selection: `software` (OpenH264), `v4l2` (first V4L2
/// memory-to-memory H.264 encoder), `v4l2:/dev/videoN`, or `auto` (V4L2 if
/// one works, else software).
pub fn create(kind: &str, settings: &EncoderSettings) -> Result<Box<dyn VideoEncoder>> {
    match kind {
        "software" => Ok(Box::new(SoftwareEncoder::new(settings)?)),
        "v4l2" => Ok(Box::new(v4l2::V4l2Encoder::new(None, settings, v4l2::FMT_H264)?)),
        "auto" => match v4l2::V4l2Encoder::new(None, settings, v4l2::FMT_H264) {
            Ok(e) => Ok(Box::new(e)),
            Err(e) => {
                log::info!("no hardware encoder ({e:#}), using the software encoder");
                Ok(Box::new(SoftwareEncoder::new(settings)?))
            }
        },
        other => match other.strip_prefix("v4l2:") {
            Some(dev) => Ok(Box::new(v4l2::V4l2Encoder::new(Some(std::path::Path::new(dev)), settings, v4l2::FMT_H264)?)),
            None => anyhow::bail!("unknown encoder '{other}'"),
        },
    }
}

/// Splits an Annex B access unit into NAL units, keeping start codes.
pub fn nal_units(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            let s = if i > 0 && data[i - 1] == 0 { i - 1 } else { i };
            starts.push((s, i + 3));
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut out = Vec::with_capacity(starts.len());
    for (k, &(s, _)) in starts.iter().enumerate() {
        let e = starts.get(k + 1).map(|n| n.0).unwrap_or(data.len());
        out.push(&data[s..e]);
    }
    out
}

/// NAL unit type of a unit returned by [`nal_units`].
pub fn nal_type(nal: &[u8]) -> Option<u8> {
    let hdr = if nal.starts_with(&[0, 0, 0, 1]) { 4 } else { 3 };
    nal.get(hdr).map(|b| b & 0x1f)
}

/// Separates SPS (7) and PPS (8) from the rest of an access unit.
pub fn split_parameter_sets(au: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let mut config = Vec::new();
    let mut rest = Vec::with_capacity(au.len());
    for nal in nal_units(au) {
        match nal_type(nal) {
            Some(7) | Some(8) => config.extend_from_slice(nal),
            _ => rest.extend_from_slice(nal),
        }
    }
    (config, rest)
}

/// Converts XRGB8888 (little endian, B G R X in memory) to NV12 with BT.601
/// limited range coefficients. Width and height must be even. `y` and `uv`
/// start at the destination position, rows are `y_stride` / `uv_stride`
/// bytes apart.
#[allow(clippy::too_many_arguments)]
pub fn xrgb_to_nv12(
    src: &[u8],
    src_stride: usize,
    width: u32,
    height: u32,
    y: &mut [u8],
    y_stride: usize,
    uv: &mut [u8],
    uv_stride: usize,
) {
    let (w, h) = (width as usize, height as usize);
    for row in 0..h {
        let line = &src[row * src_stride..row * src_stride + w * 4];
        let yl = &mut y[row * y_stride..row * y_stride + w];
        for (x, px) in line.chunks_exact(4).enumerate() {
            let (b, g, r) = (px[0] as i32, px[1] as i32, px[2] as i32);
            yl[x] = (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16) as u8;
        }
    }
    for row in (0..h).step_by(2) {
        let l0 = &src[row * src_stride..];
        let l1 = &src[(row + 1) * src_stride..];
        let uvl = &mut uv[(row / 2) * uv_stride..(row / 2) * uv_stride + w];
        for x in (0..w).step_by(2) {
            let mut r = 0;
            let mut g = 0;
            let mut b = 0;
            for p in [&l0[x * 4..x * 4 + 8], &l1[x * 4..x * 4 + 8]] {
                b += p[0] as i32 + p[4] as i32;
                g += p[1] as i32 + p[5] as i32;
                r += p[2] as i32 + p[6] as i32;
            }
            let (r, g, b) = (r / 4, g / 4, b / 4);
            uvl[x] = (((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
            uvl[x + 1] = (((112 * r - 94 * g - 18 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_sets() {
        let au = [0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 3, 0, 0, 1, 0x65, 9, 9];
        let (cfg, rest) = split_parameter_sets(&au);
        assert_eq!(cfg, vec![0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 3]);
        assert_eq!(rest, vec![0, 0, 1, 0x65, 9, 9]);
    }

    #[test]
    fn software_encoder_produces_parameter_sets() {
        let s = EncoderSettings { width: 64, height: 48, fps: 30, bitrate: 500_000 };
        let mut enc = create("software", &s).unwrap();
        let y = vec![128u8; 64 * 48];
        let uv = vec![128u8; 64 * 24];
        let f = Nv12Frame { width: 64, height: 48, y: &y, y_stride: 64, uv: &uv, uv_stride: 64 };
        let first = enc.encode(&f, false).unwrap().unwrap();
        assert!(first.keyframe);
        let cfg = first.config.unwrap();
        assert_eq!(nal_type(nal_units(&cfg)[0]), Some(7));
        assert!(nal_units(&first.data).iter().any(|n| nal_type(n) == Some(5)));
        let second = enc.encode(&f, false).unwrap();
        if let Some(u) = second {
            assert!(u.config.is_none());
        }
        let forced = enc.encode(&f, true).unwrap().unwrap();
        assert!(forced.keyframe);
    }

    #[test]
    fn color_conversion() {
        // white and black 2x2 blocks
        let mut src = vec![0u8; 4 * 2 * 4];
        for px in src[..16].chunks_exact_mut(4) {
            px.copy_from_slice(&[255, 255, 255, 0]);
        }
        let mut y = vec![0; 8];
        let mut uv = vec![0; 4];
        // 4x2 image: first row white, second row black
        xrgb_to_nv12(&src, 16, 4, 2, &mut y, 4, &mut uv, 4);
        assert_eq!(&y[..4], &[235; 4]);
        assert_eq!(&y[4..], &[16; 4]);
        assert!(uv.iter().all(|&c| (127..=129).contains(&c)));
    }
}
