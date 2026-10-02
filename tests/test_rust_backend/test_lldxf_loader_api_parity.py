# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: low-level tag loading API against Rust (dxf-lldxf).

Ports test_042_tags_loader (strtag, DXFVertex.dxfstr, internal_tag_compiler
2D/3D/multiple/no-EOF-linebreak/comments/float-as-int, ascii_tags_loader with
and without skip_comments, external tag_compiler incl. XDATA coords, error
tags and polyline XDATA), test_003_dxf_binary_tag (DXFBinaryTag init/index/
dxfstr/long string/hex round trip, binary_data_to_dxf_tags) and
test_053_embedded_object_tags (is_embedded_object_marker, ExtendedTags with
one and two embedded objects via `xtags_ops`).
The upstream fixtures are imported from the upstream test modules.
Not ported: `MText.from_text`/`mtext.text` of test_053 (entity level, see
test_mtext_parity).
"""

from __future__ import annotations

import importlib.util
from io import StringIO
from pathlib import Path

from ezdxf.lldxf.extendedtags import ExtendedTags
from ezdxf.lldxf.tagger import ascii_tags_loader, internal_tag_compiler, tag_compiler
from ezdxf.lldxf.tags import binary_data_to_dxf_tags
from ezdxf.lldxf.types import DXFBinaryTag, DXFTag, is_embedded_object_marker, strtag

from ._lldxf import check, new_cases
from ._tags import freeze_struct, freeze_tag, freeze_tags, thaw

_DIR = Path(__file__).parent.parent / "test_00_dxf_low_level_structs"


def _load(name: str):
    spec = importlib.util.spec_from_file_location("_up" + name, _DIR / f"{name}.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


up42 = _load("test_042_tags_loader")
up53 = _load("test_053_embedded_object_tags")

CASES, case = new_cases()

# --- 042 strtag ---
for code, value in [(1, 1), (10, 3.1415), (0, "SECTION"), (310, "FF"), (-1, "x"), (1000, 2.5)]:
    case("strtag", code, value)

# --- 042 internal_tag_compiler ---
INTERNAL = [
    up42.TAGS1, up42.TAGS_3D_COORDS, up42.TAGS_2D_COORDS, up42.TAGS_2D_COORDS2,
    up42.TAGS_NO_LINE_BREAK_AT_EOF, up42.FLOAT_FOR_INT_TAGS, up42.TEST_NO_EOF,
    up42.POINT_2D_TAGS, up42.TEST_TAGREADER, up42.TEST_TAGREADER_COMMENTS,
    up42.XDATA_COORDS, up42.TAGS_WITH_ERROR, up42.TAGS_WITH_COORD_ERROR,
    "", "0\n", "  0\nSECTION\n  2", "x\ny\n", " 10\n1\n 20\n", " 10\n1\n 20\n2\n 30\n3\n 10\n4\n 20\n5\n",
]
for t in INTERNAL:
    case("internal_compile", t)

# --- 042 ascii_tags_loader / tag_compiler ---
ASCII = INTERNAL + ["999\ncomment\n0\nEOF\n", "999\ncomment\n0\nEOF\n1\nbeyond\n", "0\r\nEOF\r\n", "5\nA\n", "5"]
for t in ASCII:
    case("ascii_load", t, True)
    case("ascii_load", t, False)
EXTERNAL = [
    up42.TEST_TAGREADER, up42.POINT_TAGS, up42.XDATA_COORDS, up42.POINT_2D_TAGS,
    up42.TAGS_WITH_ERROR, up42.TAGS_WITH_COORD_ERROR, up42.FLOAT_FOR_INT_TAGS,
    up42.POLYLINE_WITH_XDATA, up42.TAGS_2D_COORDS, up42.TAGS_2D_COORDS2,
    up42.TAGS_NO_LINE_BREAK_AT_EOF, up42.TEST_TAGREADER_COMMENTS,
]
for t in EXTERNAL:
    case("external_compile", t)

# --- 003 DXFBinaryTag ---
LONG_HEX = (
    "414349532042696E61727946696C652855000000000000020000000C00000007104175746F6465736B204175746F434144"
    "071841534D203231392E302E302E3536303020556E6B6E6F776E071853756E204D61792020342031353A34373A32332032"
    "3031340600000000000F03F068DEDB5A0F7C6B03E06BBBDD7D9DF7CDB"
)
ALL_BYTES = "".join("%0.2X" % b for b in range(256))
for code, hx in [(310, "FFFF"), (310, "ffff"), (1004, ""), (310, LONG_HEX), (310, ALL_BYTES), (310, "F"), (310, "zz")]:
    case("binary_tag", code, hx)

# --- 003 binary_data_to_dxf_tags ---
for data, size in [(b"0123456789", 127), (b"", 127), (b"0123456789" * 10, 10), (b"0123456789" * 10, 7),
                   (bytes(range(256)), 127), (b"abc", 1)]:
    case("binary_data_to_tags", data.hex().upper(), size)

# --- 053 embedded object marker ---
for triple in [["tag", 101, "Embedded Object"], ["tag", 101, "embedded object"], ["tag", 100, "Embedded Object"],
               ["tag", 101, 5], ["tag", 101, "Embedded Object "], ["vertex", 10, [1, 2, 3]], ["binary", 310, "FF"]]:
    case("is_embedded_object_marker", triple)

# --- 053 ExtendedTags with embedded objects ---
TWO = "0\nTEST\n5\nFFFF\n101\nEmbedded Object\n1\nText\n101\nEmbedded Object\n2\nText2\n"
for t in (up53.MTEXT, TWO):
    case("xtags_ops", {"text": t, "legacy": False}, [["struct"], ["iter"], ["noclass_len"], ["subclass_count"], ["write"]])
    case("xtags_ops", {"text": t, "legacy": True}, [["struct"], ["iter"]])


def py_internal(text):
    return freeze_tags(internal_tag_compiler(text))


def py_ascii(text, skip):
    return [[t.code, t.value] for t in ascii_tags_loader(StringIO(text, newline=None), skip_comments=skip)]


def py_external(text):
    return freeze_tags(tag_compiler(ascii_tags_loader(StringIO(text, newline=None))))


def py_binary_tag(code, hx):
    tag = DXFBinaryTag.from_string(code, hx)
    assert tag == DXFBinaryTag(code, bytes.fromhex(hx))
    return [tag.tostring(), tag.dxfstr(), len(tag.value), tag[1].hex().upper()]


def py_binary_data(hx, size):
    tags = binary_data_to_dxf_tags(bytes.fromhex(hx), value_size=size)
    return [[t.code, t.value.hex().upper() if isinstance(t.value, bytes) else t.value] for t in tags]


def py_xtags(src, ops):
    x = ExtendedTags.from_text(src["text"])
    if src["legacy"]:
        x = ExtendedTags.from_text(src["text"], legacy=True)
    out = []
    for op in ops:
        if op[0] == "struct":
            out.append(freeze_struct(x))
        elif op[0] == "iter":
            out.append(freeze_tags(x))
        elif op[0] == "noclass_len":
            out.append(len(x.noclass))
        elif op[0] == "subclass_count":
            out.append(len(x.subclasses))
        elif op[0] == "write":
            from ._tags import write_all
            out.append(write_all(list(x)))
    return [out, freeze_struct(x)]


def test_loader_api_matches_python(tmp_path):
    check(
        CASES,
        {
            "strtag": lambda c, v: strtag((c, v)),
            "internal_compile": py_internal,
            "ascii_load": py_ascii,
            "external_compile": py_external,
            "binary_tag": py_binary_tag,
            "binary_data_to_tags": py_binary_data,
            "is_embedded_object_marker": lambda t: is_embedded_object_marker(thaw(t)),
            "xtags_ops": py_xtags,
        },
        tmp_path,
    )
