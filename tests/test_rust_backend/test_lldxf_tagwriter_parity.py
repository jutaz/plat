# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `TagWriter` / `TagCollector` low-level interface against Rust (dxf-lldxf).

Ports tests/test_00_dxf_low_level_structs/test_052_tag_writer.py (write_tag2,
write_tag, write_point_tag, write_str, write_anything for TagWriter and
TagCollector) plus `write_tags`/`write_vertex` and cast/error edge cases.
Cases are op-scripts over one writer; Rust returns [per-op results, output]
(output = written string or the collected tags).
Not ported: `BinaryTagWriter` (binary stream, not covered by test_052).
"""

from __future__ import annotations

from io import StringIO

from ezdxf.lldxf.tagwriter import TagCollector, TagWriter

from ._lldxf import check, new_cases, norm
from ._tags import freeze_tags, thaw

CASES, case = new_cases()

VERTEX = ["vertex", 10, [7.0, 8.0, 9.0]]
SCRIPTS = [
    ("text", [["write_tag2", 0, "SECTION"]]),
    ("text", [["write_tag", ["tag", 0, "SECTION"]]]),
    ("text", [["write_tag", VERTEX]]),
    ("text", [["write_tag", ["vertex", 10, [1.0, 2.0]]]]),
    ("text", [["write_str", " 10\n7.0\n 20\n8.0\n 30\n9.0\n"]]),
    ("text", [["write_str", "... writes just any nonsense ..."]]),
    ("text", [["write_tag2", 70, 5], ["write_tag2", 40, 2.5], ["write_tag2", 1, 7],
              ["write_tag2", 999, "c"], ["write_tag2", 1000, "x"], ["write_tag2", 1234, 1e-7]]),
    ("text", [["write_tags", [["tag", 0, "LINE"], VERTEX, ["binary", 310, "FFFF"], ["tag", 70, 3]]]]),
    ("text", [["write_vertex", 10, [1.0, 2.0, 3.0]], ["write_vertex", 11, [1, 2]],
              ["write_vertex", 10, []], ["write_vertex", 10, [0.1 + 0.2]]]),
    ("text", [["write_tag2", 5, None], ["write_tag2", 5, True]]),
    ("collector", [["write_tag2", 0, "SECTION"]]),
    ("collector", [["write_tag", ["tag", 0, "SECTION"]]]),
    ("collector", [["write_tag", VERTEX]]),
    ("collector", [["write_tag", ["binary", 310, "FFFF"]]]),
    ("collector", [["write_str", " 10\n7.0\n 20\n8.0\n 30\n9.0\n"]]),
    ("collector", [["write_str", "  0\nLINE\n 70\n5\n 40\n2.5\n"]]),
    ("collector", [["write_str", "  0\nLINE\n 70\nx\n"]]),
    ("collector", [["write_str", "  0\nLINE\n 70\n"]]),
    ("collector", [["write_tag2", 70, "5"], ["write_tag2", 70, "5.0"], ["write_tag2", 70, 5.7],
                   ["write_tag2", 40, "2.5"], ["write_tag2", 40, 3], ["write_tag2", 40, "x"],
                   ["write_tag2", 1, 42], ["write_tag2", 1, 2.5], ["write_tag2", 1, None]]),
    ("collector", [["write_tags", [["tag", 0, "LINE"], VERTEX, ["tag", 70, 3]]]]),
    ("collector", [["write_vertex", 10, [1.0, 2.0, 3.0]], ["write_vertex", 20, [4, "5"]]]),
]
for kind, ops in SCRIPTS:
    case("tagwriter_ops", kind, ops)


def _apply(w, op):
    name = op[0]
    if name == "write_tag2":
        w.write_tag2(op[1], op[2])
    elif name == "write_tag":
        w.write_tag(thaw(op[1]))
    elif name == "write_tags":
        w.write_tags([thaw(t) for t in op[1]])
    elif name == "write_str":
        w.write_str(op[1])
    elif name == "write_vertex":
        w.write_vertex(op[1], op[2])
    else:
        raise AssertionError(op)


def tagwriter_ops(kind, ops):
    stream = StringIO()
    w = TagWriter(stream) if kind == "text" else TagCollector()
    out = []
    for op in ops:
        try:
            _apply(w, op)
            out.append(None)
        except Exception as e:
            out.append({"error": type(e).__name__})
    out.append(stream.getvalue() if kind == "text" else freeze_tags(w.tags))
    return norm(out)


def test_tagwriter_matches_python(tmp_path):
    check(CASES, {"tagwriter_ops": tagwriter_ops}, tmp_path)
