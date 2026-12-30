#!/usr/bin/env python3
#  Copyright (c) 2026, Manfred Moitzi
#  License: MIT License
"""Regenerate/check dxf-textlayout bidi Unicode tables (offline, deterministic).

Inputs (pinned versions):
  - UCD 17.0.0: DerivedBidiClass.txt, UnicodeData.txt  (class/mark tables)
  - UCD 16.0.0: BidiBrackets.txt, BidiMirroring.txt    (bracket/mirror tables)

The bracket/mirror tables must match upstream 5e3dc6c95 tools/_bidi.py.
Class/mark tables are derived from Unicode 17.0.0 (Python 3.15 local runtime);
Python 3.12 CI uses Unicode 15.0.0, so some code points differ (see --diff-15).

Usage:
  python tools/build_textlayout_bidi_tables.py \
    --ucd-17 /path/to/17.0.0/ucd --ucd-16 /path/to/16.0.0/ucd --check

  # byte-for-byte regeneration proof:
  python tools/build_textlayout_bidi_tables.py ... --emit > /tmp/a.rs
  python tools/build_textlayout_bidi_tables.py ... --emit > /tmp/b.rs
  diff -u /tmp/a.rs /tmp/b.rs

Unicode Character Database data:
Copyright © 1991-2025 Unicode, Inc. All rights reserved.
Unicode and the Unicode Logo are registered trademarks of Unicode, Inc.
SPDX-License-Identifier: Unicode-3.0
Terms: https://www.unicode.org/terms_of_use.html
"""
from __future__ import annotations

import argparse
import hashlib
import re
import sys
from pathlib import Path

BIDI_RS = Path(__file__).resolve().parents[1] / "rust/crates/dxf-textlayout/src/bidi.rs"

# Pinned input versions and SHA-256 checksums.
UCD_17 = "17.0.0"
UCD_16 = "16.0.0"
CHECKSUMS = {
    (UCD_17, "UnicodeData.txt"): "2e1efc1dcb59c575eedf5ccae60f95229f706ee6d031835247d843c11d96470c",
    (UCD_17, "extracted/DerivedBidiClass.txt"): "4867b4b7f0731ed1bfcd34cc6251211ff1542541fce0734b6fbda139ee80b3a4",
    (UCD_16, "BidiBrackets.txt"): "b8f32554c6f658821fb0ee742d21c5b1f2086b9bf13071fed04894b022f93d67",
    (UCD_16, "BidiMirroring.txt"): "d7afdadd1bbd66f5a663ac0e8f7958f18fd9491fc0bc59ec5877cb82db71db7d",
}

BC = ["AL","AN","B","BN","CS","EN","ES","ET","FSI","LRE","LRI","LRO","NSM","ON","PDF","PDI","R","RLE","RLI","RLO","S","WS"]
BC_INDEX = {name: i for i, name in enumerate(BC)}
LONG = {
    "Left_To_Right":"L","Right_To_Left":"R","Arabic_Letter":"AL",
    "European_Number":"EN","European_Separator":"ES","European_Terminator":"ET",
    "Arabic_Number":"AN","Common_Separator":"CS","Nonspacing_Mark":"NSM",
    "Boundary_Neutral":"BN","Paragraph_Separator":"B","Segment_Separator":"S",
    "White_Space":"WS","Other_Neutral":"ON",
    "Left_To_Right_Embedding":"LRE","Left_To_Right_Override":"LRO",
    "Right_To_Left_Embedding":"RLE","Right_To_Left_Override":"RLO",
    "Pop_Directional_Format":"PDF","Left_To_Right_Isolate":"LRI",
    "Right_To_Left_Isolate":"RLI","First_Strong_Isolate":"FSI",
    "Pop_Directional_Isolate":"PDI",
}
for _v in list(LONG.values()):
    LONG[_v] = _v


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 16), b""):
            h.update(chunk)
    return h.hexdigest()


def resolve_ucd_file(root: Path, name: str) -> Path:
    # Accept either <root>/name or <root>/extracted/name etc as passed.
    p = root / name
    if p.is_file():
        return p
    # also try basename directly under root
    p2 = root / Path(name).name
    if p2.is_file():
        return p2
    raise FileNotFoundError(f"missing {name} under {root}")


def verify_checksum(path: Path, version: str, name: str) -> None:
    expected = CHECKSUMS.get((version, name))
    if expected is None:
        return
    actual = sha256(path)
    if actual != expected:
        raise SystemExit(
            f"checksum mismatch for {path} ({version} {name}):\n"
            f"  expected {expected}\n  actual   {actual}"
        )


