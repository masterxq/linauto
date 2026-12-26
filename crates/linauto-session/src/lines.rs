//! A connection to an application over a socket: one JSON object per line.
//!
//! The application gets its end of the socket over D-Bus. Closing it, also
//! by the end of the program, ends what it asked for.

use std::os::fd::OwnedFd;

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::mpsc;

/// Lines waiting for an application that does not read. One that lets them
/// pile up is disconnected: old values are of no use to it.
const WAITING: usize = 256;
/// Bytes the kernel holds for it in addition.
const SOCKET_BUFFER: libc::c_int = 32 << 10;
/// An application that does not read for this long is disconnected.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(5);
/// Longest line an application may send.
const LONGEST: usize = 64 << 10;

/// Our end of one connection; dropping it closes the socket once what waits
/// is written.
pub struct Lines {
    tx: mpsc::Sender<String>,
}

impl Lines {
    /// Makes a socket pair. `received` gets every line the application sends
    /// and `None` when it is gone. The descriptor is for the application.
    pub fn open(received: impl Fn(Option<Result<Value, String>>) + Send + Sync + 'static) -> std::io::Result<(Self, OwnedFd)> {
        let (ours, theirs) = std::os::unix::net::UnixStream::pair()?;
        ours.set_nonblocking(true)?;
        // SAFETY: the option takes an int.
        unsafe {
            use std::os::fd::AsRawFd;
            libc::setsockopt(ours.as_raw_fd(), libc::SOL_SOCKET, libc::SO_SNDBUF, (&SOCKET_BUFFER as *const libc::c_int).cast(), size_of::<libc::c_int>() as libc::socklen_t);
        }
        let (mut rd, mut wr) = UnixStream::from_std(ours)?.into_split();
        let (tx, mut rx) = mpsc::channel::<String>(WAITING);
        tokio::spawn(async move {
            let write = async {
                while let Some(line) = rx.recv().await {
                    if !tokio::time::timeout(PATIENCE, wr.write_all(line.as_bytes())).await.is_ok_and(|r| r.is_ok()) {
                        break;
                    }
                }
            };
            let read = async {
                let mut buf = Vec::new();
                loop {
                    match rd.read_buf(&mut buf).await {
                        Ok(0) | Err(_) => return,
                        Ok(_) => {}
                    }
                    while let Some(n) = buf.iter().position(|&b| b == b'\n') {
                        let line: Vec<u8> = buf.drain(..=n).collect();
                        if !line.trim_ascii().is_empty() {
                            received(Some(serde_json::from_slice(&line).map_err(|e| e.to_string())));
                        }
                    }
                    if buf.len() > LONGEST {
                        return;
                    }
                }
            };
            tokio::select! {
                _ = write => {}
                _ = read => {}
            }
            received(None);
        });
        Ok((Self { tx }, theirs.into()))
    }

    /// Queues one object; false if the application does not read or is gone.
    pub fn send(&self, v: &Value) -> bool {
        self.send_line(format!("{v}\n"))
    }

    pub fn send_line(&self, line: String) -> bool {
        self.tx.try_send(line).is_ok()
    }
}
