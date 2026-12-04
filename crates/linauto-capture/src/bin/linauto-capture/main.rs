//! linauto-capture: reads the records of car connections.
//!
//! `dump` prints every record in time order with the messages decoded,
//! `summary` condenses a connection into a few lines: how far it got, the
//! car, its services and how it ended.

mod decode;
mod summary;
mod tlsrec;
mod wire;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result};
use linauto_capture::format::{DIR_RX, Record};

const USAGE: &str = "usage: linauto-capture dump [--wire] [--no-media] <car directory|messages.cap>
       linauto-capture summary <car directory>...";

fn main() -> ExitCode {
    // Output into a closed pipe ends the program quietly.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("dump") => dump_cmd(&args[1..]),
        Some("summary") => summary_cmd(&args[1..]),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("linauto-capture: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn cap_path(p: &Path) -> PathBuf {
    if p.is_dir() { p.join("messages.cap") } else { p.to_path_buf() }
}

/// Records of a connection and a note about a cut-off end.
pub fn load(p: &Path) -> Result<(Vec<Record>, Option<String>)> {
    let f = cap_path(p);
    let data = std::fs::read(&f).with_context(|| format!("reading {}", f.display()))?;
    Ok(linauto_capture::read_records(&data))
}

/// Converts monotonic stamps to local time using the clock record.
pub struct Clock {
    base: Option<(u64, u64)>,
    first: u64,
}

impl Clock {
    pub fn new(recs: &[Record]) -> Self {
        let base = recs.iter().find_map(|r| match r {
            Record::Meta { text, .. } if text.starts_with("clock ") => {
                let v = |k: &str| text.split_whitespace().find_map(|w| w.strip_prefix(k)).and_then(|x| x.parse::<u64>().ok());
                Some((v("mono_ns=")?, v("realtime_ns=")?))
            }
            _ => None,
        });
        Clock { base, first: recs.first().map(|r| r.time()).unwrap_or(0) }
    }

    pub fn local(&self, t: u64) -> String {
        match self.base {
            Some((m, r)) => linauto_capture::local_time((r as i128 + t as i128 - m as i128).max(0) as u64),
            None => format!("mono {}.{:06}", t / 1_000_000_000, (t / 1000) % 1_000_000),
        }
    }

    /// Time of day with milliseconds.
    pub fn short(&self, t: u64) -> String {
        let l = self.local(t);
        l.get(11..23).map(String::from).unwrap_or(l)
    }

    /// Seconds since the first record.
    pub fn rel(&self, t: u64) -> f64 {
        (t as f64 - self.first as f64) / 1e9
    }
}

fn dump_cmd(args: &[String]) -> Result<()> {
    let mut wire_all = false;
    let mut media = true;
    let mut path = None;
    for a in args {
        match a.as_str() {
            "--wire" => wire_all = true,
            "--no-media" => media = false,
            _ => path = Some(PathBuf::from(a)),
        }
    }
    let path = path.context(USAGE)?;
    let (recs, tail) = load(&path)?;
    let clock = Clock::new(&recs);
    let mut dec = decode::Decoder::new(&recs);
    for r in &recs {
        let t = r.time();
        let head = format!("{} +{:.6}", clock.short(t), clock.rel(t));
        match r {
            Record::Meta { text, .. } => println!("{head} META {text}"),
            Record::Log { text, .. } => println!("{head} LOG  {text}"),
            Record::Raw { dir, data, .. } => {
                println!("{head} RAW  {} {} bytes: {}", if *dir == DIR_RX { "RX" } else { "TX" }, data.len(), wire::hex(data, 96))
            }
            Record::BadFrame { channel, flags, error, body, .. } => {
                println!("{head} BAD  ch{channel} flags {flags:#04x}: {error}; body {}", wire::hex(body, 96))
            }
            Record::Message { dir, channel, flags, len, body, .. } => {
                let d = dec.describe(*dir, *channel, *flags, *len, body, wire_all);
                if !media && d.media {
                    continue;
                }
                let dir = if *dir == DIR_RX { "RX" } else { "TX" };
                println!("{head} {dir}   {}", d.lines[0]);
                for l in &d.lines[1..] {
                    println!("{:>width$}{l}", "", width = head.len() + 8);
                }
            }
        }
    }
    if let Some(t) = tail {
        println!("end of file: {t}");
    }
    Ok(())
}

fn summary_cmd(args: &[String]) -> Result<()> {
    anyhow::ensure!(!args.is_empty(), "{USAGE}");
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            println!();
        }
        let p = Path::new(a);
        let (recs, tail) = load(p)?;
        for l in summary::summarize(p, &recs, tail.as_deref()) {
            println!("{l}");
        }
    }
    Ok(())
}
