# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity for the DWG loader basics (tests/test_08_addons/test_807_dwg_loader_basics.py).

Oracle: ``ezdxf.addons.dwg`` (fileheader, header_section, classes_section,
loader) and ``ezdxf.tools.test.parse_hex_dump``. Rust: ``dxf-addons5``
(``dwg`` module, runner ``addons5_runner``). ``crc8``/``crc32`` of test_807 are
covered by ``test_backends_crc_parity.py``.

Covered: ``load_commands`` (+ error paths), the embedded ``HEADER_DESCRIPTION``,
``parse_bitstream`` on pseudo random data for every release branch,
``FileHeader`` / header section / classes section / ``DwgDocument.load`` on the
real ``807_1.dwg`` fixture and on corrupted / truncated / patched variants
(CRC on and off), and ``parse_hex_dump``.

Not ported (documented limitation, not an oracle gap):

* ``skip_next_if`` is ``eval()``-ed in Python. Rust evaluates the
  ``<operand> ==|!= <operand>`` subset where an operand is an int literal or
  ``header['$NAME']`` - this covers the only predicate used by
  ``HEADER_DESCRIPTION`` (``header['$CEPSNTYPE'] != 3``). Arbitrary Python
  expressions cannot be evaluated by Rust (oracle: ``header_section.py``
  ``parse_bitstream``).
* ``DwgDocument`` returns a ``Drawing``; only its observable loader state
  (class registry, ``dxf_object_types``, ``$ACADVER``, ``$ACADMAINTVER``,
  ``$DWGCODEPAGE``) is compared.
