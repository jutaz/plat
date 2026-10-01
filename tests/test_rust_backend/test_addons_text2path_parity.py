# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ``ezdxf.addons.text2path`` for stroke fonts (.lff, .shp, .shx) and
``*monospace`` vs Rust (``dxf-addons5``).

Covers ``make_path_from_str``, ``make_paths_from_str``,
``make_hatches_from_str`` (always empty for stroke fonts) and
``alignment_transformation`` (all 15 ``TextEntityAlignment`` members).

The oracle bypasses the font manager (system font scan) by wrapping the
glyph caches of the stroke font files in ``fonts/strokefonts`` directly;
``text2path.get_font`` is patched accordingly.

Not ported (TrueType rendering needs ``fontTools``, which has no Rust
counterpart; ``ezdxf.fonts.ttfonts.TTFontRenderer`` imports it):

- test_814 ``CHAR_TO_PATH`` / Chinese characters / LiberationSans ``ff``
  hatches and holes: all render TrueType outlines.
- ``make_hatches_from_str`` for TrueType fonts (hatch creation needs outline
  paths); for stroke fonts it returns ``[]`` and is covered here.
- the entity based functions of test_814 (``make_path_from_entity`` etc.)
  use ``fonts.get_font_face`` / ``font_manager.find_font_name``, which depend
  on the system font scan and ``FontFace`` lookup via fontTools metadata.
