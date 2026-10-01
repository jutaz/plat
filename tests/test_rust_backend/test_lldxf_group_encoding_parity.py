# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: group_tags (041) and DXF unicode / MIF decoding (056) against Rust.

Ports tests/test_00_dxf_low_level_structs/test_041_group_tags.py and
test_056_special_string_decoding.py; every upstream assertion is a case
here (group counts/lengths are visible in the full group dump). Python is
the oracle.

The MIF sweep decodes every two-byte value of code pages 1-5 and so pins
the Python codec tables (encoding_rs differs from cp932/cp950/cp936 in
places; Rust carries a generated override table, mif_overrides.txt).

Not ported: lone-surrogate escapes (``\\U+D800``..``\\U+DFFF``) decode to a
Python str that JSON/Rust strings cannot carry.
"""

from __future__ import annotations

import ezdxf
import pytest
from ezdxf.lldxf.encoding import decode_mif_to_unicode, has_mif_encoding
from ezdxf.lldxf.tags import group_tags, internal_tag_compiler

from ._bridge import assert_parity
from .test_lldxf_group_encoding_text import TESTTAGS

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


for _text, _split in [
    (TESTTAGS, 0),
    (TESTTAGS, 2),
    (TESTTAGS, 70),
    (TESTTAGS, 40),
    (TESTTAGS, 999),
    ("", 0),
    ("  1\nabc\n  0\nA\n  1\nb\n", 0),
    ("  0\nA\n  0\nB\n", 0),
    ("  0\nA\n", 0),
    (" 10\n1.0\n 20\n2.0\n  0\nA\n 10\n1\n 20\n2\n 30\n3\n", 0),
    (" 10\n1.0\n 20\n2.0\n  0\nA\n", 10),
    (" 10\n1.0\n 20\n2.0\n  0\nA\n", 20),
    ("  0\nA\n310\nABCD\n  0\nB\n", 0),
    ("  0\nA\nxx\nB\n", 0),
    ("  0\nA\n 70\n", 0),
    ("  0\nA\n 70\n1\n  0\n", 0),
]:
    case("group_tags", _text, _split)

for _s in [
    r"\U+039B", r"\\U+039B", r"\U+039b", r"\\U+039b", r"\U+039", r"\U+",
    "ABC", "", r"U+039B", r"\U+039G", r"x\U+0041y", "\u039b\\U+0041",
]:
    case("has_dxf_unicode", _s)

for _s in [
    "", "\n\r\t", "abc",
    r"abc\U+039B\U+0391\U+0393\U+0395\U+03A1xyz",
    r"abc\U+039b\U+0391\U+0393\U+0395\U+03a1xyz",
    r"abc\U+039B\\U+0391\\U+0393\\U+0395\\U+03A1xyz",
    r"abc\U+039B0\U+03911\U+03932\U+03953\U+03A1xyz",
    r"\U+0000", r"\U+00e9\U+00E9", r"\\\U+0041", r"\U+039", r"\U+039BB",
    "ünï\\U+20AC€", "\\U+1F60", r"\U+D7FF\U+E000",
]:
    case("decode_dxf_unicode", _s)

for _s in [
    r"\M+5D7DF\M+5CFDF\M+5BCDC", r"\M+5d7df\M+5cfdf\M+5bccd",
    r"M+5BCDC", r"\M+5BCD", "", "abc", r"\M+6D7DF", r"\M+0D7DF",
    r"\M+5D7DF\M+5CFDFM+5BCDC", "ä\\M+1829F", r"\M+5D7DG",
]:
    case("has_mif_encoding", _s)

for _s in [
    "abc", r"\M+5D7DF\M+5CFDF\M+5BCDC", r"*\M+5D7DF*",
    r"\M+5D7DF\M+5CFDFM+5BCDC", r"\M+5d7df\M+5cfdf\M+5bcDC",
    r"*\M+5D7df*", r"\M+5D7DF\M+5cFDfM+5BCdC", "", "\n\r\t",
    r"\M+1829F\M+2A440\M+3B0A1\M+4B0A1\M+5B0A1",
    r"\M+1FFFF\M+5FFFF\M+10041", r"\M+10080\M+500A0\M+50080", r"\M+5D7D",
    "x\\M+5D7DFy\\M+9D7DF",
]:
    case("decode_mif_to_unicode", _s)

for _page in range(1, 6):
    case("mif_sweep", _page, 2)


def python_expected(c: dict):
    fn, args = c["fn"], c["args"]
    try:
        if fn == "group_tags":
            groups = group_tags(internal_tag_compiler(args[0]), args[1])
            return [_flat(g) for g in groups]
        if fn == "has_dxf_unicode":
            return ezdxf.has_dxf_unicode(args[0])
        if fn == "decode_dxf_unicode":
            return ezdxf.decode_dxf_unicode(args[0])
        if fn == "has_mif_encoding":
            return has_mif_encoding(args[0])
        if fn == "decode_mif_to_unicode":
            return decode_mif_to_unicode(args[0])
        if fn == "mif_sweep":
            out = []
            for n in range(0x10000):
                src = f"\\M+{args[0]}{n:04X}"
                res = decode_mif_to_unicode(src)
                if res != src:
                    out.append([f"{n:04X}", res])
            return out
    except (ValueError, TypeError, IndexError, OverflowError) as e:
        return {"error": type(e).__name__}
    raise AssertionError(fn)


def _flat(group) -> list:
    out = []
    for tag in group:
        if hasattr(tag, "dxftags"):
            out.extend([t.code, t.value] for t in tag.dxftags())
        elif tag.code in (310, 1004) and isinstance(tag.value, bytes):
            out.append([tag.code, tag.tostring()])
        else:
            out.append([tag.code, tag.value])
    return out


def test_upstream_041_group_counts():
    groups = list(group_tags(internal_tag_compiler(TESTTAGS)))
    assert len(groups) == 36
    assert groups[0][0].value == "SECTION" and len(groups[0]) == 2
    assert groups[1][0].value == "TABLE" and len(groups[1]) == 3
    assert groups[-1][0].value == "ENDTAB" and len(groups[-1]) == 1


def test_lldxf_group_encoding_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-lldxf", "lldxf_runner")
