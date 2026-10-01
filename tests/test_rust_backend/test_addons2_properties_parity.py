# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: addons/drawing/properties.py (810) pure colour helpers and
LayoutProperties against Rust `dxf-addons2`."""

from __future__ import annotations

import pytest

pytest.importorskip("PIL")  # ezdxf.addons.drawing imports PIL

from ezdxf.addons.drawing import properties as P  # noqa: E402

from ._bridge import assert_parity

PKG, BIN = "dxf-addons2", "addons2_runner"

CASES: list[dict] = []


def case(op, *args):
    CASES.append({"id": f"props:{len(CASES)}", "fn": "props", "args": [op, *args]})


for c in ["#000000", "#ffffff", "#FFFFFF", "#12345G", "#123456", "#1234567", "#12345678",
          "#123456789", "123456", "", "#", "#ABCDEF00", "#abcdefg0", "##12345", "#12345\n",
          "#ÄÄÄÄÄÄ", 1, None, ["#000000"], 1.5, True]:
    case("is_valid_color", c)
for rgb in [[0, 0, 0], [255, 255, 255], [1, 2, 3], [256, 0, 0], [-1, 0, 0], [10, 255, 16],
            [1.0, 2, 3], [1.5, 2, 3], [300.5, 0, 0]]:
    case("rgb_to_hex", rgb)
for h in ["#ff00ff", "ff00ff", "##ff00ff", "#ff00f", "#ff00ffaa", "", "#gg0000", "#00 0000",
          "#AbCdEf", "#+f0000", "#-10000"]:
    case("hex_to_rgb", h)
for col, a in [("#ff0000", 0), ("#ff0000", 255), ("#ff0000", 16), ("#ff0000aa", 1), ("ff0000", 1),
               ("#ff00", 1), ("#ff0000", 256), ("#ff0000", -1), ("#ff0000", 171)]:
    case("set_color_alpha", col, a)
for t in [0, 1, 0.5, 0.25, 0.1, -3, 7, 0.002, 0.998, 0.4980392156862745, 0.75, 0.3]:
    case("transparency_to_alpha", t)
for col in ["#000000", "#ffffff", "#212830", "#212830ff", "#808080", "#333333", "#343434",
            "#0000ff", "ff0000", "#12", "#zz0000", "", "#ff"]:
    case("is_dark_color", col)
case("is_dark_color", "#333333", 0.5)
case("is_dark_color", "#333333", 0.0)
for bg, fg, dark in [("#000000", None, None), ("#ffffff", None, None), ("#212830", None, None),
                     ("#ffffff80", None, None), ("#00000080", "#123456", None),
                     ("#ffffff", "#ff0000aa", True), ("#000000", None, False),
                     ("white", None, None), ("#ffffff", "red", None), ("#fffff", None, None),
                     (5, None, None), ("#ffffff", 5, None), ("#808080", None, None),
                     ("#7f7f7f", None, None)]:
    case("layout_colors", bg, fg, dark)


def py(op, *a):
    if op == "is_valid_color":
        return P.is_valid_color(*a)
    if op == "rgb_to_hex":
        return P.rgb_to_hex(a[0])
    if op == "hex_to_rgb":
        return list(P.hex_to_rgb(a[0]))
    if op == "set_color_alpha":
        return P.set_color_alpha(*a)
    if op == "transparency_to_alpha":
        return P.transparency_to_alpha(*a)
    if op == "is_dark_color":
        return P.is_dark_color(*a)
    if op == "layout_colors":
        lp = P.LayoutProperties("L", a[0], a[1], dark_background=a[2])
        return [lp.background_color, lp.default_color, lp.has_dark_background]
    raise AssertionError(op)


def expected(case):
    try:
        return py(*case["args"])
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}


def test_properties_pure_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)
