//! ACIS SAT text codec, mirroring `src/ezdxf/tools/crypt.py`
//! plus the code 1/3 chunking helpers from
//! `src/ezdxf/entities/acis.py` (`textlines2tags` / `tags2textlines`).
//!
//! At the DXF entity layer the SAT payload is an opaque sequence of
//! plaintext strings: no ACIS structural parsing happens here. Loading
//! collects code 1 (line head) / code 3 (continuation) tags, decodes
//! each reassembled line; export encodes each line and re-chunks at
//! 255 characters.

/// Decode one SAT line: the inverse of [`encode_line`].
///
/// Byte-oriented like the Python oracle (`bytes(text, 'ascii')`):
/// - 0x20 -> ' ', 0x40 -> '_', 0x5F -> '@', 0x41..=0x5E map to
///   'A'.. mirrored (`0x41 + (0x5E - c)`); a decoded 0x5E ('A')
///   skips the following char (the space encode appends for 'A').
/// - every other byte decodes as `chr(c ^ 0x5F)`.
pub fn decode_line(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut skip = false;
    for &c in bytes {
        if skip {
            skip = false;
            continue;
        }
        match c {
            0x20 => out.push(b' '),
            0x40 => out.push(b'_'),
            0x5F => out.push(b'@'),
            0x41..=0x5E => {
                out.push(0x41 + (0x5E - c));
                skip = c == 0x5E;
            }
            _ => out.push(c ^ 0x5F),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Encode one SAT line: the inverse of [`decode_line`].
///
/// - ' ' -> ' ', '_' -> '@', '@' -> '_', 'A'..='^' mirror to
///   `0x5E - (c - 0x41)`; an encoded 'A' appends a space (which the
///   decoder skips).
/// - every other char encodes as `chr(ord(c) ^ 0x5F)`.
pub fn encode_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            ' ' => out.push(' '),
            '_' => out.push('@'),
            '@' => out.push('_'),
            'A'..='\u{5e}' => {
                out.push(char::from_u32(0x5E - (c as u32 - 0x41)).unwrap_or(c));
                if c == 'A' {
                    out.push(' ');
                }
            }
            _ => out.push(char::from_u32((c as u32) ^ 0x5F).unwrap_or(c)),
        }
    }
    out
}

/// Split text lines into (code, chunk) tags: first 255 chars as
/// code 1, each continuation chunk of up to 255 chars as code 3.
/// Mirrors `textlines2tags` in `src/ezdxf/entities/acis.py`.
pub fn textlines_to_tags(lines: &[String]) -> Vec<(i32, String)> {
    let mut tags = Vec::new();
    for line in lines {
        let chars: Vec<char> = line.chars().collect();
        let head: String = chars.iter().take(255).collect();
        tags.push((1, head));
        let mut rest = &chars[255.min(chars.len())..];
        while !rest.is_empty() {
            let take = rest.len().min(255);
            tags.push((3, rest[..take].iter().collect()));
            rest = &rest[take..];
        }
    }
    tags
}

/// Reassemble text lines from code 1/3 tags: code 1 starts a line
/// (yielding the previous one), code 3 appends. Other codes are
/// ignored by the caller contract — pass only 1/3 tags.
/// Mirrors `tags2textlines` in `src/ezdxf/entities/acis.py`.
pub fn tags_to_textlines(tags: &[(i32, String)]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current: Option<String> = None;
    for (code, value) in tags {
        match code {
            1 => {
                if let Some(line) = current.take() {
                    lines.push(line);
                }
                current = Some(value.clone());
            }
            3 => {
                if let Some(line) = current.as_mut() {
                    line.push_str(value);
                }
            }
            _ => {}
        }
    }
    if let Some(line) = current {
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_vectors() {
        for s in [
            "body $1 $2$",
            "An A-test_line@here XYZ",
            "cone-eye-point 1.0 2.0 3.0",
            "",
        ] {
            assert_eq!(decode_line(&encode_line(s)), s, "line: {s:?}");
        }
    }

    #[test]
    fn known_encoding() {
        // Oracle vectors from Python `crypt.encode`.
        assert_eq!(encode_line("body $1 $2$"), "=0;& {n {m{");
        assert_eq!(
            encode_line("An A-test_line@here XYZ"),
            "^ 1 ^ r+:,+@361:_7:-: GFE"
        );
    }

    #[test]
    fn chunking_shape() {
        let long = "x".repeat(600);
        let tags = textlines_to_tags(&["short".to_string(), long.clone()]);
        let codes: Vec<(i32, usize)> =
            tags.iter().map(|(c, v)| (*c, v.len())).collect();
        assert_eq!(codes, vec![(1, 5), (1, 255), (3, 255), (3, 90)]);
        assert_eq!(tags_to_textlines(&tags), vec!["short".to_string(), long]);
    }
}
