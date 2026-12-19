//! configfs gadgets: the normal gadget of the system with the probe
//! function, and the accessory gadget.

use std::ffi::CString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

pub const CONFIGFS: &str = "/sys/kernel/config/usb_gadget";
pub const UDC_CLASS: &str = "/sys/class/udc";

/// FunctionFS instance names (global in the kernel).
pub const PROBE_FUNCTION: &str = "linauto_probe";
pub const ACCESSORY_FUNCTION: &str = "linauto_acc";

/// Vendor and product id of a device in accessory mode.
pub const ACCESSORY_VID: u16 = 0x18d1;
pub const ACCESSORY_PID: u16 = 0x2d00;

fn write(path: impl AsRef<Path>, value: &str) -> Result<()> {
    let p = path.as_ref();
    fs::write(p, value).with_context(|| format!("writing {} to {}", value.trim_end(), p.display()))
}

fn read(path: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn mkdir(path: impl AsRef<Path>) -> Result<()> {
    let p = path.as_ref();
    match fs::create_dir(p) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => Err(e).with_context(|| format!("creating {}", p.display())),
        _ => Ok(()),
    }
}

fn rmdir(path: impl AsRef<Path>) {
    let p = path.as_ref();
    if let Err(e) = fs::remove_dir(p) {
        if e.kind() != io::ErrorKind::NotFound {
            log::warn!("removing {}: {e}", p.display());
        }
    }
}

#[derive(Debug, Clone)]
pub struct Gadget {
    pub dir: PathBuf,
}

impl Gadget {
    pub fn new(name: &str) -> Self {
        Gadget { dir: Path::new(CONFIGFS).join(name) }
    }

    pub fn name(&self) -> String {
        self.dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    pub fn exists(&self) -> bool {
        self.dir.is_dir()
    }

    pub fn udc(&self) -> Option<String> {
        read(self.dir.join("UDC")).filter(|s| !s.is_empty())
    }

    pub fn bind(&self, udc: &str) -> Result<()> {
        write(self.dir.join("UDC"), udc)?;
        log::info!("gadget {} bound to {udc}", self.name());
        Ok(())
    }

    pub fn unbind(&self) -> Result<()> {
        if self.udc().is_some() {
            write(self.dir.join("UDC"), "\n")?;
            log::info!("gadget {} unbound", self.name());
        }
        Ok(())
    }

    /// The first configuration (configfs lists them in name order).
    pub fn config(&self) -> Result<PathBuf> {
        let mut c: Vec<PathBuf> = fs::read_dir(self.dir.join("configs"))
            .with_context(|| format!("reading configurations of {}", self.dir.display()))?
            .flatten()
            .map(|e| e.path())
            .collect();
        c.sort();
        c.into_iter().next().with_context(|| format!("gadget {} has no configuration", self.name()))
    }

    pub fn function_dir(&self, ffs_name: &str) -> PathBuf {
        self.dir.join("functions").join(format!("ffs.{ffs_name}"))
    }

    pub fn is_linked(&self, ffs_name: &str) -> bool {
        self.config().map(|c| c.join(format!("ffs.{ffs_name}")).symlink_metadata().is_ok()).unwrap_or(false)
    }

    pub fn link(&self, ffs_name: &str) -> Result<()> {
        if !self.is_linked(ffs_name) {
            let link = self.config()?.join(format!("ffs.{ffs_name}"));
            std::os::unix::fs::symlink(self.function_dir(ffs_name), &link)
                .with_context(|| format!("linking {}", link.display()))?;
        }
        Ok(())
    }

    pub fn unlink(&self, ffs_name: &str) -> Result<()> {
        if self.is_linked(ffs_name) {
            let link = self.config()?.join(format!("ffs.{ffs_name}"));
            fs::remove_file(&link).with_context(|| format!("removing {}", link.display()))?;
        }
        Ok(())
    }
}

/// Controllers present.
pub fn controllers() -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(UDC_CLASS)
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// Gadgets in configfs except `skip`.
pub fn gadgets(skip: &str) -> Vec<Gadget> {
    let mut v: Vec<Gadget> = fs::read_dir(CONFIGFS)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().is_dir() && e.file_name() != skip)
                .map(|e| Gadget { dir: e.path() })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| a.dir.cmp(&b.dir));
    v
}

/// Finds the normal gadget and its controller. `None` while the system has
/// not set up its gadget yet.
pub fn find_system_gadget(gadget: &str, udc: &str, accessory: &str) -> Option<(Gadget, String)> {
    let candidates = if gadget == "auto" { gadgets(accessory) } else { vec![Gadget::new(gadget)] };
    for g in &candidates {
        if let Some(u) = g.udc() {
            if udc == "auto" || u == udc {
                return Some((g.clone(), u));
            }
        }
    }
    if gadget != "auto" && candidates[0].exists() {
        let u = if udc == "auto" { controllers().into_iter().next()? } else { udc.to_string() };
        return Some((candidates[0].clone(), u));
    }
    None
}

