//! TLS records carried in the handshake messages: record and handshake
//! types, offered and chosen parameters, certificates, alerts.

use crate::wire::hex;

pub fn cipher_name(c: u16) -> String {
    let n = match c {
        0x002f => "RSA-AES128-SHA",
        0x0035 => "RSA-AES256-SHA",
        0x003c => "RSA-AES128-SHA256",
        0x003d => "RSA-AES256-SHA256",
        0x009c => "RSA-AES128-GCM-SHA256",
        0x009d => "RSA-AES256-GCM-SHA384",
        0x009e => "DHE-RSA-AES128-GCM-SHA256",
        0x009f => "DHE-RSA-AES256-GCM-SHA384",
        0x00ff => "EMPTY-RENEGOTIATION-INFO-SCSV",
        0x1301 => "TLS13-AES128-GCM-SHA256",
        0x1302 => "TLS13-AES256-GCM-SHA384",
        0x1303 => "TLS13-CHACHA20-POLY1305-SHA256",
        0x5600 => "FALLBACK-SCSV",
        0xc009 => "ECDHE-ECDSA-AES128-SHA",
        0xc00a => "ECDHE-ECDSA-AES256-SHA",
        0xc013 => "ECDHE-RSA-AES128-SHA",
        0xc014 => "ECDHE-RSA-AES256-SHA",
        0xc023 => "ECDHE-ECDSA-AES128-SHA256",
        0xc024 => "ECDHE-ECDSA-AES256-SHA384",
        0xc027 => "ECDHE-RSA-AES128-SHA256",
        0xc028 => "ECDHE-RSA-AES256-SHA384",
        0xc02b => "ECDHE-ECDSA-AES128-GCM-SHA256",
        0xc02c => "ECDHE-ECDSA-AES256-GCM-SHA384",
        0xc02f => "ECDHE-RSA-AES128-GCM-SHA256",
        0xc030 => "ECDHE-RSA-AES256-GCM-SHA384",
        0xcca8 => "ECDHE-RSA-CHACHA20-POLY1305",
        0xcca9 => "ECDHE-ECDSA-CHACHA20-POLY1305",
        _ => return format!("{c:#06x}"),
    };
    n.into()
}

pub fn alert_name(d: u8) -> &'static str {
    match d {
        0 => "close_notify",
        10 => "unexpected_message",
        20 => "bad_record_mac",
        22 => "record_overflow",
        40 => "handshake_failure",
        42 => "bad_certificate",
        43 => "unsupported_certificate",
        44 => "certificate_revoked",
        45 => "certificate_expired",
        46 => "certificate_unknown",
        47 => "illegal_parameter",
        48 => "unknown_ca",
        49 => "access_denied",
        50 => "decode_error",
        51 => "decrypt_error",
        70 => "protocol_version",
        71 => "insufficient_security",
        80 => "internal_error",
        86 => "inappropriate_fallback",
        90 => "user_canceled",
        100 => "no_renegotiation",
        109 => "missing_extension",
        110 => "unsupported_extension",
        112 => "unrecognized_name",
        116 => "certificate_required",
        120 => "no_application_protocol",
        _ => "?",
    }
}

fn version(v: u16) -> String {
    match v {
        0x0300 => "SSLv3".into(),
        0x0301 => "TLSv1.0".into(),
        0x0302 => "TLSv1.1".into(),
        0x0303 => "TLSv1.2".into(),
        0x0304 => "TLSv1.3".into(),
        _ => format!("{v:#06x}"),
    }
}

fn ext_name(t: u16) -> String {
    let n = match t {
        0 => "server_name",
        5 => "status_request",
        10 => "supported_groups",
        11 => "ec_point_formats",
        13 => "signature_algorithms",
        16 => "alpn",
        18 => "signed_certificate_timestamp",
        21 => "padding",
        22 => "encrypt_then_mac",
        23 => "extended_master_secret",
        35 => "session_ticket",
        43 => "supported_versions",
        45 => "psk_key_exchange_modes",
        51 => "key_share",
        0xff01 => "renegotiation_info",
        _ => return t.to_string(),
    };
    n.into()
}