"""

from __future__ import annotations

import json
import math
import random
import struct
from pathlib import Path

import pytest

from ezdxf.addons.dwg.fileheader import FileHeader
from ezdxf.addons.dwg.header_section import (
    HEADER_DESCRIPTION,
    load_commands,
    load_header_section,
    parse_bitstream,
)
from ezdxf.addons.dwg.classes_section import load_classes_section
from ezdxf.addons.dwg.loader import DwgDocument
from ezdxf.tools.binarydata import BitStream
from ezdxf.tools.test import parse_hex_dump

from ._bridge import REPO_ROOT, assert_parity

PKG = "dxf-addons5"
BIN = "addons5_runner"
FILE1 = REPO_ROOT / "tests" / "test_08_addons" / "807_1.dwg"

pytestmark = pytest.mark.skipif(
    not FILE1.exists(), reason=f"Data file '{FILE1}' not present."
)

HDR_START, HDR_SIZE = 407435, 564
CLS_START, CLS_SIZE = 408722, 847


def _norm(v):
    if isinstance(v, float) and not math.isfinite(v):
        return repr(v)
    if isinstance(v, (list, tuple)):
        return [_norm(x) for x in v]
    if isinstance(v, dict):
        return {k: _norm(x) for k, x in v.items()}
    return v


def _err(e: Exception) -> dict:
    return {"error": type(e).__name__}


def _build(spec: dict) -> bytes:
    if "hex" in spec:
        return bytes.fromhex(spec["hex"])
    data = bytearray(Path(spec["file"]).read_bytes())
    for off, val in spec.get("patch", []):
        if off < len(data):
            data[off] = val
    if "cut" in spec:
        data = data[: spec["cut"]]
    return bytes(data)


def _file(**kw) -> dict:
    return {"file": str(FILE1), **kw}


_d = FILE1.read_bytes()
HDR_DATA_SIZE = struct.unpack_from("<L", _d, HDR_START + 16)[0]
HDR_CRC_POS = HDR_START + 20 + HDR_DATA_SIZE
CLS_DATA_SIZE = struct.unpack_from("<L", _d, CLS_START + 16)[0]
CLS_END_SENTINEL = CLS_START + 16 + 6 + CLS_DATA_SIZE


def _variants() -> dict[str, dict]:
    v = {
        "full": _file(),
        "empty": {"hex": ""},
        "cut5": _file(cut=5),
        "cut6": _file(cut=6),
        "cut0x13": _file(cut=0x13),
        "cut0x15": _file(cut=0x15),
        "cut0x19": _file(cut=0x19),
        "cut0x30": _file(cut=0x30),
        "cut0x4f": _file(cut=0x4F),
        "cut0x50": _file(cut=0x50),
        "cut0x55": _file(cut=0x55),
        "cut0x61": _file(cut=0x61),
        "cut_in_header": _file(cut=HDR_START + 100),
        "cut_in_classes": _file(cut=CLS_START + 100),
        "cut_after_classes": _file(cut=CLS_START + CLS_SIZE),
        "ver_ac1018": _file(patch=[[4, 0x31], [5, 0x38]]),
        "ver_ac1012": _file(patch=[[4, 0x31], [5, 0x32]]),
        "ver_ac1014": _file(patch=[[4, 0x31], [5, 0x34]]),
        "ver_garbage": {"hex": "ff41433130313500"},
        "no_dwg": {"hex": "4143313031350000"[:12]},
        "cp28": _file(patch=[[0x13, 28]]),
        "cp29": _file(patch=[[0x13, 29]]),
        "cp37": _file(patch=[[0x13, 37]]),
        "cp38": _file(patch=[[0x13, 38]]),
        "cp39": _file(patch=[[0x13, 39]]),
        "cp41": _file(patch=[[0x13, 41]]),
        "cp99": _file(patch=[[0x13, 99]]),
        "cp_neg": _file(patch=[[0x13, 0xFF], [0x14, 0xFF]]),
        "maint": _file(patch=[[0xB, 0x2A]]),
        "count2": _file(patch=[[0x15, 2]]),
        "count3": _file(patch=[[0x15, 3]]),
        "count7": _file(patch=[[0x15, 7]]),
        "dup_section_id": _file(patch=[[0x19 + 9, 0]]),
        "crc_bad": _file(patch=[[0x4F, _d[0x4F] ^ 1]]),
        "fh_sentinel_bad": _file(patch=[[0x51, 0]]),
        "hdr_sentinel_bad": _file(patch=[[HDR_START, 0]]),
        "hdr_size_bad": _file(patch=[[HDR_START + 16, 3]]),
        "hdr_end_sentinel_bad": _file(patch=[[HDR_START + HDR_SIZE - 1, 0]]),
        "hdr_crc_bad": _file(patch=[[HDR_CRC_POS, _d[HDR_CRC_POS] ^ 1]]),
        "hdr_data_bad": _file(patch=[[HDR_START + 40, _d[HDR_START + 40] ^ 0x55]]),
        "hdr_data_bad2": _file(patch=[[HDR_START + 25, 0xFF], [HDR_START + 26, 0xFF]]),
        "cls_sentinel_bad": _file(patch=[[CLS_START + 3, 0]]),
        "cls_size_small": _file(patch=[[CLS_START + 16, 40]]),
        "cls_size_big": _file(patch=[[CLS_START + 17, 9]]),
        "cls_end_sentinel_bad": _file(patch=[[CLS_END_SENTINEL, 0]]),
        "cls_data_bad": _file(patch=[[CLS_START + 30, 0xFF], [CLS_START + 31, 0xFF]]),
        "cls_data_bad2": _file(patch=[[CLS_START + 60, _d[CLS_START + 60] ^ 0x0F]]),
        "sect0_missing": _file(patch=[[0x19, 7]]),
        "sect1_missing": _file(patch=[[0x19 + 9, 7]]),
    }
    v["no_dwg"] = {"hex": "414331303135"[:10]}
    return v


VARIANTS = _variants()


def _oracle_file_header(data: bytes, crc: bool):
    fh = FileHeader(data, crc_check=crc)
    return {
        "version": fh.version,
        "encoding": fh.encoding,
        "maint": fh.maintenance_release_version,
        "sections": [[k, list(s)] for k, s in fh.sections.items()],
    }


def _oracle_header_vars(data: bytes, crc: bool):
    doc = DwgDocument(data, crc_check=crc)
    hdr = load_header_section(doc.specs, doc.data, crc).load_header_vars()
    return [[k, v] for k, v in hdr.items()]


def _class_json(c) -> dict:
    keys = ("name", "cpp_class_name", "app_name", "flags", "instance_count",
            "was_a_proxy", "is_an_entity")
    return {k: c.dxf.get(k) for k in keys if c.dxf.hasattr(k)}


def _oracle_classes(data: bytes, crc: bool):
    doc = DwgDocument(data, crc_check=crc)
    sec = load_classes_section(doc.specs, doc.data, crc)
    return [[n, _class_json(c)] for n, c in sec.load_classes()]


def _oracle_load(data: bytes, crc: bool):
    doc = DwgDocument(data, crc_check=crc)
    doc.load()
    return {
        "object_types": [[k, v] for k, v in doc.dxf_object_types.items()],
        "classes": [_class_json(c) for c in doc.doc.classes],
        "acadver": doc.doc.header["$ACADVER"],
        "maint": doc.doc.header["$ACADMAINTVER"],
        "codepage": doc.doc.header["$DWGCODEPAGE"],
        "encoding": doc.doc.encoding,
    }


def _oracle_bitstream(desc: str, version: str, hexdata: str, encoding: str):
    bs = BitStream(bytes.fromhex(hexdata), dxfversion=version, encoding=encoding)
    hdr = parse_bitstream(bs, load_commands(desc))
    return {"vars": [[k, v] for k, v in hdr.items()], "bit_index": bs.bit_index}


FILE_FNS = {
    "file_header": _oracle_file_header,
    "header_vars": _oracle_header_vars,
    "classes": _oracle_classes,
    "load": _oracle_load,
}

_rng = random.Random(807)
RANDOM_HEX = [bytes(_rng.randrange(256) for _ in range(3000)).hex() for _ in range(6)]
# mostly plausible bytes: bit-short/double codes dominated by 2-bit prefixes
BIASED_HEX = [
    bytes(_rng.choice([0x00, 0x55, 0xAA, 0x80, 0xB0, 0x20, 0x41, 0x10]) for _ in range(3000)).hex()
    for _ in range(4)
]

CODE_DESC = {
    code: f"ver: all\n$V: {code}\n$W: {code}\n"
    for code in ("B", "RC", "RS", "BS", "RL", "BL", "RD", "2RD", "BD", "2BD",
                 "3BD", "T", "TV", "H", "BLL", "CMC", "XX")
}

COMMAND_TEXTS = [
    "ver: all",
    "ver: R13",
    "ver: R2000",
    "ver: R2004+",
    "ver: R13 - R14  # comment",
    "$TEST: H  # comment",
    "$TEST : BLL",
    "skip_bits : 7",
    "skip_next_if: 1 == 1\n$TEST : BLL",
    "# only a comment\n\n   \n$A: B",
    "ver: R9 - R2018",
    "ver: R12+",
    "ver: R2007",
    "ver: R2010+\n$A: BD",
    "ver: R13 - R14 - R2000",
    "ver: all\n  $X: BS  # c\nskip_bits: 3\nskip_next_if: header['$X'] != 3",
    # error paths
    "ver R13",
    "ver: R13: R14",
    "$A: B # comment: more",
    "foo: bar",
    "ver: R15",
    "ver: R15 - R2000",
    "ver: R13 - R99",
    "ver: ",
    "ver: R2004 +",
    "ver: +",
    ": B",
    "skip_bits",
    "a: b",
]

HEX_DUMPS = [
    "00000 41 43 31 30\n00004 31 34\n",
    "\n\n00000 01 02\n\n00002 03\n",
    "00000 41 43 31 30 31 34 00 00\n00008 00 00 00 00 01 3F 0C 00\n",
    "00000 01\n00002 02\n",
    "00001 01\n",
    "00000 zz\n",
    "00000 01  02\n",
    "00000 1FF\n",
    "00000 100\n",
    "   \n",
    "00000\n00000\n",
    "0 1 2\n",
    "00000 0A 0b 0C\n",
]


def _hex_dump_oracle(txt: str):
    return parse_hex_dump(txt).hex()


def _cases():
    cases, specs = [], {}
    for name, spec in VARIANTS.items():
        for fn in FILE_FNS:
            for crc in (False, True):
                cid = f"{fn}:{name}:{int(crc)}"
                cases.append({"id": cid, "fn": fn, "args": [spec, crc]})
                specs[cid] = (fn, spec, crc)
    return cases, specs


def _expected_file(case, specs):
    fn, spec, crc = specs[case["id"]]
    try:
        return _norm(json.loads(json.dumps(FILE_FNS[fn](_build(spec), crc))))
    except Exception as e:  # noqa: BLE001
        return _err(e)


def test_file_loader_parity(tmp_path):
    cases, specs = _cases()
    assert_parity(cases, lambda c: _expected_file(c, specs), tmp_path, PKG, BIN)


def test_real_file_expectations():
    # anchor: the oracle itself sees what test_807 expects
    got = _oracle_load(FILE1.read_bytes(), True)
    assert len(got["object_types"]) == 15
    assert got["object_types"][0] == [500, "ACDBDICTIONARYWDFLT"]
    assert got["object_types"][-1] == [514, "LAYOUT"]
    assert got["codepage"] == "ANSI_1252"


def test_load_commands_parity(tmp_path):
    texts = COMMAND_TEXTS + [HEADER_DESCRIPTION]
    cases = [{"id": f"lc{i}", "fn": "load_commands", "args": [t]} for i, t in enumerate(texts)]

    def expected(case):
        t = texts[int(case["id"][2:])]
        try:
            return _norm(json.loads(json.dumps(load_commands(t))))
        except Exception as e:  # noqa: BLE001
            return _err(e)

    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_embedded_header_description_matches_oracle(tmp_path):
    cases = [{"id": "d", "fn": "header_description", "args": []}]
    assert_parity(cases, lambda c: HEADER_DESCRIPTION, tmp_path, PKG, BIN)


def test_parse_bitstream_parity(tmp_path):
    jobs = []
    for code, desc in CODE_DESC.items():
        for hx in RANDOM_HEX[:3] + BIASED_HEX[:2]:
            jobs.append((desc, "AC1015", hx[:200], "cp1252"))
    for ver in ("AC1012", "AC1014", "AC1015", "AC1018", "AC1021", "AC1024", "AC1027", "AC1032"):
        for hx in RANDOM_HEX + BIASED_HEX:
            jobs.append((HEADER_DESCRIPTION, ver, hx, "cp1252"))
    skip_desc = (
        "ver: all\n$A: B\nskip_next_if: header['$A'] != 1\n$B: RC\n$C: RC\n"
        "skip_next_if: header['$A'] == 1\nver: R2007\n$D: RC\nskip_bits: 5\n$E: RC\n"
    )
    for ver in ("AC1015", "AC1021"):
        for hx in ("ff" * 8, "00" * 8, "80aa55ff00112233", "40" * 8):
            jobs.append((skip_desc, ver, hx, "cp1252"))
    jobs.append(("skip_next_if: header['$NOPE'] != 1\n$A: B", "AC1015", "ff", "cp1252"))
    jobs.append(("skip_bits: x\n$A: B", "AC1015", "ff", "cp1252"))
    jobs.append(("skip_bits: 100\n$A: B", "AC1015", "ff", "cp1252"))
    jobs.append(("$A: B\n$A: BS\n$B: B\n$A: RC", "AC1015", "ff00ff00", "cp1252"))
    jobs.append(("$A: T", "AC1015", "ff00", "latin1"))
    jobs.append(("$A: TV", "AC1021", "80804100420043", "cp1252"))

    cases = [
        {"id": f"pb{i}", "fn": "parse_bitstream", "args": list(j)} for i, j in enumerate(jobs)
    ]

    def expected(case):
        desc, ver, hx, enc = jobs[int(case["id"][2:])]
        try:
            return _norm(json.loads(json.dumps(_oracle_bitstream(desc, ver, hx, enc))))
        except Exception as e:  # noqa: BLE001
            return _err(e)

    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_parse_hex_dump_parity(tmp_path):
    import importlib.util

    spec = importlib.util.spec_from_file_location(
        "_upstream_807", REPO_ROOT / "tests" / "test_08_addons" / "test_807_dwg_loader_basics.py"
    )
    t807 = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(t807)

    dumps = HEX_DUMPS + [t807.R14_TEST_HDR]
    cases = [{"id": f"h{i}", "fn": "parse_hex_dump", "args": [t]} for i, t in enumerate(dumps)]

    def expected(case):
        try:
            return _hex_dump_oracle(dumps[int(case["id"][1:])])
        except Exception as e:  # noqa: BLE001
            return _err(e)

    assert_parity(cases, expected, tmp_path, PKG, BIN)
