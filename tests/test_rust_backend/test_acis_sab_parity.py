# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ACIS SAB decoder / encoder / builder against Rust (mirrors 530).

Binary data crosses as hex. The stateful ``Decoder`` is driven by op-scripts
(first error aborts the script and the case compares the error name).
Tokens cross as ``[tag, value]``; vectors as float lists, non-finite floats
as ``repr`` strings, resolved pointers as ``{"ptr": index | None}``.
Encoder inputs use ``{"vec": [x, y, z]}`` for ``Vec3`` and
``{"tuple": [x, y, z]}`` for a plain tuple (the decoder's representation,
which the Python ``Encoder`` rejects with AssertionError - an oracle quirk
that makes ``parse_sab(...).dump_sab()`` fail for any file with vectors).
``struct.error`` is literally named ``error``. Python is the oracle.

Not covered: entities with ``attributes is None`` (AttributeError path,
unreachable through exporter/parser), huge ints beyond i64.
"""

from __future__ import annotations

import importlib.util
import struct
from datetime import datetime
from pathlib import Path

from ezdxf.acis import const, hdr, sab
from ezdxf.math import Vec3

from ._bridge import assert_parity

CASES: list[dict] = []

_cp = Path(__file__).resolve().parent.parent / "test_05_tools" / "conftest.py"
_spec = importlib.util.spec_from_file_location("_acis_conftest", _cp)
_conf = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_conf)
CUBE_R2013 = bytes(_conf.CUBE777_SAB_R2013)
CUBE_R2018 = bytes(_conf.CUBE777_SAB_R2018)

T = const.Tags
BUILDER_ID = const.EZDXF_BUILDER_ID


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def fnum(v):
    if isinstance(v, float) and (v != v or v in (float("inf"), float("-inf"))):
        return repr(v)
    return v


def norm_val(v):
    if isinstance(v, sab.SabEntity):
        return {"ptr": None if v is sab.NULL_PTR else v._idx}
    if isinstance(v, (tuple, Vec3)):
        return [fnum(float(x)) for x in v]
    return fnum(v)


def norm_record(r):
    return [[int(t.tag), norm_val(t.value)] for t in r]


def norm_header(h):
    return {
        "version": h.version,
        "n_records": h.n_records,
        "n_entities": h.n_entities,
        "flags": h.flags,
        "product_id": h.product_id,
        "acis_version": h.acis_version,
        "creation_date": [h.creation_date.year, h.creation_date.month, h.creation_date.day,
                          h.creation_date.hour, h.creation_date.minute, h.creation_date.second],
        "units_in_mm": fnum(h.units_in_mm),
    }


def norm_builder(b):
    for i, e in enumerate(b.entities):
        e._idx = i
    return {
        "header": norm_header(b.header),
        "bodies": [e._idx for e in b.bodies],
        "entities": [
            {
                "name": e.name,
                "id": e.id,
                "attr": norm_val(e.attributes),
                "attr_ptr": e.attr_ptr,
                "data": norm_record(e.data),
            }
            for e in b.entities
        ],
    }


def tok_value(v):
    if isinstance(v, dict):
        if "vec" in v:
            return Vec3(*v["vec"])
        if "tuple" in v:
            return tuple(v["tuple"])
    return v


# --- synthetic byte builders ---
def b_int(v):
    return struct.pack("<Bi", T.INT, v)


def b_ptr(v):
    return struct.pack("<Bi", T.POINTER, v)


def b_dbl(v):
    return struct.pack("<Bd", T.DOUBLE, v)


def b_str(s):
    d = s.encode()
    return struct.pack("<BB", T.STR, len(d)) + d


def b_lit(s):
    d = s.encode()
    return struct.pack("<Bi", T.LITERAL_STR, len(d)) + d


def b_type(name):
    parts = name.split("-")
    out = b""
    for p in parts[:-1]:
        out += struct.pack("<BB", T.ENTITY_TYPE_EX, len(p)) + p.encode()
    return out + struct.pack("<BB", T.ENTITY_TYPE, len(parts[-1])) + parts[-1].encode()


def b_vec(tag, x, y, z):
    return struct.pack("<B3d", tag, x, y, z)


END = bytes([T.RECORD_END])
TRUE = bytes([T.BOOL_TRUE])
FALSE = bytes([T.BOOL_FALSE])


def header_bytes(version=21800, date=(2022, 5, 2, 5, 33, 25), n_entities=2, flags=12):
    h = hdr.AcisHeader()
    h.version = version
    h.n_entities = n_entities
    h.flags = flags
    h.product_id = "Prod"
    h.acis_version = "ACIS 218.00 NT"
    h.creation_date = datetime(*date)
    h.units_in_mm = 1.0
    return h.dumpb()


# --- Decoder over the real cubes ---
case("sab_decoder", CUBE_R2013.hex(), [["header"], ["index"], ["has_data"]])
case("sab_decoder", CUBE_R2018.hex(), [["header"], ["index"]])
case("sab_decoder", CUBE_R2013.hex(), [["header"], ["record"], ["index"]])
case("sab_decoder", CUBE_R2013.hex(), [["header"], ["records"]])
case("sab_decoder", CUBE_R2018.hex(), [["header"], ["records"]])
case("sab_decoder", CUBE_R2013.hex(), [["records"]])
case("sab_decoder", CUBE_R2013.hex(), [["header"], ["record"], ["record"], ["record"], ["index"]])
case("parse_sab", CUBE_R2013.hex())
case("parse_sab", CUBE_R2018.hex())
case("header_roundtrip", CUBE_R2013.hex())
case("header_roundtrip", CUBE_R2018.hex())
case("sab_roundtrip", CUBE_R2013.hex())
case("sab_roundtrip", CUBE_R2018.hex())
case("parse_sab", {"str": "ACIS BinaryFile"})

# truncations: header errors and mid-record cuts
for n in (0, 1, 14, 15, 16, 19, 27, 31, 32, 33, 34, 40, 50, 60, 70, 75, 76, 77, 80, 100):
    case("sab_decoder", CUBE_R2013[:n].hex(), [["header"]])
    case("parse_sab", CUBE_R2013[:n].hex())
for n in range(100, len(CUBE_R2013), 61):
    case("parse_sab", CUBE_R2013[:n].hex())
    case("sab_decoder", CUBE_R2013[:n].hex(), [["header"], ["records"]])
for n in range(100, len(CUBE_R2018), 211):
    case("parse_sab", CUBE_R2018[:n].hex())

# --- signature / header primitives ---
HB = header_bytes()
case("sab_decoder", HB.hex(), [["header"], ["index"]])
case("sab_decoder", header_bytes(22300).hex(), [["header"]])
case("sab_decoder", header_bytes(400).hex(), [["header"]])
case("sab_decoder", b"XCIS BinaryFile".hex(), [["header"]])
case("sab_decoder", b"ASM BinaryFile4".hex() + HB[15:].hex(), [["header"]])
case("sab_decoder", header_bytes(date=(2024, 2, 29, 23, 59, 59)).hex(), [["header"]])
bad_date = HB.replace(b"Mon May  2 05:33:25 2022", b"Mon May 99 05:33:25 2022")
case("sab_decoder", bad_date.hex(), [["header"]])
case("sab_decoder", HB.replace(b"\x07\x04Prod", b"\x08\x04Prod").hex(), [["header"]])
case("sab_decoder", HB.replace(b"\x07\x04Prod", b"\x07\x04Pr\xffd").hex(), [["header"]])
case("sab_decoder", (HB[:-18] + b"\x07" + HB[-17:]).hex(), [["header"]])
case("sab_decoder", (HB[:-18] + b"\x07" + HB[-17:]).hex(), [["header"]])

# --- primitive reads incl. python slicing / negative-index quirks ---
case("sab_decoder", b"\x01\x02\x03\x04\x05".hex(), [["read_byte"], ["read_int"], ["index"], ["read_byte"]])
case("sab_decoder", b"\x01\x02\x03".hex(), [["read_int"]])
case("sab_decoder", b"\x01\x02\x03".hex(), [["read_float"]])
case("sab_decoder", struct.pack("<3d", 1, 2, 3).hex(), [["read_floats", 3], ["index"]])
case("sab_decoder", struct.pack("<2d", 1, 2).hex(), [["read_floats", 3]])
case("sab_decoder", struct.pack("<2d", 1, 2).hex(), [["read_floats", 0], ["read_floats", 1]])
case("sab_decoder", b"abc".hex(), [["read_bytes", 5], ["index"], ["read_byte"]])
case("sab_decoder", b"abc".hex(), [["read_bytes", 0], ["read_bytes", 2], ["read_bytes", 2], ["index"]])
case("sab_decoder", b"abc".hex(), [["read_str", 2], ["read_str", 5]])
case("sab_decoder", b"a\xffc".hex(), [["read_str", 3]])
case("sab_decoder", "héllo".encode().hex(), [["read_str", 6]])
case("sab_decoder", "héllo".encode().hex(), [["read_str", 2]])
case("sab_decoder", b"abcdef".hex(), [["read_bytes", 4], ["read_bytes", -2], ["index"], ["read_byte"]])
case("sab_decoder", b"abcdef".hex(), [["read_bytes", 3], ["read_bytes", -9], ["index"]])
case("sab_decoder", b"abcdef".hex(), [["read_bytes", 5], ["read_bytes", -2], ["read_bytes", -2]])
case("sab_decoder", b"abcdef".hex(), [["read_bytes", 2], ["read_bytes", -5], ["read_byte"], ["read_int"]])
case("sab_decoder", b"abcdef".hex(), [["read_bytes", 1], ["read_bytes", -2], ["read_byte"]])
case("sab_decoder", b"".hex(), [["read_byte"]])
case("sab_decoder", b"".hex(), [["has_data"], ["records"], ["record"]])
case("sab_decoder", (b"\x07\x03abc" + b_dbl(2.5)).hex(), [["read_str_tag"], ["read_double_tag"], ["has_data"]])
case("sab_decoder", b"\x06\x03abc".hex(), [["read_str_tag"]])
case("sab_decoder", b_dbl(1.0).hex(), [["read_str_tag"]])
case("sab_decoder", b"\x07\x03abc".hex(), [["read_double_tag"]])

# --- read_record: every tag ---
REC = {
    "int": b_type("t") + b_int(-5) + b_int(2**31 - 1) + END,
    "dbl": b_type("t") + b_dbl(1.5) + b_dbl(-0.0) + b_dbl(float("inf")) + END,
    "dbl_nan": b_type("t") + b_dbl(float("nan")) + END,
    "str": b_type("t") + b_str("héllo") + b_str("") + END,
    "ptr": b_type("t") + b_ptr(-1) + b_ptr(7) + END,
    "bool": b_type("t") + TRUE + FALSE + END,
    "lit": b_type("t") + b_lit("a b c ") + b_lit("") + END,
    "type_ex": b_type("ref_vt-eye-attrib") + b_type("x") + END,
    "type_ex_only": struct.pack("<BB", T.ENTITY_TYPE_EX, 1) + b"a" + END,
    "vec": b_type("t") + b_vec(T.LOCATION_VEC, 1, 2, 3) + b_vec(T.DIRECTION_VEC, 0, 0, 1) + END,
    "enum": b_type("t") + struct.pack("<Bi", T.ENUM, 3) + END,
    "unk17": b_type("t") + struct.pack("<Bd", T.UNKNOWN_0x17, 2.0) + END,
    "subtype": b_type("t") + bytes([T.SUBTYPE_START, T.SUBTYPE_START, T.SUBTYPE_END, T.SUBTYPE_END,
                                    T.SUBTYPE_END, T.SUBTYPE_START]) + END,
    "unknown_tag": b_type("t") + b"\x99" + END,
    "unknown_tag_first": b"\x99",
    "tag_zero": b_type("t") + b"\x00",
    "no_end": b_type("t") + b_int(1),
    "no_end_empty": b"",
    "end_marker_acis": b_type("End-of-ACIS-data"),
    "end_marker_asm": b_type("End-of-ASM-data"),
    "end_marker_hist": b_type("Begin-of-ACIS-History-data"),
    "end_marker_str": b_str("End-of-ACIS-data"),
    "end_marker_after_other": b_type("a") + b_type("End-of-ACIS-data"),
    "end_only": END,
    "two": b_type("a") + b_int(1) + END + b_type("b") + b_int(2) + END,
    "trunc_int": b_type("t") + b"\x04\x01\x02",
    "trunc_dbl": b_type("t") + b"\x06\x01\x02",
    "trunc_vec": b_type("t") + b"\x13\x01\x02",
    "trunc_str": b_type("t") + b"\x07\x09ab",
    "trunc_lit": b_type("t") + b"\x12\x09\x00\x00\x00ab",
    "tag_only": b_type("t") + b"\x07",
    "neg_lit": b_type("t") + b"\x12\xff\xff\xff\xff",
    "bad_utf8": b_type("t") + b"\x07\x02\xff\xfe" + END,
    "bad_utf8_type": b"\x0d\x02\xff\xfe" + END,
}
for key, raw in REC.items():
    case("sab_decoder", raw.hex(), [["record"], ["index"], ["has_data"]])
    case("sab_decoder", raw.hex(), [["records"]])
case("sab_decoder", REC["two"].hex(), [["record"], ["record"], ["record"]])
case("sab_decoder", (REC["two"] + b"\x04").hex(), [["records"]])
case("sab_decoder", (REC["two"] + b_type("End-of-ASM-data")).hex(), [["records"]])
case("sab_decoder", (REC["two"] + b"\x99").hex(), [["records"]])
case("sab_decoder", (REC["two"] + b"\x99\x99").hex(), [["records"]])

# --- build_entities ---
def raw_rec(*toks):
    return [list(t) for t in toks]


E = int(T.ENTITY_TYPE)
P = int(T.POINTER)
I = int(T.INT)
S = int(T.STR)
case("sab_build_entities", [raw_rec((E, "body"), (P, -1), (I, 5), (S, "x"), (P, 0))], 21800)
case("sab_build_entities", [raw_rec((E, "body"), (P, -1), (S, "x"), (P, 0))], 400)
case("sab_build_entities", [raw_rec((E, "body"), (P, -1), (I, 5))], 699)
case("sab_build_entities", [raw_rec((E, "End-of-ASM-data"))], 700)
case("sab_build_entities", [raw_rec((E, "End-of-ACIS-data")), raw_rec((E, "body"), (P, -1), (I, 1))], 700)
case("sab_build_entities", [raw_rec((E, "Begin-of-ACIS-History-data"))], 700)
case("sab_build_entities", [raw_rec((S, "x"), (P, -1), (I, 1))], 700)
case("sab_build_entities", [raw_rec((E, "body"), (I, -1), (I, 1))], 700)
case("sab_build_entities", [raw_rec((E, "body"), (P, -1), (P, 1))], 700)
case("sab_build_entities", [raw_rec((E, "body"), (P, -1))], 700)
case("sab_build_entities", [raw_rec((E, "body"))], 700)
case("sab_build_entities", [raw_rec((E, "body"))], 400)
case("sab_build_entities", [raw_rec((E, "body"), (P, -1))], 400)
case("sab_build_entities", [[]], 700)
case("sab_build_entities", [], 700)
case("sab_build_entities", [raw_rec((E, "a"), (P, -1), (I, 1)), raw_rec((E, "b"), (S, "z"))], 700)

# --- parse_sab / pointer resolution on synthetic files ---
def sab_file(records, version=21800, end=True):
    out = header_bytes(version)
    for r in records:
        out += r
    return out


body = b_type("body") + b_ptr(-1) + b_int(0) + b_ptr(1) + b_ptr(-1) + END
lump = b_type("lump") + b_ptr(0) + b_int(1) + b_ptr(-1) + b_ptr(0) + b_vec(T.LOCATION_VEC, 1, 2, 3) + END
asmh = b_type("asmheader") + b_ptr(-1) + b_int(-1) + b_str("208.0.4.7009") + END
endm = b_type("End-of-ASM-data")
case("parse_sab", sab_file([asmh, body, lump, endm]).hex())
case("parse_sab", sab_file([body, lump, endm]).hex())
case("parse_sab", sab_file([body, lump]).hex())
case("parse_sab", sab_file([body, lump, endm, b"\x99\x99"]).hex())
case("parse_sab", sab_file([]).hex())
case("parse_sab", sab_file([endm]).hex())
case("parse_sab", sab_file([b_type("a") + b_ptr(5) + b_int(0) + END, endm]).hex())
case("parse_sab", sab_file([b_type("a") + b_ptr(-5) + b_int(0) + END, endm]).hex())
case("parse_sab", sab_file([b_type("a") + b_ptr(-2) + b_int(0) + b_ptr(-3) + END, endm]).hex())
case("parse_sab", sab_file([b_type("a") + b_ptr(0) + b_int(0) + b_ptr(0) + b_ptr(1) + END, endm]).hex())
case("parse_sab", sab_file([b_type("a") + b_ptr(-1) + b_int(0) + b_ptr(3) + END, endm]).hex())
case("parse_sab", sab_file([b_type("a") + b_ptr(-1) + END, endm]).hex())
case("parse_sab", sab_file([b_str("a") + END, endm]).hex())
case("parse_sab", sab_file([b_type("a") + b_ptr(-1) + b_int(0) + b"\x99", endm]).hex())
case("parse_sab", sab_file([END, endm]).hex())
case("parse_sab", sab_file([b_type("a") + b_ptr(-1) + b_int(0) + END, b"\x99"]).hex())
case("parse_sab", sab_file([b_type("a") + b_ptr(-1) + b_int(0) + END, b_type("b") + b_int(1)]).hex())
case("parse_sab", sab_file([body, lump, endm], 400).hex())
case("parse_sab", sab_file([b_type("a") + b_ptr(-1) + b_str("s") + END, endm], 400).hex())
case("parse_sab", sab_file([b_type("body") + b_ptr(-1) + b_int(0) + END,
                            b_type("body") + b_ptr(0) + b_int(1) + END, endm]).hex())

# --- header dumpb ---
case("header_dumpb", 21800, 0, 2, 12, "Open Design Alliance ACIS Builder", "ACIS 218.00 NT",
     [2022, 5, 2, 5, 33, 25], 1.0)
case("header_dumpb", 22300, 0, 1, 0, BUILDER_ID, "ACIS 223.00 NT", [2022, 1, 1, 10, 0, 0], 25.4)
case("header_dumpb", 21801, 3, 1, 4, "p", "a", [2024, 2, 29, 23, 59, 59], 0.001)
case("header_dumpb", 700, 0, 1, 0, "Üñí", "ACIS 32.0 NT", [2022, 1, 1, 10, 0, 0], 1.0)
case("header_dumpb", 700, 0, 1, 0, "x" * 255, "a", [2022, 1, 1, 10, 0, 0], 1.0)
case("header_dumpb", 700, 0, 1, 0, "x" * 256, "a", [2022, 1, 1, 10, 0, 0], 1.0)
case("header_dumpb", 700, 0, 1, 0, "é" * 128, "a", [2022, 1, 1, 10, 0, 0], 1.0)
case("header_dumpb", 700, 0, 1, 0, "", "", [2022, 1, 1, 10, 0, 0], -0.0)
case("header_dumpb", 2**31, 0, 1, 0, "p", "a", [2022, 1, 1, 10, 0, 0], 1.0)
case("header_dumpb", 2**31 - 1, -(2**31), 2**31 - 1, -1, "p", "a", [2022, 1, 1, 10, 0, 0], 1.0)
case("header_dumpb", 700, 0, 2**31, 0, "p", "a", [2022, 1, 1, 10, 0, 0], 1.0)
case("header_dumpb", 700, -(2**31) - 1, 1, 0, "p", "a", [2022, 1, 1, 10, 0, 0], 1.0)
case("header_dumpb", 700, 0, 1, 2**31, "p", "a", [2022, 1, 1, 10, 0, 0], 1.0)
case("header_dumpb", 700, 0, 1, 0, "p", "a" * 300, [2022, 1, 1, 10, 0, 0], 1.0)
case("header_dumpb", 700, 0, 1, 0, "p", "a", [1, 1, 1, 0, 0, 0], 1e300)

# --- Encoder ---
def enc(*toks):
    return [[int(t), v] for t, v in toks]


case("encode_tokens", enc((T.INT, 5), (T.INT, -2**31), (T.INT, 2**31 - 1), (T.POINTER, -1), (T.ENUM, 7)))
case("encode_tokens", enc((T.INT, 2**31)))
case("encode_tokens", enc((T.INT, -(2**31) - 1)))
case("encode_tokens", enc((T.POINTER, 2**31)))
case("encode_tokens", enc((T.ENUM, True)))
case("encode_tokens", enc((T.INT, True)))
case("encode_tokens", enc((T.INT, 1.5)))
case("encode_tokens", enc((T.INT, "1")))
case("encode_tokens", enc((T.INT, None)))
case("encode_tokens", enc((T.DOUBLE, 1.5), (T.DOUBLE, -0.0), (T.DOUBLE, 1e300)))
case("encode_tokens", enc((T.DOUBLE, 1)))
case("encode_tokens", enc((T.DOUBLE, True)))
case("encode_tokens", enc((T.DOUBLE, "x")))
case("encode_tokens", enc((T.STR, "abc"), (T.STR, ""), (T.STR, "é" * 127)))
case("encode_tokens", enc((T.STR, "é" * 128)))
case("encode_tokens", enc((T.STR, "x" * 255)))
case("encode_tokens", enc((T.STR, "x" * 256)))
case("encode_tokens", enc((T.STR, 5)))
case("encode_tokens", enc((T.LITERAL_STR, "a b c "), (T.LITERAL_STR, ""), (T.LITERAL_STR, "é" * 300)))
case("encode_tokens", enc((T.LITERAL_STR, 5)))
case("encode_tokens", enc((T.ENTITY_TYPE, "body"), (T.ENTITY_TYPE_EX, "ref_vt"), (T.ENTITY_TYPE, "")))
case("encode_tokens", enc((T.ENTITY_TYPE, "x" * 256)))
case("encode_tokens", enc((T.ENTITY_TYPE_EX, "x" * 256)))
case("encode_tokens", enc((T.ENTITY_TYPE_EX, None)))
case("encode_tokens", enc((T.LOCATION_VEC, {"vec": [1, 2, 3]}), (T.DIRECTION_VEC, {"vec": [0.5, -0.0, 1e-300]})))
case("encode_tokens", enc((T.LOCATION_VEC, {"tuple": [1.0, 2.0, 3.0]})))
case("encode_tokens", enc((T.DIRECTION_VEC, [1.0, 2.0, 3.0])))
case("encode_tokens", enc((T.LOCATION_VEC, None)))
case("encode_tokens", enc((T.BOOL_TRUE, True), (T.BOOL_FALSE, False), (T.BOOL_TRUE, None), (T.BOOL_FALSE, 7)))
case("encode_tokens", enc((T.SUBTYPE_START, 1), (T.SUBTYPE_END, 1), (T.SUBTYPE_START, None)))
case("encode_tokens", enc((T.RECORD_END, None)))
case("encode_tokens", enc((T.NO_TYPE, None)))
case("encode_tokens", enc((T.UNKNOWN_0x17, 1.0)))
case("encode_tokens", enc((T.BYTE, 1)))
case("encode_tokens", [[0x99, 1]])
case("encode_tokens", enc((T.INT, 1), (T.INT, 2**31), (T.NO_TYPE, 0)))
case("encode_tokens", enc((T.NO_TYPE, 0), (T.INT, 2**31)))
case("encode_tokens", [])

for name in ("body", "plane-surface", "ref_vt-eye-attrib", "null-ptr", "", "a--b", "-", "x" * 256,
             "a-" + "y" * 256, "é-ü", "End-of-ASM-data"):
    case("encode_entity_type", name)

# --- dump_sab ---
DATE = [2022, 1, 1, 10, 0, 0]
H = {"version": 21800, "date": DATE, "product_id": BUILDER_ID}
def ptr(i):
    return {"ptr": i}
ENTS = [
    {"name": "lump", "id": 1, "data": [[P, ptr(1)], [I, 3], [int(T.DOUBLE), 2.5]]},
    {"name": "body", "id": 4, "attr": 0, "data": [[P, ptr(0)], [P, ptr(None)], [int(T.BOOL_TRUE), True],
                                                  [int(T.LOCATION_VEC), {"vec": [1, 2, 3]}]]},
    {"name": "asmheader", "id": -1, "data": [[S, "208.0.4.7009"]]},
    {"name": "plane-surface", "id": 9, "data": [[int(T.ENTITY_TYPE), "ref_vt-eye-attrib"],
                                                 [int(T.LITERAL_STR), "1 0 0 "]]},
    {"name": "body", "id": 2, "data": []},
]
case("dump_sab", H, ENTS)
case("dump_sab", {**H, "version": 22300}, ENTS)
case("dump_sab", {**H, "version": 22300, "asm_end_marker": True}, ENTS)
case("dump_sab", {**H, "version": 700, "flags": 1}, ENTS)
case("dump_sab", H, [])
case("dump_sab", {**H, "asm_end_marker": True}, [])
case("dump_sab", H, [{"name": "body"}])
case("dump_sab", H, [{"name": "null-ptr"}])
case("dump_sab", H, [{"name": "body", "data": [[P, {"ext": "stray"}]]}])
case("dump_sab", H, [{"name": "body", "data": [[P, {"ext": "null-ptr"}]]}])
case("dump_sab", H, [{"name": "body", "attr": {"ext": "stray"}}])
case("dump_sab", H, [{"name": "body", "attr": {"ext": "null-ptr"}}])
case("dump_sab", H, [{"name": "body", "data": [[int(T.ENTITY_TYPE), "null-ptr"]]}])
case("dump_sab", H, [{"name": "body", "data": [[int(T.ENTITY_TYPE), "a-b-c"]]}])
case("dump_sab", H, [{"name": "body", "id": 2**31}])
case("dump_sab", H, [{"name": "body", "data": [[int(T.LOCATION_VEC), {"tuple": [1.0, 2.0, 3.0]}]]}])
case("dump_sab", H, [{"name": "body", "data": [[0x99, 1]]}])
case("dump_sab", H, [{"name": "body", "id": 2**31}, {"name": "x", "data": [[0x99, 1]]}])
case("dump_sab", H, [{"name": "x", "data": [[0x99, 1]]}, {"name": "body", "id": 2**31}])
case("dump_sab", H, [{"name": "x" * 300}, {"name": "null-ptr"}])
case("dump_sab", H, [{"name": "null-ptr"}, {"name": "x" * 300}])
case("dump_sab", H, [{"name": "lump", "data": [[S, "x" * 300]]}, {"name": "null-ptr"}])


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        return _expected(fn, a)
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}


def make_entities(specs):
    ents = [sab.SabEntity(s["name"], -1, s.get("id", -1)) for s in specs]
    ext = {}

    def ext_ent(name):
        if name not in ext:
            e = sab.SabEntity(name, -1, -1)
            e.attributes = sab.NULL_PTR
            ext[name] = e
        return ext[name]

    def ref(r):
        if r is None:
            return sab.NULL_PTR
        if isinstance(r, dict):
            return ext_ent(r["ext"])
        return ents[r]

    for e, s in zip(ents, specs):
        e.attributes = ref(s.get("attr"))
        data = []
        for tag, v in s.get("data", []):
            if tag == int(T.POINTER):
                v = ref(v["ptr"]) if "ext" not in v else ext_ent(v["ext"])
            else:
                v = tok_value(v)
            data.append(sab.Token(tag, v))
        e.data = data
    return ents


def make_header(spec):
    h = hdr.AcisHeader()
    h.set_version(spec["version"])
    h.creation_date = datetime(*spec["date"])
    h.product_id = spec["product_id"]
    h.flags = spec.get("flags", 0)
    h.asm_end_marker = spec.get("asm_end_marker", False)
    return h


def run_ops(d: sab.Decoder, ops):
    out = []
    for op in ops:
        name = op[0]
        if name == "header":
            out.append(norm_header(d.read_header()))
        elif name == "record":
            out.append(norm_record(d.read_record()))
        elif name == "records":
            out.append([norm_record(r) for r in d.read_records()])
        elif name == "index":
            out.append(d.index)
        elif name == "has_data":
            out.append(d.has_data)
        elif name == "read_byte":
            out.append(d.read_byte())
        elif name == "read_bytes":
            out.append(d.read_bytes(op[1]).hex())
        elif name == "read_int":
            out.append(d.read_int())
        elif name == "read_float":
            out.append(fnum(d.read_float()))
        elif name == "read_floats":
            out.append([fnum(x) for x in d.read_floats(op[1])])
        elif name == "read_str":
            out.append(d.read_str(op[1]))
        elif name == "read_str_tag":
            out.append(d.read_str_tag())
        elif name == "read_double_tag":
            out.append(fnum(d.read_double_tag()))
        else:
            raise AssertionError(op)
    return out


def _expected(fn, a):
    if fn == "sab_decoder":
        return run_ops(sab.Decoder(bytes.fromhex(a[0])), a[1])
    if fn == "parse_sab":
        data = a[0]
        data = data["str"] if isinstance(data, dict) else bytes.fromhex(data)
        return norm_builder(sab.parse_sab(data))
    if fn == "header_roundtrip":
        data = bytes.fromhex(a[0])
        h = sab.Decoder(data).read_header()
        out = h.dumpb()
        return [out == data[: len(out)], out.hex()]
    if fn == "sab_roundtrip":
        return sab.parse_sab(bytes.fromhex(a[0])).dump_sab().hex()
    if fn == "sab_build_entities":
        recs = [[sab.Token(t, v) for t, v in r] for r in a[0]]
        ents = list(sab.build_entities(recs, a[1]))
        return [{"name": e.name, "attr_ptr": e.attr_ptr, "id": e.id, "data": norm_record(e.data)}
                for e in ents]
    if fn == "header_dumpb":
        h = hdr.AcisHeader()
        (h.version, h.n_records, h.n_entities, h.flags, h.product_id, h.acis_version) = a[:6]
        h.creation_date = datetime(*a[6])
        h.units_in_mm = a[7]
        return h.dumpb().hex()
    if fn == "encode_tokens":
        e = sab.Encoder()
        for tag, v in a[0]:
            e.write_token(sab.Token(tag, tok_value(v)))
        return b"".join(e.buffer).hex()
    if fn == "encode_entity_type":
        return [[int(t.tag), t.value] for t in sab.encode_entity_type(a[0])]
    if fn == "dump_sab":
        b = sab.SabBuilder()
        b.header = make_header(a[0])
        b.set_entities(make_entities(a[1]))
        return b.dump_sab().hex()
    raise AssertionError(fn)


def test_acis_sab_parity(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-acis", "acis_runner")
