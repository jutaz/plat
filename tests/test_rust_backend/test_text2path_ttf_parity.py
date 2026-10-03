# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: TrueType part of ``ezdxf.addons.text2path`` (test_814) vs Rust (``dxf-addons5``).

Both sides load the SAME font files, never the system font scan:
``text2path.get_font`` is patched to ``fonts.sideload_ttf(path, 1.0)`` in the oracle, the
Rust ``get_font`` loads ``.ttf/.ttc/.otf`` names the same way (first face). The pinned font is
``rust/crates/dxf-fonts/data/DejaVuSans.ttf``; LiberationSans-Regular (test_814 ``DEFAULT``)
comes from ``fonts/liberation-fonts-ttf-2.1.1`` and the CJK cases use the system
``wqy-zenhei.ttc`` (skipped when absent; NotoSansSC of upstream is not in the repository).

Covers ``make_path(s)_from_str`` (CHAR_TO_PATH / Chinese characters / sizes / all alignments /
matrices), ``make_hatches_from_str`` (compared as HATCH dumps, hole counts), and the entity
functions ``make_path(s)_from_entity``, ``make_hatches_from_entity`` and ``virtual_entities``
with a TrueType font. Errors compare by exception type name.

Not covered: ``make_hatches_from_str(..., m=...)`` (the oracle transforms HATCH entities as a
unit; Rust returns an error there).
"""

from __future__ import annotations

import pathlib

import pytest

pytest.importorskip("fontTools")

from ezdxf.addons import text2path  # noqa: E402
from ezdxf.entities import Text  # noqa: E402
from ezdxf.enums import TextEntityAlignment  # noqa: E402
from ezdxf.fonts import fonts  # noqa: E402
from ezdxf.math import Matrix44  # noqa: E402

from ._bridge import REPO_ROOT, assert_parity  # noqa: E402
from .test_addons_text2path_parity import path_json  # noqa: E402
from .test_path_entity_convert_parity import entity_dump  # noqa: E402
from .test_text2path_entities_parity import make_entity, spec  # noqa: E402
from . import test_text2path_entities_parity as ent  # noqa: E402

PKG, BIN = "dxf-addons5", "addons5_runner"
DEJAVU = str(REPO_ROOT / "rust" / "crates" / "dxf-fonts" / "data" / "DejaVuSans.ttf")
LIBERATION = str(REPO_ROOT / "fonts" / "liberation-fonts-ttf-2.1.1" / "LiberationSans-Regular.ttf")
WQY = "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc"

ALIGNS = [a.name for a in TextEntityAlignment]
MATRICES = [None, list(Matrix44.translate(3, -2, 0)), list(Matrix44.z_rotate(0.5))]
CHAR_TO_PATH = ["1", "2", ".", "0", "a", "!", "@", "8", "ü", "&", "ä", "ö", "%", ":", ";", "=", "Ü"]
CHINESE = ["中", "国", "文", "字"]
TEXTS = ["XXX", "AAA", "TEXT", "Hello World", "Äöü€ß", " ", "gjpqy", "AV To WA", "\U0001f600x"]


@pytest.fixture(autouse=True)
def _patch(monkeypatch):
    monkeypatch.setattr(text2path, "get_font", lambda name: fonts.sideload_ttf(name, 1.0))
    monkeypatch.setattr(fonts, "get_font_face", lambda name: name)
    monkeypatch.setattr(Text, "font_name", lambda self: ent._CURRENT["font"])


def _m(m):
    return None if m is None else Matrix44(m)


def expected(case):
    fn, a = case["fn"], case["args"]
    try:
        if fn == "make_hatch_dumps_from_str":
            s, font, size, align, length, m = a
            hs = text2path.make_hatches_from_str(s, font, size, TextEntityAlignment[align], length)
            return [entity_dump(h) for h in hs]
        if fn == "make_hatches_from_str":
            return len(text2path.make_hatches_from_str(a[0], a[1]))
        if fn in ("make_path_from_str", "make_paths_from_str"):
            s, font, size, align, length, m = a
            align = TextEntityAlignment[align]
            if fn == "make_path_from_str":
                return path_json(text2path.make_path_from_str(s, font, size, align, length, _m(m)))
            return [path_json(p) for p in text2path.make_paths_from_str(s, font, size, align, length, _m(m))]
        ent._CURRENT["font"] = a[0]["font"]
        e = make_entity(a[0])
        if fn == "make_path_from_entity":
            return path_json(text2path.make_path_from_entity(e))
        if fn == "make_paths_from_entity":
            return [path_json(p) for p in text2path.make_paths_from_entity(e)]
        if fn == "make_hatches_from_entity":
            return [entity_dump(h) for h in text2path.make_hatches_from_entity(e)]
        return [entity_dump(x) for x in text2path.virtual_entities(e, kind=a[1])]
    except Exception as ex:  # noqa: BLE001
        return {"error": type(ex).__name__}


class Cases:
    def __init__(self):
        self.cases: list[dict] = []

    def add(self, fn, *args):
        self.cases.append({"id": f"{fn}:{len(self.cases)}", "fn": fn, "args": list(args)})

    def run(self, tmp_path):
        assert_parity(self.cases, expected, tmp_path, PKG, BIN)


def string_cases(c: Cases, font: str, texts: list[str]):
    for text in texts:
        for size in (1.0, 2.5, 100.0, -1.0, 0.0, 0.05):
            c.add("make_path_from_str", text, font, size, "LEFT", 0.0, None)
            c.add("make_paths_from_str", text, font, size, "CENTER", 0.0, None)
        for align in ALIGNS:
            c.add("make_path_from_str", text, font, 1.0, align, 7.5, None)
        for align in ("RIGHT", "MIDDLE", "TOP_CENTER", "BOTTOM_RIGHT", "MIDDLE_CENTER"):
            for m in MATRICES:
                c.add("make_paths_from_str", text, font, 3.0, align, 0.0, m)
        for align in ("ALIGNED", "FIT"):
            for length in (0.0, 3.0, -4.0):
                c.add("make_paths_from_str", text, font, 2.0, align, length, None)
        c.add("make_hatches_from_str", text, font, 1.0, "LEFT", 0.0, None)
        c.add("make_hatch_dumps_from_str", text, font, 1.0, "LEFT", 0.0, None)
        c.add("make_hatch_dumps_from_str", text, font, 2.0, "FIT", 3.0, None)
    c.add("make_path_from_str", "", font, 1.0, "LEFT", 0.0, None)
    c.add("make_paths_from_str", "", font, 1.0, "FIT", 5.0, None)
    c.add("make_hatch_dumps_from_str", "", font, 1.0, "LEFT", 0.0, None)


@pytest.mark.parametrize("font", [DEJAVU, LIBERATION], ids=["dejavu", "liberation"])
def test_string_functions(tmp_path, font):
    c = Cases()
    string_cases(c, font, TEXTS + CHAR_TO_PATH)
    c.run(tmp_path)


def test_chinese_characters(tmp_path):
    if not pathlib.Path(WQY).exists():
        pytest.skip("wqy-zenhei.ttc not installed")
    c = Cases()
    string_cases(c, WQY, CHINESE)
    c.run(tmp_path)


def test_font_errors(tmp_path):
    c = Cases()
    for font in ("missing.ttf", str(pathlib.Path(DEJAVU).with_suffix(".txt"))):
        c.add("make_path_from_str", "A", font, 1.0, "LEFT", 0.0, None)
    c.run(tmp_path)


@pytest.mark.parametrize("font", [DEJAVU, LIBERATION], ids=["dejavu", "liberation"])
def test_entities(tmp_path, font):
    c = Cases()
    base = {"font": font}
    for align in ALIGNS:
        p = spec("TEXT", align, height=1.5, **base)
        if align in ("FIT", "ALIGNED"):
            p["align_point"] = [9, 7, 0]
        elif align != "LEFT":
            p["align_point"] = [7, 7, 0]
        c.add("make_path_from_entity", p)
        c.add("make_paths_from_entity", p)
        c.add("make_hatches_from_entity", p)
        c.add("virtual_entities", p, 7)
    variants = [
        spec("j", "BOTTOM_CENTER", align_point=[7, 7, 0], **base),
        spec("X", "TOP_CENTER", align_point=[7, 7, 0], **base),
        spec("X", "MIDDLE_CENTER", align_point=[7, 7, 0], **base),
        spec("TEXT", "LEFT", rotation=90, **base),
        spec("TEXT", "LEFT", rotation=33.0, width=0.7, oblique=15.0, **base),
        spec("TEXT", "LEFT", flags=6, **base),
        spec("TEXT", "LEFT", extrusion=[1, 1, 1], insert=[1, 2, 3], **base),
        spec("ATTRIB", "LEFT", type="ATTRIB", **base),
        spec("%%uHello%%d", "LEFT", **base),
        spec("", "LEFT", **base),
        spec("TEXT", "LEFT", graphic={"layer": "L1", "color": 3}, **base),
    ]
    for v in variants:
        for fn in ("make_path_from_entity", "make_paths_from_entity", "make_hatches_from_entity"):
            c.add(fn, v)
        for kind in (0, 1, 2, 4, 7):
            c.add("virtual_entities", v, kind)
    c.run(tmp_path)
