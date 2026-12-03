//! Message layer: framing, reassembly and TLS for one connection.

use crate::frame::{self, Assembler, FrameDecoder, FLAG_CONTROL, FLAG_ENCRYPTED};
use crate::ids::control;
use crate::tls::{Tls, TlsConfig, TlsInfo};
use crate::Error;

/// A complete message (id already split off).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub channel: u8,
    /// Channel control message (channel open/close on a service channel).
    pub control: bool,
    pub id: u16,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkEvent {
    Message(Message),
    /// The TLS handshake has completed.
    Secure(TlsInfo),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Phone side: TLS server.
    Phone,
    /// Head unit side: TLS client.
    HeadUnit,
}

pub struct Link {
    tls: Tls,
    decoder: FrameDecoder,
    assembler: Assembler,
    out: Vec<u8>,
}

impl Link {
    pub fn new(role: Role, tls: &TlsConfig) -> Result<Self, Error> {
        let tls = match role {
            Role::Phone => Tls::server(tls)?,
            Role::HeadUnit => Tls::client(tls)?,
        };
        Ok(Self { tls, decoder: FrameDecoder::new(), assembler: Assembler::default(), out: Vec::new() })
    }

    pub fn secure(&self) -> bool {
        self.tls.established()
    }

    /// Starts the TLS handshake (client side).
    pub fn start_handshake(&mut self) -> Result<(), Error> {
        self.tls.handshake(&[])?;
        self.flush_handshake()
    }

    fn flush_handshake(&mut self) -> Result<(), Error> {
        let hs = self.tls.take_output();
        if !hs.is_empty() {
            self.send_clear(0, false, control::TLS_HANDSHAKE, &hs)?;
        }
        Ok(())
    }

    /// Processes bytes from the transport.
    pub fn feed(&mut self, data: &[u8]) -> Result<Vec<LinkEvent>, Error> {
        self.decoder.push(data);
        let mut events = Vec::new();
        while let Some(f) = self.decoder.next_frame() {
            let position = f.position();
            let control_flag = f.control();
            let body = if f.encrypted() { self.tls.open(&f.body)? } else { f.body };
            let Some(msg) = self.assembler.push(f.channel, position, body)? else { continue };
            if msg.len() < 2 {
                return Err(Error::Framing("message shorter than its id"));
            }
            let id = u16::from_be_bytes([msg[0], msg[1]]);
            let payload = msg[2..].to_vec();
            if f.channel == 0 && id == control::TLS_HANDSHAKE && !control_flag {
                let was = self.tls.established();
                let done = self.tls.handshake(&payload)?;
                self.flush_handshake()?;
                if done && !was {
                    events.push(LinkEvent::Secure(self.tls.info()));
                }
                continue;
            }
            events.push(LinkEvent::Message(Message { channel: f.channel, control: control_flag, id, payload }));
        }
        Ok(events)
    }

    /// Queues a message; encrypted once the handshake is complete.
    pub fn send(&mut self, channel: u8, control: bool, id: u16, body: &[u8]) -> Result<(), Error> {
        if self.tls.established() {
            self.send_sealed(channel, control, id, body)
        } else {
            self.send_clear(channel, control, id, body)
        }
    }

    pub fn send_clear(&mut self, channel: u8, control: bool, id: u16, body: &[u8]) -> Result<(), Error> {
        let payload = with_id(id, body);
        let flags = if control { FLAG_CONTROL } else { 0 };
        frame::write_message(&mut self.out, channel, flags, &payload, |c| Ok(c.to_vec()))
    }

    fn send_sealed(&mut self, channel: u8, control: bool, id: u16, body: &[u8]) -> Result<(), Error> {
        let payload = with_id(id, body);
        let flags = FLAG_ENCRYPTED | if control { FLAG_CONTROL } else { 0 };
        let tls = &mut self.tls;
        frame::write_message(&mut self.out, channel, flags, &payload, |c| tls.seal(c))
    }

    /// Bytes to write to the transport.
    pub fn take_output(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.out)
    }

    pub fn has_output(&self) -> bool {
        !self.out.is_empty()
    }
}

fn with_id(id: u16, body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(body.len() + 2);
    v.extend_from_slice(&id.to_be_bytes());
    v.extend_from_slice(body);
    v
}
