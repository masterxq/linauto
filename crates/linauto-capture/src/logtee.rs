//! Logger that writes to stderr (journal) through env_logger and, once a
//! recording is active, also every line of the linauto crates down to
//! debug level into the text log of the process and into the record of the
//! current car connection.

use std::fs::File;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use log::{LevelFilter, Log, Metadata, Record};

use crate::CarCapture;

struct Tee {
    inner: env_logger::Logger,
    active: AtomicBool,
    file: Mutex<Option<File>>,
    car: Mutex<Option<CarCapture>>,
}

static TEE: OnceLock<Tee> = OnceLock::new();

fn ours(m: &Metadata) -> bool {
    m.level() <= LevelFilter::Debug && m.target().starts_with("linauto")
}

impl Log for Tee {
    fn enabled(&self, m: &Metadata) -> bool {
        self.inner.enabled(m) || (self.active.load(Ordering::Relaxed) && ours(m))
    }

    fn log(&self, r: &Record) {
        if self.inner.matches(r) {
            self.inner.log(r);
        }
        if !self.active.load(Ordering::Relaxed) || !(ours(r.metadata()) || self.inner.matches(r)) {
            return;
        }
        let (mono, real) = (crate::mono_ns(), crate::realtime_ns());
        let text = format!("{:<5} {}: {}", r.level(), r.target(), r.args());
        if let Ok(mut f) = self.file.lock() {
            if let Some(f) = f.as_mut() {
                let line = format!("{} {}.{:06} {text}\n", crate::local_time(real), mono / 1_000_000_000, (mono / 1000) % 1_000_000);
                let _ = f.write_all(line.as_bytes());
            }
        }
        // The recorder may log while it holds its own lock.
        if let Ok(c) = self.car.try_lock() {
            if let Some(c) = c.as_ref() {
                c.log_line(mono, &text);
            }
        }
    }

    fn flush(&self) {
        self.inner.flush();
    }
}

/// Installs the logger. `default_filter` applies when `RUST_LOG` is unset.
pub fn init(default_filter: &str) {
    let inner = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(default_filter))
        .format_timestamp_millis()
        .build();
    let max = inner.filter();
    let tee = TEE.get_or_init(|| Tee { inner, active: AtomicBool::new(false), file: Mutex::new(None), car: Mutex::new(None) });
    if log::set_logger(tee).is_ok() {
        log::set_max_level(max);
    }
}

/// From now on every log line also goes to `file`, starting with a line
/// that relates the monotonic clock to the wall clock.
pub fn record_to(mut file: File) {
    let Some(t) = TEE.get() else { return };
    let _ = writeln!(file, "{} {}", crate::local_time(crate::realtime_ns()), crate::clock_line());
    *t.file.lock().unwrap() = Some(file);
    t.active.store(true, Ordering::Relaxed);
    log::set_max_level(t.inner.filter().max(LevelFilter::Debug));
}

/// Log lines also go into the record of `car` while it is set.
pub fn set_car(car: Option<CarCapture>) {
    if let Some(t) = TEE.get() {
        *t.car.lock().unwrap() = car;
    }
}

/// Writes the text log to the storage device.
pub fn sync() {
    if let Some(t) = TEE.get() {
        if let Ok(f) = t.file.lock() {
            if let Some(f) = f.as_ref() {
                let _ = f.sync_data();
            }
        }
    }
}
