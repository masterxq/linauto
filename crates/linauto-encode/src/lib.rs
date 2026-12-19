//! Video encoders for the car display stream.
//!
//! The car expects H.264 constrained baseline, with the parameter sets
//! (SPS/PPS) delivered separately before the first picture. Encoders take
//! NV12 frames, the format hardware encoders consume directly. A
//! [`Pipeline`] takes XRGB8888 pictures and converts them on a V4L2
//! converter or on the CPU.

pub mod convert;
mod dmabuf;
mod pipeline;
mod software;
pub mod v4l2;

use anyhow::Result;

pub use pipeline::{Canvas, Conversion, FMT_ARGB8888, Frame, FrameLayout, Pipeline, PipelineTimes, StepStart, StepTime, thread_cpu_time};
pub use v4l2::SourceLayout;
pub use convert::FMT_XRGB8888;
pub use software::SoftwareEncoder;

/// Y'CbCr matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Matrix {
    Bt601,
    Bt709,
}

/// Y'CbCr encoding of the pictures, as signalled in the stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colorimetry {
    pub matrix: Matrix,
    pub full_range: bool,
}

impl Colorimetry {
    pub const BT601_LIMITED: Self = Self { matrix: Matrix::Bt601, full_range: false };
}

impl std::fmt::Display for Colorimetry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let m = match self.matrix {
            Matrix::Bt601 => "BT.601",
            Matrix::Bt709 => "BT.709",
        };
        write!(f, "{m} {} range", if self.full_range { "full" } else { "limited" })
    }
}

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

/// The encoder marked every picture of a longer run as failed; opening it
/// again sets it up anew.
#[derive(Debug)]
pub struct EncoderFailing {
    pub card: String,
    pub pictures: u32,
}

impl std::fmt::Display for EncoderFailing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {} pictures in a row with the error flag", self.card, self.pictures)
    }
}

impl std::error::Error for EncoderFailing {}

#[derive(Debug, Clone)]
pub struct EncoderSettings {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u32,
}

pub trait VideoEncoder: Send {
    fn name(&self) -> &'static str;
    /// Y'CbCr encoding the stream signals; frames must use it.
    fn colorimetry(&self) -> Colorimetry {
        Colorimetry::BT601_LIMITED
    }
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

/// Profile and level of the first H.264 sequence parameter set in `data`
/// (Annex B): profile_idc, the constraint flags and level_idc.
pub fn h264_profile_level(data: &[u8]) -> Option<(u8, u8, u8)> {
    nal_units(data).into_iter().find_map(|n| {
        let start = if n.starts_with(&[0, 0, 0, 1]) { 4 } else { 3 };
        let body = n.get(start..)?;
        (body.len() >= 4 && body[0] & 0x1f == 7).then(|| (body[1], body[2], body[3]))
    })
}

/// Splits an Annex B access unit into NAL units, keeping start codes.
/// Zero bytes after a unit (trailing_zero_8bits, e.g. the padding of an
/// encoder's header buffer) are dropped: a NAL unit never ends with a zero
/// byte, its last byte holds the RBSP stop bit or a cabac_zero_word.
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
        let mut e = starts.get(k + 1).map(|n| n.0).unwrap_or(data.len());
        while e > starts[k].1 && data[e - 1] == 0 {
            e -= 1;
        }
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

/// Fixed point (16 fractional bits) RGB -> Y'CbCr coefficients.
struct Coefficients {
    y: [i32; 3],
    cb: [i32; 3],
    cr: [i32; 3],
    y_offset: i32,
}

impl Coefficients {
    fn new(c: Colorimetry) -> Self {
        let (kr, kb) = match c.matrix {
            Matrix::Bt601 => (0.299, 0.114),
            Matrix::Bt709 => (0.2126, 0.0722),
        };
        let (sy, sc, y_offset) = if c.full_range { (1.0, 1.0, 0) } else { (219.0 / 255.0, 224.0 / 255.0, 16) };
        let q = |v: f64| (v * 65536.0).round() as i32;
        // Rows sum exactly to the scale (Y) or zero (Cb, Cr): grey stays
        // grey without rounding drift.
        let (yr, yb) = (q(kr * sy), q(kb * sy));
        let y = [yr, q(sy) - yr - yb, yb];
        let (cbr, cbb) = (q(-kr / (2.0 * (1.0 - kb)) * sc), q(0.5 * sc));
        let (crr, crb) = (q(0.5 * sc), q(-kb / (2.0 * (1.0 - kr)) * sc));
        Self { y, cb: [cbr, -cbr - cbb, cbb], cr: [crr, -crr - crb, crb], y_offset }
    }
}

/// The RGB to Y'CbCr conversion `c` for a shader: per output component
/// (Y', Cb, Cr) the factors of R, G and B and the offset, for values
/// normalised to 0..1 (8-bit value / 255). Same rounding of the factors as
/// the CPU conversion.
pub fn ycbcr_rows(c: Colorimetry) -> [[f32; 4]; 3] {
    let k = Coefficients::new(c);
    let f = |v: i32| v as f32 / 65536.0;
    [
        [f(k.y[0]), f(k.y[1]), f(k.y[2]), k.y_offset as f32 / 255.0],
        [f(k.cb[0]), f(k.cb[1]), f(k.cb[2]), 128.0 / 255.0],
        [f(k.cr[0]), f(k.cr[1]), f(k.cr[2]), 128.0 / 255.0],
    ]
}

/// Converts XRGB8888 (little endian, B G R X in memory) to NV12 with the
/// Y'CbCr encoding `c`; chroma is the mean of each 2x2 block. Width and
/// height must be even. `y` and `uv` start at the destination position,
/// rows are `y_stride` / `uv_stride` bytes apart.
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
    c: Colorimetry,
) {
    // Larger pictures: two halves at the same time.
    let top = height as usize / 4 * 2;
    if width * height < 640 * 480 || top == 0 {
        return convert_rows(src, src_stride, width, height, y, y_stride, uv, uv_stride, c);
    }
    let (y0, y1) = y.split_at_mut(top * y_stride);
    let (uv0, uv1) = uv.split_at_mut(top / 2 * uv_stride);
    std::thread::scope(|s| {
        s.spawn(move || convert_rows(src, src_stride, width, top as u32, y0, y_stride, uv0, uv_stride, c));
        convert_rows(&src[top * src_stride..], src_stride, width, height - top as u32, y1, y_stride, uv1, uv_stride, c);
    });
}

