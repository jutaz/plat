//! Unicode bidirectional helpers ported from `ezdxf.tools._bidi`.
//!
//! ## Data provenance
//!
//! Bidi class ranges (`BIDI_RANGES`) are generated from Unicode 17.0.0
//! `ucd/extracted/DerivedBidiClass.txt` (UAX #44 derived property, @missing
//! defaults + explicit assignments, then merged; `L` omitted as default).
//! Combining-mark ranges (`COMBINING_MARK_RANGES`) are generated from Unicode
//! 17.0.0 `ucd/UnicodeData.txt` General_Category `Mn`/`Mc`/`Me`.
//!
//! Bracket and mirroring tables are copied from upstream `5e3dc6c95`
//! `tools/_bidi.py` (`_BRACKET_PAIRS` + `_EXTRA_MIRROR_PAIRS`), which pins them
//! to Unicode 16.0.0 `ucd/BidiBrackets.txt` and `ucd/BidiMirroring.txt`.
//! The class/mark source version (17.0.0) differs from that bracket/mirror
//! pin (16.0.0) and from Python 3.12 CI runtime Unicode (15.0.0); see
//! `tools/build_textlayout_bidi_tables.py --check` and task notes for the
//! classified 15.0.0-vs-17.0.0 differences.
//!
//! Pinned input checksums (SHA-256):
//! - `UnicodeData.txt` (17.0.0): `2e1efc1dcb59c575eedf5ccae60f95229f706ee6d031835247d843c11d96470c`
//! - `DerivedBidiClass.txt` (17.0.0): `4867b4b7f0731ed1bfcd34cc6251211ff1542541fce0734b6fbda139ee80b3a4`
//! - `BidiBrackets.txt` (16.0.0): `b8f32554c6f658821fb0ee742d21c5b1f2086b9bf13071fed04894b022f93d67`
//! - `BidiMirroring.txt` (16.0.0): `d7afdadd1bbd66f5a663ac0e8f7958f18fd9491fc0bc59ec5877cb82db71db7d`
//!
//! Regenerate/check offline (deterministic):
//! `python tools/build_textlayout_bidi_tables.py --ucd-17 <dir-17.0.0/ucd> --ucd-16 <dir-16.0.0/ucd> --check`
//!
//! ## Unicode license notice
//!
//! Unicode Character Database data used to generate/verify these tables:
//! Copyright © 1991-2025 Unicode, Inc. All rights reserved.
//! Unicode and the Unicode Logo are registered trademarks of Unicode, Inc.
//! in the U.S. and other countries.
//! Distributed under the Unicode Terms of Use: <https://www.unicode.org/terms_of_use.html>
//! SPDX-License-Identifier: Unicode-3.0

use std::collections::HashMap;

