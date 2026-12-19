//! Car audio on systems whose sound server is PulseAudio: one null sink per
//! car audio channel, each read from its monitor by `parec`. The programs
//! of PulseAudio (`pactl`, `parec`) do the work, so that nothing links to
//! the sound server. No microphone.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use anyhow::{Context, Result};
use linauto_protocol::ids::audio_stream;
use linauto_protocol::phone::PcmFormat;
use tokio::sync::mpsc;

pub use crate::audio_api::{AudioEvent, SinkSpec};

/// A monitor delivers silence while nothing plays; after this much of it
/// the stream to the car stops.
const SILENCE_MS: usize = 1500;
/// Length of one read.
const CHUNK_MS: usize = 40;

struct Sink {
    name: &'static str,
    module: String,
    recorder: Child,
    thread: Option<std::thread::JoinHandle<()>>,
}

pub struct Audio {
    sinks: Vec<Sink>,
    /// Default output before the car, restored at the end.
    previous: Option<String>,
    /// Whether the media sink was made the default output.
    default_set: bool,
    state: Option<PathBuf>,
}

fn names(stream: i32) -> Option<(&'static str, &'static str)> {
    match stream {
        audio_stream::MEDIA => Some(("linauto.media", "Car: media")),
        audio_stream::GUIDANCE => Some(("linauto.guidance", "Car: navigation")),
        audio_stream::SYSTEM => Some(("linauto.system", "Car: system sounds")),
        audio_stream::TELEPHONY => Some(("linauto.telephony", "Car: phone")),
        _ => None,
    }
}

const MEDIA: &str = "linauto.media";

