# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.recover (055) against Rust.

Ports tests/test_00_dxf_low_level_structs/test_055_recover_loader.py (every
upstream assertion is a case here) and extends it to the rest of the
recover pipeline up to the ``Drawing`` construction: ``safe_tag_loader``
(with the lldxf.repair filters), ``rebuild_sections``, ``load_section_dict``,
``rebuild_tables``, ``recover_rootdict``, ``check_entities`` and the whole
``Recover.run`` (``section_dict``, ``errors``, ``fixes``, ``dxfversion``).
Python is the oracle.

Bridge conventions: raw ``bytes`` travel as latin-1 strings; compiled tags
are ``[code, value]`` with a list value for DXFVertex and ``{"bin": HEX}``
for DXFBinaryTag.

test_023_fix_invalid_located_group_codes.py is not related to recover
(LWPolyline.from_text, entity level) and belongs to the entity ports.

Not ported (not representable over the bridge): the ``Drawing`` / ``Auditor``
part of ``read``/``readfile``/``explore`` (``_load_and_audit_document``,
file IO) is the document layer; ``errors="surrogateescape"`` keeps invalid
bytes as lone surrogates, which JSON/Rust strings cannot hold (Rust decodes
them like "replace"; not exercised); CJK code page bytes decode through
encoding_rs, not covered by the cases; ints beyond i64 and NaN/inf floats.
"""

from __future__ import annotations

import ezdxf
import pytest
from io import BytesIO, StringIO

from ezdxf.audit import AuditError
from ezdxf.lldxf import const
from ezdxf.lldxf.types import DXFBinaryTag, DXFTag, DXFVertex
from ezdxf.recover import (
    Recover,
    _detect_dxf_version,
    _search_float,
    _search_int,
    byte_tag_compiler,
    bytes_loader,
    detect_encoding,
    safe_tag_loader,
    synced_bytes_loader,
)

from ._bridge import assert_parity

CASES: list[dict] = []
LOADERS = {"bytes": bytes_loader, "synced": synced_bytes_loader}


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def b2s(data: bytes) -> str:
    return data.decode("latin1")


def s2b(text: str) -> bytes:
    return text.encode("latin1")


def dxf(*pairs) -> str:
    return b2s(b"".join(b"%3d\n%s\n" % (c, v if isinstance(v, bytes) else str(v).encode()) for c, v in pairs))


HEADER = """  0
SECTION
  2
HEADER
  9
$ACADVER
  1
AC1027
  9
$ACADMAINTVER
 70
105
  9
$DWGCODEPAGE
  3
ANSI_1252
  9
TEST
  1
ÄÖÜ
"""

MALFORMED_GROUP_CODES = b"""  0x
SECTION
  +2x
HEADER
  \t9\t
$ACADVER
  1.0
AC1027
"""

MALFORMED_VALUE_TAGS = b"""  70 # int value
  42xyz
40 # float value
  47.11xyz
10 # 3D vertex
 1.0x
20
 1.0y
30
 1.0z
11 # 2D vertex
 2.0x
21
 2.0y
 0
DUMMY
"""

OUT_OF_SYNC_TAGS = """
  0
SECTION
  2
HEADER

  9
$ACADVER
  1
AC1027
  9
$ACADMAINTVER
 70
105
  9
$DWGCODEPAGE

  3
ANSI_1252
  9
TEST
  1