// merged bidi class ranges: (start, end, class)
const BC: &[&str] = &[
    "AL", "AN", "B", "BN", "CS", "EN", "ES", "ET", "FSI", "LRE", "LRI", "LRO", "NSM", "ON", "PDF",
    "PDI", "R", "RLE", "RLI", "RLO", "S", "WS",
];
static BIDI_RANGES: &[(u32, u32, u8)] = &[
    (0x0000, 0x0008, 3),
    (0x0009, 0x0009, 20),
    (0x000A, 0x000A, 2),
    (0x000B, 0x000B, 20),
    (0x000C, 0x000C, 21),
    (0x000D, 0x000D, 2),
    (0x000E, 0x001B, 3),
    (0x001C, 0x001E, 2),
    (0x001F, 0x001F, 20),
    (0x0020, 0x0020, 21),
    (0x0021, 0x0022, 13),
    (0x0023, 0x0025, 7),
    (0x0026, 0x002A, 13),
    (0x002B, 0x002B, 6),
    (0x002C, 0x002C, 4),
    (0x002D, 0x002D, 6),
    (0x002E, 0x002F, 4),
    (0x0030, 0x0039, 5),
    (0x003A, 0x003A, 4),
    (0x003B, 0x0040, 13),
    (0x005B, 0x0060, 13),
    (0x007B, 0x007E, 13),
    (0x007F, 0x0084, 3),
    (0x0085, 0x0085, 2),
    (0x0086, 0x009F, 3),
    (0x00A0, 0x00A0, 4),
    (0x00A1, 0x00A1, 13),
    (0x00A2, 0x00A5, 7),
    (0x00A6, 0x00A9, 13),
    (0x00AB, 0x00AC, 13),
    (0x00AD, 0x00AD, 3),
    (0x00AE, 0x00AF, 13),
    (0x00B0, 0x00B1, 7),
    (0x00B2, 0x00B3, 5),
    (0x00B4, 0x00B4, 13),
    (0x00B6, 0x00B8, 13),
    (0x00B9, 0x00B9, 5),
    (0x00BB, 0x00BF, 13),
    (0x00D7, 0x00D7, 13),
    (0x00F7, 0x00F7, 13),
    (0x02B9, 0x02BA, 13),
    (0x02C2, 0x02CF, 13),
    (0x02D2, 0x02DF, 13),
    (0x02E5, 0x02ED, 13),
    (0x02EF, 0x02FF, 13),
    (0x0300, 0x036F, 12),
    (0x0374, 0x0375, 13),
    (0x037E, 0x037E, 13),
    (0x0384, 0x0385, 13),
    (0x0387, 0x0387, 13),
    (0x03F6, 0x03F6, 13),
    (0x0483, 0x0489, 12),
    (0x058A, 0x058A, 13),
    (0x058D, 0x058E, 13),
    (0x058F, 0x058F, 7),
    (0x0590, 0x0590, 16),
    (0x0591, 0x05BD, 12),
    (0x05BE, 0x05BE, 16),
    (0x05BF, 0x05BF, 12),
    (0x05C0, 0x05C0, 16),
    (0x05C1, 0x05C2, 12),
    (0x05C3, 0x05C3, 16),
    (0x05C4, 0x05C5, 12),
    (0x05C6, 0x05C6, 16),
    (0x05C7, 0x05C7, 12),
    (0x05C8, 0x05FF, 16),
    (0x0600, 0x0605, 1),
    (0x0606, 0x0607, 13),
    (0x0608, 0x0608, 0),
    (0x0609, 0x060A, 7),
    (0x060B, 0x060B, 0),
    (0x060C, 0x060C, 4),
    (0x060D, 0x060D, 0),
    (0x060E, 0x060F, 13),
    (0x0610, 0x061A, 12),
    (0x061B, 0x064A, 0),
    (0x064B, 0x065F, 12),
    (0x0660, 0x0669, 1),
    (0x066A, 0x066A, 7),
    (0x066B, 0x066C, 1),
    (0x066D, 0x066F, 0),
    (0x0670, 0x0670, 12),
    (0x0671, 0x06D5, 0),
    (0x06D6, 0x06DC, 12),
    (0x06DD, 0x06DD, 1),
    (0x06DE, 0x06DE, 13),
    (0x06DF, 0x06E4, 12),
    (0x06E5, 0x06E6, 0),
    (0x06E7, 0x06E8, 12),
    (0x06E9, 0x06E9, 13),
    (0x06EA, 0x06ED, 12),
    (0x06EE, 0x06EF, 0),
    (0x06F0, 0x06F9, 5),
    (0x06FA, 0x0710, 0),
    (0x0711, 0x0711, 12),
    (0x0712, 0x072F, 0),
    (0x0730, 0x074A, 12),
    (0x074B, 0x07A5, 0),
    (0x07A6, 0x07B0, 12),
    (0x07B1, 0x07BF, 0),
    (0x07C0, 0x07EA, 16),
    (0x07EB, 0x07F3, 12),
    (0x07F4, 0x07F5, 16),
    (0x07F6, 0x07F9, 13),
    (0x07FA, 0x07FC, 16),
    (0x07FD, 0x07FD, 12),
    (0x07FE, 0x0815, 16),
    (0x0816, 0x0819, 12),
    (0x081A, 0x081A, 16),
    (0x081B, 0x0823, 12),
    (0x0824, 0x0824, 16),
    (0x0825, 0x0827, 12),
    (0x0828, 0x0828, 16),
    (0x0829, 0x082D, 12),
    (0x082E, 0x0858, 16),
    (0x0859, 0x085B, 12),
    (0x085C, 0x085F, 16),
    (0x0860, 0x088F, 0),
    (0x0890, 0x0891, 1),
    (0x0892, 0x0896, 0),
    (0x0897, 0x089F, 12),
    (0x08A0, 0x08C9, 0),
    (0x08CA, 0x08E1, 12),
    (0x08E2, 0x08E2, 1),
    (0x08E3, 0x0902, 12),
    (0x093A, 0x093A, 12),
    (0x093C, 0x093C, 12),
    (0x0941, 0x0948, 12),
    (0x094D, 0x094D, 12),
    (0x0951, 0x0957, 12),
    (0x0962, 0x0963, 12),
    (0x0981, 0x0981, 12),
    (0x09BC, 0x09BC, 12),
    (0x09C1, 0x09C4, 12),
    (0x09CD, 0x09CD, 12),
    (0x09E2, 0x09E3, 12),
    (0x09F2, 0x09F3, 7),
    (0x09FB, 0x09FB, 7),
    (0x09FE, 0x09FE, 12),
    (0x0A01, 0x0A02, 12),
    (0x0A3C, 0x0A3C, 12),
    (0x0A41, 0x0A42, 12),
    (0x0A47, 0x0A48, 12),
    (0x0A4B, 0x0A4D, 12),
    (0x0A51, 0x0A51, 12),
    (0x0A70, 0x0A71, 12),
    (0x0A75, 0x0A75, 12),
    (0x0A81, 0x0A82, 12),
    (0x0ABC, 0x0ABC, 12),
    (0x0AC1, 0x0AC5, 12),
    (0x0AC7, 0x0AC8, 12),
    (0x0ACD, 0x0ACD, 12),
    (0x0AE2, 0x0AE3, 12),
    (0x0AF1, 0x0AF1, 7),
    (0x0AFA, 0x0AFF, 12),
    (0x0B01, 0x0B01, 12),
    (0x0B3C, 0x0B3C, 12),
    (0x0B3F, 0x0B3F, 12),
    (0x0B41, 0x0B44, 12),
    (0x0B4D, 0x0B4D, 12),
    (0x0B55, 0x0B56, 12),
    (0x0B62, 0x0B63, 12),
    (0x0B82, 0x0B82, 12),
    (0x0BC0, 0x0BC0, 12),
    (0x0BCD, 0x0BCD, 12),
    (0x0BF3, 0x0BF8, 13),
    (0x0BF9, 0x0BF9, 7),
    (0x0BFA, 0x0BFA, 13),
    (0x0C00, 0x0C00, 12),
    (0x0C04, 0x0C04, 12),
    (0x0C3C, 0x0C3C, 12),
    (0x0C3E, 0x0C40, 12),
    (0x0C46, 0x0C48, 12),
    (0x0C4A, 0x0C4D, 12),
    (0x0C55, 0x0C56, 12),
    (0x0C62, 0x0C63, 12),
    (0x0C78, 0x0C7E, 13),
    (0x0C81, 0x0C81, 12),
    (0x0CBC, 0x0CBC, 12),
    (0x0CCC, 0x0CCD, 12),
    (0x0CE2, 0x0CE3, 12),
    (0x0D00, 0x0D01, 12),
    (0x0D3B, 0x0D3C, 12),
    (0x0D41, 0x0D44, 12),
    (0x0D4D, 0x0D4D, 12),
    (0x0D62, 0x0D63, 12),
    (0x0D81, 0x0D81, 12),
    (0x0DCA, 0x0DCA, 12),
    (0x0DD2, 0x0DD4, 12),
    (0x0DD6, 0x0DD6, 12),
    (0x0E31, 0x0E31, 12),
    (0x0E34, 0x0E3A, 12),
    (0x0E3F, 0x0E3F, 7),
    (0x0E47, 0x0E4E, 12),
    (0x0EB1, 0x0EB1, 12),
    (0x0EB4, 0x0EBC, 12),
    (0x0EC8, 0x0ECE, 12),
    (0x0F18, 0x0F19, 12),
    (0x0F35, 0x0F35, 12),
    (0x0F37, 0x0F37, 12),
    (0x0F39, 0x0F39, 12),
    (0x0F3A, 0x0F3D, 13),
    (0x0F71, 0x0F7E, 12),
    (0x0F80, 0x0F84, 12),
    (0x0F86, 0x0F87, 12),
    (0x0F8D, 0x0F97, 12),
    (0x0F99, 0x0FBC, 12),
    (0x0FC6, 0x0FC6, 12),
    (0x102D, 0x1030, 12),
    (0x1032, 0x1037, 12),
    (0x1039, 0x103A, 12),
    (0x103D, 0x103E, 12),
    (0x1058, 0x1059, 12),
    (0x105E, 0x1060, 12),
    (0x1071, 0x1074, 12),
    (0x1082, 0x1082, 12),
    (0x1085, 0x1086, 12),
    (0x108D, 0x108D, 12),
    (0x109D, 0x109D, 12),
    (0x135D, 0x135F, 12),
    (0x1390, 0x1399, 13),
    (0x1400, 0x1400, 13),
    (0x1680, 0x1680, 21),
    (0x169B, 0x169C, 13),
    (0x1712, 0x1714, 12),
    (0x1732, 0x1733, 12),
    (0x1752, 0x1753, 12),
    (0x1772, 0x1773, 12),
    (0x17B4, 0x17B5, 12),
    (0x17B7, 0x17BD, 12),
    (0x17C6, 0x17C6, 12),
    (0x17C9, 0x17D3, 12),
    (0x17DB, 0x17DB, 7),
    (0x17DD, 0x17DD, 12),
    (0x17F0, 0x17F9, 13),
    (0x1800, 0x180A, 13),
    (0x180B, 0x180D, 12),
    (0x180E, 0x180E, 3),
    (0x180F, 0x180F, 12),
    (0x1885, 0x1886, 12),
    (0x18A9, 0x18A9, 12),
    (0x1920, 0x1922, 12),
    (0x1927, 0x1928, 12),
    (0x1932, 0x1932, 12),
    (0x1939, 0x193B, 12),
    (0x1940, 0x1940, 13),
    (0x1944, 0x1945, 13),
    (0x19DE, 0x19FF, 13),
    (0x1A17, 0x1A18, 12),
    (0x1A1B, 0x1A1B, 12),
    (0x1A56, 0x1A56, 12),
    (0x1A58, 0x1A5E, 12),
    (0x1A60, 0x1A60, 12),
    (0x1A62, 0x1A62, 12),
    (0x1A65, 0x1A6C, 12),
    (0x1A73, 0x1A7C, 12),
    (0x1A7F, 0x1A7F, 12),
    (0x1AB0, 0x1ADD, 12),
    (0x1AE0, 0x1AEB, 12),
    (0x1B00, 0x1B03, 12),
    (0x1B34, 0x1B34, 12),
    (0x1B36, 0x1B3A, 12),
    (0x1B3C, 0x1B3C, 12),
    (0x1B42, 0x1B42, 12),
    (0x1B6B, 0x1B73, 12),
    (0x1B80, 0x1B81, 12),
    (0x1BA2, 0x1BA5, 12),
    (0x1BA8, 0x1BA9, 12),
    (0x1BAB, 0x1BAD, 12),
    (0x1BE6, 0x1BE6, 12),
    (0x1BE8, 0x1BE9, 12),
    (0x1BED, 0x1BED, 12),
    (0x1BEF, 0x1BF1, 12),
    (0x1C2C, 0x1C33, 12),
    (0x1C36, 0x1C37, 12),
    (0x1CD0, 0x1CD2, 12),
    (0x1CD4, 0x1CE0, 12),
    (0x1CE2, 0x1CE8, 12),
    (0x1CED, 0x1CED, 12),
    (0x1CF4, 0x1CF4, 12),
    (0x1CF8, 0x1CF9, 12),
    (0x1DC0, 0x1DFF, 12),
    (0x1FBD, 0x1FBD, 13),
    (0x1FBF, 0x1FC1, 13),
    (0x1FCD, 0x1FCF, 13),
    (0x1FDD, 0x1FDF, 13),
    (0x1FED, 0x1FEF, 13),
    (0x1FFD, 0x1FFE, 13),
    (0x2000, 0x200A, 21),
    (0x200B, 0x200D, 3),
    (0x200F, 0x200F, 16),
    (0x2010, 0x2027, 13),
    (0x2028, 0x2028, 21),
    (0x2029, 0x2029, 2),
    (0x202A, 0x202A, 9),
    (0x202B, 0x202B, 17),
    (0x202C, 0x202C, 14),
    (0x202D, 0x202D, 11),
    (0x202E, 0x202E, 19),
    (0x202F, 0x202F, 4),
    (0x2030, 0x2034, 7),
    (0x2035, 0x2043, 13),
    (0x2044, 0x2044, 4),
    (0x2045, 0x205E, 13),
    (0x205F, 0x205F, 21),
    (0x2060, 0x2065, 3),
    (0x2066, 0x2066, 10),
    (0x2067, 0x2067, 18),
    (0x2068, 0x2068, 8),
    (0x2069, 0x2069, 15),
    (0x206A, 0x206F, 3),
    (0x2070, 0x2070, 5),
    (0x2074, 0x2079, 5),
    (0x207A, 0x207B, 6),
    (0x207C, 0x207E, 13),
    (0x2080, 0x2089, 5),
    (0x208A, 0x208B, 6),
    (0x208C, 0x208E, 13),
    (0x20A0, 0x20CF, 7),
    (0x20D0, 0x20F0, 12),
    (0x2100, 0x2101, 13),
    (0x2103, 0x2106, 13),
    (0x2108, 0x2109, 13),
    (0x2114, 0x2114, 13),
    (0x2116, 0x2118, 13),
    (0x211E, 0x2123, 13),
    (0x2125, 0x2125, 13),
    (0x2127, 0x2127, 13),
    (0x2129, 0x2129, 13),
    (0x212E, 0x212E, 7),
    (0x213A, 0x213B, 13),
    (0x2140, 0x2144, 13),
    (0x214A, 0x214D, 13),
    (0x2150, 0x215F, 13),
    (0x2189, 0x218B, 13),
    (0x2190, 0x2211, 13),
    (0x2212, 0x2212, 6),
    (0x2213, 0x2213, 7),
    (0x2214, 0x2335, 13),
    (0x237B, 0x2394, 13),
    (0x2396, 0x2429, 13),
    (0x2440, 0x244A, 13),
    (0x2460, 0x2487, 13),
    (0x2488, 0x249B, 5),
    (0x24EA, 0x26AB, 13),
    (0x26AD, 0x27FF, 13),
    (0x2900, 0x2B73, 13),
    (0x2B76, 0x2BFF, 13),
    (0x2CE5, 0x2CEA, 13),
    (0x2CEF, 0x2CF1, 12),
    (0x2CF9, 0x2CFF, 13),
    (0x2D7F, 0x2D7F, 12),
    (0x2DE0, 0x2DFF, 12),
    (0x2E00, 0x2E5D, 13),
    (0x2E80, 0x2E99, 13),
    (0x2E9B, 0x2EF3, 13),
    (0x2F00, 0x2FD5, 13),
    (0x2FF0, 0x2FFF, 13),
    (0x3000, 0x3000, 21),
    (0x3001, 0x3004, 13),
    (0x3008, 0x3020, 13),
    (0x302A, 0x302D, 12),
    (0x3030, 0x3030, 13),
    (0x3036, 0x3037, 13),
    (0x303D, 0x303F, 13),
    (0x3099, 0x309A, 12),
    (0x309B, 0x309C, 13),
    (0x30A0, 0x30A0, 13),
    (0x30FB, 0x30FB, 13),
    (0x31C0, 0x31E5, 13),
    (0x31EF, 0x31EF, 13),
    (0x321D, 0x321E, 13),
    (0x3250, 0x325F, 13),
    (0x327C, 0x327E, 13),
    (0x32B1, 0x32BF, 13),
    (0x32CC, 0x32CF, 13),
    (0x3377, 0x337A, 13),
    (0x33DE, 0x33DF, 13),
    (0x33FF, 0x33FF, 13),
    (0x4DC0, 0x4DFF, 13),
    (0xA490, 0xA4C6, 13),
    (0xA60D, 0xA60F, 13),
    (0xA66F, 0xA672, 12),
    (0xA673, 0xA673, 13),
    (0xA674, 0xA67D, 12),
    (0xA67E, 0xA67F, 13),
    (0xA69E, 0xA69F, 12),
    (0xA6F0, 0xA6F1, 12),
    (0xA700, 0xA721, 13),
    (0xA788, 0xA788, 13),
    (0xA802, 0xA802, 12),
    (0xA806, 0xA806, 12),
    (0xA80B, 0xA80B, 12),
    (0xA825, 0xA826, 12),
    (0xA828, 0xA82B, 13),
    (0xA82C, 0xA82C, 12),
    (0xA838, 0xA839, 7),
    (0xA874, 0xA877, 13),
    (0xA8C4, 0xA8C5, 12),
    (0xA8E0, 0xA8F1, 12),
    (0xA8FF, 0xA8FF, 12),
    (0xA926, 0xA92D, 12),
    (0xA947, 0xA951, 12),
    (0xA980, 0xA982, 12),
    (0xA9B3, 0xA9B3, 12),
    (0xA9B6, 0xA9B9, 12),
    (0xA9BC, 0xA9BD, 12),
    (0xA9E5, 0xA9E5, 12),
    (0xAA29, 0xAA2E, 12),
    (0xAA31, 0xAA32, 12),
    (0xAA35, 0xAA36, 12),
    (0xAA43, 0xAA43, 12),
    (0xAA4C, 0xAA4C, 12),
    (0xAA7C, 0xAA7C, 12),
    (0xAAB0, 0xAAB0, 12),
    (0xAAB2, 0xAAB4, 12),
    (0xAAB7, 0xAAB8, 12),
    (0xAABE, 0xAABF, 12),
    (0xAAC1, 0xAAC1, 12),
    (0xAAEC, 0xAAED, 12),
    (0xAAF6, 0xAAF6, 12),
    (0xAB6A, 0xAB6B, 13),
    (0xABE5, 0xABE5, 12),
    (0xABE8, 0xABE8, 12),
    (0xABED, 0xABED, 12),
    (0xFB1D, 0xFB1D, 16),
    (0xFB1E, 0xFB1E, 12),
    (0xFB1F, 0xFB28, 16),
    (0xFB29, 0xFB29, 6),
    (0xFB2A, 0xFB4F, 16),
    (0xFB50, 0xFBC2, 0),
    (0xFBC3, 0xFBD2, 13),
    (0xFBD3, 0xFD3D, 0),
    (0xFD3E, 0xFD4F, 13),
    (0xFD50, 0xFD8F, 0),
    (0xFD90, 0xFD91, 13),
    (0xFD92, 0xFDC7, 0),
    (0xFDC8, 0xFDCF, 13),
    (0xFDD0, 0xFDEF, 3),
    (0xFDF0, 0xFDFC, 0),
    (0xFDFD, 0xFDFF, 13),
    (0xFE00, 0xFE0F, 12),
    (0xFE10, 0xFE19, 13),
    (0xFE20, 0xFE2F, 12),
    (0xFE30, 0xFE4F, 13),
    (0xFE50, 0xFE50, 4),
    (0xFE51, 0xFE51, 13),
    (0xFE52, 0xFE52, 4),
    (0xFE54, 0xFE54, 13),
    (0xFE55, 0xFE55, 4),
    (0xFE56, 0xFE5E, 13),
    (0xFE5F, 0xFE5F, 7),
    (0xFE60, 0xFE61, 13),
    (0xFE62, 0xFE63, 6),
    (0xFE64, 0xFE66, 13),
    (0xFE68, 0xFE68, 13),
    (0xFE69, 0xFE6A, 7),
    (0xFE6B, 0xFE6B, 13),
    (0xFE70, 0xFEFE, 0),
    (0xFEFF, 0xFEFF, 3),
    (0xFF01, 0xFF02, 13),
    (0xFF03, 0xFF05, 7),
    (0xFF06, 0xFF0A, 13),
    (0xFF0B, 0xFF0B, 6),
    (0xFF0C, 0xFF0C, 4),
    (0xFF0D, 0xFF0D, 6),
    (0xFF0E, 0xFF0F, 4),
    (0xFF10, 0xFF19, 5),
    (0xFF1A, 0xFF1A, 4),
    (0xFF1B, 0xFF20, 13),
    (0xFF3B, 0xFF40, 13),
    (0xFF5B, 0xFF65, 13),
    (0xFFE0, 0xFFE1, 7),
    (0xFFE2, 0xFFE4, 13),
    (0xFFE5, 0xFFE6, 7),
    (0xFFE8, 0xFFEE, 13),
    (0xFFF0, 0xFFF8, 3),
    (0xFFF9, 0xFFFD, 13),
    (0xFFFE, 0xFFFF, 3),
    (0x10101, 0x10101, 13),
    (0x10140, 0x1018C, 13),
    (0x10190, 0x1019C, 13),
    (0x101A0, 0x101A0, 13),
    (0x101FD, 0x101FD, 12),
    (0x102E0, 0x102E0, 12),
    (0x102E1, 0x102FB, 5),
    (0x10376, 0x1037A, 12),
    (0x10800, 0x1091E, 16),
    (0x1091F, 0x1091F, 13),
    (0x10920, 0x10A00, 16),
    (0x10A01, 0x10A03, 12),
    (0x10A04, 0x10A04, 16),
    (0x10A05, 0x10A06, 12),
    (0x10A07, 0x10A0B, 16),
    (0x10A0C, 0x10A0F, 12),
    (0x10A10, 0x10A37, 16),
    (0x10A38, 0x10A3A, 12),
    (0x10A3B, 0x10A3E, 16),
    (0x10A3F, 0x10A3F, 12),
    (0x10A40, 0x10AE4, 16),
    (0x10AE5, 0x10AE6, 12),
    (0x10AE7, 0x10B38, 16),
    (0x10B39, 0x10B3F, 13),
    (0x10B40, 0x10CFF, 16),
    (0x10D00, 0x10D23, 0),
    (0x10D24, 0x10D27, 12),
    (0x10D28, 0x10D2F, 0),
    (0x10D30, 0x10D39, 1),
    (0x10D3A, 0x10D3F, 0),
    (0x10D40, 0x10D49, 1),
    (0x10D4A, 0x10D68, 16),
    (0x10D69, 0x10D6D, 12),
    (0x10D6E, 0x10D6E, 13),
    (0x10D6F, 0x10E5F, 16),
    (0x10E60, 0x10E7E, 1),
    (0x10E7F, 0x10EAA, 16),
    (0x10EAB, 0x10EAC, 12),
    (0x10EAD, 0x10EBF, 16),
    (0x10EC0, 0x10ECF, 0),
    (0x10ED0, 0x10ED8, 13),
    (0x10ED9, 0x10EF9, 0),
    (0x10EFA, 0x10EFF, 12),
    (0x10F00, 0x10F2F, 16),
    (0x10F30, 0x10F45, 0),
    (0x10F46, 0x10F50, 12),
    (0x10F51, 0x10F6F, 0),
    (0x10F70, 0x10F81, 16),
    (0x10F82, 0x10F85, 12),
    (0x10F86, 0x10FFF, 16),
    (0x11001, 0x11001, 12),
    (0x11038, 0x11046, 12),
    (0x11052, 0x11065, 13),
    (0x11070, 0x11070, 12),
    (0x11073, 0x11074, 12),
    (0x1107F, 0x11081, 12),
    (0x110B3, 0x110B6, 12),
    (0x110B9, 0x110BA, 12),
    (0x110C2, 0x110C2, 12),
    (0x11100, 0x11102, 12),
    (0x11127, 0x1112B, 12),
    (0x1112D, 0x11134, 12),
    (0x11173, 0x11173, 12),
    (0x11180, 0x11181, 12),
    (0x111B6, 0x111BE, 12),
    (0x111C9, 0x111CC, 12),
    (0x111CF, 0x111CF, 12),
    (0x1122F, 0x11231, 12),
    (0x11234, 0x11234, 12),
    (0x11236, 0x11237, 12),
    (0x1123E, 0x1123E, 12),
    (0x11241, 0x11241, 12),
    (0x112DF, 0x112DF, 12),
    (0x112E3, 0x112EA, 12),
    (0x11300, 0x11301, 12),
    (0x1133B, 0x1133C, 12),
    (0x11340, 0x11340, 12),
    (0x11366, 0x1136C, 12),
    (0x11370, 0x11374, 12),
    (0x113BB, 0x113C0, 12),
    (0x113CE, 0x113CE, 12),
    (0x113D0, 0x113D0, 12),
    (0x113D2, 0x113D2, 12),
    (0x113E1, 0x113E2, 12),
    (0x11438, 0x1143F, 12),
    (0x11442, 0x11444, 12),
    (0x11446, 0x11446, 12),
    (0x1145E, 0x1145E, 12),
    (0x114B3, 0x114B8, 12),
    (0x114BA, 0x114BA, 12),
    (0x114BF, 0x114C0, 12),
    (0x114C2, 0x114C3, 12),
    (0x115B2, 0x115B5, 12),
    (0x115BC, 0x115BD, 12),
    (0x115BF, 0x115C0, 12),
    (0x115DC, 0x115DD, 12),
    (0x11633, 0x1163A, 12),
    (0x1163D, 0x1163D, 12),
    (0x1163F, 0x11640, 12),
    (0x11660, 0x1166C, 13),
    (0x116AB, 0x116AB, 12),
    (0x116AD, 0x116AD, 12),
    (0x116B0, 0x116B5, 12),
    (0x116B7, 0x116B7, 12),
    (0x1171D, 0x1171D, 12),
    (0x1171F, 0x1171F, 12),
    (0x11722, 0x11725, 12),
    (0x11727, 0x1172B, 12),
    (0x1182F, 0x11837, 12),
    (0x11839, 0x1183A, 12),
    (0x1193B, 0x1193C, 12),
    (0x1193E, 0x1193E, 12),
    (0x11943, 0x11943, 12),
    (0x119D4, 0x119D7, 12),
    (0x119DA, 0x119DB, 12),
    (0x119E0, 0x119E0, 12),
    (0x11A01, 0x11A06, 12),
    (0x11A09, 0x11A0A, 12),
    (0x11A33, 0x11A38, 12),
    (0x11A3B, 0x11A3E, 12),
    (0x11A47, 0x11A47, 12),
    (0x11A51, 0x11A56, 12),
    (0x11A59, 0x11A5B, 12),
    (0x11A8A, 0x11A96, 12),
    (0x11A98, 0x11A99, 12),
    (0x11B60, 0x11B60, 12),
    (0x11B62, 0x11B64, 12),
    (0x11B66, 0x11B66, 12),
    (0x11C30, 0x11C36, 12),
    (0x11C38, 0x11C3D, 12),
    (0x11C92, 0x11CA7, 12),
    (0x11CAA, 0x11CB0, 12),
    (0x11CB2, 0x11CB3, 12),
    (0x11CB5, 0x11CB6, 12),
    (0x11D31, 0x11D36, 12),
    (0x11D3A, 0x11D3A, 12),
    (0x11D3C, 0x11D3D, 12),
    (0x11D3F, 0x11D45, 12),
    (0x11D47, 0x11D47, 12),
    (0x11D90, 0x11D91, 12),
    (0x11D95, 0x11D95, 12),
    (0x11D97, 0x11D97, 12),
    (0x11EF3, 0x11EF4, 12),
    (0x11F00, 0x11F01, 12),
    (0x11F36, 0x11F3A, 12),
    (0x11F40, 0x11F40, 12),
    (0x11F42, 0x11F42, 12),
    (0x11F5A, 0x11F5A, 12),
    (0x11FD5, 0x11FDC, 13),
    (0x11FDD, 0x11FE0, 7),
    (0x11FE1, 0x11FF1, 13),
    (0x13440, 0x13440, 12),
    (0x13447, 0x13455, 12),
    (0x1611E, 0x16129, 12),
    (0x1612D, 0x1612F, 12),
    (0x16AF0, 0x16AF4, 12),
    (0x16B30, 0x16B36, 12),
    (0x16F4F, 0x16F4F, 12),
    (0x16F8F, 0x16F92, 12),
    (0x16FE2, 0x16FE2, 13),
    (0x16FE4, 0x16FE4, 12),
    (0x1BC9D, 0x1BC9E, 12),
    (0x1BCA0, 0x1BCA3, 3),
    (0x1CC00, 0x1CCD5, 13),
    (0x1CCF0, 0x1CCF9, 5),
    (0x1CCFA, 0x1CCFC, 13),
    (0x1CD00, 0x1CEB3, 13),
    (0x1CEBA, 0x1CED0, 13),
    (0x1CEE0, 0x1CEF0, 13),
    (0x1CF00, 0x1CF2D, 12),
    (0x1CF30, 0x1CF46, 12),
    (0x1D167, 0x1D169, 12),
    (0x1D173, 0x1D17A, 3),
    (0x1D17B, 0x1D182, 12),
    (0x1D185, 0x1D18B, 12),
    (0x1D1AA, 0x1D1AD, 12),
    (0x1D1E9, 0x1D1EA, 13),
    (0x1D200, 0x1D241, 13),
    (0x1D242, 0x1D244, 12),
    (0x1D245, 0x1D245, 13),
    (0x1D300, 0x1D356, 13),
    (0x1D6C1, 0x1D6C1, 13),
    (0x1D6DB, 0x1D6DB, 13),
    (0x1D6FB, 0x1D6FB, 13),
    (0x1D715, 0x1D715, 13),
    (0x1D735, 0x1D735, 13),
    (0x1D74F, 0x1D74F, 13),
    (0x1D76F, 0x1D76F, 13),
    (0x1D789, 0x1D789, 13),
    (0x1D7A9, 0x1D7A9, 13),
    (0x1D7C3, 0x1D7C3, 13),
    (0x1D7CE, 0x1D7FF, 5),
    (0x1DA00, 0x1DA36, 12),
    (0x1DA3B, 0x1DA6C, 12),
    (0x1DA75, 0x1DA75, 12),
    (0x1DA84, 0x1DA84, 12),
    (0x1DA9B, 0x1DA9F, 12),
    (0x1DAA1, 0x1DAAF, 12),
    (0x1E000, 0x1E006, 12),
    (0x1E008, 0x1E018, 12),
    (0x1E01B, 0x1E021, 12),
    (0x1E023, 0x1E024, 12),
    (0x1E026, 0x1E02A, 12),
    (0x1E08F, 0x1E08F, 12),
    (0x1E130, 0x1E136, 12),
    (0x1E2AE, 0x1E2AE, 12),
    (0x1E2EC, 0x1E2EF, 12),
    (0x1E2FF, 0x1E2FF, 7),
    (0x1E4EC, 0x1E4EF, 12),
    (0x1E5EE, 0x1E5EF, 12),
    (0x1E6E3, 0x1E6E3, 12),
    (0x1E6E6, 0x1E6E6, 12),
    (0x1E6EE, 0x1E6EF, 12),
    (0x1E6F5, 0x1E6F5, 12),
    (0x1E800, 0x1E8CF, 16),
    (0x1E8D0, 0x1E8D6, 12),
    (0x1E8D7, 0x1E943, 16),
    (0x1E944, 0x1E94A, 12),
    (0x1E94B, 0x1EC6F, 16),
    (0x1EC70, 0x1ECBF, 0),
    (0x1ECC0, 0x1ECFF, 16),
    (0x1ED00, 0x1ED4F, 0),
    (0x1ED50, 0x1EDFF, 16),
    (0x1EE00, 0x1EEEF, 0),
    (0x1EEF0, 0x1EEF1, 13),
    (0x1EEF2, 0x1EEFF, 0),
    (0x1EF00, 0x1EFFF, 16),
    (0x1F000, 0x1F02B, 13),
    (0x1F030, 0x1F093, 13),
    (0x1F0A0, 0x1F0AE, 13),
    (0x1F0B1, 0x1F0BF, 13),
    (0x1F0C1, 0x1F0CF, 13),
    (0x1F0D1, 0x1F0F5, 13),
    (0x1F100, 0x1F10A, 5),
    (0x1F10B, 0x1F10F, 13),
    (0x1F12F, 0x1F12F, 13),
    (0x1F16A, 0x1F16F, 13),
    (0x1F1AD, 0x1F1AD, 13),
    (0x1F260, 0x1F265, 13),
    (0x1F300, 0x1F6D8, 13),
    (0x1F6DC, 0x1F6EC, 13),
    (0x1F6F0, 0x1F6FC, 13),
    (0x1F700, 0x1F7D9, 13),
    (0x1F7E0, 0x1F7EB, 13),
    (0x1F7F0, 0x1F7F0, 13),
    (0x1F800, 0x1F80B, 13),
    (0x1F810, 0x1F847, 13),
    (0x1F850, 0x1F859, 13),
    (0x1F860, 0x1F887, 13),
    (0x1F890, 0x1F8AD, 13),
    (0x1F8B0, 0x1F8BB, 13),
    (0x1F8C0, 0x1F8C1, 13),
    (0x1F8D0, 0x1F8D8, 13),
    (0x1F900, 0x1FA57, 13),
    (0x1FA60, 0x1FA6D, 13),
    (0x1FA70, 0x1FA7C, 13),
    (0x1FA80, 0x1FA8A, 13),
    (0x1FA8E, 0x1FAC6, 13),
    (0x1FAC8, 0x1FAC8, 13),
    (0x1FACD, 0x1FADC, 13),
    (0x1FADF, 0x1FAEA, 13),
    (0x1FAEF, 0x1FAF8, 13),
    (0x1FB00, 0x1FB92, 13),
    (0x1FB94, 0x1FBEF, 13),
    (0x1FBF0, 0x1FBF9, 5),
    (0x1FBFA, 0x1FBFA, 13),
    (0x1FFFE, 0x1FFFF, 3),
    (0x2FFFE, 0x2FFFF, 3),
    (0x3FFFE, 0x3FFFF, 3),
    (0x4FFFE, 0x4FFFF, 3),
    (0x5FFFE, 0x5FFFF, 3),
    (0x6FFFE, 0x6FFFF, 3),
    (0x7FFFE, 0x7FFFF, 3),
    (0x8FFFE, 0x8FFFF, 3),
    (0x9FFFE, 0x9FFFF, 3),
    (0xAFFFE, 0xAFFFF, 3),
    (0xBFFFE, 0xBFFFF, 3),
    (0xCFFFE, 0xCFFFF, 3),
    (0xDFFFE, 0xE00FF, 3),
    (0xE0100, 0xE01EF, 12),
    (0xE01F0, 0xE0FFF, 3),
    (0xEFFFE, 0xEFFFF, 3),
    (0xFFFFE, 0xFFFFF, 3),
    (0x10FFFE, 0x10FFFF, 3),
];
// 763 ranges
static COMBINING_MARK_RANGES: &[(u32, u32)] = &[
    (0x0300, 0x036F),
    (0x0483, 0x0489),
    (0x0591, 0x05BD),
    (0x05BF, 0x05BF),
    (0x05C1, 0x05C2),
    (0x05C4, 0x05C5),
    (0x05C7, 0x05C7),
    (0x0610, 0x061A),
    (0x064B, 0x065F),
    (0x0670, 0x0670),
    (0x06D6, 0x06DC),
    (0x06DF, 0x06E4),
    (0x06E7, 0x06E8),
    (0x06EA, 0x06ED),
    (0x0711, 0x0711),
    (0x0730, 0x074A),
    (0x07A6, 0x07B0),
    (0x07EB, 0x07F3),
    (0x07FD, 0x07FD),
    (0x0816, 0x0819),
    (0x081B, 0x0823),
    (0x0825, 0x0827),
    (0x0829, 0x082D),
    (0x0859, 0x085B),
    (0x0897, 0x089F),
    (0x08CA, 0x08E1),
    (0x08E3, 0x0903),
    (0x093A, 0x093C),
    (0x093E, 0x094F),
    (0x0951, 0x0957),
    (0x0962, 0x0963),
    (0x0981, 0x0983),
    (0x09BC, 0x09BC),
    (0x09BE, 0x09C4),
    (0x09C7, 0x09C8),
    (0x09CB, 0x09CD),
    (0x09D7, 0x09D7),
    (0x09E2, 0x09E3),
    (0x09FE, 0x09FE),
    (0x0A01, 0x0A03),
    (0x0A3C, 0x0A3C),
    (0x0A3E, 0x0A42),
    (0x0A47, 0x0A48),
    (0x0A4B, 0x0A4D),
    (0x0A51, 0x0A51),
    (0x0A70, 0x0A71),
    (0x0A75, 0x0A75),
    (0x0A81, 0x0A83),
    (0x0ABC, 0x0ABC),
    (0x0ABE, 0x0AC5),
    (0x0AC7, 0x0AC9),
    (0x0ACB, 0x0ACD),
    (0x0AE2, 0x0AE3),
    (0x0AFA, 0x0AFF),
    (0x0B01, 0x0B03),
    (0x0B3C, 0x0B3C),
    (0x0B3E, 0x0B44),
    (0x0B47, 0x0B48),
    (0x0B4B, 0x0B4D),
    (0x0B55, 0x0B57),
    (0x0B62, 0x0B63),
    (0x0B82, 0x0B82),
    (0x0BBE, 0x0BC2),
    (0x0BC6, 0x0BC8),
    (0x0BCA, 0x0BCD),
    (0x0BD7, 0x0BD7),
    (0x0C00, 0x0C04),
    (0x0C3C, 0x0C3C),
    (0x0C3E, 0x0C44),
    (0x0C46, 0x0C48),
    (0x0C4A, 0x0C4D),
    (0x0C55, 0x0C56),
    (0x0C62, 0x0C63),
    (0x0C81, 0x0C83),
    (0x0CBC, 0x0CBC),
    (0x0CBE, 0x0CC4),
    (0x0CC6, 0x0CC8),
    (0x0CCA, 0x0CCD),
    (0x0CD5, 0x0CD6),
    (0x0CE2, 0x0CE3),
    (0x0CF3, 0x0CF3),
    (0x0D00, 0x0D03),
    (0x0D3B, 0x0D3C),
    (0x0D3E, 0x0D44),
    (0x0D46, 0x0D48),
    (0x0D4A, 0x0D4D),
    (0x0D57, 0x0D57),
    (0x0D62, 0x0D63),
    (0x0D81, 0x0D83),
    (0x0DCA, 0x0DCA),
    (0x0DCF, 0x0DD4),
    (0x0DD6, 0x0DD6),
    (0x0DD8, 0x0DDF),
    (0x0DF2, 0x0DF3),
    (0x0E31, 0x0E31),
    (0x0E34, 0x0E3A),
    (0x0E47, 0x0E4E),
    (0x0EB1, 0x0EB1),
    (0x0EB4, 0x0EBC),
    (0x0EC8, 0x0ECE),
    (0x0F18, 0x0F19),
    (0x0F35, 0x0F35),
    (0x0F37, 0x0F37),
    (0x0F39, 0x0F39),
    (0x0F3E, 0x0F3F),
    (0x0F71, 0x0F84),
    (0x0F86, 0x0F87),
    (0x0F8D, 0x0F97),
    (0x0F99, 0x0FBC),
    (0x0FC6, 0x0FC6),
    (0x102B, 0x103E),
    (0x1056, 0x1059),
    (0x105E, 0x1060),
    (0x1062, 0x1064),
    (0x1067, 0x106D),
    (0x1071, 0x1074),
    (0x1082, 0x108D),
    (0x108F, 0x108F),
    (0x109A, 0x109D),
    (0x135D, 0x135F),
    (0x1712, 0x1715),
    (0x1732, 0x1734),
    (0x1752, 0x1753),
    (0x1772, 0x1773),
    (0x17B4, 0x17D3),
    (0x17DD, 0x17DD),
    (0x180B, 0x180D),
    (0x180F, 0x180F),
    (0x1885, 0x1886),
    (0x18A9, 0x18A9),
    (0x1920, 0x192B),
    (0x1930, 0x193B),
    (0x1A17, 0x1A1B),
    (0x1A55, 0x1A5E),
    (0x1A60, 0x1A7C),
    (0x1A7F, 0x1A7F),
    (0x1AB0, 0x1ADD),
    (0x1AE0, 0x1AEB),
    (0x1B00, 0x1B04),
    (0x1B34, 0x1B44),
    (0x1B6B, 0x1B73),
    (0x1B80, 0x1B82),
    (0x1BA1, 0x1BAD),
    (0x1BE6, 0x1BF3),
    (0x1C24, 0x1C37),
    (0x1CD0, 0x1CD2),
    (0x1CD4, 0x1CE8),
    (0x1CED, 0x1CED),
    (0x1CF4, 0x1CF4),
    (0x1CF7, 0x1CF9),
    (0x1DC0, 0x1DFF),
    (0x20D0, 0x20F0),
    (0x2CEF, 0x2CF1),
    (0x2D7F, 0x2D7F),
    (0x2DE0, 0x2DFF),
    (0x302A, 0x302F),
    (0x3099, 0x309A),
    (0xA66F, 0xA672),
    (0xA674, 0xA67D),
    (0xA69E, 0xA69F),
    (0xA6F0, 0xA6F1),
    (0xA802, 0xA802),
    (0xA806, 0xA806),
    (0xA80B, 0xA80B),
    (0xA823, 0xA827),
    (0xA82C, 0xA82C),
    (0xA880, 0xA881),
    (0xA8B4, 0xA8C5),
    (0xA8E0, 0xA8F1),
    (0xA8FF, 0xA8FF),
    (0xA926, 0xA92D),
    (0xA947, 0xA953),
    (0xA980, 0xA983),
    (0xA9B3, 0xA9C0),
    (0xA9E5, 0xA9E5),
    (0xAA29, 0xAA36),
    (0xAA43, 0xAA43),
    (0xAA4C, 0xAA4D),
    (0xAA7B, 0xAA7D),
    (0xAAB0, 0xAAB0),
    (0xAAB2, 0xAAB4),
    (0xAAB7, 0xAAB8),
    (0xAABE, 0xAABF),
    (0xAAC1, 0xAAC1),
    (0xAAEB, 0xAAEF),
    (0xAAF5, 0xAAF6),
    (0xABE3, 0xABEA),
    (0xABEC, 0xABED),
    (0xFB1E, 0xFB1E),
    (0xFE00, 0xFE0F),
    (0xFE20, 0xFE2F),
    (0x101FD, 0x101FD),
    (0x102E0, 0x102E0),
    (0x10376, 0x1037A),
    (0x10A01, 0x10A03),
    (0x10A05, 0x10A06),
    (0x10A0C, 0x10A0F),
    (0x10A38, 0x10A3A),
    (0x10A3F, 0x10A3F),
    (0x10AE5, 0x10AE6),
    (0x10D24, 0x10D27),
    (0x10D69, 0x10D6D),
    (0x10EAB, 0x10EAC),
    (0x10EFA, 0x10EFF),
    (0x10F46, 0x10F50),
    (0x10F82, 0x10F85),
    (0x11000, 0x11002),
    (0x11038, 0x11046),
    (0x11070, 0x11070),
    (0x11073, 0x11074),
    (0x1107F, 0x11082),
    (0x110B0, 0x110BA),
    (0x110C2, 0x110C2),
    (0x11100, 0x11102),
    (0x11127, 0x11134),
    (0x11145, 0x11146),
    (0x11173, 0x11173),
    (0x11180, 0x11182),
    (0x111B3, 0x111C0),
    (0x111C9, 0x111CC),
    (0x111CE, 0x111CF),
    (0x1122C, 0x11237),
    (0x1123E, 0x1123E),
    (0x11241, 0x11241),
    (0x112DF, 0x112EA),
    (0x11300, 0x11303),
    (0x1133B, 0x1133C),
    (0x1133E, 0x11344),
    (0x11347, 0x11348),
    (0x1134B, 0x1134D),
    (0x11357, 0x11357),
    (0x11362, 0x11363),
    (0x11366, 0x1136C),
    (0x11370, 0x11374),
    (0x113B8, 0x113C0),
    (0x113C2, 0x113C2),
    (0x113C5, 0x113C5),
    (0x113C7, 0x113CA),
    (0x113CC, 0x113D0),
    (0x113D2, 0x113D2),
    (0x113E1, 0x113E2),
    (0x11435, 0x11446),
    (0x1145E, 0x1145E),
    (0x114B0, 0x114C3),
    (0x115AF, 0x115B5),
    (0x115B8, 0x115C0),
    (0x115DC, 0x115DD),
    (0x11630, 0x11640),
    (0x116AB, 0x116B7),
    (0x1171D, 0x1172B),
    (0x1182C, 0x1183A),
    (0x11930, 0x11935),
    (0x11937, 0x11938),
    (0x1193B, 0x1193E),
    (0x11940, 0x11940),
    (0x11942, 0x11943),
    (0x119D1, 0x119D7),
    (0x119DA, 0x119E0),
    (0x119E4, 0x119E4),
    (0x11A01, 0x11A0A),
    (0x11A33, 0x11A39),
    (0x11A3B, 0x11A3E),
    (0x11A47, 0x11A47),
    (0x11A51, 0x11A5B),
    (0x11A8A, 0x11A99),
    (0x11B60, 0x11B67),
    (0x11C2F, 0x11C36),
    (0x11C38, 0x11C3F),
    (0x11C92, 0x11CA7),
    (0x11CA9, 0x11CB6),
    (0x11D31, 0x11D36),
    (0x11D3A, 0x11D3A),
    (0x11D3C, 0x11D3D),
    (0x11D3F, 0x11D45),
    (0x11D47, 0x11D47),
    (0x11D8A, 0x11D8E),
    (0x11D90, 0x11D91),
    (0x11D93, 0x11D97),
    (0x11EF3, 0x11EF6),
    (0x11F00, 0x11F01),
    (0x11F03, 0x11F03),
    (0x11F34, 0x11F3A),
    (0x11F3E, 0x11F42),
    (0x11F5A, 0x11F5A),
    (0x13440, 0x13440),
    (0x13447, 0x13455),
    (0x1611E, 0x1612F),
    (0x16AF0, 0x16AF4),
    (0x16B30, 0x16B36),
    (0x16F4F, 0x16F4F),
    (0x16F51, 0x16F87),
    (0x16F8F, 0x16F92),
    (0x16FE4, 0x16FE4),
    (0x16FF0, 0x16FF1),
    (0x1BC9D, 0x1BC9E),
    (0x1CF00, 0x1CF2D),
    (0x1CF30, 0x1CF46),
    (0x1D165, 0x1D169),
    (0x1D16D, 0x1D172),
    (0x1D17B, 0x1D182),
    (0x1D185, 0x1D18B),
    (0x1D1AA, 0x1D1AD),
    (0x1D242, 0x1D244),
    (0x1DA00, 0x1DA36),
    (0x1DA3B, 0x1DA6C),
    (0x1DA75, 0x1DA75),
    (0x1DA84, 0x1DA84),
    (0x1DA9B, 0x1DA9F),
    (0x1DAA1, 0x1DAAF),
    (0x1E000, 0x1E006),
    (0x1E008, 0x1E018),
    (0x1E01B, 0x1E021),
    (0x1E023, 0x1E024),
    (0x1E026, 0x1E02A),
    (0x1E08F, 0x1E08F),
    (0x1E130, 0x1E136),
    (0x1E2AE, 0x1E2AE),
    (0x1E2EC, 0x1E2EF),
    (0x1E4EC, 0x1E4EF),
    (0x1E5EE, 0x1E5EF),
    (0x1E6E3, 0x1E6E3),
    (0x1E6E6, 0x1E6E6),
    (0x1E6EE, 0x1E6EF),
    (0x1E6F5, 0x1E6F5),
    (0x1E8D0, 0x1E8D6),
    (0x1E944, 0x1E94A),
    (0xE0100, 0xE01EF),
];

