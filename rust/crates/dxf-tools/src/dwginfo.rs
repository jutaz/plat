//! Port of `ezdxf.dwginfo.dwg_info`.

const ACAD_RELEASE: &[(&str, &str)] = &[
    ("AC1004", "R9"),
    ("AC1006", "R10"),
    ("AC1009", "R12"),
    ("AC1012", "R13"),
    ("AC1014", "R14"),
    ("AC1015", "R2000"),
    ("AC1018", "R2004"),
    ("AC1021", "R2007"),
    ("AC1024", "R2010"),
    ("AC1027", "R2013"),
    ("AC1032", "R2018"),
];

/// `bytes.decode(errors="ignore")` for UTF-8.
fn decode_ignore(mut data: &[u8]) -> String {
    let mut out = String::new();
    loop {
        match std::str::from_utf8(data) {
            Ok(s) => {
                out.push_str(s);
                return out;
            }
            Err(e) => {
                let (valid, rest) = data.split_at(e.valid_up_to());
                out.push_str(std::str::from_utf8(valid).unwrap_or(""));
                match e.error_len() {
                    Some(n) => data = &rest[n..],
                    None => return out,
                }
            }
        }
    }
}

/// Returns `(version, release)`.
pub fn dwg_info(data: &[u8]) -> (String, String) {
    let invalid = || ("invalid".to_string(), "invalid".to_string());
    if data.len() < 6 {
        return invalid();
    }
    let version = decode_ignore(&data[..6]);
    let head: String = version.chars().take(4).collect();
    if head != "AC10" {
        return invalid();
    }
    let release = ACAD_RELEASE
        .iter()
        .find(|(v, _)| *v == version)
        .map_or("unknown", |(_, r)| r);
    (version, release.to_string())
}
