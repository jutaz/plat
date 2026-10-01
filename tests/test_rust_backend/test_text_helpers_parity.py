# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: document-free text helpers against Rust.

Covers the pure surface of `ezdxf.tools.text`: plain-text
extractors (`plain_text`, `fast_plain_mtext`, `plain_mtext`),
`split_mtext_string`, `escape_dxf_line_endings`,
non-printable helpers, `rstrip0`, `has_inline_formatting_codes`,
text-angle helpers, `scale_mtext_inline_commands` (needs `:g`
precision 3), `valid_text_height` and `leading`. Entity-bound
helpers (`unified_alignment`, `is_text_vertical_stacked`,
`estimate_mtext_extents`, `TextLine`) stay queued behind the
document API. Python is the oracle, exceptions by name.
"""

from __future__ import annotations

from ezdxf.tools import text as t

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


TEXTS = [
    "plain",
    "word\\Pword",
    "a\\H2;big\\H1x;small",
    "50%% off",
    "100% sure",
    "%%cdegrees",
    "a^b^Ic^Jd",
    "\\S1/2; and \\S3#4;",
    "{\\H2;grouped}",
    "\\C1;red\\C7;white",
    "trailing\\",
    "\\",
    "",
    "tab\\there",
    "\\fArial|b0|i0;styled",
    "line1\\Pline2\\Pline3",
]
for s in TEXTS:
    case("texthelp", "plain_text", s)
    case("texthelp", "fast_plain", s, False)
    case("texthelp", "fast_plain", s, True)
    case("texthelp", "plain_mtext", s, False, 4)
    case("texthelp", "plain_mtext", s, True, 4)
    case("texthelp", "plain_mtext", s, False, 8)
    case("texthelp", "has_inline", s)
case("texthelp", "split_chunks", "abcdefghijklmnopqrstuvwxyz", 250)
case("texthelp", "split_chunks", "abcdefghijklmnopqrstuvwxyz", 10)
case("texthelp", "split_chunks", "abcdefghi^jkl", 10)
case("texthelp", "split_chunks", "", 10)
case("texthelp", "split_chunks", "abc", 0)
for s in ("a\nb", "a\r\nb", "a\rb", "plain"):
    case("texthelp", "escape_endings", s)
for args in (["hello"], ["h\x00llo", "▯"], ["a\tb", "?"], ["\x7f", "!"]):
    case("texthelp", "replace_nonprint", *args)
for ch in ("a", "\x00", "\t", "\n", " ", "\x1f", "é"):
    case("texthelp", "is_nonprint", ch)
for v in ([1], [2.5], ["2.5"], [0.30000000000000004], ["abc"], [10], [1e16]):
    case("texthelp", "rstrip0", v[0])
for a in (0, 90, 100, 180, 270, 359, -90, 720.5):
    case("texthelp", "upside", a, 3.0)
    case("texthelp", "upright", a, 3.0)
    case("texthelp", "upside", a, 10.0)
for s in ("word \\H100; word", "\\H100.000", "no commands", "\\H100",
          "word \\H2x; word", "\\Habc;word", "\\H;word"):
    case("texthelp", "scale_cmds", s, 2.0)
case("texthelp", "scale_cmds", "word \\H100; word", 0.5)
case("texthelp", "scale_cmds", "word \\H100; word", -2.0)
for h in (2.5, 0.0, 1e-10, 5):
    case("texthelp", "valid_height", h, 2.5)
for args in ([2.5, 1.0], [2.5, 2.0], [0.0, 1.0]):
    case("texthelp", "leading", *args)


def python_expected(c: dict):
    a = c["args"]
    op = a[0]
    try:
        if op == "plain_text":
            return t.plain_text(a[1])
        if op == "fast_plain":
            return t.fast_plain_mtext(a[1], split=a[2])
        if op == "plain_mtext":
            return t.plain_mtext(a[1], split=a[2], tabsize=a[3])
        if op == "split_chunks":
            return t.split_mtext_string(a[1], a[2])
        if op == "escape_endings":
            return t.escape_dxf_line_endings(a[1])
        if op == "replace_nonprint":
            return t.replace_non_printable_characters(*a[1:])
        if op == "is_nonprint":
            return t.is_non_printable_char(a[1])
        if op == "rstrip0":
            return t.rstrip0(a[1])
        if op == "has_inline":
            return t.has_inline_formatting_codes(a[1])
        if op == "upside":
            return t.is_upside_down_text_angle(a[1], a[2])
        if op == "upright":
            return t.upright_text_angle(a[1], a[2])
        if op == "scale_cmds":
            return t.scale_mtext_inline_commands(a[1], a[2])
        if op == "valid_height":
            return t.valid_text_height(a[1], a[2])
        if op == "leading":
            return t.leading(a[1], a[2])
    except (ValueError, TypeError, IndexError, KeyError) as e:
        return {"error": type(e).__name__}
    raise AssertionError(a)


def test_text_helpers_match_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-tools", "tools_runner")