struct Cursor<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Cursor<'a> {
    fn u8(&mut self) -> Option<u8> {
        let v = *self.b.get(self.p)?;
        self.p += 1;
        Some(v)
    }
    fn u16(&mut self) -> Option<u16> {
        let v = self.b.get(self.p..self.p + 2)?;
        self.p += 2;
        Some(u16::from_be_bytes([v[0], v[1]]))
    }
    fn u24(&mut self) -> Option<usize> {
        let v = self.b.get(self.p..self.p + 3)?;
        self.p += 3;
        Some(((v[0] as usize) << 16) | ((v[1] as usize) << 8) | v[2] as usize)
    }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let v = self.b.get(self.p..self.p.checked_add(n)?)?;
        self.p += n;
        Some(v)
    }
}

fn u16_list(b: &[u8]) -> Vec<u16> {
    b.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect()
}

fn extensions(c: &mut Cursor) -> Vec<String> {
    let mut out = Vec::new();
    let Some(total) = c.u16() else { return out };
    let Some(b) = c.take(total as usize) else { return out };
    let mut e = Cursor { b, p: 0 };
    while let (Some(t), Some(n)) = (e.u16(), e.u16()) {
        let Some(d) = e.take(n as usize) else { break };
        let detail = match t {
            0 => d.get(5..).map(|s| format!("={:?}", String::from_utf8_lossy(s))).unwrap_or_default(),
            10 | 13 => {
                let l = d.get(2..).map(u16_list).unwrap_or_default();
                format!("=[{}]", l.iter().map(|x| format!("{x:04x}")).collect::<Vec<_>>().join(","))
            }
            43 => {
                let l = d.get(1..).map(u16_list).unwrap_or_else(|| u16_list(d));
                format!("=[{}]", l.iter().map(|x| version(*x)).collect::<Vec<_>>().join(","))
            }
            16 => format!("={}", hex(d, 40)),
            _ if !d.is_empty() && d.len() <= 8 => format!("={}", hex(d, 8)),
            _ => String::new(),
        };
        out.push(format!("{}{detail}", ext_name(t)));
    }
    out
}

