//! linauto-ident: creates a phone identity (certificate and key).
//!
//! Without options a private CA and a phone certificate signed by it are
//! written to the output directory. Existing files are not overwritten.

use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use linauto_protocol::identity;

fn write_new(path: &Path, data: &[u8], mode: u32) -> Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)
        .with_context(|| format!("creating {}", path.display()))?;
    f.write_all(data)?;
    Ok(())
}

fn main() -> Result<()> {
    let mut out: Option<PathBuf> = None;
    let mut name = "linauto phone".to_string();
    let mut days = 3650u32;
    let mut self_signed = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-o" | "--output" => out = Some(args.next().context("--output needs a directory")?.into()),
            "--name" => name = args.next().context("--name needs a value")?,
            "--days" => days = args.next().context("--days needs a value")?.parse()?,
            "--self-signed" => self_signed = true,
            "-h" | "--help" => {
                println!("usage: linauto-ident [--output DIR] [--name CN] [--days N] [--self-signed]");
                return Ok(());
            }
            other => anyhow::bail!("unknown argument {other}"),
        }
    }
    let out = match out {
        Some(o) => o,
        None => std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .context("no HOME")?
            .join("linauto/identity"),
    };
    std::fs::create_dir_all(&out)?;
    let phone = if self_signed {
        identity::create_self_signed(&name, days)?
    } else {
        let ca = identity::create_ca(&format!("{name} CA"), days)?;
        write_new(&out.join("ca.crt"), &ca.cert_pem, 0o644)?;
        identity::create_signed(&name, days, &ca)?
    };
    write_new(&out.join("phone.key"), &phone.key_pem, 0o600)?;
    write_new(&out.join("phone.crt"), &phone.cert_pem, 0o644)?;
    println!("identity written to {}", out.display());
    Ok(())
}
