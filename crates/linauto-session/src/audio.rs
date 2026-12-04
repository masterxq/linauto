//! PipeWire nodes for the car audio: one sink per car audio channel and a
//! source for the car microphone. Runs the PipeWire main loop in its own
//! thread.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use anyhow::Result;
use linauto_protocol::ids::audio_stream;
use linauto_protocol::phone::PcmFormat;
use pipewire as pw;
use pw::spa;
use pw::spa::pod::Pod;
use pw::stream::{StreamBox, StreamFlags, StreamState};
use tokio::sync::mpsc;

use crate::defaultsink::DefaultSink;

/// Events from the PipeWire thread.
#[derive(Debug)]
pub enum AudioEvent {
    /// PCM written by applications to the sink of a car channel.
    Pcm { channel: u8, data: Vec<u8> },
    /// A sink stopped being used.
    SinkIdle { channel: u8 },
    /// An application started or stopped recording from the microphone.
    MicWanted(bool),
}

enum Command {
    MicData(Vec<u8>),
    Quit,
}

pub struct SinkSpec {
    pub channel: u8,
    pub stream: i32,
    pub format: PcmFormat,
}

pub struct Audio {
    tx: pw::channel::Sender<Command>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Audio {
    /// Creates the nodes; events arrive on `events`. With `default_state`
    /// the media sink becomes the default output until the end (the file
    /// keeps the previous default).
    pub fn start(
        sinks: Vec<SinkSpec>,
        mic: Option<PcmFormat>,
        events: mpsc::UnboundedSender<AudioEvent>,
        default_state: Option<std::path::PathBuf>,
    ) -> Result<Self> {
        let (tx, rx) = pw::channel::channel::<Command>();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
        let thread = std::thread::Builder::new().name("pipewire".into()).spawn(move || {
            if let Err(e) = run(sinks, mic, events, rx, &ready_tx, default_state) {
                let _ = ready_tx.send(Err(format!("{e:#}")));
            }
        })?;
        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Self { tx, thread: Some(thread) }),
            Ok(Err(e)) => anyhow::bail!("PipeWire: {e}"),
            Err(_) => anyhow::bail!("PipeWire thread ended"),
        }
    }

    /// Queues microphone samples received from the car.
    pub fn mic_data(&self, pcm: Vec<u8>) {
        let _ = self.tx.send(Command::MicData(pcm));
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn describe(stream: i32) -> (&'static str, &'static str, &'static str) {
    match stream {
        audio_stream::MEDIA => ("linauto.media", "Car: media", "Music"),
        audio_stream::GUIDANCE => ("linauto.guidance", "Car: navigation", "Navigation"),
        audio_stream::SYSTEM => ("linauto.system", "Car: system sounds", "Notification"),
        audio_stream::TELEPHONY => ("linauto.telephony", "Car: phone", "Phone"),
        _ => ("linauto.audio", "Car: audio", "Music"),
    }
}

fn format_param(f: PcmFormat) -> Result<Vec<u8>> {
    let mut info = spa::param::audio::AudioInfoRaw::new();
    info.set_format(spa::param::audio::AudioFormat::S16LE);
    info.set_rate(f.rate);
    info.set_channels(f.channels);
    let mut position = [0; spa::param::audio::MAX_CHANNELS];
    if f.channels == 1 {
        position[0] = spa::sys::SPA_AUDIO_CHANNEL_MONO;
    } else {
        position[0] = spa::sys::SPA_AUDIO_CHANNEL_FL;
        position[1] = spa::sys::SPA_AUDIO_CHANNEL_FR;
    }
    info.set_position(position);
    let obj = spa::pod::Value::Object(spa::pod::Object {
        type_: spa::sys::SPA_TYPE_OBJECT_Format,
        id: spa::sys::SPA_PARAM_EnumFormat,
        properties: info.into(),
    });
    Ok(spa::pod::serialize::PodSerializer::serialize(std::io::Cursor::new(Vec::new()), &obj)
        .map_err(|e| anyhow::anyhow!("format: {e:?}"))?
        .0
        .into_inner())
}

fn run(
    sinks: Vec<SinkSpec>,
    mic: Option<PcmFormat>,
    events: mpsc::UnboundedSender<AudioEvent>,
    rx: pw::channel::Receiver<Command>,
    ready: &std::sync::mpsc::Sender<Result<(), String>>,
    default_state: Option<std::path::PathBuf>,
) -> Result<()> {
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let core = context.connect_rc(None)?;

    let has_media = sinks.iter().any(|s| s.stream == audio_stream::MEDIA && s.format.bits == 16);
    let default_sink = match default_state.filter(|_| has_media) {
        Some(f) => match DefaultSink::new(&core, "linauto.media", f) {
            Ok(d) => Some(Rc::new(d)),
            Err(e) => {
                log::warn!("default output: {e}");
                None
            }
        },
        None => None,
    };
    // Round trips: 1 lists the globals, 2 brings the metadata properties,
    // 3 confirms the restored default before the end.
    let seqs: Rc<RefCell<[Option<pw::spa::utils::result::AsyncSeq>; 3]>> = Rc::new(RefCell::new([None; 3]));
    if default_sink.is_some() {
        seqs.borrow_mut()[0] = Some(core.sync(0)?);
    }
    let _core_listener = {
        let (seqs, core2, ds) = (seqs.clone(), core.clone(), default_sink.clone());
        core.add_listener_local()
            .done(move |id, seq| {
                if id != pw::core::PW_ID_CORE {
                    return;
                }
                let s = *seqs.borrow();
                if s[0] == Some(seq) {
                    seqs.borrow_mut()[1] = core2.sync(0).ok();
                } else if s[1] == Some(seq) {
                    if let Some(d) = &ds {
                        d.on_ready();
                    }
                } else if s[2] == Some(seq) {
                    seqs.borrow_mut()[2] = None;
                }
            })
            .register()
    };

    let mut keep = Vec::new();
    for s in sinks {
        if s.format.bits != 16 {
            log::warn!("channel {}: {} bit audio not supported", s.channel, s.format.bits);
            continue;
        }
        let (name, desc, role) = describe(s.stream);
        // Preferred by the session manager when no output is configured as
        // the default.
        let priority = if s.stream == audio_stream::MEDIA { "2000" } else { "0" };
        let props = pw::properties::properties! {
            *pw::keys::MEDIA_TYPE => "Audio",
            *pw::keys::MEDIA_CLASS => "Audio/Sink",
            *pw::keys::NODE_NAME => name,
            *pw::keys::NODE_DESCRIPTION => desc,
            *pw::keys::MEDIA_ROLE => role,
            *pw::keys::PRIORITY_SESSION => priority,
            "node.virtual" => "true",
        };
        let stream = StreamBox::new(&core, name, props)?;
        let channel = s.channel;
        let ev = events.clone();
        let ev2 = events.clone();
        let listener = stream
            .add_local_listener_with_user_data(())
            .state_changed(move |_, _, old, new| {
                log::debug!("sink {channel}: {old:?} -> {new:?}");
                if matches!(new, StreamState::Paused | StreamState::Unconnected) && matches!(old, StreamState::Streaming) {
                    let _ = ev2.send(AudioEvent::SinkIdle { channel });
                }
            })
            .process(move |stream, _| {
                if let Some(mut buffer) = stream.dequeue_buffer() {
                    let datas = buffer.datas_mut();
                    if let Some(d) = datas.first_mut() {
                        let size = d.chunk().size() as usize;
                        let offset = d.chunk().offset() as usize;
                        if let Some(bytes) = d.data() {
                            let end = (offset + size).min(bytes.len());
                            if end > offset {
                                let _ = ev.send(AudioEvent::Pcm { channel, data: bytes[offset..end].to_vec() });
                            }
                        }
                    }
                }
            })
            .register()?;
        let param = format_param(s.format)?;
        let mut params = [Pod::from_bytes(&param).expect("valid pod")];
        stream.connect(spa::utils::Direction::Input, None, StreamFlags::MAP_BUFFERS, &mut params)?;
        log::info!("audio sink {name} for car channel {channel}: {} Hz, {} ch", s.format.rate, s.format.channels);
        keep.push((stream, listener));
    }

    let mic_buf: Rc<RefCell<VecDeque<u8>>> = Rc::new(RefCell::new(VecDeque::new()));
    let mut mic_keep = None;
    if let Some(f) = mic {
        let props = pw::properties::properties! {
            *pw::keys::MEDIA_TYPE => "Audio",
            *pw::keys::MEDIA_CLASS => "Audio/Source",
            *pw::keys::NODE_NAME => "linauto.microphone",
            *pw::keys::NODE_DESCRIPTION => "Car: microphone",
            "node.virtual" => "true",
        };
        let stream = StreamBox::new(&core, "linauto.microphone", props)?;
        let buf = mic_buf.clone();
        let ev = events.clone();
        let frame = (f.channels as usize) * 2;
        let max_buffered = (f.rate as usize) * frame / 2;
        let listener = stream
            .add_local_listener_with_user_data(())
            .state_changed(move |_, _, old, new| {
                log::debug!("microphone: {old:?} -> {new:?}");
                match new {
                    StreamState::Streaming => {
                        let _ = ev.send(AudioEvent::MicWanted(true));
                    }
                    StreamState::Paused | StreamState::Unconnected if matches!(old, StreamState::Streaming) => {
                        let _ = ev.send(AudioEvent::MicWanted(false));
                    }
                    _ => {}
                }
            })
            .process(move |stream, _| {
                let Some(mut buffer) = stream.dequeue_buffer() else { return };
                let datas = buffer.datas_mut();
                let Some(d) = datas.first_mut() else { return };
                let mut q = buf.borrow_mut();
                // Keep the latency bounded if the reader is slower than the car.
                while q.len() > max_buffered {
                    q.drain(..frame);
                }
                let n = if let Some(out) = d.data() {
                    let n = out.len() / frame * frame;
                    let avail = q.len().min(n);
                    for (o, b) in out.iter_mut().zip(q.drain(..avail)) {
                        *o = b;
                    }
                    out[avail..n].fill(0);
                    n
                } else {
                    0
                };
                let chunk = d.chunk_mut();
                *chunk.offset_mut() = 0;
                *chunk.stride_mut() = frame as i32;
                *chunk.size_mut() = n as u32;
            })
            .register()?;
        let param = format_param(f)?;
        let mut params = [Pod::from_bytes(&param).expect("valid pod")];
        stream.connect(spa::utils::Direction::Output, None, StreamFlags::MAP_BUFFERS, &mut params)?;
        log::info!("audio source linauto.microphone: {} Hz, {} ch", f.rate, f.channels);
        mic_keep = Some((stream, listener));
    }

    let ml = mainloop.clone();
    let buf = mic_buf.clone();
    let _attached = rx.attach(mainloop.loop_(), move |cmd| match cmd {
        Command::MicData(d) => buf.borrow_mut().extend(d),
        Command::Quit => ml.quit(),
    });
    let _ = ready.send(Ok(()));
    mainloop.run();
    // Put the previous default output back and wait for the server to take
    // it, at most 500 ms.
    if default_sink.as_ref().is_some_and(|d| d.restore()) {
        seqs.borrow_mut()[2] = core.sync(0).ok();
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
        while seqs.borrow()[2].is_some() {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                log::warn!("default output: no answer from PipeWire");
                break;
            }
            mainloop.loop_().iterate(pw::loop_::Timeout::Finite(left));
        }
    }
    drop(mic_keep);
    drop(keep);
    Ok(())
}
