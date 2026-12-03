//! Byte stream to the car.

use anyhow::{Context, Result};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::config::Transport;

pub type Reader = Box<dyn AsyncRead + Unpin + Send>;
pub type Writer = Box<dyn AsyncWrite + Unpin + Send>;

pub async fn open(t: &Transport) -> Result<(Reader, Writer)> {
    match t {
        Transport::Tcp { address } => {
            let s = tokio::net::TcpStream::connect(address).await.with_context(|| format!("connecting to {address}"))?;
            s.set_nodelay(true)?;
            log::info!("connected to {address}");
            let (r, w) = s.into_split();
            Ok((Box::new(r), Box::new(w)))
        }
        Transport::Usb { ep_in, ep_out } => {
            // FunctionFS bulk endpoints: OUT carries data from the car, IN to the car.
            let r = tokio::fs::File::open(ep_out).await.with_context(|| format!("opening {}", ep_out.display()))?;
            let w = tokio::fs::OpenOptions::new()
                .write(true)
                .open(ep_in)
                .await
                .with_context(|| format!("opening {}", ep_in.display()))?;
            log::info!("using USB endpoints {} / {}", ep_out.display(), ep_in.display());
            Ok((Box::new(r), Box::new(w)))
        }
    }
}