def parse_derived_bidi_class(path: Path) -> list[tuple[int, int, int]]:
    explicit: list[tuple[int, int, str]] = []
    missing: list[tuple[int, int, str]] = []
    for raw in path.read_text(encoding="utf-8").splitlines():
        m = re.match(r"^#?\s*@missing:\s*([0-9A-F]+)\.\.([0-9A-F]+)\s*;\s*([A-Za-z_]+)", raw)
        if m:
            missing.append((int(m.group(1), 16), int(m.group(2), 16), LONG[m.group(3)]))
            continue
        line = raw.split("#")[0].strip()
        if not line:
            continue
        m = re.match(r"^([0-9A-F]+)(?:\.\.([0-9A-F]+))?\s*;\s*([A-Z]+)", line)
        if m:
            start = int(m.group(1), 16)
            end = int(m.group(2), 16) if m.group(2) else start
            explicit.append((start, end, m.group(3)))
    arr = ["L"] * 0x110000
    for s, e, c in missing:
        for cp in range(s, min(e, 0x10FFFF) + 1):
            arr[cp] = c
    for s, e, c in explicit:
        for cp in range(s, e + 1):
            arr[cp] = c
    ranges: list[tuple[int, int, int]] = []
    start = None
    prev_name = None
    prev_cp = None
    for cp in range(0x110000):
        name = arr[cp]
        if name == "L":
            if start is not None:
                ranges.append((start, prev_cp, BC_INDEX[prev_name]))
                start = None
            prev_cp = cp
            continue
        if start is None:
            start = cp
            prev_name = name
            prev_cp = cp
        elif name == prev_name and cp == prev_cp + 1:
            prev_cp = cp
        else:
            ranges.append((start, prev_cp, BC_INDEX[prev_name]))
            start = cp
            prev_name = name
            prev_cp = cp
    if start is not None:
        ranges.append((start, prev_cp, BC_INDEX[prev_name]))
    return ranges

def parse_combining_mark_ranges(path: Path) -> list[tuple[int, int]]:
    marks: list[int] = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        parts = line.split(";")
        cp = int(parts[0], 16)
        cat = parts[2]
        if cat in ("Mn", "Mc", "Me"):
            marks.append(cp)
    marks.sort()
    ranges: list[tuple[int, int]] = []
    for cp in marks:
        if not ranges or cp != ranges[-1][1] + 1:
            ranges.append((cp, cp))
        else:
            ranges[-1] = (ranges[-1][0], cp)
    return ranges


def parse_bidi_brackets(path: Path) -> list[tuple[int, int]]:
    # BidiBrackets.txt: only 'o' (open) entries define pairs; close is the second field.
    pairs: list[tuple[int, int]] = []
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.split("#")[0].strip()
        if not line:
            continue
        fields = [f.strip() for f in line.split(";")]
        if len(fields) < 3:
            continue
        opener, closer, kind = fields[0], fields[1], fields[2]
        if kind != "o":
            continue
        pairs.append((int(opener, 16), int(closer, 16)))
    # preserve file order (matches Unicode file / upstream)
    return pairs


def parse_bidi_mirroring(path: Path) -> list[tuple[int, int]]:
    # BidiMirroring.txt gives mirrored glyph pairs (both directions listed? no, one per line).
    # Upstream builds _EXTRA_MIRROR_PAIRS as the symmetric mirroring pairs excluding brackets.
    pairs: list[tuple[int, int]] = []
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.split("#")[0].strip()
        if not line:
            continue
        fields = [f.strip() for f in line.split(";")]
        if len(fields) < 2:
            continue
        a = int(fields[0], 16)
        b = int(fields[1], 16)
        pairs.append((a, b))
    return pairs


def build_extra_mirror_pairs(brackets: list[tuple[int, int]], mirroring: list[tuple[int, int]]) -> list[tuple[int, int]]:
    bracket_set = set()
    for a, b in brackets:
        bracket_set.add((a, b))
        bracket_set.add((b, a))
    # mirroring file lists one mapping per line; keep only non-bracket pairs, one direction.
    seen = set()
    out: list[tuple[int, int]] = []
    for a, b in mirroring:
        if (a, b) in bracket_set:
            continue
        key = (min(a, b), max(a, b))
        if key in seen:
            continue
        seen.add(key)
        out.append((a, b))
    return out


def fmt_hex(v: int) -> str:
    return f"0x{v:04X}"


def emit_bidi_ranges(ranges: list[tuple[int, int, int]]) -> str:
    lines = [
        "// merged bidi class ranges: (start, end, class)",
        "const BC: &[&str] = &[",
        '    "AL", "AN", "B", "BN", "CS", "EN", "ES", "ET", "FSI", "LRE", "LRI", "LRO", "NSM", "ON", "PDF",',
        '    "PDI", "R", "RLE", "RLI", "RLO", "S", "WS",',
        "];",
        "static BIDI_RANGES: &[(u32, u32, u8)] = &[",
    ]
    for s, e, c in ranges:
        lines.append(f"    ({fmt_hex(s)}, {fmt_hex(e)}, {c}),")
    lines.append("];")
    return "\n".join(lines) + "\n"


