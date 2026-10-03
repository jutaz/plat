# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: system font scan (TrueType name/OS/2 faces), best match and make_font vs Rust.

Hermetic: a fixture directory in ``tmp_path`` with copies of repository fonts, the
oracle (fontTools) and Rust scan the same files. Real system directories are only
compared by the font directory list.
"""

from __future__ import annotations

import json
import shutil

from ezdxf.fonts import font_manager as fmod

from ._bridge import REPO_ROOT, assert_parity
from .test_fonts_manager_parity import STROKE, run_manager

FONTS = REPO_ROOT / "fonts"
DEJAVU = FONTS / "dejavu-fonts-ttf-2.37" / "ttf"
LIBERATION = FONTS / "liberation-fonts-ttf-2.1.1"
OPEN_SANS = FONTS / "Open_Sans"

TTF_FILES = {
    "DejaVuSans.ttf": DEJAVU / "DejaVuSans.ttf",
    "DejaVuSans-Bold.ttf": DEJAVU / "DejaVuSans-Bold.ttf",
    "sub/DejaVuSans-Oblique.ttf": DEJAVU / "DejaVuSans-Oblique.ttf",
    "sub/DejaVuSerif-Italic.ttf": DEJAVU / "DejaVuSerif-Italic.ttf",
    "sub/deep/DejaVuSansMono.ttf": DEJAVU / "DejaVuSansMono.ttf",
    "LiberationSans-Regular.ttf": LIBERATION / "LiberationSans-Regular.ttf",
    "LiberationSans-BoldItalic.ttf": LIBERATION / "LiberationSans-BoldItalic.ttf",
    "UPPER.TTF": OPEN_SANS / "OpenSans-Italic.ttf",
    "OpenSans-Regular.ttf": OPEN_SANS / "OpenSans-Regular.ttf",
    "OpenSans-Light.ttf": OPEN_SANS / "OpenSans-Light.ttf",
    "raises-exception.ttf": FONTS / "corrupt_fonts_for_testing" / "raises-exception.ttf",
}
FAMILIES = ["DejaVu Sans", "dejavu", "DEJAVU SERIF", "Liberation Sans", "Liberation", "Open Sans", "Open", "Arial", "",
            "serif", "sans-serif", "monospace", "Dejavu Sans Mono", "raises"]
STYLES = ["Regular", "Italic", "Bold", "Oblique", "Bold Italic", "Light", "", "xyz"]


def make_dir(root, files):
    for rel, src in files.items():
        dst = root / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(src, dst)
    return root


def scenarios(tmp):
    full = make_dir(tmp / "full", TTF_FILES)
    (full / "notes.txt").write_text("x")
    (full / "bad.ttf").write_bytes(b"abc")
    (full / "empty.otf").write_bytes(b"")
    shutil.copy(STROKE / "kst32b.shx", full / "txt.shx")
    shutil.copy(STROKE / "kst32b.lff", full / "sub" / "standard.lff")
    single = make_dir(tmp / "single", {"OpenSans-Bold.ttf": OPEN_SANS / "OpenSans-Bold.ttf"})
    no_default = make_dir(tmp / "nodefault", {"OpenSans-Regular.ttf": OPEN_SANS / "OpenSans-Regular.ttf",
                                              "LiberationSans-Regular.ttf": LIBERATION / "LiberationSans-Regular.ttf"})
    shapes = (tmp / "shapes")
    shapes.mkdir()
    shutil.copy(STROKE / "kst32b.shx", shapes / "txt.shx")
    return {"full": full, "single": single, "no_default": no_default, "shapes": shapes, "empty": tmp / "missing"}


def probes():
    ops = [["len"], ["fallbacks"]]
    names = [p.rsplit("/", 1)[-1] for p in TTF_FILES] + ["dejavusans.TTF", "bad.ttf", "empty.otf", "nope.ttf", "txt.shx"]
    ops += [["has", n] for n in names]
    ops += [["face", n] for n in names]
    for fam in FAMILIES:
        for style in STYLES:
            for weight, italic in ((400, False), (700, True), (300, None)):
                ops.append(["best", fam, style, weight, 5, italic])
    for fam, style, weight in (("DejaVu Sans", "Bold", 700), ("Open Sans", "Italic", 400), ("Nope", "Regular", 400)):
        ops.append(["find_name", ["", fam, style, weight, 5]])
        ops.append(["find_name", ["LiberationSans-Regular.ttf", fam, style, weight, 5]])
    for name in ("DejaVuSans.ttf", "dejavusans-bold.ttf", "nope.ttf", "bad.ttf", "empty.otf", "UPPER.TTF", "txt.shx",
                 "txt", "standard.lff", "x.xyz", "OpenSans-Regular.ttf"):
        ops.append(["font", name, 2.5, 1.0, []])
    return ops


def test_fonts_scan_parity(tmp_path):
    dirs = scenarios(tmp_path)
    cases = []
    for key, d in dirs.items():
        for order in ("plain", "quoted", "twice"):
            folders = {"plain": [str(d)], "quoted": [f"'{d}'"], "twice": [str(d), str(d)]}[order]
            cases.append({"id": f"{key}/{order}", "fn": "manager", "args": [[["scan", folders]] + probes()]})
    cases.append({"id": "clear-rescan", "fn": "manager", "args": [
        [["scan", [str(dirs["full"])]], ["clear"], ["fallbacks"], ["scan", [str(dirs["single"])]]] + probes()]})
    cases.append({"id": "syn", "fn": "manager", "args": [
        [["scan", [str(dirs["full"])]], ["syn", True], ["len"], ["fallbacks"]]]})

    def expected(c):
        return json.loads(json.dumps(run_manager(c["args"][0])))

    assert_parity(cases, expected, tmp_path, "dxf-fonts", "fonts_runner")


def test_platform_font_dirs_documented():
    # The Rust list is copied from the oracle (Linux, macOS), keep both in sync.
    src = (REPO_ROOT / "rust" / "crates" / "dxf-fonts" / "src" / "font_scan.rs").read_text()
    for d in fmod.LINUX_FONT_DIRS + fmod.MACOS_FONT_DIRS:
        assert f'"{d}"' in src
    for d in fmod.WIN_FONT_DIRS[:1]:
        assert f'"{d}"' in src
