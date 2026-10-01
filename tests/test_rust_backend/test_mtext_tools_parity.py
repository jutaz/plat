# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: MTEXT editing/parsing against Rust (mirrors 519/520/521).

`editor` (method op-scripts incl. int/float number kinds, rgb swap,
stack dividers, paragraph `:g` formatting, bullet lists),
`parse` (full token streams with per-token context snapshots and the
final context, stacking machine, `%%` quirks, groups, property
commands incl. `yield_property_commands`) and `caret` (caret
decoding). Token data crosses as str/[upr,lwr,typ]/cmd/null;
contexts as full structs. Custom initial parser contexts are out of
scope (upstream never passes one). Python is the oracle, exceptions
by name.
"""

from __future__ import annotations

from ezdxf.enums import MTextParagraphAlignment
from ezdxf.tools.text import (
    MTextContext,
    MTextEditor,
    MTextParser,
    ParagraphProperties,
    caret_decode,
)

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def E(*ops):
    return ["editor", ""] + list(ops)


case("mtext", *E(["append", "TEXT"]))
case("mtext", *E(["stack", "1", "2", "^"]))
case("mtext", *E(["stack", "1", "2", "/"]))
case("mtext", *E(["stack", "1", "2", "#"]))
case("mtext", *E(["stack", "1", "2", "x"]))
case("mtext", *E(["color", "red"]))
case("mtext", *E(["color", "RED"]))
case("mtext", *E(["color", "chartreuse"]))
case("mtext", *E(["aci", 0]))
case("mtext", *E(["aci", 256]))
case("mtext", *E(["aci", 257]))
case("mtext", *E(["aci", -1]))
case("mtext", *E(["rgb", [255, 0, 0]]))
case("mtext", *E(["rgb", [0, 255, 0]]))
case("mtext", *E(["rgb", [0, 0, 255]]))
case("mtext", *E(["rgb", [300, -5, 18]]))
case("mtext", *E(["font", "Arial", False, False]))
case("mtext", *E(["font", "Arial", True, True]))
case("mtext", *E(["height", 2]))
case("mtext", *E(["height", 2.0]))
case("mtext", *E(["height", 1.6666]))
case("mtext", *E(["scale_height", 2]))
case("mtext", *E(["scale_height", 1.6666]))
case("mtext", *E(["width_factor", 0.5]))
case("mtext", *E(["char_tracking_factor", 1.25]))
case("mtext", *E(["oblique", 15]))
case("mtext", *E(["oblique", 15.9]))
case("mtext", *E(["group", "g"]))
case("mtext", *E(["underline", "u"]))
case("mtext", *E(["overline", "o"]))
case("mtext", *E(["strike", "s"]))
case("mtext", *E(["paragraph", [2, 0, 0, 0, [["i", 1]]]]))
case("mtext", *E(["paragraph", [2.5, 0, 0, 3, []]]))
case("mtext", *E(["paragraph", [0, 0, 0, 4, [["i", 1], ["i", 2], ["i", 3]]]]))
case("mtext", *E(["paragraph", [0, 0, 0, 0, [["s", "c2"], ["s", "r3.7"], ["f", 2.5]]]]))
case("mtext", *E(["paragraph", [0.30000000000000004, 1e16, 0.00001, 1, []]]))
case("mtext", *E(["bullet_list", 4, ["-", "+"], ["first", "second"]]))
case("mtext", *E(["bullet_list", 2.5, ["1.", "2."], ["a", "b"]]))
case("mtext", "editor", "some text",
     ["color", "red"], ["stack", "1", "2", "^"], ["append", "end."])
case("mtext", "editor", "", ["append", "x"], ["clear"], ["append", "y"])
case("mtext", "editor", 7, ["append", "x"])

PARSER_INPUTS = [
    "word1 word2 word3",
    "   ",
    "word\\~word",
    "word \\~ word",
    "word^Iword",
    "word^Jword",
    "word^Mword",
    "\\\\\\{\\} \\\\\\{\\}",
    "\\:\\;",
    "\\P",
    "word\\Pword",
    "\\N",
    "{word{word}}",
    "{{{}",
    "1\\X2",
    "%%c%%d%%p%%C%%D%%P",
    "%%a%%uTEXT%%u%%z",
    "%_%%_%%%_%%%%",
    "\\S1/2;",
    "\\S1#2;",
    "\\S1^ 2;",
    "\\S1/2",
    "\\S1/2/3;",
    "\\S1#2/3;",
    "\\S1^ 2^ 3;",
    "\\S123;",
    "\\S1/2;word",
    "\\S1/2;;",
    "\\S1\\/2;",
    "\\S1\\#2;",
    "\\S1\\^ 2;",
    "\\S1\\;2;",
    "\\S1\\\\1/\\\\2;",
    "\\S\\N^ \\P;",
    "word\\p______;word",
    "word\\f______;word",
    "\\Lword",
    "\\Lword\\l \\Lword\\l \\Lword\\l",
    "\\Lword word",
    "\\Lword\\lword",
    "\\Oword\\o",
    "\\Kword word\\k",
    "\\Lword word\\l \\Lword word\\l word",
    "word{\\Lword}word",
    "\\A0;word",
    "\\A10",
    "\\A2word",
    "\\A3word",
    "\\fArial Narrow;word",
    "\\fArial Narrow|b1;word",
    "\\fArial Narrow|i1;word",
    "\\fArial Narrow|i1|b1;word",
    "\\FArial Narrow;word",
    "\\fArial;word\\f;word",
    "\\fArial;word\\f|b1|i1;word",
    "\\H3word",
    "\\H3;word",
    "\\H-3word",
    "\\H0.3e1word",
    "\\H.3e1word",
    "\\H3xword",
    "\\H-3xword",
    "\\H30e-1x;word",
    "\\W2word",
    "\\T1.5word",
    "\\Q15word",
    "\\C1word",
    "\\C257word",
    "\\c255word",
    "\\C1;word",
    "\\q1;word",
    "\\Yword",
    "",
    "\\",
    "word\\",
    "a\\",
    "{unclosed",
    "unclosed}",
    "\\p",
    "\\f",
    "\\H",
    "\\H;",
    "\\Hx;",
    "\\C;",
    "\\c;",
    "\\pxi2,l4,t1,c2,r3.7;word",
    "\\pxi-3,l4,t4;word",
    "\\A1;\\H2;\\C3;styled",
    "tab\\there",
    "a{b}c{d}e",
    "\\S a/b;",
    "100% sure",
    "50%% off",
    "\\S\\",
    "\\S1\\",
    "\\Sa\\b\\",
]
for content in PARSER_INPUTS:
    case("mtext", "parse", content, False)
for content in ("word\\H150;word", "word\\H150word", "\\Lword\\l",
                "\\pxt4,c5,r6,7.5;word", "word\\Yword", "\\A1;word"):
    case("mtext", "parse", content, True)

for text in ("plain", "a^Ib^Jc^Md", "^A^a^?^@", "trailing^", "^", "100%^ sure",
             "a^b\nc", "\\S1^ 2;"):
    case("mtext", "caret", text)


def _ctx(c: MTextContext):
    para = c.paragraph
    tabs = []
    for v in para.tab_stops:
        tabs.append(["f", v] if isinstance(v, float) else ["s", v] if isinstance(v, str) else ["i", v])
    return [c._stroke, c.continue_stroke, c.aci,
            list(c.rgb) if c.rgb is not None else None, int(c.align),
            [c.font_face.filename, c.font_face.family, c.font_face.style,
             c.font_face.weight, c.font_face.width],
            c.cap_height, c.width_factor, c.char_tracking_factor, c.oblique,
            [para.indent, para.left, para.right, int(para.align), tabs]]


def _tok(t):
    d = t.data
    if isinstance(d, tuple):
        d = list(d)
    return [int(t.type), _ctx(t.ctx), d]


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "mtext":
            if a[0] == "editor":
                return _editor(a[1], a[2:])
            if a[0] == "parse":
                mp = MTextParser(a[1], yield_property_commands=a[2])
                toks = list(mp)
                return [[_tok(t) for t in toks], _ctx(mp.ctx)]
            if a[0] == "caret":
                return caret_decode(a[1])
    except (ValueError, TypeError, IndexError, KeyError, AssertionError) as e:
        return {"error": type(e).__name__}
    raise AssertionError((fn, a))


def _editor(init, ops):
    m = MTextEditor(init)
    for op in ops:
        name = op[0]
        if name == "append":
            m.append(op[1])
        elif name == "stack":
            m.stack(op[1], op[2], op[3])
        elif name == "color":
            m.color(op[1])
        elif name == "aci":
            m.aci(op[1])
        elif name == "rgb":
            m.rgb(tuple(op[1]))
        elif name == "font":
            m.font(op[1], op[2], op[3])
        elif name == "height":
            m.height(op[1])
        elif name == "scale_height":
            m.scale_height(op[1])
        elif name == "width_factor":
            m.width_factor(op[1])
        elif name == "char_tracking_factor":
            m.char_tracking_factor(op[1])
        elif name == "oblique":
            m.oblique(op[1])
        elif name == "group":
            m.group(op[1])
        elif name == "underline":
            m.underline(op[1])
        elif name == "overline":
            m.overline(op[1])
        elif name == "strike":
            m.strike_through(op[1])
        elif name == "paragraph":
            props = op[1]
            indent, left, right, align, tabs = props
            conv = []
            for kind, v in tabs:
                conv.append(float(v) if kind == "f" else v if kind == "s" else int(v))
            m.paragraph(ParagraphProperties(indent, left, right,
                                            MTextParagraphAlignment(align), tuple(conv)))
        elif name == "bullet_list":
            m.bullet_list(op[1], op[2], op[3])
        elif name == "clear":
            m.clear()
        else:
            raise AssertionError(op)
    return str(m)


def test_mtext_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-tools", "tools_runner")