fn certificate_lines(der: &[u8]) -> Vec<String> {
    let Ok(c) = openssl::x509::X509::from_der(der) else {
        return vec![format!("unparsable certificate ({} bytes)", der.len())];
    };
    let name = |n: &openssl::x509::X509NameRef| {
        n.entries()
            .map(|e| format!("{}={}", e.object().nid().short_name().unwrap_or("?"), String::from_utf8_lossy(e.data().as_slice())))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let key = c
        .public_key()
        .map(|k| format!("{:?} {} bit", k.id(), k.bits()))
        .unwrap_or_else(|_| "?".into());
    let fp = c.digest(openssl::hash::MessageDigest::sha256()).map(|d| hex(&d, 32)).unwrap_or_default();
    vec![
        format!("subject: {}", name(c.subject_name())),
        format!("issuer: {}", name(c.issuer_name())),
        format!("valid: {} .. {}", c.not_before(), c.not_after()),
        format!("key: {key}, signature: {}", c.signature_algorithm().object()),
        format!("sha256: {fp}"),
    ]
}

/// One direction of the TLS byte stream.
#[derive(Default)]
pub struct TlsStream {
    buf: Vec<u8>,
    hs: Vec<u8>,
    encrypted: bool,
    /// Alerts seen in this direction (level, description).
    pub alerts: Vec<(u8, u8)>,
    pub cipher_suites: Vec<u16>,
    pub chosen: Option<(u16, u16)>,
    pub certificates: Vec<Vec<String>>,
}

impl TlsStream {
    /// Feeds bytes; returns a description of each complete record.
    pub fn feed(&mut self, data: &[u8]) -> Vec<String> {
        self.buf.extend_from_slice(data);
        let mut out = Vec::new();
        loop {
            if self.buf.len() < 5 {
                break;
            }
            let (ty, ver, len) = (self.buf[0], u16::from_be_bytes([self.buf[1], self.buf[2]]), u16::from_be_bytes([self.buf[3], self.buf[4]]) as usize);
            if self.buf.len() < 5 + len {
                break;
            }
            let frag: Vec<u8> = self.buf[5..5 + len].to_vec();
            self.buf.drain(..5 + len);
            match ty {
                20 => {
                    out.push(format!("record {} change_cipher_spec", version(ver)));
                    self.encrypted = true;
                }
                21 if !self.encrypted && frag.len() >= 2 => {
                    self.alerts.push((frag[0], frag[1]));
                    let level = if frag[0] == 2 { "fatal" } else { "warning" };
                    out.push(format!("record {} alert {level} {} ({})", version(ver), alert_name(frag[1]), frag[1]));
                }
                21 => out.push(format!("record {} encrypted alert ({len} bytes)", version(ver))),
                22 if self.encrypted => out.push(format!("record {} encrypted handshake message ({len} bytes)", version(ver))),
                22 => {
                    self.hs.extend_from_slice(&frag);
                    out.push(format!("record {} handshake ({len} bytes)", version(ver)));
                    out.extend(self.handshake().into_iter().map(|s| format!("  {s}")));
                }
                23 => out.push(format!("record {} application data ({len} bytes)", version(ver))),
                _ => out.push(format!("record type {ty} {} ({len} bytes)", version(ver))),
            }
        }
        out
    }

    fn handshake(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        while self.hs.len() >= 4 {
            let n = ((self.hs[1] as usize) << 16) | ((self.hs[2] as usize) << 8) | self.hs[3] as usize;
            if self.hs.len() < 4 + n {
                break;
            }
            let ty = self.hs[0];
            let body: Vec<u8> = self.hs[4..4 + n].to_vec();
            self.hs.drain(..4 + n);
            let mut c = Cursor { b: &body, p: 0 };
            match ty {
                1 => {
                    let v = c.u16().unwrap_or(0);
                    c.take(32);
                    let sid = c.u8().unwrap_or(0) as usize;
                    c.take(sid);
                    let cs = c.u16().and_then(|n| c.take(n as usize)).map(u16_list).unwrap_or_default();
                    let comp = c.u8().and_then(|n| c.take(n as usize)).map(|b| b.to_vec()).unwrap_or_default();
                    out.push(format!("client_hello {} session_id {sid} bytes, compression {}", version(v), hex(&comp, 8)));
                    out.push(format!("  cipher suites ({}): {}", cs.len(), cs.iter().map(|x| cipher_name(*x)).collect::<Vec<_>>().join(" ")));
                    out.push(format!("  extensions: {}", extensions(&mut c).join(" ")));
                    self.cipher_suites = cs;
                }
                2 => {
                    let v = c.u16().unwrap_or(0);
                    c.take(32);
                    let sid = c.u8().unwrap_or(0) as usize;
                    c.take(sid);
                    let cs = c.u16().unwrap_or(0);
                    c.u8();
                    self.chosen = Some((v, cs));
                    out.push(format!("server_hello {} cipher {}", version(v), cipher_name(cs)));
                    out.push(format!("  extensions: {}", extensions(&mut c).join(" ")));
                }
                11 => {
                    let total = c.u24().unwrap_or(0);
                    out.push(format!("certificate ({total} bytes)"));
                    let mut i = 0;
                    while let Some(len) = c.u24() {
                        let Some(der) = c.take(len) else { break };
                        let lines = certificate_lines(der);
                        out.push(format!("  [{i}]"));
                        out.extend(lines.iter().map(|l| format!("    {l}")));
                        self.certificates.push(lines);
                        i += 1;
                    }
                }
                12 => out.push(format!("server_key_exchange ({n} bytes)")),
                13 => {
                    let types = c.u8().and_then(|k| c.take(k as usize)).map(|b| b.to_vec()).unwrap_or_default();
                    let sigs = c.u16().and_then(|k| c.take(k as usize)).map(u16_list).unwrap_or_default();
                    let cas = c.u16().unwrap_or(0);
                    out.push(format!(
                        "certificate_request types {} signature algorithms [{}] CA names {cas} bytes",
                        hex(&types, 8),
                        sigs.iter().map(|x| format!("{x:04x}")).collect::<Vec<_>>().join(",")
                    ));
                }
                4 => out.push(format!("new_session_ticket ({n} bytes)")),
                14 => out.push("server_hello_done".into()),
                15 => out.push(format!("certificate_verify ({n} bytes, algorithm {:04x})", c.u16().unwrap_or(0))),
                16 => out.push(format!("client_key_exchange ({n} bytes)")),
                20 => out.push(format!("finished ({n} bytes)")),
                _ => out.push(format!("handshake type {ty} ({n} bytes)")),
            }
        }
        out
    }
}
