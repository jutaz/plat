# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: DXF file front end (encoding, taggers, tag compiler, structure
loader, DXF info) evaluated against Rust on the repo's real-world DXF corpus
plus synthetic error cases.

Python is the oracle: `readfile()`'s pipeline pieces from `lldxf/tagger.py`,
`lldxf/loader.py` and `lldxf/validator.py`; Rust recomputes them from the raw
bytes on disk and both sides reduce to the same summary (per-section entity
and tag counts plus a sha256 of the re-written DXF text).
"""

from __future__ import annotations

import glob
import hashlib
import io

import pytest

from ezdxf.lldxf import loader, tagger, types
from ezdxf.lldxf.const import DXFStructureError
from ezdxf.lldxf.validator import (
    binary_dxf_info,
    dxf_info,
    is_binary_dxf_file,
    is_dxf_file,
)
from ezdxf.filemanagement import dxf_file_info

from ._bridge import REPO_ROOT, assert_parity

PKG = "dxf-codec"
BIN = "file_runner"


def corpus() -> list[str]:
    found = set()
    for pattern in ("examples_dxf/*", "integration_tests/data/*"):
        for name in glob.glob(str(REPO_ROOT / pattern)):
            if name.lower().endswith(".dxf"):
                found.add(name)
    return sorted(found)


def digest_entities(entities) -> str:
    h = hashlib.sha256()
    for entity in entities:
        for tag in entity:
            h.update(tag.dxfstr().encode("utf-8"))
    return h.hexdigest()


def summarize(sections) -> list:
    out = []
    for name, entities in sections.items():
        out.append(
            [
                name,
                {
                    "entities": len(entities),
                    "tags": sum(len(e) for e in entities),
                    "sha256": digest_entities(entities),
                },
            ]
        )
    return out


def info_json(info) -> dict:
    return {
        "release": info.release,
        "version": info.version,
        "encoding": info.encoding,
        "handseed": info.handseed,
        "insert_units": info.insert_units,
        "insert_base": [float(v) for v in info.insert_base],
    }


def structure_of_file(path: str) -> list:
    if is_binary_dxf_file(path):
        with open(path, "rb") as fp:
            data = fp.read()
        return summarize(
            loader.load_dxf_structure(
                tagger.tag_compiler(tagger.binary_tags_loader(data))
            )
        )
    if not is_dxf_file(path):
        raise IOError(path)
    info = dxf_file_info(path)
    with open(path, mode="rt", encoding=info.encoding, errors="surrogateescape") as fp:
        return summarize(
            loader.load_dxf_structure(tagger.tag_compiler(tagger.ascii_tags_loader(fp)))
        )


def info_of_file(path: str) -> dict:
    if is_binary_dxf_file(path):
        with open(path, "rb") as fp:
            return info_json(binary_dxf_info(fp.read()))
    return info_json(dxf_file_info(path))


def text_stream(text: str) -> io.StringIO:
    # newline=None: universal newlines like open(..., "rt") in readfile()
    return io.StringIO(text, newline=None)


def structure_of_text(text: str, ignore_missing_eof: bool = False) -> list:
    stream = text_stream(text)
    return summarize(
        loader.load_dxf_structure(
            tagger.tag_compiler(tagger.ascii_tags_loader(stream)),
            ignore_missing_eof=ignore_missing_eof,
        )
    )


def run_case(case: dict):
    op = case["op"]
    try:
        if op == "file_structure":
            return {"ok": structure_of_file(case["path"])}
        if op == "file_info":
            return {"ok": info_of_file(case["path"])}
        if op == "text_structure":
            return {
                "ok": structure_of_text(
                    case["text"], case.get("ignore_missing_eof", False)
                )
            }
        if op == "text_info":
            return {"ok": info_json(dxf_info(text_stream(case["text"])))}
        if op == "is_dxf_text":
            from ezdxf.lldxf.validator import is_dxf_stream

            return {"ok": is_dxf_stream(text_stream(case["text"]))}
        if op == "binary_structure":
            data = bytes.fromhex(case["hex"])
            return {
                "ok": summarize(
                    loader.load_dxf_structure(
                        tagger.tag_compiler(tagger.binary_tags_loader(data)),
                        ignore_missing_eof=case.get("ignore_missing_eof", False),
                    )
                )
            }
    except Exception as e:  # noqa: BLE001 - the bridge compares type names
        return {"error": type(e).__name__}
    raise AssertionError(f"unknown op {op}")


def lines(*pairs) -> str:
    return "".join(f"{code:>3}\n{value}\n" for code, value in pairs)


MINIMAL = lines(
    (0, "SECTION"),
    (2, "HEADER"),
    (9, "$ACADVER"),
    (1, "AC1027"),
    (0, "ENDSEC"),
    (0, "SECTION"),
    (2, "ENTITIES"),
    (0, "LINE"),
    (10, "1.0"),
    (20, "2.0"),
    (30, "3.0"),
    (0, "ENDSEC"),
    (0, "EOF"),
)

TEXT_CASES = {
    "minimal": MINIMAL,
    "crlf": MINIMAL.replace("\n", "\r\n"),
    "cr-only": MINIMAL.replace("\n", "\r"),
    "no-trailing-newline": MINIMAL.rstrip("\n"),
    "comments-skipped": "999\ncomment\n" + MINIMAL,
    "tags-before-section": lines((0, "JUNK"), (5, "ABC")) + MINIMAL,
    "tags-between-sections": MINIMAL.replace(
        lines((0, "ENDSEC"), (0, "SECTION"), (2, "ENTITIES")),
        lines((0, "ENDSEC"), (0, "JUNK"), (0, "SECTION"), (2, "ENTITIES")),
    ),
    "missing-endsec": lines((0, "SECTION"), (2, "HEADER"), (0, "SECTION"), (0, "EOF")),
    "endsec-without-section": lines((0, "ENDSEC"), (0, "EOF")),
    "missing-section-name": lines((0, "SECTION"), (70, "1"), (0, "ENDSEC"), (0, "EOF")),
    "missing-eof": MINIMAL.replace(lines((0, "EOF")), ""),
    "double-eof": MINIMAL + lines((0, "EOF")),
    "data-after-eof-ignored": MINIMAL + "garbage\nmore\n",
    "duplicate-section": MINIMAL.replace(lines((0, "EOF")), "")
    + lines((0, "SECTION"), (2, "ENTITIES"), (0, "POINT"), (0, "ENDSEC"), (0, "EOF")),
    "bad-group-code": "abc\nSECTION\n",
    "empty-group-code-line": "\n\n",
    "bad-float": lines((0, "SECTION"), (2, "ENTITIES"), (0, "LINE"), (10, "x"), (20, "1"), (0, "ENDSEC"), (0, "EOF")),
    "bad-int": lines((0, "SECTION"), (2, "ENTITIES"), (0, "LINE"), (70, "x"), (0, "ENDSEC"), (0, "EOF")),
    "proe-int-as-float": lines((0, "SECTION"), (2, "ENTITIES"), (0, "LINE"), (70, "1.0"), (0, "ENDSEC"), (0, "EOF")),
    "proe-int-inf": lines((0, "SECTION"), (2, "ENTITIES"), (0, "LINE"), (70, "inf"), (0, "ENDSEC"), (0, "EOF")),
    "missing-y": lines((0, "SECTION"), (2, "ENTITIES"), (0, "LINE"), (10, "1"), (30, "3"), (0, "ENDSEC"), (0, "EOF")),
    "point-2d": lines((0, "SECTION"), (2, "ENTITIES"), (0, "LINE"), (10, "1"), (20, "2"), (0, "ENDSEC"), (0, "EOF")),
    "point-then-eof": lines((0, "SECTION"), (2, "ENTITIES"), (0, "LINE"), (10, "1"), (20, "2")),
    "x-then-eof": lines((0, "SECTION"), (2, "ENTITIES"), (0, "LINE"), (10, "1")),
    "z-only-after-y": lines((0, "SECTION"), (2, "ENTITIES"), (0, "LINE"), (10, "1"), (20, "2"), (30, "3"), (11, "4"), (21, "5"), (0, "ENDSEC"), (0, "EOF")),
    "binary-hex": lines((0, "SECTION"), (2, "ENTITIES"), (0, "X"), (310, "0a0B"), (0, "ENDSEC"), (0, "EOF")),
    "binary-hex-invalid": lines((0, "SECTION"), (2, "ENTITIES"), (0, "X"), (310, "zz"), (0, "ENDSEC"), (0, "EOF")),
    "code0-whitespace": lines((0, " SECTION "), (2, "ENTITIES"), (0, "ENDSEC "), (0, "EOF ")),
    "exponent-floats": lines((0, "SECTION"), (2, "ENTITIES"), (0, "X"), (40, "1e-05"), (41, "1.5E+20"), (42, "1e16"), (43, "123456789012345678"), (44, "0.0001"), (45, "-0.0"), (46, "1e15"), (0, "ENDSEC"), (0, "EOF")),
    "eof-with-trailing-space-continues": lines((0, "SECTION"), (2, "ENTITIES"), (0, "ENDSEC")) + "  0\nEOF \n  0\nEOF\n",
    "whitespace-in-values": lines((0, "SECTION"), (2, "ENTITIES"), (0, "X"), (1, "  padded  "), (70, " 5 "), (40, " 2.5 "), (0, "ENDSEC"), (0, "EOF")),
    "thumbnail-section": MINIMAL.replace(
        lines((0, "EOF")),
        lines((0, "SECTION"), (2, "THUMBNAILIMAGE"), (90, "4"), (310, "00FF"), (0, "ENDSEC"), (0, "EOF")),
    ),
    "dxf-with-only-eof": lines((0, "EOF")),
    "empty": "",
}

INFO_TEXTS = {
    "info-minimal": MINIMAL,
    "info-full": lines(
        (0, "SECTION"), (2, "HEADER"),
        (9, "$ACADVER"), (1, "AC1015"),
        (9, "$DWGCODEPAGE"), (3, "ANSI_1251"),
        (9, "$INSBASE"), (10, "1.5"), (20, "2.5"), (30, "3.5"),
        (9, "$INSUNITS"), (70, "4"),
        (9, "$HANDSEED"), (5, "FF"),
        (0, "ENDSEC"), (0, "EOF"),
    ),
    "info-insbase-2d": lines(
        (0, "SECTION"), (2, "HEADER"),
        (9, "$INSBASE"), (10, "1.5"), (20, "2.5"),
        (9, "$ACADVER"), (1, "AC1009"),
        (0, "ENDSEC"), (0, "EOF"),
    ),
    "info-no-header": lines((0, "SECTION"), (2, "ENTITIES"), (0, "ENDSEC"), (0, "EOF")),
    "info-no-section": lines((0, "LINE"), (0, "EOF")),
    "info-unknown-version": lines((0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (1, "AC9999"), (0, "ENDSEC"), (0, "EOF")),
    "info-bad-units": lines((0, "SECTION"), (2, "HEADER"), (9, "$INSUNITS"), (70, "x"), (0, "ENDSEC"), (0, "EOF")),
    "info-bad-insbase": lines((0, "SECTION"), (2, "HEADER"), (9, "$INSBASE"), (10, "x"), (20, "1"), (0, "ENDSEC"), (0, "EOF")),
    "info-truncated": lines((0, "SECTION"), (2, "HEADER")),
    "info-cp932": lines((0, "SECTION"), (2, "HEADER"), (9, "$DWGCODEPAGE"), (3, "ANSI_932"), (0, "ENDSEC"), (0, "EOF")),
    "info-unknown-cp": lines((0, "SECTION"), (2, "HEADER"), (9, "$DWGCODEPAGE"), (3, "ANSI_9999"), (0, "ENDSEC"), (0, "EOF")),
}

IS_DXF_TEXTS = {
    "isdxf-yes": MINIMAL,
    "isdxf-comment-first": "999\nhello\n" + MINIMAL,
    "isdxf-junk-then-section": lines((0, "JUNK")) + MINIMAL,
    "isdxf-high-code": lines((1001, "APP")) + MINIMAL,
    "isdxf-bad-code": "x\nSECTION\n",
    "isdxf-empty": "",
}


def binary_bytes(version: str, tags: list, encoding: str = "cp1252") -> bytes:
    """Binary DXF writer good enough for the test inputs."""
    import struct

    out = bytearray(b"AutoCAD Binary DXF\r\n\x1a\x00")
    r12 = version <= "AC1009"
    for code, value in tags:
        if r12:
            if code >= 255:
                out += bytes([255]) + struct.pack("<H", code)
            else:
                out += bytes([code])
        else:
            out += struct.pack("<H", code)
        if code in types.BINARY_DATA:
            out += bytes([len(value)]) + value
        elif code in types.INT16:
            out += struct.pack("<h", value)
        elif code in types.DOUBLE:
            out += struct.pack("<d", value)
        elif code in types.INT32:
            out += struct.pack("<i", value)
        elif code in types.INT64:
            out += struct.pack("<q", value)
        elif code in types.BYTES:
            out += bytes([value])
        else:
            out += value.encode(encoding) + b"\x00"
    return bytes(out)


def bin_doc(version: str, header_extra=(), entity_tags=()) -> bytes:
    return binary_bytes(
        version,
        [
            (0, "SECTION"),
            (2, "HEADER"),
            (9, "$ACADVER"),
            (1, version),
            *header_extra,
            (0, "ENDSEC"),
            (0, "SECTION"),
            (2, "ENTITIES"),
            (0, "LINE"),
            *entity_tags,
            (0, "ENDSEC"),
            (0, "EOF"),
        ],
    )


BINARY_CASES = {
    "bin-r2000": bin_doc("AC1015", entity_tags=[(8, "Layer"), (10, 1.0), (20, 2.0), (30, 3.0), (62, 5), (370, -1)]),
    "bin-r12": bin_doc("AC1009", entity_tags=[(8, "L"), (10, 1.5), (20, 2.5), (62, 3)]),
    "bin-r12-xdata-code": binary_bytes("AC1009", [(0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1009"), (0, "ENDSEC"), (0, "SECTION"), (2, "ENTITIES"), (0, "LINE"), (1000, "x"), (0, "ENDSEC"), (0, "EOF")]),
    "bin-binary-chunk": bin_doc("AC1018", entity_tags=[(310, b"\x01\x02\xff")]),
    "bin-utf8": binary_bytes(
        "AC1021",
        [(0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1021"), (0, "ENDSEC"), (0, "SECTION"), (2, "ENTITIES"), (0, "TEXT"), (1, "\u00e4\u00f6"), (0, "ENDSEC"), (0, "EOF")],
        encoding="utf-8",
    ),
    "bin-cp1251": binary_bytes(
        "AC1015",
        [(0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1015"), (9, "$DWGCODEPAGE"), (3, "ANSI_1251"), (0, "ENDSEC"), (0, "SECTION"), (2, "ENTITIES"), (0, "TEXT"), (1, "\u0416\u0436"), (0, "ENDSEC"), (0, "EOF")],
        encoding="cp1251",
    ),
    "bin-int64-int32": bin_doc("AC1015", entity_tags=[(160, 2**40), (90, -5), (290, 1)]),
    "bin-missing-eof": binary_bytes("AC1015", [(0, "SECTION"), (2, "HEADER"), (0, "ENDSEC")]),
    "bin-truncated-double": bin_doc("AC1015", entity_tags=[(10, 1.0)])[:-40],
}
BAD_BINARY = {
    "bin-not-binary": b"AutoCAD Binary DXF\r\n\x1b\x00abc",
    "bin-truncated-string": binary_bytes("AC1015", [(0, "SECTION")])[:-3],
    "bin-only-signature": b"AutoCAD Binary DXF\r\n\x1a\x00",
}


def build_cases() -> list[dict]:
    cases: list[dict] = []
    for path in corpus():
        name = "/".join(path.split("/")[-2:])
        cases.append({"id": f"file-struct-{name}", "op": "file_structure", "path": path})
        cases.append({"id": f"file-info-{name}", "op": "file_info", "path": path})
    for name, text in TEXT_CASES.items():
        cases.append({"id": f"text-{name}", "op": "text_structure", "text": text})
    cases.append({"id": "text-missing-eof-ignored", "op": "text_structure", "text": TEXT_CASES["missing-eof"], "ignore_missing_eof": True})
    for name, text in INFO_TEXTS.items():
        cases.append({"id": name, "op": "text_info", "text": text})
    for name, text in IS_DXF_TEXTS.items():
        cases.append({"id": name, "op": "is_dxf_text", "text": text})
    for name, data in {**BINARY_CASES, **BAD_BINARY}.items():
        cases.append({"id": name, "op": "binary_structure", "hex": data.hex()})
    return cases


def test_rust_frontend_matches_python_oracle(tmp_path):
    cases = build_cases()
    assert sum(1 for c in cases if c["op"] == "file_structure") >= 70
    assert_parity(cases, run_case, tmp_path, PKG, BIN)