fn bidi_class(ch: char) -> &'static str {
    let cp = ch as u32;
    // binary search in merged ranges
    let mut lo: usize = 0;
    let mut hi: usize = BIDI_RANGES.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        let (s, e, _) = BIDI_RANGES[mid];
        if cp < s {
            hi = mid;
        } else if cp > e {
            lo = mid + 1;
        } else {
            return BC[BIDI_RANGES[mid].2 as usize];
        }
    }
    "L"
}

fn is_combining_mark(ch: char) -> bool {
    let cp = ch as u32;
    let mut lo: usize = 0;
    let mut hi: usize = COMBINING_MARK_RANGES.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        let (s, e) = COMBINING_MARK_RANGES[mid];
        if cp < s {
            hi = mid;
        } else if cp > e {
            lo = mid + 1;
        } else {
            return true;
        }
    }
    false
}

const RTL_TRIGGER_CLASSES: &[&str] = &["R", "AL", "RLE", "RLO", "RLI"];
fn is_rtl_trigger(cls: &str) -> bool {
    RTL_TRIGGER_CLASSES.contains(&cls)
}
fn is_strong_rtl_class(cls: &str) -> bool {
    cls == "R" || cls == "AL"
}
fn is_isolate_initiator(cls: &str) -> bool {
    cls == "LRI" || cls == "RLI" || cls == "FSI"
}
fn is_neutral_or_isolate(cls: &str) -> bool {
    matches!(cls, "B" | "S" | "WS" | "ON" | "FSI" | "LRI" | "RLI" | "PDI")
}