def emit_combining_mark_ranges(ranges: list[tuple[int, int]]) -> str:
    lines = ["static COMBINING_MARK_RANGES: &[(u32, u32)] = &["]
    for s, e in ranges:
        lines.append(f"    ({fmt_hex(s)}, {fmt_hex(e)}),")
    lines.append("];")
    return "\n".join(lines) + "\n"


def emit_bracket_pairs(pairs: list[tuple[int, int]]) -> str:
    lines = ["fn bracket_pairs() -> &'static [(u32, u32)] {", "    // 64 pairs from Unicode 16.0.0 BidiBrackets.txt", "    &["]
    for a, b in pairs:
        lines.append(f"        ({fmt_hex(a)}, {fmt_hex(b)}),")
    lines.append("    ]")
    lines.append("}")
    return "\n".join(lines) + "\n"


def emit_extra_mirror_pairs(pairs: list[tuple[int, int]]) -> str:
    lines = ["fn extra_mirror_pairs() -> &'static [(u32, u32)] {", "    &["]
    for a, b in pairs:
        lines.append(f"        ({fmt_hex(a)}, {fmt_hex(b)}),")
    lines.append("    ]")
    lines.append("}")
    return "\n".join(lines) + "\n"

def build_generated(ucd17: Path, ucd16: Path) -> dict[str, object]:
    dbc = resolve_ucd_file(ucd17, "extracted/DerivedBidiClass.txt")
    udata = resolve_ucd_file(ucd17, "UnicodeData.txt")
    verify_checksum(dbc, UCD_17, "extracted/DerivedBidiClass.txt")
    verify_checksum(udata, UCD_17, "UnicodeData.txt")
    bidi_ranges = parse_derived_bidi_class(dbc)
    mark_ranges = parse_combining_mark_ranges(udata)

    brackets_path = resolve_ucd_file(ucd16, "BidiBrackets.txt")
    mirroring_path = resolve_ucd_file(ucd16, "BidiMirroring.txt")
    verify_checksum(brackets_path, UCD_16, "BidiBrackets.txt")
    verify_checksum(mirroring_path, UCD_16, "BidiMirroring.txt")
    brackets = parse_bidi_brackets(brackets_path)
    mirroring = parse_bidi_mirroring(mirroring_path)
    extra = build_extra_mirror_pairs(brackets, mirroring)

    return {
        "bidi_ranges": bidi_ranges,
        "mark_ranges": mark_ranges,
        "brackets": brackets,
        "extra_mirrors": extra,
        "bidi_ranges_text": emit_bidi_ranges(bidi_ranges),
        "combining_mark_ranges_text": emit_combining_mark_ranges(mark_ranges),
        "bracket_pairs_text": emit_bracket_pairs(brackets),
        "extra_mirror_pairs_text": emit_extra_mirror_pairs(extra),
    }


def _extract_tuples(text: str, pattern: str) -> list[tuple[int, ...]]:
    return [tuple(int(x, 0) for x in m.groups()) for m in re.finditer(pattern, text)]


def check_against_bidi_rs(gen: dict[str, object]) -> list[str]:
    text = BIDI_RS.read_text(encoding="utf-8")
    errors: list[str] = []

    m = re.search(r"static BIDI_RANGES: &\[\(u32, u32, u8\)\] = &\[(.*?)\];", text, re.S)
    if not m:
        errors.append("bidi_ranges: not found")
    else:
        actual = [(int(a, 16), int(b, 16), int(c)) for a, b, c in re.findall(r"\(0x([0-9A-Fa-f]+), 0x([0-9A-Fa-f]+), (\d+)\)", m.group(1))]
        if actual != gen["bidi_ranges"]:
            errors.append(f"bidi_ranges: mismatch (actual {len(actual)} vs expected {len(gen['bidi_ranges'])})")

    m = re.search(r"static COMBINING_MARK_RANGES: &\[\(u32, u32\)\] = &\[(.*?)\];", text, re.S)
    if not m:
        errors.append("combining_mark_ranges: not found")
    else:
        actual = [(int(a, 16), int(b, 16)) for a, b in re.findall(r"\(0x([0-9A-Fa-f]+), 0x([0-9A-Fa-f]+)\)", m.group(1))]
        if actual != gen["mark_ranges"]:
            errors.append(f"combining_mark_ranges: mismatch (actual {len(actual)} vs expected {len(gen['mark_ranges'])})")

    m = re.search(r"fn bracket_pairs\(\) -> &'static \[\(u32, u32\)\] \{.*?&\[(.*?)\]\s*\}", text, re.S)
    if not m:
        errors.append("bracket_pairs: not found")
    else:
        actual = [(int(a, 16), int(b, 16)) for a, b in re.findall(r"\(0x([0-9A-Fa-f]+), 0x([0-9A-Fa-f]+)\)", m.group(1))]
        if actual != gen["brackets"]:
            errors.append(f"bracket_pairs: mismatch (actual {len(actual)} vs expected {len(gen['brackets'])})")

    m = re.search(r"fn extra_mirror_pairs\(\) -> &'static \[\(u32, u32\)\] \{.*?&\[(.*?)\]\s*\}", text, re.S)
    if not m:
        errors.append("extra_mirror_pairs: not found")
    else:
        actual = [(int(a, 16), int(b, 16)) for a, b in re.findall(r"\(0x([0-9A-Fa-f]+), 0x([0-9A-Fa-f]+)\)", m.group(1))]
        if actual != gen["extra_mirrors"]:
            errors.append(f"extra_mirror_pairs: mismatch (actual {len(actual)} vs expected {len(gen['extra_mirrors'])})")

    # also verify bidi.rs contains the license notice
    if "SPDX-License-Identifier: Unicode-3.0" not in text:
        errors.append("bidi.rs: missing Unicode-3.0 license notice")
    if "DerivedBidiClass.txt" not in text:
        errors.append("bidi.rs: missing DerivedBidiClass.txt provenance")
    return errors


