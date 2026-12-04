//! Protobuf wire format without a schema: field numbers and values.

fn varint(b: &[u8], pos: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *b.get(*pos)?;
        *pos += 1;
        v |= ((byte & 0x7f) as u64) << shift;
        if byte & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

#[derive(Debug, Clone)]
pub enum Value {
    Varint(u64),
    Fixed64(u64),
    Fixed32(u32),
    Bytes(Vec<u8>),
}

/// Splits a message into (field number, value) pairs; `None` if the bytes
/// are not a well-formed message.
pub fn fields(b: &[u8]) -> Option<Vec<(u32, Value)>> {
    let mut pos = 0;
    let mut out = Vec::new();
    while pos < b.len() {
        let key = varint(b, &mut pos)?;
        let (field, wt) = ((key >> 3) as u32, key & 7);
        if field == 0 || field > 100_000 {
            return None;
        }
        let v = match wt {
            0 => Value::Varint(varint(b, &mut pos)?),
            1 => {
                let v = u64::from_le_bytes(b.get(pos..pos + 8)?.try_into().ok()?);
                pos += 8;
                Value::Fixed64(v)
            }
            2 => {
                let n = varint(b, &mut pos)? as usize;
                let v = b.get(pos..pos.checked_add(n)?)?.to_vec();
                pos += n;
                Value::Bytes(v)
            }
            5 => {
                let v = u32::from_le_bytes(b.get(pos..pos + 4)?.try_into().ok()?);
                pos += 4;
                Value::Fixed32(v)
            }
            _ => return None,
        };
        out.push((field, v));
    }
    Some(out)
}

fn printable(b: &[u8]) -> bool {
    !b.is_empty() && std::str::from_utf8(b).is_ok_and(|s| s.chars().all(|c| !c.is_control() || c == '\n' || c == '\t'))
}

pub fn hex(b: &[u8], max: usize) -> String {
    let mut s: String = b.iter().take(max).map(|x| format!("{x:02x}")).collect();
    if b.len() > max {
        s.push_str(&format!("...({} bytes)", b.len()));
    }
    s
}

/// Multi-line dump, nested messages indented.
pub fn dump(b: &[u8], indent: usize, out: &mut Vec<String>) -> bool {
    let Some(fs) = fields(b) else { return false };
    let pad = "  ".repeat(indent);
    for (f, v) in fs {
        match v {
            Value::Varint(x) => {
                let signed = x as i64;
                if signed < 0 { out.push(format!("{pad}{f}: {signed}")) } else { out.push(format!("{pad}{f}: {x}")) }
            }
            Value::Fixed64(x) => out.push(format!("{pad}{f}: fixed64 {x:#x} ({})", f64::from_bits(x))),
            Value::Fixed32(x) => out.push(format!("{pad}{f}: fixed32 {x:#x} ({})", f32::from_bits(x))),
            Value::Bytes(d) => {
                if printable(&d) {
                    out.push(format!("{pad}{f}: {:?}", String::from_utf8_lossy(&d)));
                } else {
                    let mut sub = Vec::new();
                    if !d.is_empty() && dump(&d, indent + 1, &mut sub) {
                        out.push(format!("{pad}{f} {{"));
                        out.extend(sub);
                        out.push(format!("{pad}}}"));
                    } else {
                        out.push(format!("{pad}{f}: bytes {}", hex(&d, 48)));
                    }
                }
            }
        }
    }
    true
}

/// One-line form of [`dump`], or hex if the bytes are not a message.
pub fn line(b: &[u8]) -> String {
    let mut v = Vec::new();
    if b.is_empty() {
        return "(empty)".into();
    }
    if dump(b, 0, &mut v) {
        v.iter().map(|s| s.trim()).collect::<Vec<_>>().join(" ").replace("{ ", "{").replace(" }", "}")
    } else {
        format!("hex {}", hex(b, 64))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested() {
        // 1: 150, 2: { 1: "ab" }
        let b = [0x08, 0x96, 0x01, 0x12, 0x04, 0x0a, 0x02, b'a', b'b'];
        assert_eq!(line(&b), "1: 150 2 {1: \"ab\"}");
        assert!(fields(&[0x08]).is_none());
    }
}