const MAX_DEPTH: i32 = 125;
const MAX_BRACKET_STACK: usize = 63;

fn is_rtl_directional_mark(ch: char) -> bool {
    matches!(ch, '\u{200F}' | '\u{061C}')
}

fn is_bidi_control(ch: char) -> bool {
    matches!(
        ch,
        '\u{200E}'
            | '\u{200F}'
            | '\u{061C}'
            | '\u{202A}'
            | '\u{202B}'
            | '\u{202C}'
            | '\u{202D}'
            | '\u{202E}'
            | '\u{2066}'
            | '\u{2067}'
            | '\u{2068}'
            | '\u{2069}'
    )
}

fn is_ascii(s: &str) -> bool {
    s.is_ascii()
}

fn bracket_pairs() -> &'static [(u32, u32)] {
    // 64 pairs from Unicode 16.0.0 BidiBrackets.txt
    &[
        (0x0028, 0x0029),
        (0x005B, 0x005D),
        (0x007B, 0x007D),
        (0x0F3A, 0x0F3B),
        (0x0F3C, 0x0F3D),
        (0x169B, 0x169C),
        (0x2045, 0x2046),
        (0x207D, 0x207E),
        (0x208D, 0x208E),
        (0x2308, 0x2309),
        (0x230A, 0x230B),
        (0x2329, 0x232A),
        (0x2768, 0x2769),
        (0x276A, 0x276B),
        (0x276C, 0x276D),
        (0x276E, 0x276F),
        (0x2770, 0x2771),
        (0x2772, 0x2773),
        (0x2774, 0x2775),
        (0x27C5, 0x27C6),
        (0x27E6, 0x27E7),
        (0x27E8, 0x27E9),
        (0x27EA, 0x27EB),
        (0x27EC, 0x27ED),
        (0x27EE, 0x27EF),
        (0x2983, 0x2984),
        (0x2985, 0x2986),
        (0x2987, 0x2988),
        (0x2989, 0x298A),
        (0x298B, 0x298C),
        (0x298D, 0x2990),
        (0x298F, 0x298E),
        (0x2991, 0x2992),
        (0x2993, 0x2994),
        (0x2995, 0x2996),
        (0x2997, 0x2998),
        (0x29D8, 0x29D9),
        (0x29DA, 0x29DB),
        (0x29FC, 0x29FD),
        (0x2E22, 0x2E23),
        (0x2E24, 0x2E25),
        (0x2E26, 0x2E27),
        (0x2E28, 0x2E29),
        (0x2E55, 0x2E56),
        (0x2E57, 0x2E58),
        (0x2E59, 0x2E5A),
        (0x2E5B, 0x2E5C),
        (0x3008, 0x3009),
        (0x300A, 0x300B),
        (0x300C, 0x300D),
        (0x300E, 0x300F),
        (0x3010, 0x3011),
        (0x3014, 0x3015),
        (0x3016, 0x3017),
        (0x3018, 0x3019),
        (0x301A, 0x301B),
        (0xFE59, 0xFE5A),
        (0xFE5B, 0xFE5C),
        (0xFE5D, 0xFE5E),
        (0xFF08, 0xFF09),
        (0xFF3B, 0xFF3D),
        (0xFF5B, 0xFF5D),
        (0xFF5F, 0xFF60),
        (0xFF62, 0xFF63),
    ]
}

