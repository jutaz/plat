# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: binary byte/bit streams against Rust (mirrors 510/511).

Streams are stateful, so cases are op scripts: each op applies in
order to a fresh stream and appends its result (void ops append
null); the first error aborts the script and the case compares the
error name. Covers every `ByteStream`/`BitStream` reader incl.
`read_struct` format strings, string codecs (utf-8/cp1252/utf-16),
DWG helpers (handles, modular chars, bit doubles, cm colors, codes)
and the hex helpers. Floats unpack bit-exactly. Python is the oracle,
exceptions by name (`struct.error` is literally named "error").
"""

from __future__ import annotations

import random
import struct

from ezdxf.tools.binarydata import (
    BitStream,
    ByteStream,
    EndOfBufferError,
    bytes_to_hexstr,
    hex_strings_to_bytes,
)

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def hx(data: bytes) -> str:
    return data.hex()


# --- ByteStream: mirror upstream + extras ---
case("bytestream", hx(b"ABCDABC\x00"), 4, [["index"], ["has_data"], ["pstr", "utf_8"],
     ["index"], ["has_data"]])
case("bytestream", hx(b"ABCD\x00"), 4, [["pstr", "utf_8"], ["index"]])
case("bytestream", hx("A\x00B\x00C\x00D\x00\x00\x00".encode("latin1")), 4,
     [["pustr"], ["index"]])
case("bytestream", hx(struct.pack("3d", 1.0, 2.0, 3.0)), 4,
     [["struct", "d"], ["struct", "d"], ["struct", "d"], ["index"]])
case("bytestream", hx(struct.pack("<d", 1.5) + b"ABCD\x00\x00\x00"), 4,
     [["float"], ["pstr", "utf_8"], ["index"]])
case("bytestream", hx(struct.pack("<L2l3d", 1, -2, -3, 4.5, 5.5, 6.5)), 4,
     [["long"], ["slong"], ["struct", "<2l"], ["vertex"]])
case("bytestream", hx(struct.pack("<HhBbx", 7, -8, 9, 10)), 2,
     [["struct", "<H"], ["struct", "<h"], ["struct", "<B"], ["struct", "<b"],
      ["struct", "<x"], ["index"]])
case("bytestream", hx(b"no-zero-here"), 4, [["pstr", "utf_8"]])
case("bytestream", hx(b"AB"), 4, [["struct", "d"]])
case("bytestream", hx(b"AB"), 4, [["struct", "Z"]])
case("bytestream", hx("héllo\x00".encode("cp1252")), 4, [["pstr", "cp1252"]])
case("bytestream", hx(b"\xff\xfe"), 4, [["pstr", "utf_8"]])
case("bytestream", hx(b"ABCD\x00"), 8, [["pstr", "utf_8"], ["index"]])
case("bytestream", hx(b"ABCD\x00"), 1, [["pstr", "utf_8"], ["index"]])
case("bytestream", hx(b""), 4, [["index"], ["has_data"], ["alignidx", 5]])
case("bytestream", hx(b"xy"), 4, [["alignidx", 0], ["alignidx", 3], ["alignidx", 8]])
case("binhelpers", ["unhex", ["4142", "4344"]])
case("binhelpers", ["unhex", ["aabb ccdd"]])
case("binhelpers", ["unhex", ["zz"]])
case("binhelpers", ["unhex", ["abc"]])
case("binhelpers", ["hexstr", hx(b"\xde\xad\xbe\xef")])

# --- BitStream: mirror upstream + full reader coverage ---
case("bitstream", hx(b"\xaa"), "AC1015", "cp1252",
     [["bit"], ["bit"], ["bit"], ["bit"], ["bit"], ["bit"], ["bit"], ["bit"], ["bit"]])
case("bitstream", hx(b"\x0f\x0f"), "AC1015", "cp1252",
     [["bits", 4], ["bits", 2], ["bits", 3], ["bits", 4], ["bits", 3]])
case("bitstream", hx(b"\x0f\x0f"), "AC1015", "cp1252", [["bits", 4], ["ubyte"]])
case("bitstream", hx(b"\x0f\xf0"), "AC1015", "cp1252", [["bits", 4], ["sbyte"]])
case("bitstream", hx(b"\x0c\xda\xb0"), "AC1015", "cp1252", [["bits", 4], ["ushort"], ["bits", 4]])
case("bitstream", hx(b"\x00\xcd\xab"), "AC1015", "cp1252", [["ubyte"], ["ushort"]])
case("bitstream", hx(b"\x00\x0e\xfc\xda\xb0"), "AC1015", "cp1252",
     [["bits", 4], ["ulong"], ["bits", 4]])
case("bitstream", hx(b"\x00\xef\xcd\xab"), "AC1015", "cp1252", [["ulong"]])
case("bitstream", hx(b"\xe0"), "AC1015", "cp1252", [["bitshort"], ["bitshort"]])
case("bitstream", hx(b"\x00\xff\xff"), "AC1015", "cp1252", [["bits", 6], ["bitshort"]])
case("bitstream", hx(b"\x7f\x00"), "AC1015", "cp1252", [["bitshort"]])
case("bitstream", hx(b"\xe0"), "AC1015", "cp1252", [["bitshort", 3]])
case("bitstream", hx(b"\xe0\x00"), "AC1015", "cp1252", [["bitlong"], ["bitlong", 2]])
MC = bytes([0b11101001, 0b10010111, 0b11100110, 0b00110101,
            0b10000010, 0b00100100, 0b10000101, 0b01001011])
case("bitstream", hx(MC), "AC1015", "cp1252",
     [["modchars_signed"], ["modchars_signed"], ["modchars_signed"]])
case("bitstream", hx(MC), "AC1015", "cp1252",
     [["modchars_unsigned"], ["modchars_unsigned"], ["modchars_unsigned"]])
case("bitstream", hx(bytes([0b00110001, 0b11110100, 0b10001101, 0b00000000])),
     "AC1015", "cp1252", [["modshorts"]])
case("bitstream", hx(bytes([0b00000000, 0b01000000])), "AC1015", "cp1252", [["objtype"]])
case("bitstream", hx(bytes([0b01000000, 0b01000000])), "AC1015", "cp1252", [["objtype"]])
case("bitstream", hx(bytes([0b10000000, 0b01000000, 0b01000000])), "AC1015", "cp1252",
     [["objtype"]])

rnd = random.Random(511)
RBUF = bytes(rnd.randrange(256) for _ in range(24))
OPS = [["bit"], ["bits", 1], ["bits", 3], ["bits", 7], ["bits", 12], ["ubyte"],
       ["sbyte"], ["ushort"], ["sshort"], ["ulong"], ["slong"], ["float"],
       ["bit3"], ["bitshort"], ["bitlong"], ["bitlonglong"], ["rawdouble"],
       ["bitdouble"], ["aligned", 3], ["skip", 5], ["has_data"], ["align", 2],
       ["handle", 0], ["hexhandle", 100], ["objtype"], ["thickness", "AC1015"],
       ["extrusion"], ["cmcolor"]]
case("bitstream", hx(RBUF), "AC1015", "cp1252", OPS)
case("bitstream", hx(RBUF), "AC1018", "cp1252",
     [["bitshort", 2], ["bitlong", 2], ["rawdouble", 2], ["bitdouble", 2],
      ["bitdoubledef", 2, 1.5], ["thickness", "AC1018"], ["cmcolor"],
      ["code", "B"], ["code", "RC"], ["code", "BS"], ["code", "BL"],
      ["code", "RD"], ["code", "BD"], ["code", "TV"], ["code", "H"],
      ["code", "BLL"], ["code", "CMC"]])
case("bitstream", hx(RBUF), "AC1015", "cp1252", [["code", "ZZ"]])
def _pack(*items) -> bytes:
    # items: ("bits", n, v) MSB-first | ("bytes", b); pads final byte with 0.
    bits: list[int] = []
    for it in items:
        if it[0] == "bits":
            _, n, v = it
            for i in range(n - 1, -1, -1):
                bits.append((v >> i) & 1)
        else:
            for byte in it[1]:
                for i in range(7, -1, -1):
                    bits.append((byte >> i) & 1)
    out = bytearray()
    for i in range(0, len(bits), 8):
        v = 0
        for b in bits[i:i + 8]:
            v = (v << 1) | b
        out.append(v << (8 - len(bits[i:i + 8])))
    return bytes(out)


def _dbits(*values: float) -> list:
    out: list = []
    for v in values:
        out.append(("bytes", struct.pack("<d", v)))
    return out


TXT_HELLO = _pack(("bits", 2, 0b01), ("bits", 8, 5), ("bytes", b"hello"))
TXT_LATIN = _pack(("bits", 2, 0b01), ("bits", 8, 5), ("bytes", "héllo".encode("latin1")))
TXT_HI = _pack(("bits", 2, 0b01), ("bits", 8, 2), ("bytes", b"h\x00i\x00"))
TXT_BOM = _pack(("bits", 2, 0b01), ("bits", 8, 3), ("bytes", b"\xff\xfeh\x00i\x00"))
Hdl = lambda code, ln, payload: _pack(("bits", 4, code), ("bits", 4, ln), ("bytes", payload))
DBL_BITS = _pack(("bits", 2, 0), ("bytes", struct.pack("<d", 1.5)))
DBL_BITS2 = _pack(("bits", 2, 0), ("bytes", struct.pack("<d", 1.5)),
                  ("bits", 2, 0), ("bytes", struct.pack("<d", -2.25)))

case("bitstream", hx(TXT_HELLO), "AC1015", "cp1252", [["text"]])
case("bitstream", hx(TXT_LATIN), "AC1015", "latin1", [["text"]])
case("bitstream", hx(TXT_HELLO), "AC1015", "utf_8", [["text"]])
case("bitstream", hx(b"\xff"), "AC1015", "utf_8", [["text"]])
case("bitstream", hx(TXT_HI), "AC1018", "cp1252", [["textu"]])
case("bitstream", hx(TXT_BOM), "AC1018", "cp1252", [["textu"]])
case("bitstream", hx(TXT_HELLO), "AC1018", "cp1252", [["textv"]])
case("bitstream", hx(TXT_HI), "AC1015", "cp1252", [["textv"]])
case("bitstream", hx(Hdl(2, 2, b"\x10\x27")), "AC1015", "cp1252",
     [["handle", 0], ["hexhandle", 0]])
case("bitstream", hx(Hdl(6, 0, b"")), "AC1015", "cp1252", [["handle", 1000]])
case("bitstream", hx(Hdl(8, 0, b"")), "AC1015", "cp1252", [["handle", 1000]])
case("bitstream", hx(Hdl(10, 2, b"\x10\x27")), "AC1015", "cp1252", [["handle", 1000]])
case("bitstream", hx(Hdl(12, 2, b"\x10\x27")), "AC1015", "cp1252", [["handle", 1000]])
case("bitstream", hx(Hdl(4, 0, b"")), "AC1015", "cp1252", [["handle", 1000]])
case("bitstream", hx(DBL_BITS), "AC1015", "cp1252", [["bitdouble"]])
case("bitstream", hx(DBL_BITS2), "AC1015", "cp1252", [["bitdouble"], ["bitdouble"]])
case("bitstream", hx(_pack(("bits", 2, 1))), "AC1015", "cp1252", [["bitdouble"]])
case("bitstream", hx(_pack(("bits", 2, 2))), "AC1015", "cp1252", [["bitdouble"]])
case("bitstream", hx(_pack(("bits", 2, 3))), "AC1015", "cp1252", [["bitdouble"]])
case("bitstream", hx(DBL_BITS), "AC1015", "cp1252", [["bitdoubledef", 1, 3.25]])
case("bitstream", hx(_pack(("bits", 2, 1), ("bytes", b"\x01\x02\x03\x04"))),
     "AC1015", "cp1252", [["bitdoubledef", 1, 3.25]])
case("bitstream", hx(_pack(("bits", 1, 1))), "AC1015", "cp1252", [["extrusion"]])
case("bitstream", hx(_pack(("bits", 1, 0), ("bits", 2, 1), ("bits", 2, 2),
                            ("bits", 2, 0), ("bytes", struct.pack("<d", 2.5)))),
     "AC1015", "cp1252", [["extrusion"]])
case("bitstream", hx(b""), "AC1015", "cp1252", [["has_data"], ["bit"]])
case("bitstream", hx(b"\x00"), "AC1015", "cp1252", [["bits", 9]])
CMS = _pack(("bits", 2, 0), ("bits", 8, 0), ("bits", 8, 0),
            ("bits", 2, 0), ("bits", 8, 1), ("bits", 8, 2), ("bits", 8, 3), ("bits", 8, 4),
            ("bits", 8, 3),
            ("bits", 2, 1), ("bits", 8, 3), ("bytes", b"red"),
            ("bits", 2, 1), ("bits", 8, 3), ("bytes", b"std"))
case("bitstream", hx(CMS), "AC1015", "cp1252", [["cms"]])
ENC_PLAIN = _pack(("bits", 2, 0), ("bits", 8, 0), ("bits", 8, 5))
case("bitstream", hx(ENC_PLAIN), "AC1015", "cp1252", [["enc"]])
ENC_RGB = _pack(("bits", 2, 0), ("bits", 8, 0x80), ("bits", 8, 5),
                ("bits", 2, 0), ("bits", 8, 0x12), ("bits", 8, 0x34))
case("bitstream", hx(ENC_RGB), "AC1015", "cp1252", [["enc"]])
DBL2 = _pack(("bits", 2, 0), ("bytes", struct.pack("<d", 1.5)),
             ("bits", 2, 1))
case("bitstream", hx(DBL2), "AC1015", "cp1252", [["bitdoubles", 2]])
RAW2 = _pack(("bytes", struct.pack("<d", 1.5)), ("bytes", struct.pack("<d", -0.5)))
case("bitstream", hx(RAW2), "AC1015", "cp1252", [["rawdoubles", 2]])
BE = _pack(("bytes", struct.pack(">d", 1.5)))
case("bytestream", hx(BE), 4, [["struct", ">d"]])
case("bytestream", hx(struct.pack("d", 2.5)), 4, [["struct", "=d"]])


def _run_stream(fn, args):
    if fn == "bytestream":
        data, align, ops = bytes.fromhex(args[0]), args[1], args[2]
        bs = ByteStream(data, align)
        out = []
        for op in ops:
            out.append(_byte_op(bs, op))
        return [out, bs.index]
    if fn == "bitstream":
        data, version, enc, ops = bytes.fromhex(args[0]), args[1], args[2], args[3]
        bs = BitStream(data, version, enc)
        out = []
        for op in ops:
            out.append(_bit_op(bs, op))
        return [out, bs.bit_index]
    if fn == "binhelpers":
        op = args[0]
        if op[0] == "unhex":
            return list(hex_strings_to_bytes(op[1]))
        return bytes_to_hexstr(bytes.fromhex(op[1]))


def _num(v):
    if isinstance(v, float):
        return v
    return v


def _byte_op(bs, op):
    name = op[0]
    if name == "struct":
        return list(bs.read_struct(op[1]))
    if name == "float":
        return bs.read_float()
    if name == "long":
        return bs.read_long()
    if name == "slong":
        return bs.read_signed_long()
    if name == "vertex":
        return list(bs.read_vertex())
    if name == "pstr":
        return bs.read_padded_string(op[1])
    if name == "pustr":
        return bs.read_padded_unicode_string()
    if name == "index":
        return bs.index
    if name == "has_data":
        return bs.has_data
    if name == "alignidx":
        return bs.align(op[1])
    raise AssertionError(op)


def _bit_op(bs, op):
    name = op[0]
    simple = {
        "bit": lambda: bs.read_bit(), "ubyte": bs.read_unsigned_byte,
        "sbyte": bs.read_signed_byte, "ushort": bs.read_unsigned_short,
        "sshort": bs.read_signed_short, "ulong": bs.read_unsigned_long,
        "slong": bs.read_signed_long, "float": bs.read_float,
        "bit3": bs.read_3_bits, "bitlonglong": bs.read_bit_long_long,
        "rawdouble": bs.read_raw_double, "bitdouble": bs.read_bit_double,
        "modchars_signed": bs.read_signed_modular_chars,
        "modchars_unsigned": bs.read_unsigned_modular_chars,
        "modshorts": bs.read_modular_shorts, "objtype": bs.read_object_type,
        "cmcolor": bs.read_cm_color, "extrusion": lambda: list(bs.read_bit_extrusion()),
        "has_data": lambda: bs.has_data,
    }
    if name in simple:
        return simple[name]()
    if name == "bits":
        return bs.read_bits(op[1])
    if name == "bitshort":
        return list(bs.read_bit_short(op[1])) if len(op) > 1 else bs.read_bit_short()
    if name == "bitlong":
        return list(bs.read_bit_long(op[1])) if len(op) > 1 else bs.read_bit_long()
    if name == "rawdouble" and False:
        return bs.read_raw_double()
    if name == "bitdoubledef":
        return bs.read_bit_double_default(op[1], op[2])
    if name == "aligned":
        return list(bs.read_aligned_bytes(op[1]))
    if name == "skip":
        bs.skip(op[1])
        return None
    if name == "align":
        bs.align(op[1])
        return None
    if name == "handle":
        return bs.read_handle(op[1])
    if name == "hexhandle":
        return bs.read_hex_handle(op[1])
    if name == "thickness":
        return bs.read_bit_thickness(op[1])
    if name == "cms":
        return list(bs.read_cm_color_cms())
    if name == "enc":
        return list(bs.read_cm_color_enc())
    if name == "bitdoubles":
        return list(bs.read_bit_double(op[1]))
    if name == "rawdoubles":
        return list(bs.read_raw_double(op[1]))
    if name == "text":
        return bs.read_text()
    if name == "textu":
        return bs.read_text_unicode()
    if name == "textv":
        return bs.read_text_variable()
    if name == "code":
        return bs.read_code(op[1])
    raise AssertionError(op)


def python_expected(c: dict):
    try:
        return _run_stream(c["fn"], c["args"])
    except EndOfBufferError:
        return {"error": "EndOfBufferError"}
    except (ValueError, TypeError, IndexError, KeyError, UnicodeDecodeError) as e:
        return {"error": type(e).__name__}
    except Exception as e:  # struct.error, binascii.Error
        return {"error": type(e).__name__}


def test_binstream_matches_python(tmp_path):
    from ._bridge import run_rust_runner

    actual = run_rust_runner(CASES, tmp_path, "dxf-tools", "tools_runner")
    mismatches = []
    for c in CASES:
        want = python_expected(c)
        got = actual[c["id"]]
        if got != want:
            mismatches.append((c["id"], want, got))
    assert not mismatches, f"Rust/Python mismatches: {mismatches}"