def emit_all(gen: dict[str, object]) -> str:
    # Deterministic concatenation used for byte-for-byte regeneration proof.
    return (
        str(gen["bidi_ranges_text"])
        + "\n"
        + str(gen["combining_mark_ranges_text"])
        + "\n"
        + str(gen["bracket_pairs_text"])
        + "\n"
        + str(gen["extra_mirror_pairs_text"])
    )


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--ucd-17", type=Path, required=True, help="Path to Unicode 17.0.0 ucd directory (contains UnicodeData.txt and extracted/DerivedBidiClass.txt)")
    p.add_argument("--ucd-16", type=Path, required=True, help="Path to Unicode 16.0.0 ucd directory (contains BidiBrackets.txt and BidiMirroring.txt)")
    p.add_argument("--check", action="store_true", help="Check bidi.rs tables match generated output")
    p.add_argument("--emit", action="store_true", help="Emit generated Rust table block to stdout")
    p.add_argument("--diff-15", type=Path, help="Optional Unicode 15.0.0 ucd dir to report class/mark differences (Python 3.12 parity)")
    args = p.parse_args()

    gen = build_generated(args.ucd_17, args.ucd_16)

    if args.emit:
        sys.stdout.write(emit_all(gen))

    if args.diff_15:
        dbc15 = resolve_ucd_file(args.diff_15, "extracted/DerivedBidiClass.txt")
        udata15 = resolve_ucd_file(args.diff_15, "UnicodeData.txt")
        r15 = parse_derived_bidi_class(dbc15)
        r17 = parse_derived_bidi_class(resolve_ucd_file(args.ucd_17, "extracted/DerivedBidiClass.txt"))
        m15 = parse_combining_mark_ranges(udata15)
        m17 = parse_combining_mark_ranges(resolve_ucd_file(args.ucd_17, "UnicodeData.txt"))
        print(f"class ranges: 15.0.0={len(r15)} 17.0.0={len(r17)} same={r15==r17}")
        print(f"mark ranges:  15.0.0={len(m15)} 17.0.0={len(m17)} same={m15==m17}")
        # summarize codepoint diffs
        def expand(ranges):
            arr = ['L'] * 0x110000
            for s,e,c in ranges:
                name = BC[c]
                for cp in range(s,e+1): arr[cp]=name
            return arr
        a15 = expand(r15); a17 = expand(r17)
        diffs=[]
        for cp,(x,y) in enumerate(zip(a15,a17)):
            if x!=y: diffs.append((cp,x,y))
        print(f"class codepoint diffs: {len(diffs)}")
        def marks_set(ranges):
            s=set()
            for a,b in ranges: s.update(range(a,b+1))
            return s
        s15=marks_set(m15); s17=marks_set(m17)
        print(f"mark codepoint diffs: +{len(s17-s15)} -{len(s15-s17)}")

    if args.check:
        errors = check_against_bidi_rs(gen)
        if errors:
            for e in errors:
                print(e, file=sys.stderr)
            return 1
        print("textlayout bidi tables: OK (match pinned UCD 17.0.0 class/mark + 16.0.0 brackets/mirrors)")
    elif not args.emit and not args.diff_15:
        # default to check
        errors = check_against_bidi_rs(gen)
        if errors:
            for e in errors:
                print(e, file=sys.stderr)
            return 1
        print("textlayout bidi tables: OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