#[allow(clippy::too_many_arguments)]
fn convert_rows(
    src: &[u8],
    src_stride: usize,
    width: u32,
    height: u32,
    y: &mut [u8],
    y_stride: usize,
    uv: &mut [u8],
    uv_stride: usize,
    c: Colorimetry,
) {
    const ROUND: i32 = 1 << 15;
    let k = Coefficients::new(c);
    let (w, h) = (width as usize, height as usize);
    for row in 0..h {
        let line = &src[row * src_stride..row * src_stride + w * 4];
        let yl = &mut y[row * y_stride..row * y_stride + w];
        for (x, px) in line.chunks_exact(4).enumerate() {
            let (b, g, r) = (px[0] as i32, px[1] as i32, px[2] as i32);
            yl[x] = (((k.y[0] * r + k.y[1] * g + k.y[2] * b + ROUND) >> 16) + k.y_offset) as u8;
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
            // Sums of four pixels: two more fractional bits.
            uvl[x] = (((k.cb[0] * r + k.cb[1] * g + k.cb[2] * b + (ROUND << 2)) >> 18) + 128).clamp(0, 255) as u8;
            uvl[x + 1] = (((k.cr[0] * r + k.cr[1] * g + k.cr[2] * b + (ROUND << 2)) >> 18) + 128).clamp(0, 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_equal_whole() {
        let (w, h) = (1280usize, 722usize);
        let src: Vec<u8> = (0..w * h * 4).map(|i| (i * 31 + i / 977) as u8).collect();
        let c = Colorimetry::BT601_LIMITED;
        let (mut y, mut uv) = (vec![0; w * h], vec![0; w * h / 2]);
        let (mut y2, mut uv2) = (y.clone(), uv.clone());
        xrgb_to_nv12(&src, w * 4, w as u32, h as u32, &mut y, w, &mut uv, w, c);
        convert_rows(&src, w * 4, w as u32, h as u32, &mut y2, w, &mut uv2, w, c);
        assert!(y == y2 && uv == uv2);
    }

    #[test]
    fn split_sets() {
        let au = [0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 3, 0, 0, 1, 0x65, 9, 9];
        let (cfg, rest) = split_parameter_sets(&au);
        assert_eq!(cfg, vec![0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 3]);
        assert_eq!(rest, vec![0, 0, 1, 0x65, 9, 9]);
    }

    #[test]
    fn padding_after_parameter_sets_is_dropped() {
        // Header buffer as the MT6785 encoder fills it: SPS, PPS, zero padding.
        let mut au = vec![0, 0, 0, 1, 0x67, 0x42, 0x40, 0x28, 0, 0, 0, 1, 0x68, 0xca, 0x43, 0xc8];
        au.extend(std::iter::repeat_n(0, 92));
        let (cfg, rest) = split_parameter_sets(&au);
        assert_eq!(cfg, vec![0, 0, 0, 1, 0x67, 0x42, 0x40, 0x28, 0, 0, 0, 1, 0x68, 0xca, 0x43, 0xc8]);
        assert!(rest.is_empty());
        // Zero bytes inside a unit stay.
        let au = [0, 0, 1, 0x65, 0, 0, 3, 0, 7, 0, 0];
        assert_eq!(nal_units(&au), vec![&[0, 0, 1, 0x65, 0, 0, 3, 0, 7][..]]);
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
    fn profile_level() {
        let config = [0, 0, 0, 1, 0x67, 66, 0xc0, 31, 0x8c, 0, 0, 0, 1, 0x68, 0xce];
        assert_eq!(h264_profile_level(&config), Some((66, 0xc0, 31)));
        assert_eq!(h264_profile_level(&[0, 0, 1, 0x68, 0xce, 0x3c]), None);
    }

    #[test]
    fn shader_rows() {
        let [y, cb, cr] = ycbcr_rows(Colorimetry::BT601_LIMITED);
        let apply = |r: [f32; 4], c: [f32; 3]| ((r[0] * c[0] + r[1] * c[1] + r[2] * c[2] + r[3]) * 255.0).round();
        assert_eq!(apply(y, [1.0, 1.0, 1.0]), 235.0);
        assert_eq!(apply(y, [0.0, 0.0, 0.0]), 16.0);
        assert_eq!(apply(cb, [0.5, 0.5, 0.5]), 128.0);
        assert_eq!(apply(cr, [1.0, 1.0, 1.0]), 128.0);
        assert_eq!(apply(cb, [0.0, 0.0, 1.0]), 240.0);
        assert_eq!(apply(cr, [1.0, 0.0, 0.0]), 240.0);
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
        xrgb_to_nv12(&src, 16, 4, 2, &mut y, 4, &mut uv, 4, Colorimetry::BT601_LIMITED);
        assert_eq!(&y[..4], &[235; 4]);
        assert_eq!(&y[4..], &[16; 4]);
        assert!(uv.iter().all(|&c| c == 128));
    }

    /// Primaries against the defining equations, rounded.
    #[test]
    fn color_matrices() {
        let cases = [
            (Colorimetry::BT601_LIMITED, [255, 0, 0], [81, 90, 240]),
            (Colorimetry::BT601_LIMITED, [0, 255, 0], [145, 54, 34]),
            (Colorimetry::BT601_LIMITED, [0, 0, 255], [41, 240, 110]),
            (Colorimetry { matrix: Matrix::Bt709, full_range: false }, [255, 0, 0], [63, 102, 240]),
            (Colorimetry { matrix: Matrix::Bt709, full_range: false }, [0, 0, 255], [32, 240, 118]),
            (Colorimetry { matrix: Matrix::Bt601, full_range: true }, [255, 0, 0], [76, 85, 255]),
            (Colorimetry { matrix: Matrix::Bt601, full_range: true }, [255, 255, 255], [255, 128, 128]),
        ];
        for (c, [r, g, b], want) in cases {
            let src: Vec<u8> = (0..4).flat_map(|_| [b, g, r, 0]).collect();
            let (mut y, mut uv) = ([0u8; 4], [0u8; 2]);
            xrgb_to_nv12(&src, 8, 2, 2, &mut y, 2, &mut uv, 2, c);
            assert_eq!([y[0], uv[0], uv[1]], want, "{c} rgb {r},{g},{b}");
        }
    }
}
