//! Configuration of the gadget service (`/etc/linauto/usbd.toml`, then
//! `/etc/linauto/usbd.d/*.toml` in name order; later files override keys).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// A FunctionFS function in the normal gadget answers the accessory
    /// requests of the car.
    Probe,
    /// No function in the normal gadget; a session switches to accessory
    /// mode on request.
    Manual,
    Off,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub mode: Mode,
    /// USB device controller, or "auto": the one the normal gadget is bound
    /// to, else the first one.
    pub udc: String,
    /// configfs gadget of the system (USB network, serial console), or
    /// "auto": the gadget bound to the controller.
    pub gadget: String,
    /// Name of the accessory gadget this service creates.
    pub accessory_gadget: String,
    pub socket: PathBuf,
    /// Directory for the FunctionFS mounts and the state file.
    pub run_dir: PathBuf,
    /// Users allowed to take the car connection. Empty: the user of the
    /// active session on seat0.
    pub allowed_uids: Vec<u32>,
    pub accessory: Accessory,
    /// The normal gadget carries the product name of the accessory device
    /// while the probe function is in it: a car shows the name it saw first.
    pub name_gadget: bool,
    /// Seconds the car has to open the accessory interface after the
    /// switch, and to come back after a reset, before the normal gadget
    /// returns.
    pub accessory_timeout: u64,
    pub reattach_timeout: u64,
    pub capture: Capture,
}

/// Text log of every control request and state change, for analysis.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Capture {
    pub enabled: bool,
    pub dir: PathBuf,
    /// Upper bound of the directory; the oldest logs go.
    pub max_total_mb: u64,
}

impl Default for Capture {
    fn default() -> Self {
        Capture { enabled: false, dir: "/var/log/linauto".into(), max_total_mb: 50 }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Accessory {
    pub manufacturer: String,
    /// Product name; empty: the host name.
    pub product: String,
    /// Serial number; empty: the one of the normal gadget.
    pub serial: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            mode: Mode::Probe,
            udc: "auto".into(),
            gadget: "auto".into(),
            accessory_gadget: "linauto".into(),
            socket: linauto_ipc::usbd::SOCKET.into(),
            run_dir: "/run/linauto".into(),
            allowed_uids: Vec::new(),
            accessory: Accessory::default(),
            name_gadget: true,
            accessory_timeout: 10,
            reattach_timeout: 3,
            capture: Capture::default(),
        }
    }
}

impl Default for Accessory {
    fn default() -> Self {
        Accessory { manufacturer: "Linux".into(), product: String::new(), serial: String::new() }
    }
}

fn merge(base: &mut toml::Table, over: toml::Table) {
    for (k, v) in over {
        match (base.get_mut(&k), v) {
            (Some(toml::Value::Table(b)), toml::Value::Table(o)) => merge(b, o),
            (_, v) => {
                base.insert(k, v);
            }
        }
    }
}

impl Config {
    pub fn load(explicit: Option<&Path>) -> Result<Config> {
        let mut files = Vec::new();
        if let Some(p) = explicit {
            files.push(p.to_path_buf());
        } else {
            files.push(PathBuf::from("/etc/linauto/usbd.toml"));
            if let Ok(rd) = std::fs::read_dir("/etc/linauto/usbd.d") {
                let mut extra: Vec<PathBuf> =
                    rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "toml")).collect();
                extra.sort();
                files.extend(extra);
            }
        }
        let mut table = toml::Table::new();
        for f in &files {
            match std::fs::read_to_string(f) {
                Ok(s) => merge(&mut table, s.parse().with_context(|| format!("parsing {}", f.display()))?),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && explicit.is_none() => {}
                Err(e) => return Err(e).with_context(|| format!("reading {}", f.display())),
            }
        }
        Ok(toml::Value::Table(table).try_into().context("configuration")?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_override() {
        let mut t: toml::Table = "mode = \"probe\"\n[accessory]\nproduct = \"A\"\n".parse().unwrap();
        merge(&mut t, "allowed_uids = [1000]\n[accessory]\nserial = \"1\"\n".parse().unwrap());
        let c: Config = toml::Value::Table(t).try_into().unwrap();
        assert_eq!(c.mode, Mode::Probe);
        assert_eq!(c.allowed_uids, vec![1000]);
        assert_eq!((c.accessory.product.as_str(), c.accessory.serial.as_str()), ("A", "1"));
        assert_eq!(c.accessory.manufacturer, "Linux");
        assert!(toml::Value::Table("bogus = 1".parse().unwrap()).try_into::<Config>().is_err());
    }
}
