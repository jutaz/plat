# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: tests/test_10_issues/test_issue_749_text_layout.py against Rust.

Ported: `MTextParser(TEXT)` token stream (11 tokens, full token data and
contexts) through the dxf-tools `mtext` bridge, plus the upstream count.

MTextExplode (explode -> 7 entities with the real "DejaVuSansCondensed.ttf")
is ported with the `*monospace` font and compared in test_mtxpl_parity.py
(same MTEXT parser -> layout engine -> entity pipeline, bit-for-bit).

Ported too: the 7-entity count (6 exploded TEXT entities + the destroyed MTEXT,
which `len(msp)` still counts). In this environment the oracle resolves the
`\\fDIN OT` face (not installed) through `find_font_file_name` to the fallback
"DejaVuSansCondensed.ttf" (word/space widths) and the Standard style font
("txt") to "DejaVuSans.ttf" (width estimate, `Textstyle.make_font`). The Rust
runner receives these two file names plus their absolute paths in the `ttf`
spec entry, taken from the oracle's font manager, and measures with
`CachedFont` (glyph advances). The name-to-file resolution itself is compared
in test_fonts_scan_parity.py; the metrics path is compared here.
"""

from __future__ import annotations

import ezdxf
from ezdxf.addons import MTextExplode
from ezdxf.fonts import fonts
from ezdxf.tools.text import MTextParser

from ._bridge import assert_parity, run_rust_runner
from .test_mtxpl_parity import entity_record
from .test_mtext_tools_parity import python_expected

TEXT = r"{\fDIN OT|b0|i0|c0|p34;Abbruch Infoschild\PNotaus Einbindung\P\pxi-3,l4,t4;ehem.^IStaubsauger}"

CASES = [
    {"id": f"parse:{i}", "fn": "mtext", "args": ["parse", text, flag]}
    for i, (text, flag) in enumerate([(TEXT, False), (TEXT, True)])
]


def test_upstream_token_count():
    assert len(list(MTextParser(TEXT))) == 11


def test_issue_749_parse_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-tools", "tools_runner")


def _font_path(name):
    return str(fonts.font_manager._font_cache.get(name, fonts.font_manager.fallback_font_name()).file_path)


def _explode_oracle():
    doc = ezdxf.new()
    msp = doc.modelspace()
    mtext = msp.add_mtext(TEXT)
    mtext.text = TEXT
    ex = MTextExplode(msp)
    ex.explode(mtext, destroy=True)
    ents = [entity_record(e) for e in msp]
    # len(msp) also counts the destroyed MTEXT (the entity space drops it lazily)
    assert len(msp) == 7
    styles = {n: [f.family, f.is_italic, f.is_bold] for n, f in ex._required_text_styles.items()}
    return doc, mtext, {"entities": ents, "styles": styles}


def test_explode_mtext_matches_python(tmp_path):
    doc, mtext, want = _explode_oracle()
    assert len(want["entities"]) == 6

    word_ttf = fonts.find_font_file_name(fonts.FontFace(family="DIN OT", style="Regular", weight=400))
    style_ttf = doc.styles.get("Standard").make_font(2.5).name
    spec = {
        "content": TEXT,
        "char_height": 2.5,
        "font_face": {"family": "DejaVu Sans Condensed", "style": "Regular", "weight": 400},
        "ttf": {
            "word": word_ttf,
            "style": style_ttf,
            "paths": {word_ttf: _font_path(word_ttf), style_ttf: _font_path(style_ttf)},
        },
    }
    got = run_rust_runner(
        [{"id": "x:0", "fn": "mtxpl_explode", "args": [spec]}], tmp_path, "dxf-addons4", "addons4_runner"
    )
    assert word_ttf == "DejaVuSansCondensed.ttf"
    assert len(got["x:0"]["entities"]) + 1 == 7  # + the destroyed MTEXT, see _explode_oracle
    assert got["x:0"] == want
