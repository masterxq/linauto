//! What every audio backend gives the session.

use linauto_protocol::phone::PcmFormat;

/// Events from the audio backend.
#[derive(Debug)]
#[cfg_attr(not(feature = "pipewire"), allow(dead_code))]
pub enum AudioEvent {
    /// PCM written by applications to the sink of a car channel.
    Pcm { channel: u8, data: Vec<u8> },
    /// A sink stopped being used.
    SinkIdle { channel: u8 },
    /// An application started or stopped recording from the microphone.
    MicWanted(bool),
}

/// A car audio channel that gets a sink.
#[cfg_attr(not(any(feature = "pipewire", feature = "pulseaudio")), allow(dead_code))]
pub struct SinkSpec {
    pub channel: u8,
    pub stream: i32,
    pub format: PcmFormat,
}