fn extra_mirror_pairs() -> &'static [(u32, u32)] {
    &[
        (0x003C, 0x003E),
        (0x00AB, 0x00BB),
        (0x2039, 0x203A),
        (0x2208, 0x220B),
        (0x2209, 0x220C),
        (0x220A, 0x220D),
        (0x2215, 0x29F5),
        (0x221F, 0x2BFE),
        (0x2220, 0x29A3),
        (0x2221, 0x299B),
        (0x2222, 0x29A0),
        (0x2224, 0x2AEE),
        (0x223C, 0x223D),
        (0x2243, 0x22CD),
        (0x2245, 0x224C),
        (0x2252, 0x2253),
        (0x2254, 0x2255),
        (0x2264, 0x2265),
        (0x2266, 0x2267),
        (0x2268, 0x2269),
        (0x226A, 0x226B),
        (0x226E, 0x226F),
        (0x2270, 0x2271),
        (0x2272, 0x2273),
        (0x2274, 0x2275),
        (0x2276, 0x2277),
        (0x2278, 0x2279),
        (0x227A, 0x227B),
        (0x227C, 0x227D),
        (0x227E, 0x227F),
        (0x2280, 0x2281),
        (0x2282, 0x2283),
        (0x2284, 0x2285),
        (0x2286, 0x2287),
        (0x2288, 0x2289),
        (0x228A, 0x228B),
        (0x228F, 0x2290),
        (0x2291, 0x2292),
        (0x2298, 0x29B8),
        (0x22A2, 0x22A3),
        (0x22A6, 0x2ADE),
        (0x22A8, 0x2AE4),
        (0x22A9, 0x2AE3),
        (0x22AB, 0x2AE5),
        (0x22B0, 0x22B1),
        (0x22B2, 0x22B3),
        (0x22B4, 0x22B5),
        (0x22B6, 0x22B7),
        (0x22B8, 0x27DC),
        (0x22C9, 0x22CA),
        (0x22CB, 0x22CC),
        (0x22D0, 0x22D1),
        (0x22D6, 0x22D7),
        (0x22D8, 0x22D9),
        (0x22DA, 0x22DB),
        (0x22DC, 0x22DD),
        (0x22DE, 0x22DF),
        (0x22E0, 0x22E1),
        (0x22E2, 0x22E3),
        (0x22E4, 0x22E5),
        (0x22E6, 0x22E7),
        (0x22E8, 0x22E9),
        (0x22EA, 0x22EB),
        (0x22EC, 0x22ED),
        (0x22F0, 0x22F1),
        (0x22F2, 0x22FA),
        (0x22F3, 0x22FB),
        (0x22F4, 0x22FC),
        (0x22F6, 0x22FD),
        (0x22F7, 0x22FE),
        (0x27C3, 0x27C4),
        (0x27C8, 0x27C9),
        (0x27CB, 0x27CD),
        (0x27D5, 0x27D6),
        (0x27DD, 0x27DE),
        (0x27E2, 0x27E3),
        (0x27E4, 0x27E5),
        (0x29A4, 0x29A5),
        (0x29A8, 0x29A9),
        (0x29AA, 0x29AB),
        (0x29AC, 0x29AD),
        (0x29AE, 0x29AF),
        (0x29C0, 0x29C1),
        (0x29C4, 0x29C5),
        (0x29CF, 0x29D0),
        (0x29D1, 0x29D2),
        (0x29D4, 0x29D5),
        (0x29E8, 0x29E9),
        (0x29F8, 0x29F9),
        (0x2A2B, 0x2A2C),
        (0x2A2D, 0x2A2E),
        (0x2A34, 0x2A35),
        (0x2A3C, 0x2A3D),
        (0x2A64, 0x2A65),
        (0x2A79, 0x2A7A),
        (0x2A7B, 0x2A7C),
        (0x2A7D, 0x2A7E),
        (0x2A7F, 0x2A80),
        (0x2A81, 0x2A82),
        (0x2A83, 0x2A84),
        (0x2A85, 0x2A86),
        (0x2A87, 0x2A88),
        (0x2A89, 0x2A8A),
        (0x2A8B, 0x2A8C),
        (0x2A8D, 0x2A8E),
        (0x2A8F, 0x2A90),
        (0x2A91, 0x2A92),
        (0x2A93, 0x2A94),
        (0x2A95, 0x2A96),
        (0x2A97, 0x2A98),
        (0x2A99, 0x2A9A),
        (0x2A9B, 0x2A9C),
        (0x2A9D, 0x2A9E),
        (0x2A9F, 0x2AA0),
        (0x2AA1, 0x2AA2),
        (0x2AA6, 0x2AA7),
        (0x2AA8, 0x2AA9),
        (0x2AAA, 0x2AAB),
        (0x2AAC, 0x2AAD),
        (0x2AAF, 0x2AB0),
        (0x2AB1, 0x2AB2),
        (0x2AB3, 0x2AB4),
        (0x2AB5, 0x2AB6),
        (0x2AB7, 0x2AB8),
        (0x2AB9, 0x2ABA),
        (0x2ABB, 0x2ABC),
        (0x2ABD, 0x2ABE),
        (0x2ABF, 0x2AC0),
        (0x2AC1, 0x2AC2),
        (0x2AC3, 0x2AC4),
        (0x2AC5, 0x2AC6),
        (0x2AC7, 0x2AC8),
        (0x2AC9, 0x2ACA),
        (0x2ACB, 0x2ACC),
        (0x2ACD, 0x2ACE),
        (0x2ACF, 0x2AD0),
        (0x2AD1, 0x2AD2),
        (0x2AD3, 0x2AD4),
        (0x2AD5, 0x2AD6),
        (0x2AEC, 0x2AED),
        (0x2AF7, 0x2AF8),
        (0x2AF9, 0x2AFA),
        (0x2E02, 0x2E03),
        (0x2E04, 0x2E05),
        (0x2E09, 0x2E0A),
        (0x2E0C, 0x2E0D),
        (0x2E1C, 0x2E1D),
        (0x2E20, 0x2E21),
        (0xFE64, 0xFE65),
        (0xFF1C, 0xFF1E),
    ]
}

