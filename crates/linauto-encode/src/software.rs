//! Software H.264 encoder (OpenH264, constrained baseline).

use anyhow::{Context, Result};
use openh264::encoder::{
    BitRate, Complexity, Encoder, EncoderConfig, FrameRate, FrameType, IntraFramePeriod, Profile, RateControlMode, SpsPpsStrategy,
    UsageType, VuiConfig,
};
use openh264::formats::YUVSlices;
use openh264::OpenH264API;

use crate::{split_parameter_sets, EncodedUnit, EncoderSettings, Nv12Frame, VideoEncoder};

pub struct SoftwareEncoder {
    enc: Encoder,
    width: usize,
    height: usize,
    u: Vec<u8>,
    v: Vec<u8>,
    y: Vec<u8>,
    last_config: Vec<u8>,
}

impl SoftwareEncoder {
    pub fn new(s: &EncoderSettings) -> Result<Self> {
        anyhow::ensure!(s.width % 2 == 0 && s.height % 2 == 0, "frame size must be even");
        // Pictures above 800x480 take the fast mode: the usual one does not
        // reach the picture rate on the small cores of a phone, and the
        // picture is late after every touch.
        let complexity = if s.width * s.height > 800 * 480 { Complexity::Low } else { Complexity::Medium };
        let cfg = EncoderConfig::new()
            .profile(Profile::Baseline)
            .usage_type(UsageType::ScreenContentRealTime)
            .rate_control_mode(RateControlMode::Bitrate)
            .bitrate(BitRate::from_bps(s.bitrate))
            .max_frame_rate(FrameRate::from_hz(s.fps as f32))
            .complexity(complexity)
            .skip_frames(false)
            .sps_pps_strategy(SpsPpsStrategy::ConstantId)
            .intra_frame_period(IntraFramePeriod::from_num_frames(s.fps * 10))
            .vui(VuiConfig::bt601());
        let enc = Encoder::with_api_config(OpenH264API::from_source(), cfg).context("creating OpenH264 encoder")?;
        let (w, h) = (s.width as usize, s.height as usize);
        Ok(Self {
            enc,
            width: w,
            height: h,
            y: vec![0; w * h],
            u: vec![0; w * h / 4],
            v: vec![0; w * h / 4],
            last_config: Vec::new(),
        })
    }
}

impl VideoEncoder for SoftwareEncoder {
    fn name(&self) -> &'static str {
        "openh264"
    }

    fn encode(&mut self, f: &Nv12Frame<'_>, force_keyframe: bool) -> Result<Option<EncodedUnit>> {
        let (w, h) = (self.width, self.height);
        anyhow::ensure!(f.width as usize == w && f.height as usize == h, "frame size changed");
        for row in 0..h {
            self.y[row * w..(row + 1) * w].copy_from_slice(&f.y[row * f.y_stride..row * f.y_stride + w]);
        }
        let cw = w / 2;
        for row in 0..h / 2 {
            let src = &f.uv[row * f.uv_stride..row * f.uv_stride + w];
            for (x, pair) in src.chunks_exact(2).enumerate() {
                self.u[row * cw + x] = pair[0];
                self.v[row * cw + x] = pair[1];
            }
        }
        if force_keyframe {
            self.enc.force_intra_frame();
        }
        let yuv = YUVSlices::new((&self.y, &self.u, &self.v), (w, h), (w, cw, cw));
        let bs = self.enc.encode(&yuv).context("encoding frame")?;
        let keyframe = matches!(bs.frame_type(), FrameType::IDR | FrameType::I);
        if matches!(bs.frame_type(), FrameType::Skip | FrameType::Invalid) {
            return Ok(None);
        }
        let au = bs.to_vec();
        let (config, data) = split_parameter_sets(&au);
        let config = if !config.is_empty() && config != self.last_config {
            self.last_config = config.clone();
            Some(config)
        } else {
            None
        };
        Ok(Some(EncodedUnit { config, data, keyframe }))
    }
}
