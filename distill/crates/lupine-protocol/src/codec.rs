//! Pure-Rust Base64, Base64URL, hexadecimal, and 4-byte alignment utilities.

const B64_STD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const B64_URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Round `n` up to the next 4-byte boundary (`(n + 3) & !3`).
#[inline]
pub const fn pad4(n: usize) -> usize {
    (n + 3) & !3
}

fn encode_b64_inner(bytes: &[u8], alphabet: &[u8; 64], pad: bool) -> String {
    let mut out = Vec::with_capacity(bytes.len().div_ceil(3) * 4);
    let mut i = 0;
    while i + 3 <= bytes.len() {
        let n =
            (u32::from(bytes[i]) << 16) | (u32::from(bytes[i + 1]) << 8) | u32::from(bytes[i + 2]);
        out.push(alphabet[((n >> 18) & 0x3f) as usize]);
        out.push(alphabet[((n >> 12) & 0x3f) as usize]);
        out.push(alphabet[((n >> 6) & 0x3f) as usize]);
        out.push(alphabet[(n & 0x3f) as usize]);
        i += 3;
    }
    let rem = bytes.len() - i;
    if rem == 1 {
        let n = u32::from(bytes[i]) << 16;
        out.push(alphabet[((n >> 18) & 0x3f) as usize]);
        out.push(alphabet[((n >> 12) & 0x3f) as usize]);
        if pad {
            out.push(b'=');
            out.push(b'=');
        }
    } else if rem == 2 {
        let n = (u32::from(bytes[i]) << 16) | (u32::from(bytes[i + 1]) << 8);
        out.push(alphabet[((n >> 18) & 0x3f) as usize]);
        out.push(alphabet[((n >> 12) & 0x3f) as usize]);
        out.push(alphabet[((n >> 6) & 0x3f) as usize]);
        if pad {
            out.push(b'=');
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Standard RFC 4648 Base64 encoder with `=` padding.
pub fn encode_base64(bytes: &[u8]) -> String {
    encode_b64_inner(bytes, B64_STD, true)
}

/// URL-safe RFC 4648 §5 Base64URL encoder without `=` padding.
pub fn encode_base64url_nopad(bytes: &[u8]) -> String {
    encode_b64_inner(bytes, B64_URL, false)
}

#[inline]
fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

/// Decodes either standard Base64 or URL-safe Base64URL (with or without `=` padding),
/// ignoring ASCII whitespace.
pub fn decode_base64_any(input: &str) -> Result<Vec<u8>, String> {
    let non_ws: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if non_ws.is_empty() {
        return Ok(Vec::new());
    }
    let Some(last_non_eq) = non_ws.iter().rposition(|&b| b != b'=') else {
        return Err("Malformed base64 padding.".into());
    };
    let end = last_non_eq + 1;
    let pad_count = non_ws.len() - end;
    if pad_count > 2 {
        return Err("Malformed base64 trailing padding.".into());
    }
    let clean = &non_ws[..end];
    if clean.len() % 4 == 1 {
        return Err("Malformed base64 length.".into());
    }
    let mut out = Vec::with_capacity((clean.len() * 3) / 4);
    let mut i = 0;
    while i + 4 <= clean.len() {
        let a = b64_val(clean[i]).ok_or("Invalid base64 character.")?;
        let b = b64_val(clean[i + 1]).ok_or("Invalid base64 character.")?;
        let c = b64_val(clean[i + 2]).ok_or("Invalid base64 character.")?;
        let d = b64_val(clean[i + 3]).ok_or("Invalid base64 character.")?;
        let n = (u32::from(a) << 18) | (u32::from(b) << 12) | (u32::from(c) << 6) | u32::from(d);
        out.push(((n >> 16) & 0xff) as u8);
        out.push(((n >> 8) & 0xff) as u8);
        out.push((n & 0xff) as u8);
        i += 4;
    }
    let rem = clean.len() - i;
    if rem == 2 {
        if pad_count != 0 && pad_count != 2 {
            return Err("Malformed base64 padding count.".into());
        }
        let a = b64_val(clean[i]).ok_or("Invalid base64 character.")?;
        let b = b64_val(clean[i + 1]).ok_or("Invalid base64 character.")?;
        let n = (u32::from(a) << 18) | (u32::from(b) << 12);
        out.push(((n >> 16) & 0xff) as u8);
    } else if rem == 3 {
        if pad_count != 0 && pad_count != 1 {
            return Err("Malformed base64 padding count.".into());
        }
        let a = b64_val(clean[i]).ok_or("Invalid base64 character.")?;
        let b = b64_val(clean[i + 1]).ok_or("Invalid base64 character.")?;
        let c = b64_val(clean[i + 2]).ok_or("Invalid base64 character.")?;
        let n = (u32::from(a) << 18) | (u32::from(b) << 12) | (u32::from(c) << 6);
        out.push(((n >> 16) & 0xff) as u8);
        out.push(((n >> 8) & 0xff) as u8);
    } else if pad_count != 0 {
        return Err("Unexpected base64 padding on full quantum.".into());
    }
    Ok(out)
}

/// Encode bytes as lowercase hexadecimal (`2 * bytes.len()` ASCII chars).
pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

#[inline]
fn decode_hex_nibble(c: u8) -> Result<u8, String> {
    match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'a'..=b'f' => Ok(c - b'a' + 10),
        b'A'..=b'F' => Ok(c - b'A' + 10),
        _ => Err(format!("Invalid hex digit '{}'.", c as char)),
    }
}

/// Decode an exact-length hexadecimal string (`2 * N` chars) into `[u8; N]`.
pub fn hex_decode_exact<const N: usize>(hex_str: &str) -> Result<[u8; N], String> {
    if hex_str.len() != N * 2 {
        return Err(format!(
            "Expected exactly {} hex chars, got {}.",
            N * 2,
            hex_str.len()
        ));
    }
    hex_decode_prefix::<N>(hex_str)
}

/// Decode the first `2 * N` hex characters of `hex_str` into `[u8; N]`.
pub fn hex_decode_prefix<const N: usize>(hex_str: &str) -> Result<[u8; N], String> {
    if hex_str.len() < N * 2 {
        return Err(format!(
            "Expected at least {} hex chars, got {}.",
            N * 2,
            hex_str.len()
        ));
    }
    let raw = hex_str.as_bytes();
    let mut out = [0_u8; N];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = (decode_hex_nibble(raw[2 * i])? << 4) | decode_hex_nibble(raw[2 * i + 1])?;
    }
    Ok(out)
}

/// Returns `true` iff `s` is an exact 64-character lowercase hexadecimal SHA-256 digest.
#[inline]
pub fn is_lower_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pad4_rounds_up_to_4_byte_boundary() {
        assert_eq!(pad4(0), 0);
        assert_eq!(pad4(1), 4);
        assert_eq!(pad4(2), 4);
        assert_eq!(pad4(3), 4);
        assert_eq!(pad4(4), 4);
        assert_eq!(pad4(5), 8);
        assert_eq!(pad4(251), 252);
        assert_eq!(pad4(256), 256);
    }

    #[test]
    fn base64_and_base64url_roundtrip_all_remainders() {
        for len in 0..=37 {
            let payload: Vec<u8> = (0..len).map(|i| ((i * 73 + 251) & 0xff) as u8).collect();
            let std_b64 = encode_base64(&payload);
            let url_b64 = encode_base64url_nopad(&payload);
            assert!(!url_b64.contains('='));
            assert!(!url_b64.contains('+'));
            assert!(!url_b64.contains('/'));
            assert_eq!(decode_base64_any(&std_b64).unwrap(), payload);
            assert_eq!(decode_base64_any(&url_b64).unwrap(), payload);
            assert_eq!(
                decode_base64_any(&format!(" \n {std_b64} \t ")).unwrap(),
                payload
            );
        }
        assert!(decode_base64_any("====").is_err());
        assert!(decode_base64_any("A").is_err());
        assert!(decode_base64_any("YQ===").is_err());
        assert!(decode_base64_any("YQ=a").is_err());
    }

    #[test]
    fn hex_encode_and_decode_exact_and_prefix() {
        let raw = [0x00_u8, 0x3b, 0xcb, 0xbf, 0xff, 0xa5, 0x10, 0x7e];
        let hex = hex_encode(&raw);
        assert_eq!(hex, "003bcbbf".to_owned() + "ffa5107e");
        assert_eq!(hex_decode_exact::<8>(&hex).unwrap(), raw);
        assert_eq!(
            hex_decode_exact::<8>(&hex.to_ascii_uppercase()).unwrap(),
            raw
        );
        assert_eq!(
            hex_decode_prefix::<4>(&hex).unwrap(),
            [0x00, 0x3b, 0xcb, 0xbf]
        );
        assert!(hex_decode_exact::<4>(&hex).is_err());
        assert!(hex_decode_prefix::<9>(&hex).is_err());
        assert!(hex_decode_exact::<2>("00zz").is_err());

        let valid64 = "3bcbbf43ad8ab12d4483a9c0c86b91a92fa1db83099021933aff6d7061518a27";
        assert!(is_lower_hex64(valid64));
        assert!(!is_lower_hex64(&valid64.to_ascii_uppercase()));
        assert!(!is_lower_hex64(&valid64[..63]));
    }
}
