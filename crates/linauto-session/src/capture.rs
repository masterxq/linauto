//! Recording of car connections (`[capture]` in the configuration).

use std::path::PathBuf;
use std::sync::OnceLock;

use linauto_capture::format::{DIR_RX, DIR_TX};
use linauto_capture::{CarCapture, CarSettings, logtee, store};
use linauto_protocol::link::Direction;

use crate::config::{Capture, Config};

/// Text log of this process, kept when old recordings are removed.
static PROCESS_LOG: OnceLock<PathBuf> = OnceLock::new();

/// Starts the text log of the process when recording is enabled.
pub fn start(cfg: &Capture) {
    if !cfg.enabled {
        return;
    }
    if let Err(e) = store::ensure_root(&cfg.dir) {
        log::warn!("recording directory {}: {e}", cfg.dir.display());
        return;
    }
    store::prune(&cfg.dir, cfg.max_total_mb << 20, &[]);
    let p = store::new_path(&cfg.dir, "session", ".log");
    match store::create_new(&p, 0o600) {
        Ok(f) => {
            logtee::record_to(f);
            log::info!("recording car connections in {}", cfg.dir.display());
            let _ = PROCESS_LOG.set(p);
        }
        Err(e) => log::warn!("recording not possible: {}: {e}", p.display()),
    }
}

/// Opens the record of a new car connection.
pub fn car(cfg: &Capture, origin: &str, full: &Config) -> Option<CarCapture> {
    if !cfg.enabled {
        return None;
    }
    let keep: Vec<&std::path::Path> = PROCESS_LOG.get().map(|p| p.as_path()).into_iter().collect();
    for p in store::prune(&cfg.dir, cfg.max_total_mb << 20, &keep) {
        log::info!("old recording removed: {}", p.display());
    }
    let settings = CarSettings { video_seconds: cfg.video_seconds, max_bytes: cfg.max_connection_mb << 20, raw_bytes: cfg.raw_kb << 10 };
    match CarCapture::create(&cfg.dir, settings) {
        Ok(c) => {
            let release = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
            c.meta(origin);
            c.meta(&format!("linauto-session {} on kernel {}", env!("CARGO_PKG_VERSION"), release.trim()));
            c.meta(&format!(
                "device name {:?}; video max {}x{}@{} encoder {} converter {}; audio {} microphone {}; peer verify {:?}; policy require_unlock {} project_while_locked {}",
                full.device_name,
                full.video.max_width,
                full.video.max_height,
                full.video.max_fps,
                full.video.encoder,
                full.video.converter,
                full.audio.enabled,
                full.audio.microphone,
                full.peer.verify,
                full.policy.require_unlock,
                full.policy.project_while_locked
            ));
            logtee::set_car(Some(c.clone()));
            log::info!("recording this connection in {}", c.dir().display());
            Some(c)
        }
        Err(e) => {
            log::warn!("recording of the connection not possible: {e}");
            None
        }
    }
}

/// Closes the record of a connection with its result.
pub fn finish(c: &CarCapture, r: &anyhow::Result<()>) {
    let end = match r {
        Ok(()) => "end: session ended normally".to_string(),
        Err(e) => format!("end: {e:#}"),
    };
    logtee::set_car(None);
    c.finish(&end);
    logtee::sync();
}

/// Passes the messages of the connection to the record.
pub struct Tap(pub CarCapture);

impl linauto_protocol::link::Tap for Tap {
    fn message(&mut self, dir: Direction, channel: u8, flags: u8, body: &[u8]) {
        let d = if dir == Direction::Rx { DIR_RX } else { DIR_TX };
        self.0.message(d, channel, flags, body);
    }

    fn bad_frame(&mut self, channel: u8, flags: u8, body: &[u8], error: &str) {
        self.0.bad_frame(channel, flags, body, error);
    }
}