fn canonical_bracket(ch: char) -> char {
    match ch {
        '\u{2329}' => '\u{3008}',
        '\u{232A}' => '\u{3009}',
        _ => ch,
    }
}

fn build_bracket_maps() -> (HashMap<char, char>, HashMap<char, char>) {
    let mut open_to_close = HashMap::new();
    let mut close_to_open = HashMap::new();
    for &(o, c) in bracket_pairs() {
        let o = char::from_u32(o).unwrap();
        let c = char::from_u32(c).unwrap();
        open_to_close.insert(o, c);
        close_to_open.insert(c, o);
    }
    (open_to_close, close_to_open)
}

fn build_mirror_map() -> HashMap<char, char> {
    let mut m = HashMap::new();
    for &(l, r) in bracket_pairs().iter().chain(extra_mirror_pairs().iter()) {
        let l = char::from_u32(l).unwrap();
        let r = char::from_u32(r).unwrap();
        m.insert(l, r);
        m.insert(r, l);
    }
    m
}

/// Returns `true` when `text` should enter the bidirectional layout path.
pub(super) fn has_rtl(text: &str) -> bool {
    if is_ascii(text) {
        return false;
    }
    for ch in text.chars() {
        if is_rtl_directional_mark(ch) {
            continue;
        }
        if is_rtl_trigger(bidi_class(ch)) {
            return true;
        }
    }
    false
}

/// Returns `true` when `text` contains a strong RTL character.
pub(super) fn has_strong_rtl(text: &str) -> bool {
    if is_ascii(text) {
        return false;
    }
    for ch in text.chars() {
        if is_rtl_directional_mark(ch) {
            continue;
        }
        if is_strong_rtl_class(bidi_class(ch)) {
            return true;
        }
    }
    false
}

/// Removes explicit Unicode bidirectional formatting controls from `text`.
pub(super) fn strip_bidi_controls(text: &str) -> String {
    if is_ascii(text) {
        return text.to_string();
    }
    if !text.chars().any(is_bidi_control) {
        return text.to_string();
    }
    text.chars().filter(|&ch| !is_bidi_control(ch)).collect()
}

fn is_combining_or_variation(ch: char) -> bool {
    let code = ch as u32;
    if (0xFE00..=0xFE0F).contains(&code) || (0xE0100..=0xE01EF).contains(&code) {
        return true;
    }
    is_combining_mark(ch)
}

/// Reverses neutral clusters and mirrors glyphs for standalone odd-level cells.
pub(super) fn mirror_neutral_rtl(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut clusters: Vec<String> = Vec::new();
    for &ch in &chars {
        if !clusters.is_empty() && is_combining_or_variation(ch) {
            clusters.last_mut().unwrap().push(ch);
        } else {
            clusters.push(ch.to_string());
        }
    }
    let mirror_map = build_mirror_map();
    let mut mirrored: Vec<String> = Vec::with_capacity(clusters.len());
    for cluster in clusters.into_iter().rev() {
        let mut it = cluster.chars();
        let base = it.next().unwrap();
        let rest: String = it.collect();
        let mirrored_base = mirror_map.get(&base).copied().unwrap_or(base);
        let mut s = String::new();
        s.push(mirrored_base);
        s.push_str(&rest);
        mirrored.push(s);
    }
    mirrored.concat()
}

fn match_isolates(classes: &[&str]) -> (HashMap<usize, usize>, HashMap<usize, usize>) {
    let mut stack: Vec<usize> = Vec::new();
    let mut match_pdi: HashMap<usize, usize> = HashMap::new();
    let mut match_open: HashMap<usize, usize> = HashMap::new();
    for (idx, &cls) in classes.iter().enumerate() {
        if is_isolate_initiator(cls) {
            stack.push(idx);
        } else if cls == "PDI" {
            if let Some(open_idx) = stack.pop() {
                match_pdi.insert(open_idx, idx);
                match_open.insert(idx, open_idx);
            }
        }
    }
    (match_pdi, match_open)
}

fn first_strong_level(
    classes: &[&str],
    start: usize,
    end: usize,
    match_pdi: &HashMap<usize, usize>,
    stop_at_pdi: bool,
) -> i32 {
    let mut idx = start;
    while idx < end {
        let cls = classes[idx];
        if is_isolate_initiator(cls) {
            let pdi = match_pdi.get(&idx).copied();
            if pdi.is_none() {
                return 0;
            }
            idx = pdi.unwrap() + 1;
            continue;
        }
        if cls == "PDI" {
            if stop_at_pdi {
                return 0;
            }
            idx += 1;
            continue;
        }
        if cls == "L" {
            return 0;
        }
        if cls == "R" || cls == "AL" {
            return 1;
        }
        idx += 1;
    }
    0
}