fn is_mounted(path: &Path) -> bool {
    let Ok(m) = fs::read_to_string("/proc/self/mountinfo") else { return false };
    let p = path.to_string_lossy();
    m.lines().any(|l| l.split(' ').nth(4) == Some(&*p))
}

pub fn mount_functionfs(dev: &str, path: &Path) -> Result<()> {
    fs::create_dir_all(path).with_context(|| format!("creating {}", path.display()))?;
    if is_mounted(path) {
        return Ok(());
    }
    let src = CString::new(dev)?;
    let dst = CString::new(path.as_os_str().as_encoded_bytes())?;
    let fstype = CString::new("functionfs")?;
    if unsafe { libc::mount(src.as_ptr(), dst.as_ptr(), fstype.as_ptr(), libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC, std::ptr::null()) } != 0 {
        return Err(io::Error::last_os_error()).with_context(|| format!("mounting FunctionFS {dev} on {}", path.display()));
    }
    Ok(())
}

pub fn unmount(path: &Path) {
    if is_mounted(path) {
        let p = CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
        if unsafe { libc::umount2(p.as_ptr(), libc::MNT_DETACH) } != 0 {
            log::warn!("unmounting {}: {}", path.display(), io::Error::last_os_error());
        }
    }
    let _ = fs::remove_dir(path);
}

/// Strings and ids of the accessory gadget.
pub struct AccessoryIds<'a> {
    pub manufacturer: &'a str,
    pub product: &'a str,
    pub serial: &'a str,
}

/// Creates the accessory gadget with its FunctionFS function (not linked
/// yet: FunctionFS needs its descriptors first).
pub fn create_accessory(g: &Gadget, ids: &AccessoryIds<'_>) -> Result<()> {
    if g.udc().is_some() {
        bail!("accessory gadget {} is bound already", g.name());
    }
    mkdir(&g.dir)?;
    write(g.dir.join("idVendor"), &format!("0x{ACCESSORY_VID:04x}"))?;
    write(g.dir.join("idProduct"), &format!("0x{ACCESSORY_PID:04x}"))?;
    write(g.dir.join("bcdUSB"), "0x0200")?;
    write(g.dir.join("bcdDevice"), "0x0100")?;
    let s = g.dir.join("strings/0x409");
    mkdir(&s)?;
    write(s.join("manufacturer"), ids.manufacturer)?;
    write(s.join("product"), ids.product)?;
    write(s.join("serialnumber"), ids.serial)?;
    let c = g.dir.join("configs/c.1");
    mkdir(&c)?;
    mkdir(c.join("strings/0x409"))?;
    write(c.join("strings/0x409/configuration"), "accessory")?;
    write(c.join("MaxPower"), "500")?;
    mkdir(g.function_dir(ACCESSORY_FUNCTION))?;
    Ok(())
}

pub fn remove_accessory(g: &Gadget) {
    if !g.exists() {
        return;
    }
    let _ = g.unbind();
    let _ = g.unlink(ACCESSORY_FUNCTION);
    rmdir(g.function_dir(ACCESSORY_FUNCTION));
    rmdir(g.dir.join("configs/c.1/strings/0x409"));
    rmdir(g.dir.join("configs/c.1"));
    rmdir(g.dir.join("strings/0x409"));
    rmdir(&g.dir);
}

pub fn remove_function(g: &Gadget, ffs_name: &str) {
    rmdir(g.function_dir(ffs_name));
}

/// Serial number of a gadget (English strings).
pub fn product(g: &Gadget) -> Option<String> {
    read(g.dir.join("strings/0x409/product"))
}

/// Sets the product name; only an unbound gadget takes it.
pub fn set_product(g: &Gadget, name: &str) -> Result<()> {
    write(g.dir.join("strings/0x409/product"), name)
}

pub fn serial(g: &Gadget) -> Option<String> {
    read(g.dir.join("strings/0x409/serialnumber")).filter(|s| !s.is_empty())
}

/// State kept for `--cleanup` after an unclean exit.
pub struct State {
    pub gadget: String,
    pub udc: String,
}

impl State {
    pub fn save(&self, path: &Path) -> Result<()> {
        write(path, &format!("gadget={}\nudc={}\n", self.gadget, self.udc))
    }

    pub fn load(path: &Path) -> Option<State> {
        let s = fs::read_to_string(path).ok()?;
        let get = |k: &str| s.lines().find_map(|l| l.strip_prefix(k).and_then(|v| v.strip_prefix('='))).map(str::to_string);
        Some(State { gadget: get("gadget")?, udc: get("udc")? })
    }
}
