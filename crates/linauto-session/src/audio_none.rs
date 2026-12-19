//! Stand-in for builds without an audio backend: no car audio.

use anyhow::Result;
use linauto_protocol::phone::PcmFormat;
use tokio::sync::mpsc;

pub use crate::audio_api::{AudioEvent, SinkSpec};

pub struct Audio;

impl Audio {
    pub fn start(
        _sinks: Vec<SinkSpec>,
        _mic: Option<PcmFormat>,
        _events: mpsc::UnboundedSender<AudioEvent>,
        _default_state: Option<std::path::PathBuf>,
    ) -> Result<Self> {
        anyhow::bail!("built without an audio backend")
    }

    pub fn mic_data(&self, _pcm: Vec<u8>) {}
}