test
"""

# --- TestBytesLoader (both loaders) ---
for _loader in ("bytes", "synced"):
    _h = b2s(HEADER.encode("latin1"))
    case("bytes_loader" if _loader == "bytes" else "synced_bytes_loader", _h)
    case("detect_encoding", _h, _loader)
    case("bytes_loader" if _loader == "bytes" else "synced_bytes_loader", "0\r\n1\r\n0\r\n2\r\n")
    case("bytes_loader" if _loader == "bytes" else "synced_bytes_loader", b2s(MALFORMED_GROUP_CODES))
case("bytes_loader", "0\n1\n0\n2\n")
case("synced_bytes_loader", "0\r1\r0\r2\r")
case("bytes_loader", "0\r1\r0\r2\r")
case("synced_bytes_loader", OUT_OF_SYNC_TAGS)
case("bytes_loader", OUT_OF_SYNC_TAGS)

# loader edge cases
for _name in ("bytes_loader", "synced_bytes_loader"):
    case(_name, "")
    case(_name, "0")
    case(_name, "0\n")
    case(_name, "0\nSECTION")
    case(_name, "999\ncomment\n0\nSECTION\n")
    case(_name, "0\nEOF\n0\nSECTION\n")
    case(_name, "999\nEOF\n0\nX\n")
    case(_name, "xx\nSECTION\n0\nX\n")
    case(_name, "0\nSECTION\nyy\n2\nHEADER\n")
    case(_name, "1072\nA\n1071\nB\n-1\nC\n0\nD\n")
    case(_name, "0\nA \r\r\n\n1\n\n")
    case(_name, "\n\n0\nA\n")
    case(_name, "1\n\xc4\xd6\n")
    case(_name, "\x1c0\nX\n")
    case(_name, " 0 \nX\n 1\u0080\nZ\n")

# --- detect_encoding ---
for _loader in ("bytes", "synced"):
    case("detect_encoding", "", _loader)
    case("detect_encoding", dxf((9, "$ACADVER"), (1, "AC1015")), _loader)
    case("detect_encoding", dxf((9, "$DWGCODEPAGE"), (3, "ANSI_1251")), _loader)
    case("detect_encoding", dxf((9, "$DWGCODEPAGE"), (3, "ANSI_1251"), (9, "$ACADVER"), (1, "AC1015")), _loader)
    case("detect_encoding", dxf((9, "$ACADVER"), (1, "AC1021"), (9, "$DWGCODEPAGE"), (3, "ANSI_1251")), _loader)
    case("detect_encoding", dxf((9, "$ACADVER"), (1, "AC1027"), (9, "$DWGCODEPAGE"), (3, "ANSI_932")), _loader)
    case("detect_encoding", dxf((9, "$ACADVER"), (1, "AC1009"), (9, "$DWGCODEPAGE"), (3, "ANSI_936")), _loader)
    case("detect_encoding", dxf((9, "$ACADVER"), (1, "AC1009"), (9, "$DWGCODEPAGE"), (3, "ANSI_1253")), _loader)
    case("detect_encoding", dxf((9, "$ACADVER"), (1, "")) + dxf((9, "$DWGCODEPAGE"), (3, "ANSI_1251")), _loader)
    case("detect_encoding", dxf((9, "$ACADVER"), (3, "AC1021"), (9, "$DWGCODEPAGE"), (1, "x")), _loader)
    case("detect_encoding", dxf((9, "$DWGCODEPAGE"), (3, b"\x81")), _loader)
    case("detect_encoding", dxf((9, "$ACADVER"), (1, b"\x81")), _loader)
    case("detect_encoding", dxf((9, "$ACADVER"), (1, "AC1015"), (9, "$DWGCODEPAGE"), (3, "ANSI_1251")) + "xx\n", _loader)
    case("detect_encoding", dxf((9, "$ACADVER"), (1, "AC1015")) + "xx\n", _loader)
    case("detect_encoding", dxf((9, "$ACADVER"), (1, "AC1015"), (9, "$DWGCODEPAGE"), (3, "ANSI_1251")) + "xx\n9\n", _loader)

# --- _detect_dxf_version ---
case("detect_dxf_version", [])
case("detect_dxf_version", [[9, "$ACADVER"], [3, "AC1009"]])
for _ver in const.acad_release.keys():
    case("detect_dxf_version", [[9, "$ACADVER"], [3, _ver]])
case("detect_dxf_version", [[9, "$ACADVER"], [3, "AC9999"]])
for _ver in ["AC10x9", "XC1009", "0000", "AC10240", 0, None, "", "AC١٠٠٩", "AC1009\n", 1.5, True]:
    case("detect_dxf_version", [[9, "$ACADVER"], [3, _ver]])
for _ver in [" AC1015", "AC1015 ", "  AC1015  ", "\tAC1015\n", "\x1cAC1015"]:
    case("detect_dxf_version", [[9, "$ACADVER"], [3, _ver]])
case("detect_dxf_version", [[9, "$ACADVER"]])
case("detect_dxf_version", [[9, "$ACADVER"], [9, "$ACADVER"], [1, "AC1015"]])
case("detect_dxf_version", [[1, "AC1015"], [9, "$ACADVER"]])
case("detect_dxf_version", [[2, "$ACADVER"], [3, "AC1015"]])

# --- byte_tag_compiler (TestByteTagCompiler) ---
case("byte_tag_compiler", b2s(MALFORMED_VALUE_TAGS), "bytes", "cp1252", "surrogateescape")
case("byte_tag_compiler", "70\n123x\n", "bytes", "cp1252", "surrogateescape")
case("byte_tag_compiler", "50\n123_000.9\n70\n456_000\n", "bytes", "cp1252", "surrogateescape")
for _b in ["50\n1.000 e20\n", "50\n1.000 E20\n", "50\n1.000\te20\n", "50\n1.000\tE20\n"]:
    case("byte_tag_compiler", _b, "bytes", "cp1252", "surrogateescape")

_COMPILER_DATA = [
    "",
    "0\nline\n",
    "  0 \n line \n",
    "8\nLayer\xc4\n1\n\\U+00C4 \\M+1824F\n3\n\\M+5C4E3\n",
    "1\n\\U+00C4\n",
    "1\n\\M+1824F\n",
    "1\n\\M+4824F\n",
    "1\nabc\xff\n",
    "1\n\xc4\xd6\xdc\n",
    "70\n1\n70\n1.5\n70\nx\n",
    "70\n 12 \n",
    "70\n1_2\n",
    "70\n12abc\n",
    "70\n\xd9\xdb\n",
    "290\n1\n",
    "90\n+5\n",
    "160\n99999999999\n",
    "40\n1.5\n40\n1e5\n40\n.5\n",
    "40\n1.5.5\n",
    "40\n  1 . 5x\n",
    "40\nabc\n",
    "40\n\n",
    "40\n1:.5\n",
    "40\n-1.5e+2xyz\n",
    "40\n1e\n",
    "40\n1.e5\n",
    "10\n1\n20\n2\n",
    "10\n1\n20\n2\n30\n3\n",
    "10\n1\n20\n2\n40\n3\n",
    "10\n1\n20\n2\n11\n3\n21\n4\n",
    "10\n1\n20\n2\n10\n3\n20\n4\n30\n5\n",
    "10\n1\n",
    "10\n1\n20\n",
    "10\n1\n30\n2\n",
    "10\n1x\n20\n2\n",
    "10\n1x\n20\n2y\n30\n3z\n",
    "10\nx\n20\n2\n",
    "110\n1\n120\n2\n130\n3\n",
    "1010\n1\n1020\n2\n1030\n3\n",
    "210\n0\n220\n0\n230\n1\n",
    "10\n1\n20\n2\n",
    "310\nABCD\n",
    "310\nabcd\n",
    "310\nABC\n",
    "310\nXY\n",
    "1004\n0A0B\n",
    "1004\n\n",
    "1\n\n",
    "999\ncomment\n1\nx\n",
    "5\n1F\n105\nZ\n",
    "-5\nx\n",
    "2000\nx\n",
    "1071\n5\n1071\nx\n",
    "1060\n5\n",
]
for _data in _COMPILER_DATA:
    for _enc, _errors in [("cp1252", "surrogateescape"), ("utf8", "ignore"), ("cp1250", "ignore"), ("utf8", "strict")]:
        case("byte_tag_compiler", _data, "bytes", _enc, _errors)
case("byte_tag_compiler", "1\n\xff\n", "bytes", "cp1252", "bogus")
case("byte_tag_compiler", "1\n\x81\n", "bytes", "cp1252", "bogus")
case("byte_tag_compiler", "1\n\x81\xff\n", "bytes", "cp1252", "ignore")
case("byte_tag_compiler", "1\n\x81\xff\n", "bytes", "cp1252", "strict")
case("byte_tag_compiler", "1\n\xc4\xd6\n", "bytes", "cp1252", "bogus")
case("byte_tag_compiler", "1\n\x98\n", "bytes", "cp1251", "ignore")
case("byte_tag_compiler", "1\n\x81\n", "bytes", "cp874", "ignore")
case("byte_tag_compiler", "xx\n1\n0\nA\n", "bytes", "cp1252", "ignore")
case("byte_tag_compiler", "0\nA\n0\nB\nzz\n", "synced", "cp1252", "ignore")
case("byte_tag_compiler", "0\nA\n0\nB\nzz\n", "bytes", "cp1252", "ignore")

# --- search_int / search_float ---
for _s in ["0", "00", "+0", "-0"]:
    case("search_int", _s)
for _s in ["+1", "1", "01"]:
    case("search_int", _s)
for _s in [" 1", "\t1", "\r1", " \r1", "1 ", "1\t", "1\r", "1 \r"]:
    case("search_int", _s)
for _s in ["1.", "1,", "1a", "1-", "1+", "1$", "1 1", "+1 x fd fgg", "\t\r+1_ "]:
    case("search_int", _s)
for _s in ["", "x", "+", "-", "--1", "+-1", "a-1b", "a+b2", "\u0663\u0664", "x\u0663", "-\u0e53", "12345678901234567890"]:
    case("search_int", _s)
for _s in ["1.", "1,", "1a", "1-", "\t\r+1_ ", "", "x", "-7x", "\xb2"]:
    case("search_int_bytes", _s)

for _s in ["0", "0.0", "+0.", "-0."]:
    case("search_float", _s)
for _s in ["1", "+1", "1.", "1.0", "1e0", "1.e0", "1.0e0", "1E0", "1e+0", "1e-0"]:
    case("search_float", _s)
for _s in ["-1", "-1.", "-1.0", "-1e0", "-1.e0", "-1.0e0", "1e-1", "-1e-1"]:
    case("search_float", _s)
for _s in [" 1.0", "\t1.0", "\r1.0", " \r1.0", "1.0 ", "1.\t", "1.\r", "1. \r", "1e0 \t"]:
    case("search_float", _s)
for _s in [
    "1,", "1a", "1-", "1+", "1$", "1 1", "+1 x fd fgg", "\t\r+1_ ", "1.,", "1.a", "1.-", "1.+", "1.$", "1. 1",
    "+1. x fd fgg", "\t\r+1._ ", "1e0,", "1e0a", "1e0-", "1e0+", "1e0$", "1e0 1", "+1e0 x fd fgg", "\t\r+1e0_ ",
    "  1e+0xx", "  1e-0xx", "  1E+0xx", "  1E-0xx",
]:
    case("search_float", _s)
for _s in [
    "", "x", ".5", "-.5", "1:.5", "1.:e5", "1:e5", "1e:5", "1.5:", "nan", "inf", "-inf", "infinity", "1e", "1e+",
    "1.5e+x", "1_0", "\u0663.\u0664", "5e\u0663", "1.2.3", "--1", "1e5e5", "0x10", "1ee5",
]:
    case("search_float", _s)
for _s in ["1,", "1a", "1-", "1+", "1$", "1 1", "+1 x fd fgg", "\t\r+1_ ", "", "x", "nan", "inf", "-INF", "1:.5", "1e5x"]:
    case("search_float_bytes", _s)

# --- safe_tag_loader (loader + repair filters + compiler) ---
_SAFE = [
    "",
    b2s(HEADER.encode("latin1")),
    dxf((0, "LINE"), (5, "1"), (8, "0"), (11, "5"), (21, "6"), (31, "7"), (10, "1"), (20, "2"), (30, "3")),
    dxf((0, "LINE"), (11, "5"), (21, "6"), (10, "1"), (20, "2"), (0, "CIRCLE"), (10, "0"), (20, "0")),
    dxf((0, "LINE"), (10, "1"), (20, "2")),
    dxf((0, "LINE"), (10, "1"), (20, "2"), (0, "EOF")),
    dxf((0, "line"), (10, "1"), (20, "2"), (11, "3"), (21, "4"), (0, "ARC")),
    dxf((0, "LINE"), (5, "xyz"), (10, "1"), (20, "2"), (0, "LINE"), (5, "FF")),
    dxf((0, "LINE"), (5, "xyz"), (10, "1"), (20, "2"), (0, "LINE"), (5, "FF"), (0, "EOF")),
    dxf((0, "CIRCLE"), (5, "xyz"), (5, " 1F "), (5, "1_F"), (5, "0x1F"), (5, ""), (5, "-1")),
    dxf((0, "DIMSTYLE"), (105, "xyz"), (5, "xyz"), (105, "1F"), (0, "LINE"), (105, "qq"), (5, "q"), (5, "A")),
    dxf((0, "DIMSTYLE"), (105, "\x1c5"), (105, "5\x0b"), (0, "X")),
    dxf((0, "CIRCLE"), (10, "1"), (20, "2"), (30, "3"), (40, "4")),
    dxf((0, "CIRCLE"), (20, "2"), (30, "3"), (40, "4")),
    dxf((0, "CIRCLE"), (10, "1"), (40, "4")),
    dxf((0, "CIRCLE"), (10, "1"), (20, "2"), (30, "3"), (30, "3"), (40, "4"), (38, "4")),
    dxf((0, "LWPOLYLINE"), (38, "1"), (10, "1"), (20, "2"), (10, "1"), (20, "3"), (90, "2")),
    dxf((0, "X"), (11, "1"), (21, "2"), (31, "3"), (12, "1"), (22, "2"), (13, "1"), (23, "2"), (33, "3"), (14, "9")),
    dxf((0, "X"), (210, "0"), (220, "0"), (230, "1"), (1010, "0"), (1020, "0"), (1030, "0"), (1011, "1")),
    dxf((0, "X"), (110, "0"), (120, "0"), (130, "1"), (111, "1"), (121, "1")),
    dxf((0, "X"), (10, "a"), (20, "b")),
    dxf((0, "X"), (10, "1x"), (20, "2y"), (30, "3z"), (40, "4w"), (70, "5v")),
    dxf((0, "X"), (999, "comment"), (1, "text")),
    dxf((0, "X"), (310, "AB"), (310, "A")),
    dxf((9, "$DWGCODEPAGE"), (3, "ANSI_1251"), (9, "$ACADVER"), (1, "AC1015"), (1, b"\xc6\xe6")),
    dxf((9, "$DWGCODEPAGE"), (3, "ANSI_1251"), (9, "$ACADVER"), (1, "AC1021"), (1, b"\xc3\xa4")),
    dxf((9, "$DWGCODEPAGE"), (3, "ANSI_1252"), (9, "$ACADVER"), (1, "AC1021"), (1, b"\xc3")),
    dxf((9, "$DWGCODEPAGE"), (3, "ANSI_1252"), (9, "$ACADVER"), (1, "AC1015"), (1, b"\x81")),
    "xx\n0\nA\n",
    "0\nA\nzz\n",
    dxf((0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (1, b"\x81")),
]
for _data in _SAFE:
    for _loader in ("bytes", "synced"):
        for _errors in ("surrogateescape", "ignore", "strict"):
            case("safe_tag_loader", _data, _loader, _errors)

# --- Recover building blocks ---
S = "SECTION"


def t(*pairs):
    return [[c, v] for c, v in pairs]


_RB = [
    [],
    t((0, S), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1015"), (0, "ENDSEC"), (0, "EOF")),
    t((0, S), (2, "HEADER"), (0, S), (2, "TABLES"), (0, "ENDSEC")),
    t((0, S), (2, "HEADER"), (0, "EOF")),
    t((0, S), (2, "HEADER")),
    t((0, "ENDSEC"), (0, "ENDSEC")),
    t((0, "EOF")),
    t((1, "x"), (0, "LINE"), (9, "$X"), (70, 1)),
    t((9, "$ACADVER"), (1, "AC1018"), (0, "ENDSEC"), (0, S), (2, "A"), (0, "ENDSEC"), (5, "A")),
    t((0, S), (2, "A"), (0, "LINE"), (10, [1.0, 2.0]), (0, "ENDSEC"), (0, "X"), (10, [1.5, 2.5, 3.5])),
    t((0, S), (2, "A"), (310, {"bin": "ABCD"}), (0, "ENDSEC"), (310, {"bin": "AB"})),
    t((0, 5), (0, S), (2, "A"), (0, 7), (0, "ENDSEC")),
    t((0, S), (2, "A"), (0, 1.5), (0, "ENDSEC"), (0, 1.5)),
]
for _tags in _RB:
    case("rebuild_sections", _tags)

_LSD = [
    [[]],
    [],
    [t((0, S), (2, "HEADER"), (0, "ENDSEC"))[:2], []],
    [t((0, S), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1027")), []],
    [t((0, S), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1027")), t((0, S), (2, "HEADER"), (9, "$X"), (1, "y")), []],
    [t((0, S), (2, "HEADER")), t((0, S), (2, "TABLES"), (0, "TABLE")), t((0, S), (2, "TABLES"), (0, "LAYER")), []],
    [t((0, S), (2, "BLOCKS"), (0, "BLOCK"), (8, "0"), (0, "ENDBLK")), []],
    [t((0, S), (2, "HEADER")), t((0, S), (2, "CLASSES")), t((0, S), (2, "OBJECTS")), t((0, S), (2, "ACDSDATA")), []],
    [t((0, S), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1015")), t((0, S), (2, "CLASSES")), t((0, S), (2, "OBJECTS"), (0, "DICTIONARY")), t((0, S), (2, "ACDSDATA")), []],
    [t((0, S), (2, "THUMBNAILIMAGE"), (0, "X")), t((0, S), (2, "ENTITIES"), (0, "LINE")), []],
    [t((0, S), (2, "ENTITIES"), (5, "A"), (0, "LINE"), (5, "B")), []],
    [t((0, S), (2, "ENTITIES"), (0, "LINE"))],
    [t((0, S), (1, "HEADER")), t((0, S), (2, "ENTITIES"), (0, "LINE")), []],
    [t((0, S)), []],
    [t((0, S), (2, "HEADER")), t((9, "$ACADVER"), (1, "AC1018"), (9, "$FOO"), (70, 5), (1, "x"), (9, "$LAST"))],
    [t((0, S), (2, "HEADER")), t((5, "x"), (9, "$ACADVER"), (9, "$B"), (1, "AC1018"), (2, "y"))],
    [t((0, S), (2, "HEADER")), t((9, "$ACADVER"), (1, "AC1018"))],
    [t((0, S), (2, "HEADER")), t((9, "$ACADVER"), (1, "AC1018"))[:1]],
    [t((0, S), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1018"), (0, "LINE"), (0, "X"), (5, "9"))],
    [t((0, S), (2, 5)), []],
]
for _sections in _LSD:
    case("load_section_dict", _sections)

_TABLES = [
    t((0, "TABLE"), (2, "LAYER"), (5, "2")),
]
_TB = [
    [],
    [t((0, S), (2, "TABLES"))],
    [t((0, "TABLE"), (2, "LAYER"), (5, "2")), t((0, "LAYER"), (2, "0")), t((0, "ENDTAB"))],
    [t((0, "LAYER"), (2, "0"))],
    [t((0, "table"), (2, "layer"), (5, "2")), t((0, "layer"), (2, "0")), t((0, "endtab"))],
    [t((0, "TABLE"), (2, "LTYPE")), t((0, "LAYER"), (2, "0")), t((0, "LTYPE"), (2, "A")), t((0, "VPORT"), (2, "*A")),
     t((0, "BLOCK_RECORD"), (2, "*M")), t((0, "APPID"), (2, "ACAD")), t((0, "DIMSTYLE"), (2, "S")),
     t((0, "STYLE"), (2, "S")), t((0, "VIEW"), (2, "V")), t((0, "UCS"), (2, "U")), t((0, "LAYER"), (2, "1"))],
    [t((0, "TABLE"), (2, "LAYER")), t((0, "TABLE"), (2, "LAYER"), (5, "F")), t((0, "LAYER"), (2, "0"))],
    [t((0, "TABLE")), t((0, "TABLE"), (2, "BLOCK_RECORD")), t((0, "BLOCK_RECORD"), (2, "x"))],
    [t((0, "TABLE"), (2, 7)), t((0, "LAYER"), (2, "0"))],
    [t((0, "TABLE"), (2, "LAYER")), t((0, "FOO"), (2, "x")), t((0, "ENDTAB")), t((0, "SEQEND"))],
    [t((0, "TABLE"), (2, "BLOCK_RECORD")), t((0, "LAYER"), (2, "x"))],
    [[]],
    [t((0, 5))],
]
for _tables in _TB:
    for _ver in ("AC1009", "AC1015", "AC1021", "AC1006", "AC9999"):
        case("rebuild_tables", _tables, _ver)


def dct(handle, *entries):
    return t((0, "DICTIONARY"), (5, handle), *entries)


_RD = [
    [],
    [t((0, S), (2, "OBJECTS"))],
    [t((0, S), (2, "OBJECTS")), dct("A", (3, "ACAD_GROUP"))],
    [t((0, S), (2, "OBJECTS")), dct("A", (3, "X")), dct("B", (3, "ACAD_GROUP"))],
    [t((0, S), (2, "OBJECTS")), dct("A", (3, "X")), t((0, "XRECORD"), (5, "C")), dct("B", (3, "ACAD_GROUP")), dct("D", (3, "ACAD_GROUP"))],
    [t((0, S), (2, "OBJECTS")), dct("A", (3, "X")), dct("B", (3, "Y"))],
    [t((0, S), (2, "OBJECTS")), t((0, "DICTIONARY"), (3, "X")), t((0, "DICTIONARY"), (3, "ACAD_GROUP"))],
    [t((0, S), (2, "OBJECTS")), t((0, "DICTIONARY"), (3, "X")), t((0, "DICTIONARY"), (3, "ACAD_GROUP"), (105, "F"))],
    [t((0, S), (2, "OBJECTS")), t((0, "DICTIONARY"), (3, "X")), t((0, "DICTIONARY"), (3, "ACAD_GROUP"), (5, "F"))],
    [t((0, S), (2, "OBJECTS")), t((0, "XRECORD")), t((0, "DICTIONARY"))[:0] or t((0, "DICTIONARY"), (3, "ACAD_GROUP"))],
    [t((0, S), (2, "OBJECTS")), t((0, "XRECORD"), (5, "9")), t((0, "dictionary"), (3, "ACAD_GROUP"))],
    [t((0, S), (2, "OBJECTS")), t((0, "XRECORD"), (1, "9")), t((0, "DICTIONARY"), (3, "ACAD_GROUP"), (330, "0"))],
    [t((0, S), (2, "OBJECTS")), [], t((0, "DICTIONARY"), (3, "ACAD_GROUP"))],
]
for _objects in _RD:
    case("recover_rootdict", _objects)


def ent(*pairs):
    return t(*pairs)


_CE = [
    [],
    [ent((0, S), (2, "HEADER"))],
    [ent((0, "LINE"), (5, "1"), (100, "AcDbEntity"), (8, "0"), (10, [1.0, 2.0, 3.0]))],
    [ent((0, "TABLE"), (102, "{x")), ent((0, "ENDSEC"), (102, "}")), ent((0, "EOF")), ent((0, "ENDTAB")), ent((0, "ENDBLK")), ent((0, "SEQEND"), (1001, "A"), (1, "x"))],
    [ent((0, "LINE"), (102, "{APP"), (40, 1.0), (102, "}"), (1001, "T"), (1000, "S"))],
    [ent((0, "LINE"), (102, "{APP"), (40, 1.0), (1001, "T"), (1000, "S"))],
    [ent((0, "LINE"), (102, "}"))],
    [ent((0, "LINE"), (102, "{A"), (102, "{B"), (102, "}"), (102, "}"))],
    [ent((0, "LINE"), (102, "{A"), (102, "A}"))],
    [ent((0, "LINE"), (102, "x"))],
    [ent((0, "XRECORD"), (102, "{"), (1, "x"), (102, "}"), (102, "x"))],
    [ent((0, "LINE"), (1001, "TEST"), (1, "NOPE"))],
    [ent((0, "LINE"), (1001, "TEST"), (1002, "{"))],
    [ent((0, "LINE"), (1001, "TEST"), (1002, "}"))],
    [ent((0, "LINE"), (1001, "TEST"), (1002, "{"), (1002, "}"), (1000, "x"))],
    [ent((0, "LINE"), (1001, "TEST"), (1002, "x"))],
    [ent((0, "LINE"), (1001, "TEST"), (101, "Embedded Object"), (1, "x"), (102, "}"))],
    [ent((0, "LINE"), (5, "A"), (100, "A"), (100, "B"), (310, {"bin": "AB"}), (1004, {"bin": ""}))],
    [[]],
    [ent((0, "LINE"), (102, "{A")), ent((0, "CIRCLE"))],
    [ent((0, 5), (1, "x"))],
    [ent((0, "LINE"), (11, [1.0, 2.0]), (210, [0.0, 0.0, 1.0]))],
]
for _entities in _CE:
    for _r12 in (True, False):
        case("check_entities", _entities, _r12)

# --- complete Recover.run ---
R12 = dxf(
    (0, S), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1009"), (0, "ENDSEC"),
    (0, S), (2, "TABLES"),
    (0, "TABLE"), (2, "LAYER"), (70, 1), (0, "LAYER"), (2, "0"), (70, 0), (62, 7), (6, "CONTINUOUS"), (0, "ENDTAB"),
    (0, "ENDSEC"),
    (0, S), (2, "ENTITIES"),
    (0, "LINE"), (8, "0"), (100, "AcDbLine"), (11, 5), (21, 6), (10, 1), (20, 2), (30, 3),
    (0, "CIRCLE"), (8, "0"), (10, 1), (20, 2), (40, 3),
    (0, "ENDSEC"), (0, "EOF"),
)
R2000 = dxf(
    (0, S), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1015"), (9, "$DWGCODEPAGE"), (3, "ANSI_1252"), (0, "ENDSEC"),
    (0, S), (2, "CLASSES"), (0, "ENDSEC"),
    (0, S), (2, "TABLES"),
    (0, "TABLE"), (2, "LAYER"), (5, "2"), (100, "AcDbSymbolTable"), (70, 1),
    (0, "LAYER"), (5, "10"), (100, "AcDbSymbolTableRecord"), (100, "AcDbLayerTableRecord"), (2, "0"), (70, 0), (62, 7),
    (0, "ENDTAB"),
    (0, "TABLE"), (2, "BLOCK_RECORD"), (5, "1"), (70, 1), (0, "BLOCK_RECORD"), (5, "1F"), (2, "*Model_Space"), (0, "ENDTAB"),
    (0, "ENDSEC"),
    (0, S), (2, "BLOCKS"),
    (0, "BLOCK"), (5, "20"), (8, "0"), (2, "*Model_Space"), (70, 0), (10, 0), (20, 0), (30, 0), (3, "*Model_Space"), (1, ""),
    (0, "ENDBLK"), (5, "21"), (8, "0"),
    (0, "ENDSEC"),
    (0, S), (2, "ENTITIES"),
    (0, "LINE"), (5, "30"), (8, b"\xc4\xd6\xdc"), (11, "5.5"), (21, "6"), (31, "7"), (10, "1"), (20, "2"), (30, "3"),
    (0, "ENDSEC"),
    (0, S), (2, "OBJECTS"),
    (0, "DICTIONARY"), (5, "A0"), (3, "X"), (350, "A1"),
    (0, "DICTIONARY"), (5, "C"), (330, "0"), (3, "ACAD_GROUP"), (350, "2"),
    (0, "XRECORD"), (5, "A1"), (102, "{x"), (1, "y"),
    (0, "ENDSEC"), (0, "EOF"),
)


def _recover_samples() -> list[str]:
    samples = [R12, R2000]
    samples.append(R2000.replace("  0\nENDSEC\n", "", 1))
    samples.append(R2000.replace("  0\nEOF\n", ""))
    samples.append(R2000.replace("  0\nSECTION\n", "", 1))
    samples.append(R2000.replace("  2\nHEADER\n", "  1\nHEADER\n", 1))
    samples.append(R12 + R2000)
    samples.append(dxf((9, "$ACADVER"), (1, "AC1015"), (0, "LINE")) + R12)
    samples.append(R2000.replace("AC1015", "AC1009"))
    samples.append(R2000.replace("AC1015", "AC1021"))
    samples.append(R2000.replace("AC1015", "AC1021").replace("\xc4\xd6\xdc", "\xc3\x84"))
    samples.append(R2000.replace("  0\nLINE\n", "  0\nLINE\n102\n{A\n", 1))
    samples.append(R2000.replace("  0\nXRECORD\n", "  0\nXRECORD\n1001\nA\n  1\nx\n"))
    samples.append(R2000.replace("ACAD_GROUP", "ACAD_X"))
    samples.append(R2000.replace("  5\n1F\n", "  5\nQQ\n"))
    samples.append(R2000.replace("  62\n7\n", " 62\nx7\n").replace(" 62\n7\n", " 62\n7.0\n"))
    samples.append(R2000.replace(" 40\n", " 40\n"))
    samples.append(R2000.replace("  5\n30\n", " 99\n5\n  5\n30\n"))
    samples.append(R2000 + "  0\nSECTION\n  2\nTHUMBNAILIMAGE\n  0\nENDSEC\n")
    samples.append(R2000.replace("  2\nOBJECTS\n", "  2\nOBJECTS\n  0\nDICTIONARY\n  5\n99\n"))
    samples.append(R12.replace("  0\nEOF\n", "  0\nSECTION\n  2\nOBJECTS\n  0\nDICTIONARY\n  0\nENDSEC\n  0\nCLASSES\n"))
    samples.append(R12.replace(" 11\n5\n 21\n6\n", " 11\n5\n"))
    samples.append(R12.replace("  0\nENDSEC\n  0\nEOF\n", "  0\nENDSEC\n  0\nSECTION\n  2\nACDSDATA\n  0\nENDSEC\n  0\nEOF\n"))
    samples.append(
        dxf((0, S), (2, "TABLES"), (0, "TABLE"), (2, "BLOCK_RECORD"), (0, "BLOCK_RECORD"), (5, "1"), (0, "ENDTAB"), (0, "ENDSEC"))
    )
    samples.append(dxf((0, S), (2, "ENTITIES"), (0, "LINE"), (1001, "A"), (1, "x"), (0, "ENDSEC")))
    samples.append(dxf((0, S), (2, "ENTITIES"), (0, "LINE"), (102, "{A"), (0, "ENDSEC")))
    samples.append("garbage\n" + R12)
    samples.append(R12.replace("  0\nENDSEC\n", "garbage\n  0\nENDSEC\n", 1))
    samples.append("")
    samples.append("0\nEOF\n")
    for version in ("R12", "R2000", "R2007", "R2013", "R2018"):
        doc = ezdxf.new(version)
        msp = doc.modelspace()
        msp.add_line((0, 0), (1, 1))
        msp.add_circle((1, 2), 3)
        msp.add_text("Test \u00c4\u00d6\u00dc")
        if version != "R12":
            msp.add_lwpolyline([(0, 0), (1, 0), (1, 1)])
        stream = StringIO()
        doc.write(stream)
        samples.append(b2s(stream.getvalue().encode(doc.encoding)))
    return samples


for _data in _recover_samples():
    for _loader in ("bytes", "synced"):
        for _errors in ("surrogateescape", "ignore"):
            case("recover", _data, _loader, _errors)
case("recover", R2000, "bytes", "strict")
case("recover", R2000.replace("AC1015", "AC1021"), "bytes", "strict")
case("recover", R2000.replace("AC1015", "AC1021").replace("\xc4\xd6\xdc", "\xc3"), "bytes", "strict")


# --- oracle ---
def jtag(tag):
    if isinstance(tag, DXFVertex):
        return [tag.code, list(tag.value)]
    if isinstance(tag, DXFBinaryTag):
        return [tag.code, {"bin": tag.tostring()}]
    return [tag.code, tag.value]


def jtags(tags):
    return [jtag(t) for t in tags]


def jraw(tags):
    return [[t.code, t.value.decode("latin1")] for t in tags]


def jmsgs(m):
    return [[c, s] for c, s in m]


def jdict(d):
    return [[name, [jtags(e) for e in entities]] for name, entities in d.items()]


def mk(code, value):
    if isinstance(value, list):
        return DXFVertex(code, value)
    if isinstance(value, dict):
        return DXFBinaryTag.from_string(code, value["bin"])
    return DXFTag(code, value)


def mktags(pairs):
    from ezdxf.lldxf.tags import Tags

    return Tags(mk(c, v) for c, v in pairs)


def run_python(c: dict):
    fn, a = c["fn"], c["args"]
    if fn == "bytes_loader":
        return jraw(list(bytes_loader(BytesIO(s2b(a[0])))))
    if fn == "synced_bytes_loader":
        return jraw(list(synced_bytes_loader(BytesIO(s2b(a[0])))))
    if fn == "detect_encoding":
        return detect_encoding(LOADERS[a[1]](BytesIO(s2b(a[0]))))
    if fn == "detect_dxf_version":
        return _detect_dxf_version([tuple(x) for x in a[0]])
    if fn == "search_int":
        return _search_int(a[0])
    if fn == "search_int_bytes":
        return _search_int(s2b(a[0]))
    if fn == "search_float":
        return _search_float(a[0])
    if fn == "search_float_bytes":
        return _search_float(s2b(a[0]))
    if fn == "byte_tag_compiler":
        msgs: list = []
        loader = LOADERS[a[1]](BytesIO(s2b(a[0])))
        tags = list(byte_tag_compiler(loader, a[2], messages=msgs, errors=a[3]))
        return {"tags": jtags(tags), "messages": jmsgs(msgs)}
    if fn == "safe_tag_loader":
        msgs = []
        tags = list(safe_tag_loader(BytesIO(s2b(a[0])), LOADERS[a[1]], messages=msgs, errors=a[2]))
        return {"tags": jtags(tags), "messages": jmsgs(msgs)}
    if fn == "rebuild_sections":
        r = Recover()
        sections = r.rebuild_sections([mk(c, v) for c, v in a[0]])
        return {"sections": [jtags(s) for s in sections], "fixes": jmsgs(r.fixes)}
    if fn == "load_section_dict":
        r = Recover()
        r.load_section_dict([[mk(c, v) for c, v in s] for s in a[0]])
        return {"section_dict": jdict(r.section_dict), "fixes": jmsgs(r.fixes), "dxfversion": r.dxfversion}
    if fn == "rebuild_tables":
        r = Recover()
        r.dxfversion = a[1]
        tables = r.rebuild_tables([mktags(e) for e in a[0]])
        return {"tables": [jtags(e) for e in tables], "fixes": jmsgs(r.fixes)}
    if fn == "recover_rootdict":
        r = Recover()
        r.dxfversion = "AC1015"
        objects = [mktags(e) for e in a[0]]
        if objects:
            r.section_dict["OBJECTS"] = objects
        r.recover_rootdict()
        return {"objects": [jtags(e) for e in objects], "fixes": jmsgs(r.fixes)}
    if fn == "check_entities":
        r = Recover()
        out = list(r.check_entities([mktags(e) for e in a[0]], a[1]))
        return [jtags(e) for e in out]
    if fn == "recover":
        r = Recover.run(BytesIO(s2b(a[0])), loader=LOADERS[a[1]], errors=a[2])
        return {
            "section_dict": jdict(r.section_dict),
            "errors": jmsgs(r.errors),
            "fixes": jmsgs(r.fixes),
            "dxfversion": r.dxfversion,
        }
    raise AssertionError(fn)


def python_expected(c: dict):
    try:
        return run_python(c)
    except Exception as e:  # noqa: BLE001 - exception type names cross the bridge
        return {"error": type(e).__name__}


def _carries_surrogate(value) -> bool:
    if isinstance(value, str):
        return any("\ud800" <= ch <= "\udfff" for ch in value)
    if isinstance(value, dict):
        return any(_carries_surrogate(v) for v in value.values())
    if isinstance(value, (list, tuple)):
        return any(_carries_surrogate(v) for v in value)
    return False


def _bridgeable(value) -> bool:
    """Lone surrogates (surrogateescape) and bigints/nan/inf cannot cross."""
    if isinstance(value, float):
        return value == value and value not in (float("inf"), float("-inf"))
    if isinstance(value, int):
        return abs(value) < 2**63
    if isinstance(value, dict):
        return all(_bridgeable(v) for v in value.values())
    if isinstance(value, (list, tuple)):
        return all(_bridgeable(v) for v in value)
    return not _carries_surrogate(value)


def test_recover_matches_python(tmp_path):
    cases = [c for c in CASES if _bridgeable(python_expected(c))]
    assert len(cases) > len(CASES) * 0.95
    assert_parity(cases, python_expected, tmp_path, "dxf-lldxf", "lldxf_runner")


def test_audit_error_codes_are_the_ported_constants():
    assert (
        AuditError.MISSING_SECTION_TAG,
        AuditError.MISSING_SECTION_NAME_TAG,
        AuditError.MISSING_ENDSEC_TAG,
        AuditError.FOUND_TAG_OUTSIDE_SECTION,
        AuditError.REMOVED_UNSUPPORTED_SECTION,
        AuditError.REMOVED_UNSUPPORTED_TABLE,
        AuditError.MISPLACED_ROOT_DICT,
        AuditError.DECODING_ERROR,
        AuditError.INVALID_INTEGER_VALUE,
        AuditError.INVALID_FLOATING_POINT_VALUE,
    ) == (5, 6, 7, 8, 9, 10, 14, 111, 116, 117)