"""

from __future__ import annotations

import pytest

from ezdxf.addons import text2path
from ezdxf.enums import TextEntityAlignment
from ezdxf.fonts import fonts, lff, shapefile
from ezdxf.math import Matrix44

from ._bridge import REPO_ROOT, assert_parity

PKG, BIN = "dxf-addons5", "addons5_runner"
STROKE = REPO_ROOT / "fonts" / "strokefonts"
STEMS = ["azomix", "azomix_i", "iso3098", "iso3098_i", "kst32b"]
# Loadable stroke fonts of the repository; the .shp files and the azomix/kst32b
# .lff files do not load in the oracle either (error parity is tested separately).
FONTS = [str(STROKE / n) for n in ("iso3098.lff", "iso3098_i.lff", "iso3098.shx", "azomix.shx", "azomix_i.shx", "kst32b.shx")]
FONTS.append(fonts.MONOSPACE)
BROKEN = [str(STROKE / n) for n in ("azomix.lff", "kst32b.lff", "iso3098.shp", "azomix.shp")] + ["missing.lff", "missing.shx"]

TEXTS = ["Hello World", "X", "ÄÖÜ äöü ß", "  ", "i.", "a b\tc", "gjpqy", "0123456789"]
ALIGNS = [a.name for a in TextEntityAlignment]
MATRICES = [None, list(Matrix44.translate(3, -2, 0)), list(Matrix44.z_rotate(0.5))]


_FONTS: dict[str, fonts.AbstractFont] = {}


def _font(name: str) -> fonts.AbstractFont:
    if name not in _FONTS:
        _FONTS[name] = _make_font(name)
    return _FONTS[name]


def _make_font(name: str) -> fonts.AbstractFont:
    if name == fonts.MONOSPACE:
        return fonts.MonospaceFont(1.0)
    if name.endswith(".lff"):
        cache = lff.GlyphCache(lff.loads(open(name, encoding="utf8").read()))
        cls = fonts.LibreCadFont
    else:
        cache = shapefile.GlyphCache(shapefile.readfile(name))
        cls = fonts.ShapeFileFont

    class _Font(cls):  # type: ignore[valid-type, misc]
        def create_cache(self, font_name):
            return cache

    return _Font(name, 1.0)


@pytest.fixture(autouse=True)
def _patch_get_font(monkeypatch):
    monkeypatch.setattr(text2path, "get_font", lambda name: _font(name))


def fl(x):
    if x != x:
        return "nan"
    if x in (float("inf"), float("-inf")):
        return "inf" if x > 0 else "-inf"
    return x


def vj(v):
    return [fl(v.x), fl(v.y), fl(v.z)]


def path_json(p):
    return {
        "start": vj(p.start),
        "codes": [int(c) for c in p.command_codes()],
        "vertices": [vj(v) for v in p.control_vertices()],
    }


def _m(m):
    return None if m is None else Matrix44(m)


def expected(case):
    fn, a = case["fn"], case["args"]
    try:
        if fn == "make_hatches_from_str":
            return len(text2path.make_hatches_from_str(a[0], a[1]))
        s, font, size, align, length, m = a
        align = TextEntityAlignment[align]
        # the font argument is a file name here, get_font is patched
        if fn == "make_path_from_str":
            return path_json(text2path.make_path_from_str(s, font, size, align, length, _m(m)))
        return [path_json(p) for p in text2path.make_paths_from_str(s, font, size, align, length, _m(m))]
    except Exception as e:  # noqa: BLE001 - oracle error names
        return {"error": type(e).__name__}


CASES: list[dict] = []


def case(fn, *args):
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def test_make_path_all_alignments(tmp_path):
    CASES.clear()
    for font in FONTS:
        for text in TEXTS[:2]:
            for align in ALIGNS:
                case("make_path_from_str", text, font, 1.0, align, 7.5, None)
    assert_parity(CASES, expected, tmp_path, PKG, BIN)


@pytest.mark.parametrize("font", FONTS)
def test_texts_sizes_matrices(tmp_path, font):
    cases = []

    def add(fn, *args):
        cases.append({"id": f"{fn}:{len(cases)}", "fn": fn, "args": list(args)})

    for text in TEXTS:
        for size in (1.0, 2.5, 100.0, -1.0, 0.0):
            add("make_path_from_str", text, font, size, "LEFT", 0.0, None)
            add("make_paths_from_str", text, font, size, "CENTER", 0.0, None)
        for align in ("RIGHT", "MIDDLE", "TOP_CENTER", "BOTTOM_RIGHT", "MIDDLE_CENTER"):
            for m in MATRICES:
                add("make_paths_from_str", text, font, 3.0, align, 0.0, m)
        for align in ("ALIGNED", "FIT"):
            for length in (0.0, 1.0, 10.0, -4.0):
                add("make_path_from_str", text, font, 2.0, align, length, None)
                add("make_paths_from_str", text, font, 2.0, align, length, MATRICES[1])
    add("make_path_from_str", "", font, 1.0, "LEFT", 0.0, None)
    add("make_paths_from_str", "", font, 1.0, "FIT", 5.0, None)
    add("make_hatches_from_str", "Hello", font, 1.0, "LEFT", 0.0, None)
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_alignment_transformation(tmp_path):
    fms = [
        [0.0, 1.0, 0.666, 0.333],
        [0.5, 2.0, 1.2, 0.7],
        [0.0, 0.0, 0.0, 0.0],
        [-1.0, 3.5, 2.0, 1.0],
    ]
    boxes = [
        ([0.0, 0.0, 0.0], [10.0, 1.0, 0.0]),
        ([1.5, -2.0, 0.0], [4.5, 3.0, 0.0]),
        ([2.0, 0.0, 0.0], [2.0, 1.0, 0.0]),
    ]
    cases = []
    for fm in fms:
        for lo, hi in boxes:
            for align in ALIGNS:
                for length in (0.0, 1.0, 20.0):
                    cases.append(
                        {
                            "id": f"a:{len(cases)}",
                            "fn": "alignment_transformation",
                            "args": [fm, lo, hi, align, length],
                        }
                    )
    from ezdxf.fonts.font_measurements import FontMeasurements
    from ezdxf.math import BoundingBox

    def exp(c):
        fm, lo, hi, align, length = c["args"]
        try:
            m = text2path.alignment_transformation(
                FontMeasurements(*fm), BoundingBox([lo, hi]), TextEntityAlignment[align], length
            )
            return [fl(x) for x in m]
        except Exception as e:  # noqa: BLE001
            return {"error": type(e).__name__}

    assert_parity(cases, exp, tmp_path, PKG, BIN)


def test_unloadable_fonts(tmp_path):
    cases = [
        {"id": f"b:{i}", "fn": "make_path_from_str", "args": ["Hello", f, 1.0, "LEFT", 0.0, None]}
        for i, f in enumerate(BROKEN)
    ]
    cases.append({"id": "b:empty", "fn": "make_path_from_str", "args": ["", BROKEN[0], 1.0, "LEFT", 0.0, None]})
    assert_parity(cases, expected, tmp_path, PKG, BIN)
