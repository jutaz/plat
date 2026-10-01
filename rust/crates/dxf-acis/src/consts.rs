//! Constants from `ezdxf/acis/const.py`.

pub const MIN_EXPORT_VERSION: i64 = 700;
pub const END_OF_ACIS_DATA_SAT: &str = "End-of-ACIS-data";
pub const END_OF_ASM_DATA_SAT: &str = "End-of-ASM-data";
pub const BEGIN_OF_ACIS_HISTORY_DATA: &str = "Begin-of-ACIS-History-data";

pub fn acis_version(v: i64) -> Option<&'static str> {
    match v {
        400 => Some("ACIS 4.00 NT"),
        700 => Some("ACIS 32.0 NT"),
        20800 => Some("ACIS 208.00 NT"),
        21800 => Some("ACIS 218.00 NT"),
        22300 => Some("ACIS 223.00 NT"),
        _ => None,
    }
}

pub fn asm_version(v: i64) -> Option<&'static str> {
    match v {
        20800 => Some("208.0.4.7009"),
        21800 => Some("208.0.4.7009"),
        22300 => Some("222.0.0.1700"),
        _ => None,
    }
}
pub const NULL_PTR_NAME: &str = "null-ptr";
