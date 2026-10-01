# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: small document-free modules vs Rust.

- `ezdxf.dwginfo.dwg_info` (test_534), `ezdxf.version` (test_506)
- `ezdxf.comments.from_stream` (test_509)
- `ezdxf.revcloud.points` (test_544; `add_entity`/`is_revcloud` need a layout)
- `ezdxf.gfxattribs.GfxAttribs` validation/str/items/from_dict (test_527;
  header and entity helpers need a document and are not ported)
"""

from __future__ import annotations

import random
from io import StringIO

import ezdxf
from ezdxf import comments, revcloud
from ezdxf.version import __version__, version as VERSION
from ezdxf.dwginfo import dwg_info
from ezdxf.gfxattribs import GfxAttribs

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


# --- dwg_info
for h in [
    "414331303039", "414331303135", "414331303332", "414331303333", "323231303332", "",
    "4143313030", "414331303034", "414331303036", "414331303132", "414331303134",
    "414331303138", "414331303231", "414331303234", "414331303237",
    "4143313030ff", "41433130ff39", "41433130e282ac", "ff4143313030", "41433130303941424344",
]:
    case("dwg_info", h)

case("version")

# --- comments
DXF = "999\npreceding comment\n0\nSECTION\n5\nABBA\n999\ncomment before LINE\n0\nLINE\n5\nFEFE\n999\ncomment after LINE\n0\nEOF\n"
for codes in ([], [5], [0], [0, 5], [330]):
    case("comments", DXF, codes)
case("comments", DXF + "999\nafter eof\n", [0])
case("comments", "999\nno trailing newline", [])
case("comments", "999\n", [])
case("comments", "", [])
case("comments", "xx\nfoo\n", [])
case("comments", "0\nSECTION\nbad\n", [0])
case("comments", " 999 \n  padded\n 0\nEOF\n", [0])
case("comments", "999\nwin\r\n0\nEOF\r\n", [0])

# --- revcloud.points
SQ = [[0, 0], [1, 0], [1, 1], [0, 1]]
B = revcloud.REQUIRED_BULGE
case("revcloud_points", SQ, 0.1, 0.5, 0.0, 0.0)
case("revcloud_points", SQ, 0.1, B, 0.0, 0.01)
case("revcloud_points", SQ, 0.1, -B, 0.02, 0.01)
case("revcloud_points", SQ + [[0, 0]], 0.3, B, 0.0, 0.0)
case("revcloud_points", [[0, 0], [10, 0], [5, 8.5]], 0.7, B, 0.0, 0.07)
case("revcloud_points", [[0, 0], [0.5, 0], [0.5, 0.5]], 1.0, B, 0.0, 0.0)
for pts in ([], [[0, 0]], [[0, 0], [0, 0]], [[0, 0], [1, 0], [0, 0]]):
    case("revcloud_points", pts, 0.1, B, 0.0, 0.0)
case("revcloud_points", SQ, 0, B, 0.0, 0.0)
rng = random.Random(544)
for _ in range(25):
    n = rng.randint(3, 7)
    pts = [[rng.uniform(-50, 50), rng.uniform(-50, 50)] for _ in range(n)]
    case("revcloud_points", pts, rng.uniform(0.5, 9), B, 0.0, rng.choice([0.0, 0.05]))

# --- gfxattribs: setters (name, value) sequences
SET_SEQS = [
    [],
    [["layer", "Test"]],
    [["layer", "Test*"]],
    [["layer", "*Adsk"]],
    [["layer", "*"]],
    [["layer", "a\\U+b"]],
    [["color", 1]],
    [["color", 300]],
    [["color", -1]],
    [["color", 257]],
    [["color", 256]],
    [["rgb", [10, 20, 30]]],
    [["rgb", [-1, 0, 0]]],
    [["rgb", [0]]],
    [["rgb", [0, 0, 256]]],
    [["rgb", [0, 0, 1.5]]],
    [["rgb", [10, 20, 30]], ["rgb", None]],
    [["linetype", "Test"]],
    [["linetype", "*Test"]],
    [["lineweight", 18]],
    [["lineweight", 25]],
    [["lineweight", 300]],
    [["lineweight", -3]],
    [["lineweight", -2]],
    [["lineweight", -1]],
    [["lineweight", 17]],
    [["transparency", 0.5]],
    [["transparency", 0.5001]],
    [["transparency", 0.0]],
    [["transparency", 1.0]],
    [["transparency", 2.0]],
    [["transparency", -1]],
    [["transparency", -1.0]],
    [["transparency", 1]],
    [["transparency", 0]],
    [["transparency", 0.5], ["transparency", None]],
    [["ltscale", 0.5]],
    [["ltscale", 0.5001]],
    [["ltscale", 2]],
    [["ltscale", 1e-6]],
    [["ltscale", 1e-5]],
    [["ltscale", -1.0]],
    [["ltscale", 0]],
    [["layer", "Test"], ["color", 1], ["ltscale", 2.0]],
    [["layer", "Test"], ["color", 1], ["rgb", [10, 20, 30]], ["linetype", "SOLID"],
     ["lineweight", 50], ["transparency", 0.3], ["ltscale", 2.0]],
    [["layer", "Test"], ["color", 300]],
]
for seq in SET_SEQS:
    case("gfx", "set", seq)

DICTS = [
    {},
    {"color": 10},
    {"transparency": 0.5},
    {"transparency": 0x1000000},
    {"transparency": 0x02000066},
    {"transparency": 0x020000FF},
    {"transparency": 0x02000000},
    {"transparency": 0},
    {"color": 300},
    {"rgb": [0]},
    {"rgb": [1, 2, 3]},
    {"true_color": 0x0A141E},
    {"true_color": 0},
    {"true_color": 0xFFFFFF},
    {"layer": "L", "linetype": "SOLID", "lineweight": 50, "ltscale": 3.0},
    {"layer": "bad<", "color": 1},
    {"ltscale": 0.0},
    {"lineweight": 1000},
    {"transparency": 1.5},
    {"ignored": 1, "color": 3},
]
for d in DICTS:
    case("gfx", "dict", d)


def run_gfx(mode, data) -> dict:
    try:
        if mode == "set":
            g = GfxAttribs()
            for name, value in data:
                setattr(g, name, tuple(value) if name == "rgb" and value is not None else value)
        else:
            d = dict(data)
            if "rgb" in d:
                d["rgb"] = tuple(d["rgb"])
            g = GfxAttribs.from_dict(d)
    except (ezdxf.DXFValueError, ValueError, TypeError) as e:
        return {"error": type(e).__name__}
    return {
        "layer": g.layer,
        "color": g.color,
        "rgb": None if g.rgb is None else list(g.rgb),
        "linetype": g.linetype,
        "lineweight": g.lineweight,
        "transparency": g.transparency,
        "ltscale": g.ltscale,
        "str": str(g),
        "repr": repr(g),
        "items": [[k, v] for k, v in g.items()],
        "items_all": [[k, v] for k, v in g.items(default_values=True)],
    }


def python_expected(c: dict):
    fn, a = c["fn"], c["args"]
    try:
        if fn == "dwg_info":
            return list(dwg_info(bytes.fromhex(a[0])))
        if fn == "version":
            return [list(VERSION), __version__]
        if fn == "comments":
            return [[t.code, t.value] for t in comments.from_stream(StringIO(a[0]), codes=set(a[1]))]
        if fn == "revcloud_points":
            pts = revcloud.points(
                a[0], a[1], bulge=a[2], start_width=a[3], end_width=a[4]
            )
            return [list(p) for p in pts]
        if fn == "gfx":
            return run_gfx(a[0], a[1])
    except (ValueError, TypeError, IndexError, KeyError, ezdxf.DXFError) as e:
        return {"error": type(e).__name__}
    raise AssertionError(c)


def test_misc_tools_match_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-tools", "tools_runner")
