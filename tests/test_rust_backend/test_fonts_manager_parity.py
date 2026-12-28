# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: FontManager, ``fonts.make_font()`` and ``fonts.get_entity_font_face()`` vs Rust.

Mirrors test_515b_fonts_shapefiles.py and test_515c_fonts_lff.py (shape font and LFF
lookup through the font manager) on a hermetic font set built in ``tmp_path`` from the
fixtures in ``fonts/strokefonts``. Python is the live oracle: a fresh ``FontManager``
replaces ``fonts.font_manager`` per scenario, scenarios are op-scripts, an op that
raises yields ``{"error": name}`` and the script goes on.

TrueType glyph measurement/rendering (fontTools) is not portable: a TrueType request
only compares the resulting class and font name. Scanning TrueType files for name/OS/2
tables needs fontTools too, scan scenarios only contain shape files.
"""

from __future__ import annotations

import json
import shutil
from pathlib import Path

import ezdxf
from ezdxf.fonts import fonts
from ezdxf.fonts.font_face import FontFace
from ezdxf.fonts.font_manager import FontManager, get_shape_file_font_face
from ezdxf.fonts.font_synonyms import FONT_SYNONYMS

from ._bridge import REPO_ROOT, assert_parity

STROKE = REPO_ROOT / "fonts" / "strokefonts"


def fl(x):
    if x != x:
        return "nan"
    if x in (float("inf"), float("-inf")):
        return "inf" if x > 0 else "-inf"
    return x


def vj(v):
    return [fl(v.x), fl(v.y)]


def path_json(p):
    try:
        start, end = vj(p.start), vj(p.end)
    except IndexError:
        start = end = None
    return {"start": start, "end": end, "cmds": [[int(c.type)] + [vj(v) for v in c] for c in p.commands()]}


def norm(x):
    if isinstance(x, float):
        return fl(x)
    if isinstance(x, (list, tuple)):
        return [norm(i) for i in x]
    return x


def err_name(e):
    return "OSError" if isinstance(e, OSError) and type(e).__name__ == "OSError" else type(e).__name__


def guarded(fn):
    try:
        return norm(fn())
    except Exception as e:  # noqa: BLE001 - oracle error names
        return {"error": err_name(e)}


def face_list(f):
    return None if f is None else list(f)


class Manager:
    def __enter__(self):
        self.old = fonts.font_manager
        fonts.font_manager = FontManager()
        fonts._CachedFont._glyph_caches.clear()
        return fonts.font_manager

    def __exit__(self, *a):
        fonts.font_manager = self.old
        fonts._CachedFont._glyph_caches.clear()


def cache_op(c, op):
    n = op[0]
    if n == "shape":
        return path_json(c.get_shape(op[1]))
    if n == "advance":
        return c.get_advance_width(op[1])
    if n == "measure":
        return [c.font_measurements.baseline, c.font_measurements.cap_height,
                c.font_measurements.x_height, c.font_measurements.descender_height]
    if n == "space_width":
        return c.space_width
    if n == "scaling":
        return c.get_scaling_factor(op[1])
    if n == "length":
        return c.get_text_length(op[1], op[2], op[3])
    if n == "glyph_paths":
        return [path_json(p) for p in c.get_text_glyph_paths(op[1], op[2], op[3])]
    if n == "text_path":
        return path_json(c.get_text_path(op[1], op[2], op[3]))
    raise AssertionError(n)


def font_op(f, op):
    n = op[0]
    if n == "space":
        return f.space_width()
    if n == "measure":
        return list(f.measurements)
    if n == "width":
        return f.text_width(op[1])
    if n == "width_ex":
        return f.text_width_ex(op[1], op[2], op[3])
    if n == "path":
        return path_json(f.text_path(op[1]))
    if n == "path_ex":
        return path_json(f.text_path_ex(op[1], op[2], op[3]))
    if n == "glyph_paths":
        return [path_json(p) for p in f.text_glyph_paths(op[1], op[2], op[3])]
    raise AssertionError(n)


def manager_op(fm, op):
    n = op[0]
    if n == "loads":
        fm.loads(op[1])
        return None
    if n == "clear":
        fm.clear()
        return None
    if n == "scan":
        fm.scan_all(op[1])
        return None
    if n == "syn":
        fm.add_synonyms(FONT_SYNONYMS, reverse=op[1])
        return None
    if n == "has":
        return fm.has_font(op[1])
    if n == "len":
        return len(fm._font_cache)
    if n == "face":
        return list(fm.get_font_face(op[1]))
    if n == "fonts_face":
        return list(fonts.get_font_face(op[1], map_shx=op[2]))
    if n == "resolve_face":
        return list(fonts.resolve_font_face(op[1], op[2]))
    if n == "best":
        return face_list(fm.find_best_match(op[1], op[2], op[3], op[4], op[5]))
    if n == "find_name":
        return fm.find_font_name(FontFace(*op[1]))
    if n == "fallbacks":
        return [fm.fallback_font_name(), fm.fallback_shapefile(), fm.fallback_lff()]
    if n == "map_lff":
        return fonts.map_shx_to_lff(op[1])
    if n == "resolve":
        return fonts.resolve_shx_font_name(op[1], op[2])
    if n == "font":
        f = fonts.make_font(op[1], op[2], op[3])
        cls = type(f).__name__
        if cls == "TrueTypeFont":
            return [cls, f.name]
        return [cls, f.name, f.space_width(), list(f.measurements),
                [guarded(lambda o=o: font_op(f, o)) for o in op[4]]]
    if n == "shape_cache":
        c = fm.get_shapefile_glyph_cache(op[1])
        return [guarded(lambda o=o: cache_op(c, o)) for o in op[2]]
    if n == "lff_cache":
        c = fm.get_lff_glyph_cache(op[1])
        return [guarded(lambda o=o: cache_op(c, o)) for o in op[2]]
    raise AssertionError(n)


def run_manager(ops):
    with Manager() as fm:
        return [guarded(lambda o=o: manager_op(fm, o)) for o in ops]


def entity_face(c):
    styles_spec, with_doc, kind, style_name, setup = c["args"]
    with Manager() as fm:
        for op in setup:
            guarded(lambda op=op: manager_op(fm, op))
        doc = ezdxf.new("R2018")
        for name, font, family, italic, bold in c["_py_styles"]:
            st = doc.styles.new(name, dxfattribs={"font": font})
            if family:
                st.set_extended_font_data(family, italic=italic, bold=bold)
        if kind == "line":
            e = doc.modelspace().add_line((0, 0), (1, 1))
        else:
            e = doc.modelspace().add_text("x")
            e.dxf.style = style_name
        if not with_doc:
            e = e.copy()  # virtual copy
            e.doc = None
        return guarded(lambda: list(fonts.get_entity_font_face(e)))


def scenario_files(tmp: Path) -> dict[str, Path]:
    d = tmp / "fonts"
    d.mkdir()
    for dst, src in {
        "txt.shx": "kst32b.shx", "txt.shp": "kst32b.shp", "iso.shx": "azomix.shx", "iso.shp": "azomix.shp",
        "iso.lff": "iso3098.lff", "standard.lff": "kst32b.lff", "simplex.lff": "azomix.lff",
        "Azomix.SHX": "azomix.shx", "iso3098.shx": "iso3098.shx", "iso3098_i.lff": "iso3098_i.lff",
    }.items():
        shutil.copy(STROKE / src, d / dst)
    (d / "bad.shx").write_bytes(b"garbage")
    (d / "empty.shx").write_bytes(b"")
    (d / "bad.shp").write_bytes(b"*0,4,x\n1,2,3\n")
    (d / "bad.lff").write_text("not a font\n[x]\nL 1,1,2,2\n")
    (d / "crlf.lff").write_text((STROKE / "kst32b.lff").read_text().replace("\n", "\r\n"), newline="")
    (d / "binary.lff").write_bytes(b"\xff\xfe\x00bad")
    (d / "bad.ttf").write_bytes(b"abc")
    (d / "empty.ttf").write_bytes(b"")
    return {p.name: p for p in sorted(d.iterdir())}


def entry(path: Path):
    f = get_shape_file_font_face(path)
    return [str(path), f.family, f.style, f.weight, f.width]


def cache_json(entries):
    return json.dumps({"version": 2, "font-faces": entries})


def build_cases(tmp: Path) -> list[dict]:
    files = scenario_files(tmp)
    shape_names = [n for n in files if not n.endswith(".ttf")]
    shape_entries = [entry(files[n]) for n in shape_names]
    ttf_src = json.loads((REPO_ROOT / "fonts" / "font_manager_cache.json").read_text())["font-faces"]
    # The cache file is generated per checkout and holds absolute paths. Resolve
    # entries against the current repository fonts so a cache moved from another
    # path (or a stale ignored file) does not leave the test without fonts.
    font_root = REPO_ROOT / "fonts"
    ttf_entries = []
    for item in ttf_src:
        path = Path(item[0])
        if not path.exists():
            matches = sorted(font_root.rglob(path.name))
            if not matches:
                continue
            item = [str(matches[0]), *item[1:]]
        ttf_entries.append(item)
    assert ttf_entries, "font_manager_cache.json has no repository fonts"
    ttf_entries += [
        [str(files["bad.ttf"]), "Bad", "Regular", 400, 5],
        [str(files["empty.ttf"]), "Empty", "Regular", 400, 5],
        [str(tmp / "gone" / "gone.ttf"), "Gone", "Regular", 400, 5],
    ]
    full = cache_json(shape_entries + ttf_entries)
    shapes_only = cache_json(shape_entries)
    ttf_only = cache_json(ttf_entries)

    cases: list[dict] = []

    def add(fn, *args, **extra):
        c = {"id": f"{fn}:{len(cases)}", "fn": fn, "args": list(args)}
        c.update(extra)
        cases.append(c)

    def manager(ops):
        add("manager", ops)

    heights = [(2.5, 1.0), (3.0, 2.0), (0.0, 1.0), (-2.0, -1.5)]
    texts = ["1234", "   ", "", "A b", "\u00e9\u20ac", "x\ny"]
    sub = [["space"], ["measure"]]
    for t in texts:
        sub += [["width", t], ["width_ex", t, 3, 2], ["path", t], ["path_ex", t, 3, 0.5], ["glyph_paths", t, 1, 1]]
    font_names = [
        "txt.shx", "TXT.SHX", "txt", "TXT", "iso", "iso3098", "azomix", "iso.shp", "iso.lff", "standard.lff", "STANDARD.LFF",
        "*monospace", "missing.shx", "missing.shp", "missing.lff", "bad.shx", "empty.shx", "bad.shp", "bad.lff",
        "crlf.lff", "binary.lff", "a.xyz", "LiberationSans-Regular.ttf", "liberationsans-regular.TTF", "nofont.ttf",
        "bad.ttf", "empty.ttf", "gone.ttf", "dir/txt.shx", "", "x.", ".shx", "nofont", "simplex",
    ]

    # --- hermetic font set: shape files + TrueType ----------------------------
    for load in (full, shapes_only, ttf_only):
        for name in font_names:
            for h, w in heights[:2]:
                manager([["loads", load], ["font", name, h, w, sub]])
    for name in font_names:
        for h, w in heights[2:]:
            manager([["loads", full], ["font", name, h, w, sub[:12]]])
    for name in font_names:  # empty manager: everything falls to the last resort or errors
        manager([["font", name, 2.5, 1.0, sub[:12]]])

    # --- test_515b / test_515c ---------------------------------------------------
    face_names = ["txt.shx", "txt.shp", "standard.lff", "TXT.SHX", "missing", "iso.lff", "Azomix.shx", "LiberationSans-Regular.ttf",
                  "liberationsans-bold.ttf", "bad.ttf", ""]
    manager([["loads", full]] + [["face", n] for n in face_names] + [["fonts_face", n, m] for n in face_names + ["TXT", "txt"]
                                                                  for m in (True, False)])
    manager([["loads", shapes_only]] + [["face", n] for n in face_names] + [["fallbacks"]])
    manager([["face", n] for n in face_names] + [["fallbacks"], ["has", "txt.shx"], ["len"]])
    for order in ["", "t", "s", "l", "tsl", "lst", "slt", "TSL", "x"]:
        for n in ["txt", "txt.shx", "TXT", "iso", "iso.shx", "iso.shp", "unknown", "unknown.shx", "standard.lff", "arial.ttf",
                  "txt_____.ttf", "Azomix", "simplex"]:
            for load in (full, shapes_only):
                manager([["loads", load], ["resolve", n, order], ["resolve_face", n, order]])
    for n in ["txt", "txt.shx", "iso", "iso.shx", "unknown.shx", "unknown", "simplex", "iso3098", "a.b", "Azomix.SHX", "TXT"]:
        manager([["loads", full], ["map_lff", n]])
        manager([["loads", shapes_only], ["map_lff", n]])
        manager([["map_lff", n]])

    best = []
    for family in ["iso", "ISO", "iso3098", "txt", "azomix", "standard", "simplex", "", "sans-serif", "serif", "monospace",
                   "Liberation Sans", "liberation", "Open Sans", "DejaVu", "nothing", "bad", "kst"]:
        for style in ["Regular", ".shx", ".shp", ".lff", "", "bold", "Italic", "Bold Italic"]:
            for weight, width, italic in [(400, 5, False), (400, 5, None), (400, 6, False), (400, 7, False), (700, 5, True),
                                          (400, 1, True), (100, 9, None), (1000, 5, False), (400, 8, False), (400, 5, True)]:
                best.append(["best", family, style, weight, width, italic])
    manager([["loads", full]] + best)
    manager([["loads", shapes_only]] + best)
    # the match cache survives clear()/loads()
    manager([["loads", full], ["best", "iso", ".shx", 400, 5, False], ["best", "liberation", "Regular", 400, 5, False],
             ["clear"], ["best", "iso", ".shx", 400, 5, False], ["best", "txt", ".shx", 400, 5, False],
             ["loads", shapes_only], ["best", "liberation", "Regular", 400, 5, False]])
    manager([["loads", shapes_only], ["fallbacks"], ["clear"], ["fallbacks"], ["loads", ttf_only], ["fallbacks"]])
    manager([["loads", ttf_only], ["fallbacks"], ["loads", full], ["fallbacks"], ["clear"], ["fallbacks"]])

    ff = [["txt.shx", "txt", ".shx", 400, 5], ["ISO.shx", "iso", ".shx", 400, 5], ["x.ttf", "Liberation Sans", "Bold", 700, 5],
          ["", "iso", ".shp", 400, 6], ["", "iso", ".lff", 400, 7], ["", "nothing", "Regular", 400, 5], ["", "", "", 0, 0],
          ["liberationsans-regular.ttf", "foo", "Italic", 700, 3], ["", "iso", ".lff", 400, 7]]
    manager([["loads", full]] + [["find_name", f] for f in ff])
    manager([["loads", shapes_only]] + [["find_name", f] for f in ff])
    manager([["find_name", f] for f in ff])

    # shape/LFF glyph caches through the manager (test_515b::TestGlyphCache, test_515c)
    cache_ops = [["shape", 65], ["shape", 1234], ["shape", 32], ["shape", 10], ["advance", 65], ["advance", 32], ["advance", 10],
                 ["measure"], ["space_width"], ["scaling", 2.5], ["length", "   ", 6, 1], ["length", "1234", 2.5, 1],
                 ["length", "1234", 3, 2], ["glyph_paths", "   ", 6, 1], ["glyph_paths", "A b", 2, 1.5], ["text_path", "1234", 2.5, 1],
                 ["text_path", "", 2.5, 1]]
    for n in ["txt.shx", "txt.shp", "TXT.SHX", "iso.shx", "iso.shp", "missing.shx", "bad.shx", "empty.shx", "bad.shp",
              "standard.lff", "iso.lff", "txt.shx ", "Azomix.SHX", "iso3098.shx", "crlf.lff", "bad.lff", "binary.lff", ""]:
        manager([["loads", shapes_only], ["shape_cache", n, cache_ops], ["shape_cache", n, cache_ops[:3]]])
        manager([["shape_cache", n, cache_ops]])
    for n in ["standard.lff", "iso.lff", "STANDARD.LFF", "simplex.lff", "missing.lff", "bad.lff", "binary.lff", "crlf.lff",
              "txt.shx", "bad.shx", "iso3098_i.lff", "txt.shp", "gone.ttf", ""]:
        manager([["loads", shapes_only], ["lff_cache", n, cache_ops]])
        manager([["loads", full], ["lff_cache", n, cache_ops[:5]]])
        manager([["lff_cache", n, cache_ops]])

    # --- cache file loading ---------------------------------------------------
    good = shape_entries[:2]
    bad_loads = [
        "", "not json", "null", "[]", "42", '"s"', "{}", '{"version": 2}', '{"font-faces": []}',
        '{"version": 1, "font-faces": []}', '{"version": 3, "font-faces": []}', '{"version": "2", "font-faces": []}',
        '{"version": 2.0, "font-faces": []}', '{"version": 2, "font-faces": 5}', '{"version": 2, "font-faces": null}',
        '{"version": 2, "font-faces": {}}', '{"version": 1, "font-faces": 5}',
        cache_json(good + [["a", "b", "c", 1]]), cache_json(good + [["a", "b", "c", 1, 2, 3]]), cache_json(good + [5]),
        cache_json(good + [None]), cache_json(good + [[1, "f", "s", 1, 2]]), cache_json(good + [["/x/y/A.SHX", "a", "b", 1, 2]]),
        cache_json([["/a/B.ttf", "Fam", "Bold", 700, 3], ["/c/b.TTF", "Fam2", "Regular", 400, 5]]),
        cache_json([]), cache_json([["", "e", "e", 1, 1]]), cache_json([["/a/b/", "dir", "Regular", 400, 5]]),
        cache_json([["/a/b.shx/", "slash", ".shx", 400, 5]]), cache_json([["rel/x.lff", "x", ".lff", 400, 7]]),
    ]
    for b in bad_loads:
        manager([["loads", b], ["len"], ["face", "b.ttf"], ["face", "a.shx"], ["has", "txt.shx"], ["has", "x.lff"], ["has", "b"]])
        manager([["loads", shapes_only], ["loads", b], ["len"], ["has", "txt.shx"], ["face", "txt.shx"], ["has", "b.ttf"]])

    # --- scanning, synonyms -----------------------------------------------------
    scan_root = tmp / "scan"
    (scan_root / "sub" / "deep").mkdir(parents=True)
    for rel, src in {"txt.shx": "kst32b.shx", "ISO.SHP": "azomix.shp", "sub/standard.lff": "kst32b.lff",
                     "sub/deep/Azomix_i.lff": "azomix_i.lff", "sub/deep/x.shx": "azomix.shx"}.items():
        shutil.copy(STROKE / src, scan_root / rel)
    (scan_root / "readme.txt").write_text("x")
    (scan_root / "sub" / "notes.md").write_text("x")
    one = tmp / "scan_one"
    one.mkdir()
    shutil.copy(STROKE / "kst32b.shx", one / "TXT.shx")
    shutil.copy(STROKE / "kst32b.shp", one / "txt.shp")
    probes = [["len"]] + [["has", n] for n in ["txt.shx", "iso.shp", "standard.lff", "azomix_i.lff", "x.shx", "readme.txt"]]
    probes += [["face", n] for n in ["txt.shx", "iso.shp", "standard.lff", "azomix_i.lff", "x.shx", "TXT.SHP"]]
    probes += [["best", f, s, 400, 5, None] for f in ("txt", "iso", "standard", "azomix", "x") for s in (".shx", ".shp", ".lff", "")]
    for folders in (
        [str(scan_root)], [f"'{scan_root}'"], [f'"{scan_root}"'], [str(scan_root), str(one)], [str(one), str(scan_root)],
        [str(tmp / "missing")], [""], ["''"], [str(scan_root / "readme.txt")], [str(one)], [],
        [str(scan_root / "txt.shx")], [str(one), str(scan_root / "readme.txt")],
    ):
        manager([["scan", folders]] + probes)
    manager([["scan", [str(scan_root)]], ["syn", True], ["has", "Arial.ttf"], ["len"]])
    syn_entries = cache_json([
        ["/f/ariblk.ttf", "Arial Black", "Regular", 400, 5], ["/f/Comic Sans MS.ttf", "Comic", "Regular", 400, 5],
        ["/f/times.ttf", "T", "Regular", 400, 5], ["/f/Times New Roman.ttf", "T2", "Bold", 700, 5],
        ["/f/arialuni.ttf", "AU", "Regular", 400, 5], ["/f/other.ttf", "O", "Regular", 400, 5],
    ])
    for rev in (True, False):
        manager([["loads", syn_entries], ["syn", rev], ["len"]] + [["face", n] for n in
                 ["ariblk.ttf", "Arial Black.ttf", "comic.ttf", "Comic Sans MS.ttf", "times.ttf", "Times New Roman.ttf",
                  "arialuni.ttf", "Arial Unicode.ttf", "trebuc.ttf", "Trebuchet MS.ttf", "TIMES.TTF"]]
                 + [["fallbacks"]])
        manager([["loads", syn_entries], ["syn", rev], ["syn", rev], ["len"], ["find_name", ["Arial Unicode.ttf", "x", "Regular", 400, 5]]])

    # --- fonts.get_entity_font_face ----------------------------------------------
    doc = ezdxf.new("R2018")
    base_styles = []
    for st in doc.styles:
        fam, it, bd = st.get_extended_font_data()
        base_styles.append([st.dxf.name, st.dxf.font, fam, it, bd])
    extra = [
        ["Ext", "", "Arial", True, False], ["ExtBold", "arial.ttf", "Liberation Sans", False, True],
        ["ExtBoth", "", "Open Sans", True, True], ["NoFont", "", "", False, False], ["ShxStyle", "txt.shx", "", False, False],
        ["Shx2", "TXT", "", False, False], ["Ttf", "LiberationSans-Regular.ttf", "", False, False],
        ["Iso", "iso", "", False, False], ["Gone", "gone.ttf", "", False, False], ["Plain", "Missing.ttf", "", False, False],
    ]
    styles = base_styles + extra
    for load in ([], [["loads", full]], [["loads", shapes_only]], [["loads", ttf_only]]):
        for with_doc in (True, False):
            for name in ["Standard", "STANDARD", "Ext", "ExtBold", "ExtBoth", "NoFont", "ShxStyle", "Shx2", "Ttf", "Iso",
                         "Gone", "Plain", "ext", "Unknown", ""]:
                add("entity_face", styles, with_doc, "text", name, load, _py_styles=extra)
            add("entity_face", styles, with_doc, "line", "", load, _py_styles=extra)
    return cases


def test_fonts_manager_parity(tmp_path):
    cases = build_cases(tmp_path)

    def expected(c):
        if c["fn"] == "manager":
            return json.loads(json.dumps(run_manager(c["args"][0])))
        if c["fn"] == "entity_face":
            return json.loads(json.dumps(entity_face(c)))
        raise AssertionError(c["fn"])

    assert_parity(cases, expected, tmp_path, "dxf-fonts", "fonts_runner")
