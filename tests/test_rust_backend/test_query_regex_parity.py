# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: Python `re` subset behind the `?` / `!?` query relations
(`Relation.__init__`: `re.compile(value + "$", IGNORECASE?).match(text)`,
mirrors test_308 `test_match_regex*` and test_309 regex relations) against
the Rust backtracking engine `pure_tools::pyre`.

* `re_match`: raw pattern x texts, with/without IGNORECASE; compile errors
  cross as `{"error": "error"}` (`re.error`).
* `qmatch`: `entity_matcher` with `?` / `!?` relations on stand-in entities.

Known divergence: `\\d` is ASCII-only in Rust (Python matches every Unicode
`Nd`); the test texts stay ASCII for digits.
Not wired here: `EntityQuery.match()` through the layout runner
(`query::match_pattern` exists in dxf-doc, `layout_runner.rs` has no step).
"""

from __future__ import annotations

import random
import re

from ezdxf import query as q

from ._bridge import assert_parity
from .test_pure_tools_parity import ENTS, _Entity

CASES: list[dict] = []

TEXTS = [
    "",
    "a",
    "ab",
    "abc",
    "lay_lines",
    "lay_text",
    "LAY_LINES",
    "0",
    "Layer 1",
    "aaa",
    "abab",
    "a.c",
    "a\nb",
    "x1y22",
    "Construction",
    "foo_bar-baz",
    "ÄÖÜ",
    "äöü",
    "  ",
    "a b",
    "hello world",
    "AbC",
    "123",
    "a+b",
    "a|b",
]

PATTERNS = [
    "lay_.*",
    "LaY_.*",
    "lay",
    ".*",
    "",
    "a",
    "a*",
    "a+",
    "a?",
    "a{2}",
    "a{2,}",
    "a{,2}",
    "a{1,2}",
    "a{",
    "a{x}",
    "a{1,2",
    "(ab)+",
    "(?:ab)*",
    "(a|b)*c",
    "a|b",
    "a|",
    "|a",
    "^a",
    "a$",
    "^$",
    "[a-c]+",
    "[^a-c]+",
    "[]a]",
    "[a-]",
    "[-a]",
    r"[\d_]+",
    r"\d+",
    r"\D+",
    r"\w+",
    r"\W+",
    r"\s",
    r"\S+",
    r"a\.c",
    r"a\+b",
    r"a\|b",
    r"\bhello",
    r"hello\b",
    r"\Bello",
    r"(a)\1",
    r"(ab)\1",
    r"(?P<x>a)(?P=x)",
    "a.c",
    "a.*?c",
    "a*?",
    "a+?b",
    "a++",
    "a*+a",
    "(?=a)a",
    "(?!a).",
    "(?<=a)b",
    "(?<!a)b",
    "(?i)abc",
    "(?s)a.b",
    "a.b",
    "(?i:a)b",
    r"\x41",
    r"\u00c4",
    r"\n",
    "(",
    ")",
    "a)",
    "(a",
    "[a",
    "*a",
    "+",
    "?",
    "a**",
    "a{2}{3}",
    "(?P<1>a)",
    r"\1",
    "[b-a]",
    r"\q",
    "(?z)",
    "x*y*z*",
    "(a*)*",
    "(a*)+",
    "(a|ab)(c|bcd)?",
    "[a-zA-Z_]+[0-9]*",
    r"[\w ]+",
    "foo.bar",
    "(foo|bar)_?(bar|baz)?",
    "$",
    "^",
    "a^",
    "$a",
    "(?#comment)a",
    "a#b",
    "a b",
    "(?:)",
    "()",
]

# deterministic random patterns over a small alphabet
_rng = random.Random(1234)
_atoms = ["a", "b", "c", ".", "[ab]", "[^a]", r"\w", r"\d", "x", "(a|b)", "(?:ab)", "_"]
_quants = ["", "", "", "*", "+", "?", "*?", "+?", "{1,2}", "{2}", "{0,1}"]


def _random_pattern() -> str:
    n = _rng.randint(1, 5)
    out = "".join(_rng.choice(_atoms) + _rng.choice(_quants) for _ in range(n))
    if _rng.random() < 0.15:
        out = "^" + out
    if _rng.random() < 0.15:
        out += "$"
    if _rng.random() < 0.15:
        out = out + "|" + _rng.choice(_atoms)
    return out


PATTERNS += [_random_pattern() for _ in range(250)]

for pat in PATTERNS:
    for ic in (False, True):
        CASES.append({"id": f"re:{len(CASES)}", "fn": "re_match", "args": [pat, TEXTS, ic]})

QUERIES = [
    '*[layer ? "lay_.*"]',
    '*[layer ? "LaY_.*"]i',
    '* !TEXT[layer ? "lay_.*"]',
    '*[layer !? "lay_.*"]',
    '*[layer !? "LAY"]i',
    '*[layer ? "0"]',
    '*[layer ? "[a-"]',
    '*[layer ? "(a"]',
    '*[layer ? "a" & color==1]',
    '*[layer ? "(" | color==1]',
    '*[color ? "1"]',
    '*[color ? "("]',
    '*[missing ? "("]',
    "*[layer ? 1]",
    '*[layer ? "Construction$"]',
    "*[layer ? 'C.*n']",
    '*[!(layer ? "lay.*")]',
]
for s in QUERIES:
    CASES.append({"id": f"qm:{len(CASES)}", "fn": "qmatch", "args": [s, ENTS]})


def python_expected(c: dict):
    try:
        if c["fn"] == "re_match":
            pattern, texts, ic = c["args"]
            regex = re.compile(pattern, flags=re.IGNORECASE if ic else 0)
            return [regex.match(t) is not None for t in texts]
        m = q.entity_matcher(c["args"][0])
        return [m(_Entity(e)) for e in c["args"][1]]
    except Exception as e:  # noqa: BLE001 - oracle error names cross the bridge
        return {"error": type(e).__name__}


def test_query_regex_matches_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, "dxf-tools", "tools_runner")
