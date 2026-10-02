# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: tests/test_10_issues/test_issue_749_text_layout.py against Rust.

Ported: `MTextParser(TEXT)` token stream (11 tokens, full token data and
contexts) through the dxf-tools `mtext` bridge, plus the upstream count.

MTextExplode (explode -> 7 entities with the real "DejaVuSansCondensed.ttf")
is ported with the `*monospace` font and compared in test_mtxpl_parity.py
(same MTEXT parser -> layout engine -> entity pipeline, bit-for-bit).

Not ported: the 7-entity count itself. Its word widths come from
`fonts.make_font(...)` -> `TrueTypeFont` (the oracle resolves the font through
the system font cache and measures glyph advances with fontTools); the Rust
workspace has no TrueType (cmap/hmtx) reader and no font cache, so the wrapped
line breaks for that font are machine/font dependent and cannot be reproduced.
"""

from __future__ import annotations

from ezdxf.tools.text import MTextParser

from ._bridge import assert_parity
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
