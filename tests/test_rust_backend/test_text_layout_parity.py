# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: tools.text_layout (and tools.text.estimate_mtext_content_extents) against Rust.

Mirrors test_517_text_layout. Stateful boxes cross as op-scripts: the oracle
replays the script on live objects and records one result per op; an op that
raises records {"error": <name>} and the script continues. All renderers
append to one shared log, readable with the ``log`` op.

Ops: ``new``, ``str2cells``, ``call``, ``fn``, ``set``, ``log``, ``iter``,
``lines2str``, ``line_boxes``. Argument encodings: ``{"ref": name}``,
``{"rect": name}`` (Rect renderer), ``{"stroke": name}`` (StrokeRender),
``{"tab": [pos, kind]}`` (TabStop).
"""

from __future__ import annotations

import itertools
from itertools import permutations

import ezdxf.tools.text_layout as tl

from ._bridge import assert_parity
from ._lldxf import make_expected, new_cases

CASES, case = new_cases()


class Rect(tl.ContentRenderer):
    def __init__(self, name, log):
        self.name = name
        self.log = log

    def render(self, left, bottom, right, top, m=None):
        self.log.append(f"{self.name}({left:.1f}, {bottom:.1f}, {right:.1f}, {top:.1f})")

    def line(self, x1, y1, x2, y2, m=None):
        self.log.append(f"LINE({x1:.1f}, {y1:.1f})TO({x2:.1f}, {y2:.1f})")


class StrokeRender(Rect):
    def line(self, x1, y1, x2, y2, m=None):
        length = x2 - x1
        if y1 < -1:
            location = "UNDERLINE"
        elif y1 > 0:
            location = "OVERLINE"
        else:
            location = "STRIKE_THROUGH"
        self.log.append(f"{self.name}({location}, {length:.1f})")


CELL2STR = {
    tl.Text: "t",
    tl.Fraction: "f",
    tl.Space: " ",
    tl.NonBreakingSpace: "~",
    tl.Tabulator: "#",
}

CLASSES = {
    c.__name__: c
    for c in (
        tl.Text, tl.Fraction, tl.Space, tl.NonBreakingSpace, tl.Tabulator,
        tl.RigidConnection, tl.LeftLine, tl.JustifiedLine, tl.CenterLine,
        tl.RightLine, tl.Paragraph, tl.Column, tl.Layout, tl.EmptyParagraph,
    )
}


def _describe(box):
    if isinstance(box, tl.RigidConnection):
        return ["RigidConnection", [_describe(c) for c in box]]
    return type(box).__name__


def _out(v):
    if isinstance(v, tl.Box):
        return _describe(v)
    if hasattr(v, "extmin") and hasattr(v, "extmax"):
        return [[v.extmin.x, v.extmin.y], [v.extmax.x, v.extmax.y]]
    if isinstance(v, (list, tuple, itertools.islice)) or hasattr(v, "__next__"):
        return [_out(i) for i in v]
    return v


def _resolve(v, env, log):
    if isinstance(v, dict):
        if "ref" in v:
            return env[v["ref"]]
        if "rect" in v:
            return Rect(v["rect"], log)
        if "stroke" in v:
            return StrokeRender(v["stroke"], log)
        pos, kind = v["tab"]
        return tl.TabStop(pos, tl.TabStopType(kind))
    if isinstance(v, list):
        return [_resolve(i, env, log) for i in v]
    return v


def _str2cells(s, content, space, tab, log):
    out = []
    for c in s.lower():
        if c == "t":
            out.append(tl.Text(width=content, height=1, renderer=Rect("Text", log)))
        elif c == "f":
            cell = tl.Text(content / 2, 1)
            out.append(
                tl.Fraction(cell, cell, tl.Stacking.SLANTED, renderer=Rect("Fraction", log))
            )
        elif c == " ":
            out.append(tl.Space(width=space))
        elif c == "~":
            out.append(tl.NonBreakingSpace(width=space))
        elif c == "#":
            out.append(tl.Tabulator(width=tab))
        else:
            raise ValueError(c)
    return out


def _register(env, out, res):
    if out is None:
        return
    if isinstance(res, tl.Box):
        env[out] = res
    elif isinstance(res, list) and all(isinstance(r, tl.Box) for r in res):
        for i, r in enumerate(res):
            env[f"{out}{i}"] = r


def _one(op, env, log):
    kind = op[0]
    if kind == "new":
        args = [_resolve(a, env, log) for a in op[3:]]
        env[op[1]] = CLASSES[op[2]](*args)
        return None
    if kind == "str2cells":
        content, space, tab = (list(op[3:]) + [None] * 3)[:3]
        cells = _str2cells(
            op[2],
            3 if content is None else content,
            0.5 if space is None else space,
            0 if tab is None else tab,
            log,
        )
        for i, c in enumerate(cells):
            env[f"{op[1]}{i}"] = c
        return len(cells)
    if kind == "call":
        obj = env[op[2]]
        args = [_resolve(a, env, log) for a in op[4:]]
        attr = getattr(obj, op[3])
        res = attr(*args) if callable(attr) else attr
        if hasattr(res, "__next__") or isinstance(res, itertools.islice):
            res = list(res)
        _register(env, op[1], res)
        return _out(res)
    if kind == "fn":
        args = [_resolve(a, env, log) for a in op[3:]]
        res = getattr(tl, op[2])(*args)
        if hasattr(res, "__next__") or isinstance(res, itertools.islice):
            res = list(res)
        _register(env, op[1], res)
        return _out(res)
    if kind == "set":
        setattr(env[op[1]], op[2], _resolve(op[3], env, log))
        return None
    if kind == "log":
        return list(log)
    if kind == "iter":
        return [_out(c) for c in env[op[1]]]
    if kind == "lines2str":
        return ["".join(CELL2STR[type(c)] for c in line) for line in env[op[1]]]
    if kind == "line_boxes":
        out = []
        for line in env[op[1]]:
            x, y = line.final_location()
            out.append([x, y, line.total_width, line.total_height])
        return out
    raise AssertionError(kind)


def layout_script(ops):
    env: dict = {}
    log: list = []
    out = []
    for op in ops:
        try:
            out.append(_out(_one(op, env, log)))
        except Exception as e:
            out.append({"error": type(e).__name__})
    return out


def estimate(content, cap_height, width_factor, column_width, line_spacing, safety):
    from ezdxf.fonts import fonts
    from ezdxf.tools import text as text_tools

    text_tools.set_estimation_safety_factor(safety)
    try:
        return list(
            text_tools.estimate_mtext_content_extents(
                content,
                fonts.MonospaceFont(cap_height, width_factor),
                column_width,
                line_spacing,
            )
        )
    finally:
        text_tools.reset_estimation_safety_factor()


TABLE = {"layout_script": layout_script, "estimate_mtext_extents": estimate}

# test_523 test_estimate_mtext_extents plus wrapping/whitespace/format-code variants
for _args in [
    ("XXXXXXXXXXXX\\PYYYY\\PZ", 2.0, 1.0, 8.0, 1.0, 1.0),
    ("XXXXXXXXXXXX\\PYYYY\\PZ", 2.0, 1.0, 0.0, 1.0, 1.01),
    ("a\\P\\Pb", 2.5, 0.8, 0.0, 1.5, 1.01),
    ("   ", 1.0, 1.0, 0.0, 1.0, 1.01),
    ("", 1.0, 1.0, 5.0, 1.0, 1.01),
    ("{\\C1;red} text \\Lunder\\l", 3.0, 1.2, 10.0, 2.0, 1.01),
    ("line one is long\\Pshort", 2.0, 1.0, 7.0, 1.0, 1.01),
]:
    case("estimate_mtext_extents", *_args)


# ----------------------------------------------------------------- builders
def ref(n):
    return {"ref": n}


def rect(n):
    return {"rect": n}


def refs(prefix, count):
    return [ref(f"{prefix}{i}") for i in range(count)]


def tab(pos, kind=0):
    return {"tab": [pos, kind]}


def new(name, cls, *a):
    return ["new", name, cls, *a]


def call(out, name, method, *a):
    return ["call", out, name, method, *a]


def script(*ops):
    case("layout_script", list(ops))


def fn(out, name, *a):
    return ["fn", out, name, *a]


LOG = ["log"]

# ------------------------------------------------- resolve_margins / insert
for m in (None, [], [1], [1, 2], [1, 2, 3], [1, 2, 3, 4], [1, 2, 3, 4, 5], [0.5, -2]):
    script(fn(None, "resolve_margins", m))
for align in (0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 2.5, -1):
    script(fn(None, "insert_location", align, 4, 6))
    script(fn(None, "insert_location", align, 0, 0))
script(fn(None, "lorem_ipsum", 0), fn(None, "lorem_ipsum", 3), fn(None, "lorem_ipsum", 120))
script(fn(None, "leading", 1, 1), fn(None, "leading", 2.5, 0.8), fn(None, "leading", 0, 3))

# ------------------------------------------------------------ TopLevelLayout
LAYOUT1 = new("l", "Layout", 10, None, [1, 1], rect("Layout1"))
script(LAYOUT1, call(None, "l", "place", 0, 0, 1), call(None, "l", "render"), LOG)
script(LAYOUT1, call(None, "l", "place", 0, 0, 5), call(None, "l", "render"), LOG)
script(LAYOUT1, call(None, "l", "place"), call(None, "l", "render"), LOG)
for al in (2, 3, 4, 6, 7, 8, 9, 0, 11):
    script(LAYOUT1, call(None, "l", "place", 3, -2, al), call(None, "l", "render"), LOG,
           call(None, "l", "bbox"), call(None, "l", "final_location"))
script(
    LAYOUT1,
    call(None, "l", "content_width"),
    call("c", "l", "append_column", None, 17, 0, None, rect("Col1")),
    call(None, "l", "total_width"),
    call(None, "l", "total_height"),
    call(None, "l", "place", 0, 0, 7),
    call(None, "l", "render"),
    LOG,
)
script(
    LAYOUT1,
    call(None, "l", "append_column", 5, 10, 2, [1], rect("Col1")),
    call(None, "l", "append_column", 7, 20, 0, [1], rect("Col2")),
    call(None, "l", "content_width"),
    call(None, "l", "content_height"),
    call(None, "l", "total_width"),
    call(None, "l", "total_height"),
    call(None, "l", "place", 0, 0, 1),
    call(None, "l", "render"),
    LOG,
    call(None, "l", "__len__"),
    ["iter", "l"],
)
script(
    LAYOUT1,
    call(None, "l", "bbox"),
    call(None, "l", "append_column", 10, 10),
    call(None, "l", "bbox"),
    call(None, "l", "is_placed"),
    call(None, "l", "place", 0, 0, 5),
    call(None, "l", "bbox"),
    call(None, "l", "is_placed"),
    call(None, "l", "final_location"),
)
script(
    LAYOUT1,
    call(None, "l", "append_column", None, 10),
    call(None, "l", "append_column", 0, 10),
    call(None, "l", "append_column", 4, 10),
    call(None, "l", "__len__"),
    call(None, "l", "content_width"),
)
script(
    LAYOUT1,
    call(None, "l", "append_column", None, 10),
    call(None, "l", "append_column", None, 10),
    call(None, "l", "__len__"),
    call(None, "l", "current_column_index"),
    call(None, "l", "next_column"),
    call(None, "l", "current_column_index"),
    call(None, "l", "next_column"),
    call(None, "l", "current_column_index"),
    call(None, "l", "__len__"),
)
script(
    LAYOUT1,
    call(None, "l", "append_column", None, 10),
    call(None, "l", "__len__"),
    call(None, "l", "current_column_index"),
    call(None, "l", "next_column"),
    call(None, "l", "current_column_index"),
    call(None, "l", "__len__"),
)
script(
    LAYOUT1,
    call(None, "l", "next_column"),
    call(None, "l", "__len__"),
    call(None, "l", "has_flex_height"),
    call(None, "l", "content_height"),
    call(None, "l", "top_margin"),
    call(None, "l", "left_margin"),
)
script(
    new("l", "Layout", 10, 8),
    call(None, "l", "has_flex_height"),
    call(None, "l", "content_height"),
    call(None, "l", "content_width"),
    call(None, "l", "append_column", None, 3, 1, [1, 2, 3, 4]),
    call(None, "l", "content_height"),
    call(None, "l", "right_margin"),
)
script(new("l", "Layout", 10), call(None, "l", "append_column", None, None), call(None, "l", "total_height"))

# ------------------------------------------------------------------- Column
COLUMN1 = new("c", "Column", 5, 7, 0, [1, 2, 3, 4], rect("C1"))
script(
    COLUMN1,
    call(None, "c", "place", 0, 0),
    call(None, "c", "content_width"),
    call(None, "c", "content_height"),
    call(None, "c", "total_width"),
    call(None, "c", "total_height"),
    call(None, "c", "render"),
    LOG,
    call(None, "c", "is_placed"),
    call(None, "c", "final_location"),
    call(None, "c", "bbox"),
)
script(
    COLUMN1,
    call(None, "c", "is_placed"),
    call(None, "c", "final_location"),
    call(None, "c", "render"),
    call(None, "c", "gutter"),
    call(None, "c", "max_content_height"),
    call(None, "c", "has_free_space"),
    call(None, "c", "used_content_height"),
    call(None, "c", "has_flex_height"),
    call("e", "c", "clone_empty"),
    call(None, "e", "content_height"),
    call(None, "e", "max_content_height"),
    call(None, "e", "total_width"),
    ["iter", "c"],
)
script(
    new("c", "Column", 5, None, 2, [1], rect("C")),
    call(None, "c", "has_flex_height"),
    call(None, "c", "max_content_height"),
    call(None, "c", "has_free_space"),
    call("e", "c", "clone_empty"),
    call(None, "e", "has_flex_height"),
    call(None, "e", "max_content_height"),
    call(None, "e", "gutter"),
    call(None, "e", "top_margin"),
    call(None, "c", "place", 1, -1),
    call(None, "c", "render"),
    LOG,
)
script(new("c", "Column", None, 5), call(None, "c", "content_width"), call(None, "c", "total_width"),
       call(None, "c", "clone_empty"))

# ---------------------------------------------------- paragraph basics
script(
    new("p", "Paragraph", 12, 1, [0.7, 0.5, 0.9]),
    call(None, "p", "line_width", True),
    call(None, "p", "line_width", False),
)
script(
    new("p", "Paragraph", 10, 1, [0, 0, 0], 1, None, None, rect("PAR")),
    call(None, "p", "content_height"),
    call(None, "p", "content_width"),
    call(None, "p", "place", 0, 0),
    call(None, "p", "render"),
    LOG,
    call(None, "p", "distance_to_next_paragraph"),
    call(None, "p", "total_height"),
    call(None, "p", "is_placed"),
)
script(new("p", "Paragraph", 10, 1, [1, 2], 1), call(None, "p", "line_width", True))
script(new("p", "Paragraph", 10, 1, [1, 2, 3, 4]))
script(new("p", "Paragraph", 10, 1, None))
script(new("p", "Paragraph", 10, 9, [0, 0, 0]), ["str2cells", "c", "t t t", 3],
       call(None, "p", "append_content", refs("c", 5)), call(None, "p", "distribute_content"),
       ["lines2str", "p"])
script(new("p", "Paragraph", None, 1), call(None, "p", "content_width"),
       call(None, "p", "set_total_width", 7), call(None, "p", "content_width"),
       call(None, "p", "total_width"))
script(new("p", "Paragraph", None, 1, [0, 0, 0], 1, [0.5, 1]),
       call(None, "p", "set_total_width", 7), call(None, "p", "content_width"),
       call(None, "p", "total_width"), call(None, "p", "left_margin"), call(None, "p", "bottom_margin"))


def para(cells, width=10, align=1, indent=(0, 0, 0), ls=1, tabs=None, height=None,
         content=3, space=0.5, tabw=0, margins=None, extra=(), first_height=True):
    ops = [
        ["str2cells", "c", cells, content, space, tabw],
        new("p", "Paragraph", width, align, list(indent), ls, margins, tabs, rect("PAR")),
        call(None, "p", "append_content", refs("c", len(cells))),
    ]
    if first_height:
        ops.append(call("rest", "p", "distribute_content", height))
    ops += [
        ["lines2str", "p"],
        ["line_boxes", "p"],
        call(None, "p", "content_height"),
        call(None, "p", "total_height"),
        call(None, "p", "place", 0, 0),
        ["line_boxes", "p"],
        call(None, "p", "render"),
        LOG,
        call(None, "p", "distance_to_next_paragraph"),
        call("rl", "rest", "distribute_content", None),
        ["lines2str", "rest"],
        call(None, "rest", "content_width"),
    ]
    return ops + list(extra)


THREE = 1.667 * 2 + 1
for s, kw in [
    ("t t t t t t t t t", {}),
    ("t t t~t t t", {}),
    ("t t t", {"content": 12}),
    ("t~t~t t~t t", {"content": 5}),
    ("ttt", {}),
    ("", {}),
    (" ", {}),
    ("t", {"width": 2}),
    ("t t t t t t t t t", {"height": THREE}),
    ("t t t t t t t t t", {"height": THREE - 0.01}),
    ("t t t~t t t t t t", {"height": 0}),
    ("t t t~t t t t t t", {"height": 1}),
    ("t t t t t t t t t", {"height": -1}),
    ("t t t t t t t t t", {"height": 100}),
    ("t   t t", {}),
    ("t t f t f t", {}),
    ("f f f f", {"content": 4}),
    ("t#t", {"content": 6, "tabs": [tab(4)]}),
    ("t#t", {"content": 6, "width": 6, "tabs": [tab(4)]}),
    ("t#t", {"content": 2, "tabs": [tab(4), tab(8, 1)], "tabw": 0.5}),
    ("t#t#t", {"content": 2, "tabs": [tab(3, 2), tab(8, 1)], "tabw": 0.5}),
    ("t#t", {"content": 2}),
    ("t t#t t#t", {"content": 2, "tabs": [tab(5), tab(6, 1), tab(7, 2)], "indent": (1, 2, 0)}),
]:
    for al in (1, 2, 3, 4):
        script(*para(s, **{"align": al, **kw}))
    script(*para(s, **{"align": 1, "indent": (0.7, 0.5, 0.9), **kw}))
    script(*para(s, **{"align": 4, "indent": (0.7, 0.5, 0.5), "ls": 1.5, **kw}))
    script(*para(s, **{"align": 3, "indent": (0.5, 0.5, 0), "margins": [1, 2], **kw}))

# distribute_content before append / twice / without width
script(
    new("p", "Paragraph", 10, 1, [0, 0, 0], 1, None, None, rect("PAR")),
    call(None, "p", "distribute_content"),
    ["lines2str", "p"],
    call(None, "p", "place", 0, 0),
    call(None, "p", "render"),
    LOG,
)
script(
    new("p", "Paragraph", None, 1),
    ["str2cells", "c", "t t", 3],
    call(None, "p", "append_content", refs("c", 3)),
    call(None, "p", "distribute_content"),
    call(None, "p", "line_width", True),
)
script(
    new("p", "Paragraph", 10),
    ["str2cells", "c", "t t t t t", 3],
    call(None, "p", "append_content", refs("c", 9)),
    call(None, "p", "distribute_content"),
    ["lines2str", "p"],
    call(None, "p", "distribute_content"),
    ["lines2str", "p"],
)
script(
    new("p", "Paragraph", 10),
    ["str2cells", "c", "t t", 3],
    call(None, "p", "append_content", [ref("c0"), ref("nope")]),
    call(None, "p", "append_content", ref("c0")),
    call(None, "p", "append_content", None),
)

# ------------------------------------------------------- vertical alignment


def build_line(align, kind="LeftLine"):
    return [
        new("line", kind, 7),
        new("big0", "Text", 3, 3),
        new("small", "Text", 1, 1, align, 0, rect("CELL")),
        new("big1", "Text", 3, 3),
        call(None, "line", "append", ref("big0")),
        call(None, "line", "append", ref("small")),
        call(None, "line", "append", ref("big1")),
        call(None, "line", "place", 0, 0),
        call(None, "line", "total_width"),
        call(None, "line", "total_height"),
        call(None, "big0", "final_location"),
        call(None, "small", "final_location"),
        call(None, "big1", "final_location"),
        call(None, "small", "render"),
        LOG,
        ["iter", "line"],
    ]


for kind in ("LeftLine", "JustifiedLine", "CenterLine", "RightLine"):
    for a in (0, 1, 2, 3):
        script(*build_line(a, kind))
script(
    new("big0", "Text", 3, 3),
    new("bottom", "Text", 1, 1, 0),
    new("center", "Text", 1, 1, 1),
    new("top", "Text", 1, 1, 2),
    new("big1", "Text", 3, 3),
    new("line", "LeftLine", 9),
    *[call(None, "line", "append", ref(n)) for n in ("big0", "top", "center", "bottom", "big1")],
    call(None, "line", "place", 0, 0),
    call(None, "bottom", "final_location"),
    call(None, "center", "final_location"),
    call(None, "top", "final_location"),
    fn(None, "vertical_cell_shift", ref("bottom"), 3),
    fn(None, "vertical_cell_shift", ref("center"), 3),
    fn(None, "vertical_cell_shift", ref("top"), 3),
    call(None, "top", "valign"),
)
script(new("t", "Text", 1, 1, 3))
script(new("t", "Text", 1, 1, -1))
script(new("t", "Text", 1, 1, 0.5))
script(new("t", "Text", 1, 1, 1, 0, rect("T")), call(None, "t", "render"),
       call(None, "t", "place", 2, 3), call(None, "t", "render"), LOG,
       call(None, "t", "is_visible"), call(None, "t", "bbox"),
       call(None, "t", "set_final_location", 5, 6), call(None, "t", "final_location"),
       call(None, "t", "bbox"))
script(new("t", "Text", 1, 1), call(None, "t", "place", 2, 3), call(None, "t", "render"),
       call(None, "t", "final_location"))
script(new("t", "Text", 1, 1), call(None, "t", "final_location"), call(None, "t", "bbox"))
script(new("t", "Text", 1, 2), call(None, "t", "total_width"), call(None, "t", "total_height"),
       ["set", "t", "valign", 2], call(None, "t", "valign"),
       ["set", "t", "renderer", rect("R")], call(None, "t", "place", 0, 0), call(None, "t", "render"), LOG)

# ---------------------------------------------------------- stroke rendering
for stroke in (0, 1, 2, 4, 3, 5, 6, 7, 8, 9, 12):
    script(
        new("t", "Text", 3, 1, 0, stroke, {"stroke": "STROKE"}),
        call(None, "t", "place", 0, 0),
        fn(None, "render_text_strokes", [ref("t")]),
        LOG,
        call(None, "t", "stroke"),
    )
for stroke in (1, 1 + 8, 2 + 8, 4 + 8, 15):
    for seq in ("w", "w s w", "w s n s w", "w s w s w", "w t w", "w s", "s w", "w w", "w r w"):
        names = {"w": "w", "s": "s", "n": "n", "t": "tb", "r": "r"}
        script(
            new("w", "Text", 3, 1, 0, stroke, {"stroke": "STROKE"}),
            new("s", "Space", 0.5),
            new("n", "NonBreakingSpace", 0.5),
            new("tb", "Tabulator", 0.5),
            new("r", "RigidConnection", [ref("s")]),
            call(None, "w", "place", 0, 0),
            fn(None, "render_text_strokes", [ref(names[c]) for c in seq.split()]),
            LOG,
        )
script(
    new("t", "Text", 3, 1, 0, 1),
    call(None, "t", "place", 0, 0),
    fn(None, "render_text_strokes", [ref("t")]),
)
script(
    new("t", "Text", 3, 1, 0, 1, rect("R")),
    fn(None, "render_text_strokes", [ref("t")]),
)
script(
    new("t", "Text", 3, 1, 0, 1, {"stroke": "S"}),
    call(None, "t", "place", 1, -2),
    call(None, "t", "render_stroke", 0, 0),
    call(None, "t", "render_stroke", 0.5, 2),
    LOG,
)

# ------------------------------------------------------------------ fraction
for stacking in (0, 1, 2):
    for valign in (0, 1, 2):
        script(
            new("a", "Text", 1, 1, 0, 0, rect("A")),
            new("b", "Text", 1, 1, 0, 0, rect("B")),
            new("f", "Fraction", ref("a"), ref("b"), stacking, valign, rect("Fraction")),
            call(None, "f", "total_width"),
            call(None, "f", "total_height"),
            call(None, "f", "place", 0, 2 * 1.2 if stacking != 2 else 2),
            call(None, "f", "render"),
            LOG,
            call(None, "f", "final_location"),
        )
script(
    new("a", "Text", 2, 3, 0, 0, rect("A")),
    new("b", "Text", 1, 1, 0, 0, rect("B")),
    new("f", "Fraction", ref("a"), ref("b"), 1, 0, rect("F")),
    call(None, "f", "place", 4, -5),
    call(None, "f", "render"),
    LOG,
    call(None, "f", "bbox"),
)
script(
    new("a", "Text", 1, 1),
    new("b", "Text", 1, 1),
    new("f", "Fraction", ref("a"), ref("b"), 0, 0, rect("F")),
    call(None, "f", "place", 0, 0),
    call(None, "f", "render"),
    LOG,
)
script(
    new("a", "Text", 1, 1),
    new("b", "Text", 1, 1),
    new("f", "Fraction", ref("a"), ref("b"), 3),
    call(None, "f", "total_height"),
)
script(
    new("a", "Text", 1, 1),
    new("b", "Text", 1, 1),
    new("f", "Fraction", ref("a"), ref("b")),
    call(None, "f", "total_width"),
    call(None, "f", "total_height"),
)

# ------------------------------------------------------------------- str2cells
for s in ("tf ~#", "x", "T F", "", "t\n", "t.t"):
    script(["str2cells", "c", s], ["iter", "c0"])
script(["str2cells", "c", "tf ~#", 2, 0.25, 0.75], *[call(None, f"c{i}", "total_width") for i in range(5)],
       *[call(None, f"c{i}", "total_height") for i in range(5)])
script(["str2cells", "c", "x"], call(None, "c0", "total_width"))

# ---------------------------------------------------------- normalize_cells
NORM_ERR = ["tt", "tf", "ft", "ff", "t~f t", "f f", "t  ft", "tt ", "~tt", "ttt", "t#t"]
NORM_OK = [
    "t~f", "f~f", "f~t", "t~t~", "t~t", "t~~t", "t~~~t", "t~ t", "t ~t", "t~~ t", "t ~~t", "~t",
    "~~t", "t#~t", "t~#t", "t~#~t", "t t", "t  t", "t   t", " t", "  t", "   t", "", " ", "~", "#",
    "t t t~t t", "t~t t t~t~t t", "t t~ ", "t# t", "t #t", "t ~# t", "t f~f t", "t~t~t t~t t",
]
for content in NORM_ERR + NORM_OK:
    script(["str2cells", "c", content], fn("n", "normalize_cells", refs("c", len(content))))
for glue in permutations([" ", "~", " ", "#"]):
    content = "t" + "".join(glue)
    script(["str2cells", "c", content], fn("n", "normalize_cells", refs("c", len(content))))


def norm_count(content):
    cells = tl.normalize_cells(_str2cells(content, 3, 0.5, 0, []))
    return len(cells)


for content in NORM_OK + ["t~t t~t", "t~t~t t~t~t", "t~t t t", "t t", "t~t ~ t~t", "t~f~t"]:
    try:
        n = norm_count(content)
    except tl.LayoutError:
        continue
    script(
        ["str2cells", "c", content],
        fn("n", "normalize_cells", refs("c", len(content))),
        fn("g", "group_non_breakable_cells", refs("n", n)),
        fn(None, "content_width", refs("n", n)),
        fn("gr", "growable_cells", refs("n", n)),
    )
script(fn(None, "group_non_breakable_cells", [ref("zz")]))
script(["str2cells", "c", "t~t t"], fn("g", "group_non_breakable_cells", refs("c", 5)),
       call(None, "g0", "total_width"), call(None, "g0", "total_height"),
       call(None, "g0", "place", 1, -1), call(None, "g0", "render"), LOG,
       call("gg", "g0", "growable_glue"), ["iter", "g0"])
script(["str2cells", "c", "t~t"], new("r", "RigidConnection", refs("c", 3), 1),
       call(None, "r", "total_width"), call(None, "r", "total_height"),
       call(None, "r", "place", 2, -2), call(None, "r", "final_location"),
       call("gg", "r", "growable_glue"), call(None, "r", "valign"))
script(new("r", "RigidConnection"), call(None, "r", "total_width"), call(None, "r", "total_height"),
       call(None, "r", "place", 0, 0), call(None, "r", "render"), call(None, "r", "growable_glue"))
script(new("r", "RigidConnection", None), call(None, "r", "total_width"))
script(new("r", "RigidConnection", 5))

# -------------------------------------------------------------------- Space
script(
    new("s", "Space", 1, 0.1),
    call(None, "s", "resize", 0.5), call(None, "s", "total_width"),
    call(None, "s", "resize", 0), call(None, "s", "total_width"),
    call(None, "s", "can_shrink"), call(None, "s", "can_grow"),
)
script(new("s", "Space", 1), call(None, "s", "resize", 0.5), call(None, "s", "total_width"),
       call(None, "s", "can_shrink"), call(None, "s", "can_grow"),
       call(None, "s", "_width"), call(None, "s", "_min_width"), call(None, "s", "_max_width"))
script(new("s", "Space", 1, None, 2), call(None, "s", "resize", 1.5), call(None, "s", "total_width"),
       call(None, "s", "resize", 3), call(None, "s", "total_width"),
       call(None, "s", "can_grow"), call(None, "s", "_max_width"))
script(new("s", "Space", 1), call(None, "s", "resize", 1.5), call(None, "s", "total_width"),
       call(None, "s", "resize", 30), call(None, "s", "total_width"))
script(new("s", "Space", 1, 0.5, 1.0), call(None, "s", "can_grow"), call(None, "s", "can_shrink"),
       call(None, "s", "resize", 0.7), call(None, "s", "total_width"),
       call(None, "s", "resize", 2), call(None, "s", "total_width"))
script(new("s", "Space", 1), call(None, "s", "total_height"), call(None, "s", "is_visible"),
       call(None, "s", "render"), call(None, "s", "place", 1, 2), call(None, "s", "final_location"))
script(new("s", "NonBreakingSpace", 1, 0.25, 3), call("sp", "s", "to_space"), call(None, "sp", "_min_width"),
       call(None, "sp", "_max_width"), call(None, "sp", "_width"))
script(new("s", "Tabulator", 0.5), call("sp", "s", "to_space"), call(None, "sp", "total_width"))
script(new("s", "Space", 0), call(None, "s", "can_shrink"), call(None, "s", "can_grow"),
       call(None, "s", "resize", 2), call(None, "s", "total_width"))
script(new("s", "Space", 2, 0), call(None, "s", "_min_width"))
script(new("s", "Space", 2, 3), call(None, "s", "can_shrink"), call(None, "s", "resize", 1),
       call(None, "s", "total_width"))
script(new("t", "Text", 1, 1), call(None, "t", "to_space"), call(None, "t", "resize", 1),
       call(None, "t", "can_grow"))

# -------------------------------------------------------------------- lines


def line_with_tabs(kind, width, stops, cells, content, space, tabw=0.0):
    ops = [new("line", kind, width, stops),
           ["str2cells", "c", cells, content, space, tabw]]
    pending = None
    for i, ch in enumerate(cells):
        if pending is not None:
            if ch != " " and ch != "#" and ch != "~":
                ops.append(["set", f"c{i}", "renderer", rect("TAB-TEXT")])
            ops.append(call(None, "line", "append_with_tab", ref(f"c{i}"), ref(f"c{pending}")))
            pending = None
            continue
        if ch == "#":
            pending = i
        else:
            if ch in "tf":
                ops.append(["set", f"c{i}", "renderer", rect("TEXT")])
            ops.append(call(None, "line", "append", ref(f"c{i}")))
    ops += [
        call(None, "line", "place", 0, 0),
        call(None, "line", "render"),
        LOG,
        call(None, "line", "total_width"),
        call(None, "line", "total_height"),
        call(None, "line", "has_content"),
        call(None, "line", "_current_offset"),
        call(None, "line", "_cells"),
        call(None, "line", "has_tab_support"),
    ]
    return ops


for kind in (0, 1, 2):
    stops = [tab(6, kind), tab(12, kind)]
    script(*line_with_tabs("LeftLine", 20, stops, "t#t#t t", 2, 0.5))
    script(*line_with_tabs("JustifiedLine", 20, stops, "t#t#t t", 2, 0.5))
script(*line_with_tabs("LeftLine", 20, None, "t#t", 2, 0.5, 0.5))
script(*line_with_tabs("LeftLine", 20, [], "t#t#t", 2, 0.5, 0.5))
script(*line_with_tabs("LeftLine", 5, [tab(3)], "t#t", 2, 0.5, 0.5))
script(*line_with_tabs("LeftLine", 20, [tab(3, 1), tab(2, 0), tab(9, 2)], "t#t#t#t", 2, 0.5))
script(*line_with_tabs("LeftLine", 20, [tab(1)], "t#t", 2, 0.5))
script(*line_with_tabs("LeftLine", 20, [tab(2)], "t#t", 2, 0.5))
script(*line_with_tabs("LeftLine", 20, [tab(6, 1)], "t#t t", 3, 0.5))
script(*line_with_tabs("LeftLine", 20, [tab(4, 2)], "t#t t", 5, 0.5))
script(*line_with_tabs("LeftLine", 8, [tab(4, 2)], "t#t t", 5, 0.5))
script(*line_with_tabs("LeftLine", 20, [tab(10, 2), tab(12)], "t#f t", 4, 0.5))
script(*line_with_tabs("LeftLine", 20, [tab(6)], "t#t#t", 2, 0.5))
script(*line_with_tabs("LeftLine", 20, [tab(5)], "t~t#t", 2, 0.5))
script(*line_with_tabs("LeftLine", 20, [tab(5)], "t##t", 2, 0.5, 0.25))
script(new("l", "LeftLine", 10, [tab(1, 5)]))
script(new("l", "LeftLine", 10, [tab(1, 1.5)]))

script(
    new("line", "LeftLine", 10),
    call(None, "line", "line_width"),
    call(None, "line", "total_width"),
    call(None, "line", "total_height"),
    call(None, "line", "has_content"),
    new("t1", "Text", 1, 1), new("t2", "Text", 1, 2), new("t3", "Text", 1, 3),
    call(None, "line", "append", ref("t1")), call(None, "line", "total_height"),
    call(None, "line", "append", ref("t2")), call(None, "line", "total_height"),
    call(None, "line", "append", ref("t3")), call(None, "line", "total_height"),
    call(None, "line", "total_width"),
    call(None, "line", "has_content"),
)
for kind in ("LeftLine", "JustifiedLine", "CenterLine", "RightLine"):
    script(
        new("line", kind, 10),
        new("a", "Text", 5, 1), new("b", "Text", 5, 1), new("c", "Text", 5, 1),
        call(None, "line", "append", ref("a")),
        call(None, "line", "append", ref("b")),
        call(None, "line", "append", ref("c")),
        call(None, "line", "total_width"),
        call(None, "line", "_current_offset"),
        call(None, "line", "has_tab_support"),
    )
    script(
        new("line", kind, 10),
        new("a", "Text", 12, 1), new("b", "Text", 1, 1), new("s", "Space", 1),
        call(None, "line", "append", ref("a")),
        call(None, "line", "total_width"),
        call(None, "line", "_current_offset"),
        call(None, "line", "append", ref("b")),
        call(None, "line", "append", ref("s")),
        call(None, "line", "_cells"),
        call(None, "line", "total_width"),
    )
    script(
        new("line", kind, 10),
        new("a", "Text", 5, 1), new("b", "Text", 5, 1),
        call(None, "line", "append", ref("a")),
        call(None, "line", "append", ref("b")),
        call(None, "line", "total_width"),
        call(None, "line", "place", 0, 0),
        call(None, "line", "final_location"),
        call(None, "a", "final_location"),
        call(None, "b", "final_location"),
        call(None, "line", "start_offset"),
    )
    script(
        new("line", kind, 10),
        new("a", "Text", 3, 1), new("s", "Space", 1), new("t", "Tabulator", 2), new("r", "RigidConnection"),
        call(None, "line", "append", ref("a")),
        call(None, "line", "append", ref("t")),
        call(None, "line", "append", ref("s")),
        call(None, "line", "_cells"),
        call(None, "line", "append", ref("r")),
        call(None, "line", "remove_line_breaking_space"),
        call(None, "line", "_cells"),
        call(None, "line", "remove_line_breaking_space"),
        call(None, "line", "_cells"),
        call(None, "line", "total_width"),
    )
    script(
        new("line", kind, 10),
        new("a", "Text", 3, 1), new("s", "Space", 1), new("n", "NonBreakingSpace", 1),
        call(None, "line", "append", ref("a")),
        call(None, "line", "append", ref("n")),
        call(None, "line", "remove_line_breaking_space"),
        call(None, "line", "append", ref("s")),
        call(None, "line", "remove_line_breaking_space"),
        call(None, "line", "_cells"),
    )
    script(
        new("line", kind, 10),
        call(None, "line", "remove_line_breaking_space"),
        call(None, "line", "append", ref("zz")),
        call(None, "line", "append", None),
        call(None, "line", "total_width"),
        call(None, "line", "total_height"),
        call(None, "line", "place", 1, 1),
        call(None, "line", "final_location"),
        call(None, "line", "start_offset"),
    )
    script(
        new("line", kind, 10),
        new("a", "Text", 3, 1), new("b", "Fraction", ref("a"), ref("a"), 2),
        new("s", "Space", 1),
        new("r", "RigidConnection", [ref("a"), ref("s"), ref("a")]),
        call(None, "line", "append", ref("a")),
        call(None, "line", "append", ref("s")),
        call(None, "line", "append", ref("r")),
        call("cs", "line", "cells"),
        call("fl", "line", "flatten"),
        ["iter", "line"],
        call(None, "line", "total_width"),
        call(None, "line", "total_height"),
    )
script(new("line", "LeftLine", 10), new("a", "Text", 3, 1), call(None, "line", "append_with_tab", ref("a"), ref("a")),
       new("t", "Tabulator", 0), call(None, "line", "append_with_tab", ref("a"), ref("t")))
script(new("line", "CenterLine", 10), new("a", "Text", 3, 1), new("t", "Tabulator", 0),
       call(None, "line", "append_with_tab", ref("a"), ref("t")))
script(new("line", "RightLine", 10), new("a", "Text", 3, 1), new("t", "Tabulator", 2),
       call(None, "line", "append", ref("a")), call(None, "line", "append", ref("t")),
       call(None, "line", "_cells"), call(None, "line", "total_width"))

# JustifiedLine distribute
for width, cells, stops in [
    (20, "t t t", None),
    (12, "t t t", None),
    (12, "t t~t t", None),
    (20, "t#t t t", [tab(8)]),
    (20, "t t#t t", [tab(8), tab(12, 1)]),
    (10, "t", None),
    (10, "", None),
    (15, "t  t t", None),
    (15, "f t f", None),
]:
    ops = line_with_tabs("JustifiedLine", width, stops, cells, 2, 1)
    # drop place/render tail, redo it with distribute in between
    head = ops[: len(ops) - 9]
    script(*head, call(None, "line", "distribute"), call(None, "line", "_cells"),
           call(None, "line", "place", 0, 0), call(None, "line", "render"), LOG,
           call(None, "line", "total_width"), ["line_boxes", "line"] if False else call(None, "line", "has_content"))
script(
    new("line", "JustifiedLine", 12), new("a", "Text", 2, 1), new("s", "Space", 1, 0.5, 2),
    new("s2", "Space", 1, 0.5, 1.5), new("b", "Text", 2, 1),
    *[call(None, "line", "append", ref(n)) for n in ("a", "s", "b", "s2", "a")],
    call(None, "line", "distribute"),
    call(None, "line", "_cells"),
    call(None, "s", "total_width"),
    call(None, "s2", "total_width"),
)
script(new("line", "LeftLine", 12), call(None, "line", "distribute"))

# ------------------------------------------------------- misc cell helpers
script(
    ["str2cells", "c", "t t"],
    fn(None, "linear_placing", refs("c", 3), 1, -1),
    call(None, "c0", "final_location"),
    call(None, "c1", "final_location"),
    call(None, "c2", "final_location"),
    fn(None, "render_cells", refs("c", 3)),
    LOG,
)
script(["str2cells", "c", "t t"], fn(None, "render_cells", refs("c", 3)), LOG)
script(["str2cells", "c", "t t"], fn(None, "render_cells", [ref("c0"), ref("c1")]))
script(["str2cells", "c", "t"], fn(None, "linear_placing", [ref("c0")], 1))
script(new("p", "Paragraph", 5), fn(None, "render_cells", [ref("p")]))
script(
    ["str2cells", "c", "tft"],
    fn(None, "content_width", refs("c", 3)),
    fn(None, "content_width", []),
)
script(
    new("a", "Space", 1), new("b", "Space", 1, 0.5, 1), new("c", "Tabulator", 1), new("d", "Text", 1, 1),
    new("e", "NonBreakingSpace", 2),
    fn("g", "growable_cells", [ref(n) for n in "abcde"]),
    fn(None, "content_width", [ref(n) for n in "abcde"]),
)
script(fn("g", "growable_cells", []), fn(None, "growable_cells", None))

# ------------------------------------------------------------- tab stops
for tabs, off, border in [
    ([(4, 0), (8, 0)], -2, 10),
    ([(4, 0), (8, 0)], -4, 10),
    ([(4, 0), (8, 0)], 4, 8),
    ([(4, 1), (8, 2), (0, 0), (-1, 2)], 1, 100),
    ([(4, 1), (8, 2)], 0, 3.5),
    ([], 5, 5),
]:
    script(fn(None, "shift_tab_stops", [tab(p, k) for p, k in tabs], off, border))
script(fn(None, "shift_tab_stops", [tab(1, 4)], 0, 5))
script(fn(None, "shift_tab_stops", None, 0, 5))

# --------------------------------------------------------- EmptyParagraph
for cap, ls in [(2, 1), (1, 1), (0, 1), (1.5, 2), (3, 0.5)]:
    script(
        new("p", "EmptyParagraph", cap, ls),
        call(None, "p", "total_width"),
        call(None, "p", "total_height"),
        call(None, "p", "distance_to_next_paragraph"),
        call(None, "p", "set_total_width", 7),
        call(None, "p", "total_width"),
        call(None, "p", "distribute_content"),
        call(None, "p", "distribute_content", 3),
        call(None, "p", "is_visible"),
        call(None, "p", "render"),
    )
script(new("p", "EmptyParagraph", 2), call(None, "p", "distance_to_next_paragraph"))

# -------------------------------------------------- columns with paragraphs


def make_paras(*contents, width=None, extra_cap=None):
    ops = []
    for i, content in enumerate(contents):
        ops.append(["str2cells", f"s{i}_", content, 3, 0.5, 0])
        ops.append(new(f"p{i}", "Paragraph", width, 1, [0, 0, 0], 1, None, None, rect(f"P{i}")))
        ops.append(call(None, f"p{i}", "append_content", refs(f"s{i}_", len(content))))
    return ops


script(
    *make_paras("t t t t t t t t t", "t t t"),
    new("c", "Column", 10, 6, 0, None, rect("COL")),
    call("rest", "c", "append_paragraphs", [ref("p0"), ref("p1")]),
    call(None, "c", "used_content_height"),
    call(None, "c", "has_free_space"),
    call(None, "c", "content_height"),
    ["iter", "c"],
    call(None, "c", "__len__"),
    call(None, "c", "place", 0, 0),
    call(None, "c", "render"),
    LOG,
    call(None, "rest0", "distribute_content", None),
    ["lines2str", "rest0"],
)
script(
    *make_paras("t t t t t t t t t", "t t t"),
    new("c", "Column", 10, None, 0, [1], rect("COL")),
    call("rest", "c", "append_paragraphs", [ref("p0"), ref("p1")]),
    call(None, "c", "used_content_height"),
    call(None, "c", "has_free_space"),
    call(None, "c", "content_height"),
    ["lines2str", "p0"],
    ["lines2str", "p1"],
    call(None, "c", "place", 2, -2),
    call(None, "c", "render"),
    LOG,
)
script(
    *make_paras("t t t t t t t t t"),
    new("c", "Column", 10, 0.5),
    call("rest", "c", "append_paragraphs", [ref("p0")]),
    call(None, "c", "has_free_space"),
    call(None, "c", "used_content_height"),
    call(None, "rest0", "content_width"),
)
script(
    *make_paras("t t t t t t t t t", "t t"),
    new("c", "Column", 10, 3.5),
    call(None, "c", "append_paragraphs", [ref("p0"), ref("p1")]),
    ["lines2str", "p0"],
    call(None, "c", "append_paragraphs", [ref("p1")]),
)
script(new("c", "Column", 10, 5), call(None, "c", "append_paragraphs", []),
       call(None, "c", "append_paragraphs", [ref("zz")]),
       call(None, "c", "used_content_height"))
script(new("c", "Column", 10, 5), new("t", "Text", 1, 1), call(None, "c", "append_paragraphs", [ref("t")]))
script(
    *make_paras("t t"),
    new("e", "EmptyParagraph", 1),
    new("c", "Column", 10, 6),
    call(None, "c", "append_paragraphs", [ref("e"), ref("p0")]),
    call(None, "c", "used_content_height"),
    call(None, "c", "__len__"),
    ["iter", "c"],
    call(None, "c", "place", 0, 0),
    call(None, "c", "render"),
    LOG,
)
script(
    *make_paras("t t t t t t"),
    new("e", "EmptyParagraph", 1),
    new("c", "Column", 10, None),
    call(None, "c", "append_paragraphs", [ref("p0"), ref("e")]),
    call(None, "c", "used_content_height"),
    call(None, "c", "content_height"),
    call(None, "c", "total_height"),
)

# ------------------------------------------------------- layout flow
LAYOUT20 = new("l", "Layout", 20, None, None, rect("LAY"))
script(
    LAYOUT20,
    call(None, "l", "append_column", 10, 4, 1, None, rect("C1")),
    *make_paras("t t t t t t t t t", "t t t t t"),
    call(None, "l", "append_paragraphs", [ref("p0"), ref("p1")]),
    call(None, "l", "__len__"),
    call(None, "l", "current_column_index"),
    call(None, "l", "content_width"),
    call(None, "l", "content_height"),
    call(None, "l", "total_width"),
    call(None, "l", "total_height"),
    call(None, "l", "place", 0, 0, 5),
    call(None, "l", "render"),
    LOG,
    ["iter", "l"],
)
script(
    LAYOUT20,
    call(None, "l", "append_column", 10, 4, 1, None, rect("C1")),
    call(None, "l", "append_column", 5, 8, 1, [0.5], rect("C2")),
    *make_paras("t t t t t t t t t t t t", "t t t t t"),
    call(None, "l", "append_paragraphs", [ref("p0"), ref("p1")]),
    call(None, "l", "__len__"),
    call(None, "l", "current_column_index"),
    call(None, "l", "place", 1, 1, 9),
    call(None, "l", "render"),
    LOG,
)
script(
    LAYOUT20,
    call(None, "l", "append_paragraphs", [ref("zz")]),
    *make_paras("t t"),
    call(None, "l", "append_paragraphs", [ref("p0")]),
    call(None, "l", "__len__"),
)
script(
    LAYOUT20,
    call(None, "l", "append_column", 10, 0.1),
    *make_paras("t"),
    call(None, "l", "append_paragraphs", [ref("p0")]),
    call(None, "l", "__len__"),
)
script(
    LAYOUT20,
    call(None, "l", "append_column", 10, 20),
    *make_paras("t t t t t t t t t t t t"),
    call(None, "l", "append_paragraphs", []),
    call(None, "l", "append_paragraphs", [ref("p0")]),
    call(None, "l", "__len__"),
    call(None, "l", "current_column_index"),
    call(None, "l", "content_height"),
    call("e", "l", "append_paragraphs", [ref("p0")]),
)
script(
    LAYOUT20,
    call(None, "l", "append_column", 10, 4),
    *make_paras("t t t t t t"),
    new("e", "EmptyParagraph", 1),
    call(None, "l", "append_paragraphs", [ref("e"), ref("p0")]),
    call(None, "l", "__len__"),
)

# ------------------------------------------------- bidi levels (caller-level)
# base RTL paragraph: visual order reverses, emitted render events prove it
script(
    new("p", "Paragraph", 10.0, 1, [0, 0, 0], 1.0, None, None, None, 1),
    ["str2cells", "c", "t t t", 2.0, 1.0],
    ["set", "c0", "bidi_level", 1],
    ["set", "c1", "bidi_level", 1],
    ["set", "c2", "bidi_level", 1],
    ["set", "c3", "bidi_level", 1],
    ["set", "c4", "bidi_level", 1],
    call(None, "p", "append_content", refs("c", 5)),
    call("rem", "p", "distribute_content", None),
    call(None, "p", "place", 0.0, 0.0),
    call(None, "p", "render"),
    LOG,
    ["line_boxes", "p"],
)
# explicit base_bidi_level=0 still accepted (default path) with bidi cell levels
script(
    new("p", "Paragraph", 10.0, 1, [0, 0, 0], 1.0, None, None, None, 0),
    ["str2cells", "c", "t t t", 2.0, 1.0],
    ["set", "c0", "bidi_level", 2],
    ["set", "c1", "bidi_level", 2],
    ["set", "c2", "bidi_level", 1],
    ["set", "c3", "bidi_level", 2],
    ["set", "c4", "bidi_level", 2],
    call(None, "p", "append_content", refs("c", 5)),
    call("rem", "p", "distribute_content", None),
    call(None, "p", "place", 0.0, 0.0),
    call(None, "p", "render"),
    LOG,
    ["line_boxes", "p"],
)
# non-bidi regression through same caller shape
script(
    new("p", "Paragraph", 10.0, 1, [0, 0, 0], 1.0, None, None, None, 0),
    ["str2cells", "c", "t t t", 2.0, 1.0],
    call(None, "p", "append_content", refs("c", 5)),
    call("rem", "p", "distribute_content", None),
    call(None, "p", "place", 0.0, 0.0),
    call(None, "p", "render"),
    LOG,
    ["line_boxes", "p"],
)

# ------------------------------------------------- generic / error paths
script(call(None, "nope", "total_width"))
script(new("x", "Nope"))
script(new("t", "Text"))
script(new("t", "Text", 1))
script(new("t", "Text", 1, 1), call(None, "t", "nonexistent"))
script(new("t", "Text", 1, 1), ["iter", "t"])
script(new("t", "Text", 1, 1), call(None, "t", "append", ref("t")))
script(new("t", "Text", 1, 1), call(None, "t", "distribute_content"))
script(new("t", "Text", 1, 1), call(None, "t", "__len__"))
script(new("p", "Paragraph", 5), call(None, "p", "__len__"), call(None, "p", "append_column"))
script(new("l", "Layout", 5), call(None, "l", "append_content", []))
script(fn(None, "no_such_function"))
script(["str2cells", "c", "t#t"], new("line", "LeftLine", 10), call(None, "line", "append_with_tab", ref("c0")))
script(
    new("line", "LeftLine", 10),
    ["str2cells", "c", "t#t", 3, 0.5, 1],
    call(None, "line", "append", ref("c0")),
    call(None, "line", "append_with_tab", ref("c2"), ref("c0")),
    call(None, "line", "_cells"),
)
script(
    new("line", "LeftLine", 10),
    ["str2cells", "c", "t#t", 3, 0.5, 1],
    call(None, "line", "append_with_tab", ref("c2"), ref("c1")),
    call(None, "line", "_cells"),
    call(None, "line", "total_width"),
)


def test_text_layout_matches_python(tmp_path):
    assert_parity(CASES, make_expected(TABLE), tmp_path, "dxf-textlayout", "textlayout_runner")
