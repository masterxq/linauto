//! Sources of the encoded car display stream.

use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use linauto_encode::{EncoderSettings, Nv12Frame};
use linauto_ipc::{Decoder, ToCompositor, ToSession};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

/// Handle to a running video source.
pub struct VideoSource {
    pub commands: mpsc::UnboundedSender<ToCompositor>,
    pub output: mpsc::Receiver<ToSession>,
    child: Option<Child>,
    /// The session end of the socket to the compositor.
    socket: Option<OwnedFd>,
}

impl VideoSource {
    pub fn send(&self, msg: ToCompositor) {
        let _ = self.commands.send(msg);
    }

    /// Whether this is a compositor process that still runs and listens.
    pub fn reusable(&mut self) -> bool {
        self.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))) && !self.commands.is_closed()
    }

    /// Drops output that arrived for an earlier car.
    pub fn drain(&mut self) {
        while self.output.try_recv().is_ok() {}
    }
}

impl Drop for VideoSource {
    fn drop(&mut self) {
        if let Some(fd) = &self.socket {
            // The socket halves belong to tasks that do not run while this
            // blocks: shut it down so the compositor sees its end now.
            unsafe { libc::shutdown(fd.as_raw_fd(), libc::SHUT_RDWR) };
        }
        if let Some(mut c) = self.child.take() {
            // The compositor exits when the socket closes; give it a moment.
            let deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline {
                if let Ok(Some(_)) = c.try_wait() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// Starts the compositor with one end of a socket pair as fd 3.
pub fn spawn_compositor(argv: &[String], history: Option<(&std::path::Path, u64)>) -> Result<VideoSource> {
    let (ours, theirs) = std::os::unix::net::UnixStream::pair()?;
    let theirs: OwnedFd = theirs.into();
    let fd = theirs.as_raw_fd();
    let mut cmd = Command::new(argv.first().context("empty compositor command")?);
    cmd.args(&argv[1..]).env(linauto_ipc::FD_ENV, "3");
    match history {
        Some((path, max)) => cmd.env(linauto_capture::logtee::HISTORY_ENV, linauto_capture::logtee::history_env(path, max)),
        None => cmd.env_remove(linauto_capture::logtee::HISTORY_ENV),
    };
    // SAFETY: only async-signal-safe calls between fork and exec.
    unsafe {
        cmd.pre_exec(move || {
            if libc::dup2(fd, 3) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = cmd.spawn().with_context(|| format!("starting {}", argv[0]))?;
    drop(theirs);
    let control: OwnedFd = ours.try_clone()?.into();
    ours.set_nonblocking(true)?;
    let stream = tokio::net::UnixStream::from_std(ours)?;
    let (mut rd, mut wr) = stream.into_split();

    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<ToCompositor>();
    let (out_tx, out_rx) = mpsc::channel::<ToSession>(8);
    tokio::spawn(async move {
        while let Some(m) = cmd_rx.recv().await {
            if wr.write_all(&m.encode()).await.is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        let mut dec = Decoder::<ToSession>::default();
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            let n = match rd.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            dec.push(&buf[..n]);
            loop {
                match dec.next() {
                    Ok(Some(m)) => {
                        if out_tx.send(m).await.is_err() {
                            return;
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        log::error!("compositor sent an invalid message: {e}");
                        return;
                    }
                }
            }
        }
        log::warn!("compositor connection closed");
    });
    Ok(VideoSource { commands: cmd_tx, output: out_rx, child: Some(child), socket: Some(control) })
}

/// Built-in test picture: moving colour bars and a running block, encoded
/// with the configured encoder. Runs in its own thread.
pub fn test_pattern() -> VideoSource {
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<ToCompositor>();
    let (out_tx, out_rx) = mpsc::channel::<ToSession>(8);
    std::thread::spawn(move || {
        let mut st: Option<PatternState> = None;
        let mut running = false;
        let mut credit = 0u32;
        let mut keyframe = false;
        let mut next = Instant::now();
        let t0 = Instant::now();
        loop {
            // Handle commands; block when nothing can be produced.
            let msg = if running && credit > 0 && st.is_some() {
                let now = Instant::now();
                if now < next {
                    std::thread::sleep(next - now);
                }
                cmd_rx.try_recv().ok()
            } else {
                match cmd_rx.blocking_recv() {
                    Some(m) => Some(m),
                    None => return,
                }
            };
            if let Some(m) = msg {
                match m {
                    ToCompositor::Configure { width, height, fps, encoder, .. } => {
                        let s = EncoderSettings { width, height, fps, bitrate: width * height * fps / 8 };
                        match linauto_encode::create(&encoder, &s) {
                            Ok(enc) => {
                                log::info!("test pattern {width}x{height}@{fps} with encoder {}", enc.name());
                                st = Some(PatternState::new(width, height, fps, enc));
                            }
                            Err(e) => log::error!("encoder: {e:#}"),
                        }
                    }
                    ToCompositor::Start => {
                        running = true;
                        keyframe = true;
                    }
                    ToCompositor::Stop => running = false,
                    ToCompositor::Credit(n) => credit += n,
                    ToCompositor::SetCredit(n) => credit = n,
                    ToCompositor::Keyframe => keyframe = true,
                    _ => {}
                }
                continue;
            }
            let Some(s) = st.as_mut() else { continue };
            let ts = t0.elapsed().as_micros() as u64;
            match s.frame(keyframe) {
                Ok(Some(u)) => {
                    keyframe = false;
                    if let Some(c) = u.config {
                        if out_tx.blocking_send(ToSession::CodecConfig(c)).is_err() {
                            return;
                        }
                    }
                    credit -= 1;
                    if out_tx.blocking_send(ToSession::Picture { timestamp_us: ts, keyframe: u.keyframe, data: u.data }).is_err() {
                        return;
                    }
                }
                Ok(None) => {}
                Err(e) => log::error!("encoding test pattern: {e:#}"),
            }
            // Keep a fixed schedule; resynchronise after a longer stall.
            let period = Duration::from_micros(1_000_000 / s.fps as u64);
            next += period;
            let now = Instant::now();
            if next + period < now {
                next = now;
            }
        }
    });
    VideoSource { commands: cmd_tx, output: out_rx, child: None, socket: None }
}

struct PatternState {
    w: u32,
    h: u32,
    fps: u32,
    n: u64,
    rgb: Vec<u8>,
    y: Vec<u8>,
    uv: Vec<u8>,
    enc: Box<dyn linauto_encode::VideoEncoder>,
}

impl PatternState {
    fn new(w: u32, h: u32, fps: u32, enc: Box<dyn linauto_encode::VideoEncoder>) -> Self {
        let n = (w * h) as usize;
        Self { w, h, fps, n: 0, rgb: vec![0; n * 4], y: vec![0; n], uv: vec![0; n / 2], enc }
    }

    fn frame(&mut self, key: bool) -> Result<Option<linauto_encode::EncodedUnit>> {
        const BARS: [[u8; 3]; 7] =
            [[192, 192, 192], [0, 192, 192], [192, 192, 0], [0, 192, 0], [192, 0, 192], [0, 0, 192], [192, 0, 0]];
        let (w, h) = (self.w as usize, self.h as usize);
        let shift = (self.n as usize * 4) % w;
        let block = ((self.n as usize * 8) % (w - h / 4), h * 3 / 4);
        for yy in 0..h {
            for xx in 0..w {
                let bar = BARS[((xx + shift) % w) * 7 / w];
                let inside = xx >= block.0 && xx < block.0 + h / 4 && yy >= block.1;
                let c = if inside { [255, 255, 255] } else { bar };
                let o = (yy * w + xx) * 4;
                self.rgb[o] = c[2];
                self.rgb[o + 1] = c[1];
                self.rgb[o + 2] = c[0];
            }
        }
        self.n += 1;
        let c = self.enc.colorimetry();
        linauto_encode::xrgb_to_nv12(&self.rgb, w * 4, self.w, self.h, &mut self.y, w, &mut self.uv, w, c);
        let f = Nv12Frame { width: self.w, height: self.h, y: &self.y, y_stride: w, uv: &self.uv, uv_stride: w };
        self.enc.encode(&f, key)
    }
}