/// Resolves per-character bidirectional embedding levels for one paragraph.
pub(super) fn resolve_levels(text: &str, base_level: Option<i32>) -> (i32, Vec<i32>) {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    if n == 0 {
        return (base_level.unwrap_or(0), Vec::new());
    }

    let orig_classes: Vec<&'static str> = chars.iter().map(|&ch| bidi_class(ch)).collect();
    let (match_pdi, match_open) = match_isolates(&orig_classes);
    let base_level =
        base_level.unwrap_or_else(|| first_strong_level(&orig_classes, 0, n, &match_pdi, false));

    // X1-X8
    let mut explicit_levels: Vec<i32> = vec![base_level; n];
    let mut types: Vec<&'static str> = orig_classes.clone();
    // stack items: (level, override_type_or_None, is_isolate)
    let mut stack: Vec<(i32, Option<&'static str>, bool)> = vec![(base_level, None, false)];
    let mut overflow_isolate: i32 = 0;
    let mut overflow_embedding: i32 = 0;
    let mut valid_isolate: i32 = 0;

    for i in 0..n {
        let cls = orig_classes[i];
        let (cur_level, cur_override, _cur_isolate) = stack.last().copied().unwrap();
        if cls == "RLE" || cls == "LRE" || cls == "RLO" || cls == "LRO" {
            let next_lvl = if cls == "RLE" || cls == "RLO" {
                (cur_level + 1) | 1
            } else {
                (cur_level + 2) & !1
            };
            if next_lvl <= MAX_DEPTH && overflow_isolate == 0 && overflow_embedding == 0 {
                let override_ty = if cls == "RLO" {
                    Some("R")
                } else if cls == "LRO" {
                    Some("L")
                } else {
                    None
                };
                stack.push((next_lvl, override_ty, false));
            } else if overflow_isolate == 0 {
                overflow_embedding += 1;
            }
            explicit_levels[i] = cur_level;
            types[i] = "BN";
        } else if is_isolate_initiator(cls) {
            explicit_levels[i] = cur_level;
            if let Some(ov) = cur_override {
                types[i] = ov;
            }
            if overflow_isolate == 0 && overflow_embedding == 0 {
                let next_lvl = if cls == "FSI" {
                    let iso_end = match_pdi.get(&i).copied().unwrap_or(n);
                    let iso_dir =
                        first_strong_level(&orig_classes, i + 1, iso_end, &match_pdi, true);
                    if iso_dir == 1 {
                        (cur_level + 1) | 1
                    } else {
                        (cur_level + 2) & !1
                    }
                } else if cls == "RLI" {
                    (cur_level + 1) | 1
                } else {
                    (cur_level + 2) & !1
                };
                if next_lvl <= MAX_DEPTH {
                    valid_isolate += 1;
                    stack.push((next_lvl, None, true));
                } else {
                    overflow_isolate += 1;
                }
            } else {
                overflow_isolate += 1;
            }
        } else if cls == "PDI" {
            if overflow_isolate > 0 {
                overflow_isolate -= 1;
            } else if valid_isolate > 0 {
                overflow_embedding = 0;
                while stack.len() > 1 && !stack.last().unwrap().2 {
                    stack.pop();
                }
                if stack.len() > 1 {
                    stack.pop();
                }
                valid_isolate -= 1;
            }
            explicit_levels[i] = stack.last().unwrap().0;
            if let Some(ov) = stack.last().unwrap().1 {
                types[i] = ov;
            }
        } else if cls == "PDF" {
            explicit_levels[i] = cur_level;
            types[i] = "BN";
            if overflow_isolate > 0 {
                // pass
            } else if overflow_embedding > 0 {
                overflow_embedding -= 1;
            } else if stack.len() > 1 && !stack.last().unwrap().2 {
                stack.pop();
            }
        } else if cls == "B" {
            explicit_levels[i] = base_level;
        } else if cls == "BN" {
            explicit_levels[i] = cur_level;
        } else {
            explicit_levels[i] = cur_level;
            if let Some(ov) = cur_override {
                types[i] = ov;
            }
        }
    }

    // X9-X10 / BD13: Partition non-BN indices into level runs
    let mut level_runs: Vec<Vec<usize>> = Vec::new();
    let mut run_by_start: HashMap<usize, usize> = HashMap::new();
    let mut current_run: Vec<usize> = Vec::new();
    let mut current_lvl: i32 = -1;
    for i in 0..n {
        if types[i] == "BN" {
            continue;
        }
        let lvl = explicit_levels[i];
        if !current_run.is_empty() && lvl != current_lvl {
            let start_idx = current_run[0];
            run_by_start.insert(start_idx, level_runs.len());
            level_runs.push(current_run);
            current_run = vec![i];
            current_lvl = lvl;
        } else {
            if current_run.is_empty() {
                current_lvl = lvl;
            }
            current_run.push(i);
            current_lvl = lvl;
        }
    }
    if !current_run.is_empty() {
        run_by_start.insert(current_run[0], level_runs.len());
        level_runs.push(current_run);
    }

    // prev/next non-BN
    let mut prev_non_bn: Vec<i32> = vec![-1; n];
    let mut last_seen: i32 = -1;
    for i in 0..n {
        prev_non_bn[i] = last_seen;
        if types[i] != "BN" {
            last_seen = i as i32;
        }
    }
    let mut next_non_bn: Vec<i32> = vec![-1; n];
    let mut next_seen: i32 = -1;
    for i in (0..n).rev() {
        next_non_bn[i] = next_seen;
        if types[i] != "BN" {
            next_seen = i as i32;
        }
    }

    // Chain level runs into BD13 isolating run sequences.
    let mut iso_sequences: Vec<Vec<usize>> = Vec::new();
    for run_idx in 0..level_runs.len() {
        let run = &level_runs[run_idx];
        let first_i = run[0];
        if orig_classes[first_i] == "PDI" && match_open.contains_key(&first_i) {
            let open_i = match_open[&first_i];
            if explicit_levels[open_i] == explicit_levels[first_i] {
                continue;
            }
        }
        let mut seq = run.clone();
        let mut cur_run = run.clone();
        loop {
            let last_i = *cur_run.last().unwrap();
            if is_isolate_initiator(orig_classes[last_i]) && match_pdi.contains_key(&last_i) {
                let pdi_i = match_pdi[&last_i];
                if let Some(&next_run_idx) = run_by_start.get(&pdi_i) {
                    if explicit_levels[pdi_i] == explicit_levels[last_i] {
                        cur_run = level_runs[next_run_idx].clone();
                        seq.extend(cur_run.iter().copied());
                        continue;
                    }
                }
            }
            break;
        }
        iso_sequences.push(seq);
    }

    let mut resolved_levels = explicit_levels.clone();

    for seq in iso_sequences.iter() {
        let run_level = explicit_levels[seq[0]];
        let p_idx = prev_non_bn[seq[0]];
        let prev_level = if p_idx < 0 {
            base_level
        } else {
            explicit_levels[p_idx as usize]
        };
        let last_i = *seq.last().unwrap();
        let next_level =
            if is_isolate_initiator(orig_classes[last_i]) && !match_pdi.contains_key(&last_i) {
                base_level
            } else {
                let n_idx = next_non_bn[last_i];
                if n_idx < 0 {
                    base_level
                } else {
                    explicit_levels[n_idx as usize]
                }
            };

        let sos = if (prev_level.max(run_level)).rem_euclid(2) == 1 {
            "R"
        } else {
            "L"
        };
        let eos = if (run_level.max(next_level)).rem_euclid(2) == 1 {
            "R"
        } else {
            "L"
        };
        let embed_dir = if run_level.rem_euclid(2) == 1 { "R" } else { "L" };

        // W1
        let mut prev_type = sos;
        for &idx in seq.iter() {
            if types[idx] == "NSM" {
                types[idx] = if matches!(prev_type, "LRI" | "RLI" | "FSI" | "PDI") {
                    "ON"
                } else {
                    prev_type
                };
            }
            prev_type = types[idx];
        }

        // W2
        let mut last_strong = sos;
        for &idx in seq.iter() {
            let t = types[idx];
            if t == "L" || t == "R" || t == "AL" {
                last_strong = t;
            } else if t == "EN" && last_strong == "AL" {
                types[idx] = "AN";
            }
        }

        // W3
        for &idx in seq.iter() {
            if types[idx] == "AL" {
                types[idx] = "R";
            }
        }

        // W4
        let seq_len = seq.len();
        for pos in 1..(if seq_len >= 2 { seq_len - 1 } else { 0 }) {
            let idx = seq[pos];
            let t = types[idx];
            let prev_t = types[seq[pos - 1]];
            let next_t = types[seq[pos + 1]];
            if t == "ES" && prev_t == "EN" && next_t == "EN" {
                types[idx] = "EN";
            } else if t == "CS" && prev_t == next_t && (prev_t == "EN" || prev_t == "AN") {
                types[idx] = prev_t;
            }
        }

        // W5
        let mut pos: usize = 0;
        while pos < seq_len {
            if types[seq[pos]] == "ET" {
                let mut end_pos = pos;
                while end_pos < seq_len && types[seq[end_pos]] == "ET" {
                    end_pos += 1;
                }
                let left_en = pos > 0 && types[seq[pos - 1]] == "EN";
                let right_en = end_pos < seq_len && types[seq[end_pos]] == "EN";
                if left_en || right_en {
                    for k in pos..end_pos {
                        types[seq[k]] = "EN";
                    }
                }
                pos = end_pos;
            } else {
                pos += 1;
            }
        }

        // W6
        for &idx in seq.iter() {
            if matches!(types[idx], "ES" | "ET" | "CS") {
                types[idx] = "ON";
            }
        }

        // W7
        let mut last_strong2 = sos;
        for &idx in seq.iter() {
            let t = types[idx];
            if t == "L" || t == "R" {
                last_strong2 = t;
            } else if t == "EN" && last_strong2 == "L" {
                types[idx] = "L";
            }
        }

        // N0
        resolve_paired_brackets(&chars, seq, &orig_classes, &mut types, sos, embed_dir);

        // N1 & N2
        let mut pos2: usize = 0;
        while pos2 < seq_len {
            if is_neutral_or_isolate(types[seq[pos2]]) {
                let mut end_pos = pos2;
                while end_pos < seq_len && is_neutral_or_isolate(types[seq[end_pos]]) {
                    end_pos += 1;
                }
                let before = if pos2 == 0 { sos } else { types[seq[pos2 - 1]] };
                let after = if end_pos == seq_len {
                    eos
                } else {
                    types[seq[end_pos]]
                };
                let before_dir = if matches!(before, "R" | "EN" | "AN") {
                    "R"
                } else {
                    before
                };
                let after_dir = if matches!(after, "R" | "EN" | "AN") {
                    "R"
                } else {
                    after
                };
                let resolved = if before_dir == after_dir && matches!(before_dir, "L" | "R") {
                    before_dir
                } else {
                    embed_dir
                };
                for k in pos2..end_pos {
                    types[seq[k]] = resolved;
                }
                pos2 = end_pos;
            } else {
                pos2 += 1;
            }
        }

        // I1 & I2
        for &idx in seq.iter() {
            let t = types[idx];
            if run_level.rem_euclid(2) == 0 {
                if t == "R" {
                    resolved_levels[idx] = run_level + 1;
                } else if t == "AN" || t == "EN" {
                    resolved_levels[idx] = run_level + 2;
                }
            } else {
                if t == "L" || t == "EN" || t == "AN" {
                    resolved_levels[idx] = run_level + 1;
                }
            }
        }
    }

    // Propagate to BN
    for i in 0..n {
        if types[i] == "BN" {
            if prev_non_bn[i] >= 0 {
                resolved_levels[i] = resolved_levels[prev_non_bn[i] as usize];
            } else if next_non_bn[i] >= 0 {
                resolved_levels[i] = resolved_levels[next_non_bn[i] as usize];
            } else {
                resolved_levels[i] = base_level;
            }
        }
    }

    (base_level, resolved_levels)
}

fn resolve_paired_brackets(
    chars: &[char],
    seq: &[usize],
    orig_classes: &[&'static str],
    types: &mut [&'static str],
    sos: &str,
    embed_dir: &str,
) {
    let (open_to_close, close_to_open) = build_bracket_maps();
    let mut open_stack: Vec<(usize, char)> = Vec::new(); // (pos in seq, expected close)
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for (pos, &idx) in seq.iter().enumerate() {
        if types[idx] != "ON" {
            continue;
        }
        let ch = canonical_bracket(chars[idx]);
        if let Some(&close_ch) = open_to_close.get(&ch) {
            if open_stack.len() >= MAX_BRACKET_STACK {
                break;
            }
            open_stack.push((pos, close_ch));
        } else if close_to_open.contains_key(&ch) {
            // find matching open
            let mut found: Option<usize> = None;
            for s_idx in (0..open_stack.len()).rev() {
                if open_stack[s_idx].1 == ch {
                    found = Some(s_idx);
                    break;
                }
            }
            if let Some(s_idx) = found {
                pairs.push((open_stack[s_idx].0, pos));
                open_stack.truncate(s_idx);
            }
        }
    }

    pairs.sort();
    let seq_len = seq.len();
    let opposite_dir = if embed_dir == "R" { "L" } else { "R" };

    let mut set_with_trailing_nsm =
        |bracket_pos: usize, direction: &'static str, types: &mut [&'static str]| {
            types[seq[bracket_pos]] = direction;
            let mut k = bracket_pos + 1;
            while k < seq_len && orig_classes[seq[k]] == "NSM" {
                types[seq[k]] = direction;
                k += 1;
            }
        };

    for (open_pos, close_pos) in pairs {
        let mut found_embed = false;
        let mut found_opposite = false;
        for p in (open_pos + 1)..close_pos {
            let t = types[seq[p]];
            let strong = if t == "R" || t == "EN" || t == "AN" {
                Some("R")
            } else if t == "L" {
                Some("L")
            } else {
                None
            };
            if let Some(s) = strong {
                if s == embed_dir {
                    found_embed = true;
                    break;
                }
                if s == opposite_dir {
                    found_opposite = true;
                }
            }
        }
        let resolved = if found_embed {
            Some(embed_dir)
        } else if found_opposite {
            let mut prev_strong = sos;
            let mut p: isize = open_pos as isize - 1;
            while p >= 0 {
                let t = types[seq[p as usize]];
                if t == "L" || t == "R" || t == "EN" || t == "AN" {
                    prev_strong = if t == "R" || t == "EN" || t == "AN" {
                        "R"
                    } else {
                        "L"
                    };
                    break;
                }
                p -= 1;
            }
            if prev_strong == opposite_dir {
                Some(opposite_dir)
            } else {
                Some(embed_dir)
            }
        } else {
            None
        };
        if let Some(resolved_dir) = resolved {
            let dir_static: &'static str = if resolved_dir == "R" { "R" } else { "L" };
            set_with_trailing_nsm(open_pos, dir_static, types);
            set_with_trailing_nsm(close_pos, dir_static, types);
        }
    }
}

/// Applies UAX #9 rule L1 level resets for one line.
pub(super) fn apply_l1_levels(
    levels: &[i32],
    is_whitespace: &[bool],
    base_level: i32,
    is_separator: Option<&[bool]>,
) -> super::Res<Vec<i32>> {
    let mut line_levels: Vec<i32> = levels.to_vec();
    if let Some(is_sep) = is_separator {
        for (sep_idx, &sep) in is_sep.iter().enumerate() {
            if sep {
                if sep_idx >= line_levels.len() {
                    return super::fail("IndexError");
                }
                line_levels[sep_idx] = base_level;
                let mut j = sep_idx as isize - 1;
                while j >= 0 {
                    let jj = j as usize;
                    if jj >= is_whitespace.len() {
                        return super::fail("IndexError");
                    }
                    if !is_whitespace[jj] {
                        break;
                    }
                    if jj >= line_levels.len() {
                        return super::fail("IndexError");
                    }
                    line_levels[jj] = base_level;
                    j -= 1;
                }
            }
        }
    }

    let mut idx = line_levels.len() as isize - 1;
    while idx >= 0 {
        let ii = idx as usize;
        if ii >= is_whitespace.len() {
            return super::fail("IndexError");
        }
        if !is_whitespace[ii] {
            break;
        }
        line_levels[ii] = base_level;
        idx -= 1;
    }
    Ok(line_levels)
}

/// Returns visual left-to-right item indices for one line (UAX #9 L1 and L2).
pub(super) fn reorder_visual_indices(
    levels: &[super::BidiLevelVal],
    is_whitespace: &[bool],
    base_level: i32,
    is_separator: Option<&[bool]>,
) -> super::Res<Vec<usize>> {
    let n = levels.len();
    if n <= 1 {
        return Ok((0..n).collect());
    }

    // L1 operates on numeric values; resets produce int base_level.
    let mut line_levels: Vec<super::BidiLevelVal> = levels.to_vec();
    if let Some(is_sep) = is_separator {
        for (sep_idx, &sep) in is_sep.iter().enumerate() {
            if sep {
                if sep_idx >= line_levels.len() {
                    return super::fail("IndexError");
                }
                line_levels[sep_idx] = super::BidiLevelVal::Int(base_level);
                let mut j = sep_idx as isize - 1;
                while j >= 0 {
                    let jj = j as usize;
                    if jj >= is_whitespace.len() {
                        return super::fail("IndexError");
                    }
                    if !is_whitespace[jj] {
                        break;
                    }
                    if jj >= line_levels.len() {
                        return super::fail("IndexError");
                    }
                    line_levels[jj] = super::BidiLevelVal::Int(base_level);
                    j -= 1;
                }
            }
        }
    }
    let mut idx = line_levels.len() as isize - 1;
    while idx >= 0 {
        let ii = idx as usize;
        if ii >= is_whitespace.len() {
            return super::fail("IndexError");
        }
        if !is_whitespace[ii] {
            break;
        }
        line_levels[ii] = super::BidiLevelVal::Int(base_level);
        idx -= 1;
    }

    // Python: max(line_levels) with first-wins on tie.
    let mut max_level = line_levels[0];
    let mut max_num = max_level.numeric().ok_or_else(|| "TypeError".to_string())?;
    for &lvl in &line_levels[1..] {
        let num = lvl.numeric().ok_or_else(|| "TypeError".to_string())?;
        if num > max_num {
            max_level = lvl;
            max_num = num;
        }
    }
    if max_num == 0.0 {
        return Ok((0..n).collect());
    }

    // Min odd by numeric value, first on tie.
    let mut min_odd: Option<super::BidiLevelVal> = None;
    let mut min_odd_num = 0.0f64;
    for &lvl in &line_levels {
        let num = lvl.numeric().ok_or_else(|| "TypeError".to_string())?;
        let is_odd = (num % 2.0) == 1.0;
        if is_odd {
            match min_odd {
                None => {
                    min_odd = Some(lvl);
                    min_odd_num = num;
                }
                Some(_) if num < min_odd_num => {
                    min_odd = Some(lvl);
                    min_odd_num = num;
                }
                _ => {}
            }
        }
    }
    let Some(min_odd_val) = min_odd else {
        return Ok((0..n).collect());
    };
    if min_odd_num > max_num {
        return Ok((0..n).collect());
    }

    // range(max_level, min_odd - 1, -1): Python rejects float endpoints.
    let max_i = max_level.as_int().ok_or_else(|| "TypeError".to_string())?;
    let min_odd_i = min_odd_val.as_int().ok_or_else(|| "TypeError".to_string())?;

    let mut order: Vec<usize> = (0..n).collect();
    let mut level = max_i;
    while level >= min_odd_i {
        let mut i: usize = 0;
        while i < n {
            let li = line_levels[order[i]]
                .numeric()
                .ok_or_else(|| "TypeError".to_string())?;
            if li >= level as f64 {
                let mut j = i + 1;
                while j < n {
                    let lj = line_levels[order[j]]
                        .numeric()
                        .ok_or_else(|| "TypeError".to_string())?;
                    if lj >= level as f64 {
                        j += 1;
                    } else {
                        break;
                    }
                }
                order[i..j].reverse();
                i = j;
            } else {
                i += 1;
            }
        }
        level -= 1;
    }
    Ok(order)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_rtl_cases() {
        assert!(!has_rtl(""));
        assert!(!has_rtl("ABC 123"));
        assert!(has_rtl("שלום"));
        assert!(!has_rtl("\u{0661}\u{0662}")); // AN digits only
        assert!(!has_rtl("\u{200F}")); // RLM alone does not trigger
        assert!(has_rtl("\u{202B}")); // RLE triggers
        assert!(has_rtl("A\u{05D0}B")); // mixed
    }

    #[test]
    fn has_strong_rtl_cases() {
        assert!(!has_strong_rtl(""));
        assert!(!has_strong_rtl("ABC"));
        assert!(has_strong_rtl("שלום"));
        assert!(!has_strong_rtl("\u{0661}")); // AN not strong RTL
        assert!(!has_strong_rtl("\u{200F}")); // RLM excluded
    }

    #[test]
    fn strip_bidi_controls_cases() {
        assert_eq!(strip_bidi_controls(""), "");
        assert_eq!(strip_bidi_controls("ABC"), "ABC");
        assert_eq!(
            strip_bidi_controls("A\u{200E}B\u{200F}C\u{202A}D\u{202C}"),
            "ABCD"
        );
        assert_eq!(strip_bidi_controls("\u{2066}X\u{2069}"), "X");
        // ZWJ/ZWNJ preserved
        assert_eq!(
            strip_bidi_controls("A\u{200D}B\u{200C}C"),
            "A\u{200D}B\u{200C}C"
        );
    }

    #[test]
    fn mirror_neutral_rtl_cases() {
        assert_eq!(mirror_neutral_rtl(""), "");
        assert_eq!(mirror_neutral_rtl("(ABC)"), "(CBA)");
        assert_eq!(mirror_neutral_rtl("<->"), "<->");
        // combining mark stays attached to base
        assert_eq!(mirror_neutral_rtl("A\u{0301}B"), "BA\u{0301}");
    }

    #[test]
    fn resolve_levels_negative_base_level() {
        // upstream 5e3dc6c95: base_level -1 must be handled like Python
        assert_eq!(
            resolve_levels("abc \u{05D0}", Some(-1)),
            (-1, vec![0, 0, 0, -1, -1])
        );
    }

    #[test]
    fn resolve_levels_empty_and_ascii() {
        assert_eq!(resolve_levels("", None), (0, vec![]));
        assert_eq!(resolve_levels("", Some(1)), (1, vec![]));
        let (base, levels) = resolve_levels("ABC", None);
        assert_eq!(base, 0);
        assert_eq!(levels, vec![0, 0, 0]);
    }

    #[test]
    fn resolve_levels_mixed_rtl_ltr_digits() {
        // mixed
        let (base, levels) = resolve_levels("A\u{05D0}B", None);
        assert_eq!((base, levels), (0, vec![0, 1, 0]));
        // digits after RTL
        let (base, levels) = resolve_levels("A\u{05D0}123B", None);
        assert_eq!((base, levels), (0, vec![0, 1, 2, 2, 2, 0]));
        // Arabic-Indic digits (AN) with RTL
        let (base, levels) = resolve_levels("\u{05D0}\u{0661}\u{0662}\u{05D1}", None);
        assert_eq!(base, 1);
        assert_eq!(levels, vec![1, 2, 2, 1]);
    }

    #[test]
    fn resolve_levels_brackets_neutrals() {
        let (base, levels) = resolve_levels("(\u{05D0})", None);
        assert_eq!((base, levels), (1, vec![1, 1, 1]));
        // neutral between strongs
        let (base, levels) = resolve_levels("A B", None);
        assert_eq!(base, 0);
        assert_eq!(levels, vec![0, 0, 0]);
    }

    fn ints(v: &[i32]) -> Vec<super::super::BidiLevelVal> {
        v.iter().map(|&x| super::super::BidiLevelVal::Int(x)).collect()
    }

    #[test]
    fn apply_l1_and_reorder_visual() {
        // trailing whitespace reset
        let levels = vec![0, 1, 1, 0];
        let ws = vec![false, false, false, true];
        let reset = apply_l1_levels(&levels, &ws, 0, None).unwrap();
        assert_eq!(reset, vec![0, 1, 1, 0]); // last is whitespace already level 0
        let reset2 =
            apply_l1_levels(&[0, 1, 1, 1], &[false, false, false, true], 0, None).unwrap();
        assert_eq!(reset2, vec![0, 1, 1, 0]);

        // reorder
        let order =
            reorder_visual_indices(&ints(&[0, 1, 1, 0]), &[false, false, false, false], 0, None)
                .unwrap();
        assert_eq!(order, vec![0, 2, 1, 3]);
        // empty
        assert_eq!(
            reorder_visual_indices(&[], &[], 0, None).unwrap(),
            Vec::<usize>::new()
        );
        assert_eq!(apply_l1_levels(&[], &[], 0, None).unwrap(), Vec::<i32>::new());
    }

    #[test]
    fn apply_l1_levels_mismatched_lengths_match_python() {
        // shorter is_whitespace than levels => IndexError
        assert_eq!(
            apply_l1_levels(&[0, 1, 2], &[false], 0, None),
            Err("IndexError".to_string())
        );
        // longer is_whitespace than levels => ok (Python ignores extra)
        assert_eq!(
            apply_l1_levels(&[0], &[false, true], 0, None),
            Ok(vec![0])
        );
        // empty levels, nonempty ws => ok
        assert_eq!(apply_l1_levels(&[], &[false], 0, None), Ok(vec![]));
        // nonempty levels, empty ws => IndexError
        assert_eq!(
            apply_l1_levels(&[0], &[], 0, None),
            Err("IndexError".to_string())
        );
        // empty both => ok
        assert_eq!(apply_l1_levels(&[], &[], 0, None), Ok(vec![]));

        // separator longer than levels, true beyond levels => IndexError
        assert_eq!(
            apply_l1_levels(&[0], &[false], 0, Some(&[false, true])),
            Err("IndexError".to_string())
        );
        // separator shorter than levels => ok
        assert_eq!(
            apply_l1_levels(&[0, 1], &[false, false], 0, Some(&[true])),
            Ok(vec![0, 1])
        );
        // separator triggers but whitespace shorter => IndexError
        assert_eq!(
            apply_l1_levels(&[0, 1], &[], 0, Some(&[true, false])),
            Err("IndexError".to_string())
        );
        assert_eq!(
            apply_l1_levels(&[0, 1], &[false], 0, Some(&[false, true])),
            Err("IndexError".to_string())
        );
    }

    #[test]
    fn reorder_visual_indices_mismatched_lengths_match_python() {
        // shorter is_whitespace than levels => IndexError
        assert_eq!(
            reorder_visual_indices(&ints(&[0, 1, 2]), &[false], 0, None),
            Err("IndexError".to_string())
        );
        // longer is_whitespace than levels => ok
        assert_eq!(
            reorder_visual_indices(&ints(&[0]), &[false, true], 0, None),
            Ok(vec![0])
        );
        // empty levels, nonempty ws => ok (n<=1 early return)
        assert_eq!(reorder_visual_indices(&[], &[false], 0, None), Ok(vec![]));
        // nonempty levels, empty ws => ok for n<=1 early return (matches Python)
        assert_eq!(reorder_visual_indices(&ints(&[0]), &[], 0, None), Ok(vec![0]));
        // empty both => ok
        assert_eq!(reorder_visual_indices(&[], &[], 0, None), Ok(vec![]));
        // separator mismatch => IndexError
        assert_eq!(
            reorder_visual_indices(&ints(&[0, 1]), &[false], 0, Some(&[true, false])),
            Err("IndexError".to_string())
        );
        // n>1 with empty ws => IndexError
        assert_eq!(
            reorder_visual_indices(&ints(&[0, 1]), &[], 0, None),
            Err("IndexError".to_string())
        );
    }
}