fn pactl(args: &[&str]) -> Result<String> {
    let o = Command::new("pactl").env("LC_ALL", "C").args(args).stdin(Stdio::null()).output().context("starting pactl")?;
    anyhow::ensure!(o.status.success(), "pactl {}: {}", args.join(" "), String::from_utf8_lossy(&o.stderr).trim());
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn default_sink() -> Option<String> {
    pactl(&["get-default-sink"]).ok().filter(|s| !s.is_empty())
}

/// Removes sinks left behind by a session that was killed.
fn unload_stale() {
    let Ok(list) = pactl(&["list", "short", "modules"]) else { return };
    for l in list.lines().filter(|l| l.contains("module-null-sink") && l.contains("sink_name=linauto.")) {
        if let Some(id) = l.split_whitespace().next() {
            let _ = pactl(&["unload-module", id]);
        }
    }
}

/// Streams that played on `from` follow to the media sink. Sound servers
/// that keep a stream on the output it started on do not move it with the
/// default output.
fn move_streams(from: &str) {
    let index = |name: &str| {
        let list = pactl(&["list", "short", "sinks"]).ok()?;
        list.lines().find_map(|l| {
            let mut w = l.split_whitespace();
            let id = w.next()?;
            (w.next()? == name).then(|| id.to_string())
        })
    };
    let (Some(from), Ok(list)) = (index(from), pactl(&["list", "short", "sink-inputs"])) else { return };
    for l in list.lines() {
        let mut w = l.split_whitespace();
        if let (Some(id), Some(sink)) = (w.next(), w.next()) {
            if sink == from {
                if let Err(e) = pactl(&["move-sink-input", id, MEDIA]) {
                    log::debug!("{e:#}");
                }
            }
        }
    }
}

fn start_sink(spec: &SinkSpec, name: &'static str, description: &str, events: mpsc::UnboundedSender<AudioEvent>) -> Result<Sink> {
    let (rate, channels) = (spec.format.rate, spec.format.channels);
    let module = pactl(&[
        "load-module",
        "module-null-sink",
        &format!("sink_name={name}"),
        "format=s16le",
        &format!("rate={rate}"),
        &format!("channels={channels}"),
        &format!("sink_properties=device.description='{description}'"),
    ])?;
    let recorder = Command::new("parec")
        .args(["--raw", "--format=s16le", "--client-name=linauto"])
        .arg(format!("--latency-msec={CHUNK_MS}"))
        .arg(format!("--device={name}.monitor"))
        .arg(format!("--rate={rate}"))
        .arg(format!("--channels={channels}"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn();
    let mut recorder = match recorder {
        Ok(r) => r,
        Err(e) => {
            let _ = pactl(&["unload-module", &module]);
            return Err(e).context("starting parec");
        }
    };
    let mut out = recorder.stdout.take().context("output of parec")?;
    let channel = spec.channel;
    let chunk = rate as usize * CHUNK_MS / 1000 * channels as usize * 2;
    let thread = std::thread::Builder::new().name(name.into()).spawn(move || {
        let mut buf = vec![0u8; chunk];
        // Starts silent: the car gets a stream with the first sound.
        let mut silent = SILENCE_MS;
        while out.read_exact(&mut buf).is_ok() {
            if buf.iter().all(|b| *b == 0) {
                if silent >= SILENCE_MS {
                    continue;
                }
                silent += CHUNK_MS;
                if silent >= SILENCE_MS {
                    let _ = events.send(AudioEvent::SinkIdle { channel });
                    continue;
                }
            } else {
                silent = 0;
            }
            if events.send(AudioEvent::Pcm { channel, data: buf.clone() }).is_err() {
                return;
            }
        }
        // Ended by the session, or the sound server went away.
        if silent < SILENCE_MS {
            let _ = events.send(AudioEvent::SinkIdle { channel });
        }
        log::info!("audio sink {name}: recording ended");
    })?;
    log::info!("audio sink {name} for car channel {channel}: {rate} Hz, {channels} ch");
    Ok(Sink { name, module, recorder, thread: Some(thread) })
}

impl Audio {
    /// Creates the sinks; events arrive on `events`. With `default_state`
    /// the media sink becomes the default output until the end (the file
    /// keeps the previous default).
    pub fn start(
        sinks: Vec<SinkSpec>,
        _mic: Option<PcmFormat>,
        events: mpsc::UnboundedSender<AudioEvent>,
        default_state: Option<PathBuf>,
    ) -> Result<Self> {
        // A killed session left its sink as the default; the file then
        // names the real one.
        let mut previous = default_sink().filter(|d| !d.starts_with("linauto."));
        if let Some(f) = &default_state {
            match &previous {
                Some(p) => {
                    let _ = f.parent().map(std::fs::create_dir_all);
                    let _ = std::fs::write(f, p);
                }
                None => previous = std::fs::read_to_string(f).ok().filter(|p| !p.is_empty()),
            }
        }
        unload_stale();
        let mut a = Audio { sinks: Vec::new(), previous, default_set: false, state: default_state };
        for s in &sinks {
            let Some((name, description)) = names(s.stream) else { continue };
            if s.format.bits != 16 || a.sinks.iter().any(|k| k.name == name) {
                continue;
            }
            // On an error `a` is dropped and takes the sinks made so far away.
            a.sinks.push(start_sink(s, name, description, events.clone())?);
        }
        anyhow::ensure!(!a.sinks.is_empty(), "the car offers no 16 bit audio channel");
        if a.state.is_some() && a.sinks.iter().any(|s| s.name == MEDIA) {
            match pactl(&["set-default-sink", MEDIA]) {
                Ok(_) => {
                    a.default_set = true;
                    if let Some(p) = &a.previous {
                        move_streams(p);
                    }
                    log::info!("default output {MEDIA}, before {:?}", a.previous);
                }
                Err(e) => log::warn!("default output: {e:#}"),
            }
        }
        Ok(a)
    }

    pub fn mic_data(&self, _pcm: Vec<u8>) {}
}

impl Drop for Audio {
    fn drop(&mut self) {
        // The previous default returns unless another one was chosen
        // meanwhile.
        if self.default_set && default_sink().as_deref() == Some(MEDIA) {
            if let Some(p) = &self.previous {
                if let Err(e) = pactl(&["set-default-sink", p]) {
                    log::warn!("previous output: {e:#}");
                }
            }
        }
        if let Some(f) = &self.state {
            let _ = std::fs::remove_file(f);
        }
        for s in &mut self.sinks {
            let _ = s.recorder.kill();
            let _ = s.recorder.wait();
            if let Some(t) = s.thread.take() {
                let _ = t.join();
            }
            if let Err(e) = pactl(&["unload-module", &s.module]) {
                log::warn!("removing {}: {e:#}", s.name);
            }
        }
    }
}
