//! Restart of a service after its package was updated.
//!
//! The services are not restarted by the package: that would end the
//! connection to a car. They look themselves whether their program file was
//! replaced while no car is connected, and exit with [`RESTART`], on which
//! systemd starts the new version.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// Exit status asking for the restart (`RestartForceExitStatus=`).
pub const RESTART: u8 = 75;

/// How often a waiting service looks.
pub const EVERY: Duration = Duration::from_secs(60);

/// Age of the new file from which on the update counts as finished: the
/// packages it came with are unpacked one after the other.
const SETTLED: Duration = Duration::from_secs(30);

/// The path of a program file that was replaced, from the target of
/// `/proc/self/exe`.
fn replaced_path(exe: &Path) -> Option<PathBuf> {
    exe.to_str()?.strip_suffix(" (deleted)").map(PathBuf::from)
}

/// Whether another version of this program is installed since it was
/// started. Always false outside of systemd: nothing would start it again.
pub fn installed() -> bool {
    use std::os::unix::fs::MetadataExt;
    if std::env::var_os("INVOCATION_ID").is_none() {
        return false;
    }
    let Some(path) = std::fs::read_link("/proc/self/exe").ok().as_deref().and_then(replaced_path) else { return false };
    // Gone without a successor: the package was removed. The change time
    // is that of the installation, not of the build.
    let Ok(m) = std::fs::metadata(&path) else { return false };
    let changed = std::time::UNIX_EPOCH + Duration::from_secs(m.ctime().max(0) as u64);
    changed.elapsed().is_ok_and(|age| age >= SETTLED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaced() {
        assert_eq!(replaced_path(Path::new("/usr/bin/x (deleted)")), Some(PathBuf::from("/usr/bin/x")));
        assert_eq!(replaced_path(Path::new("/usr/bin/x")), None);
    }
}
