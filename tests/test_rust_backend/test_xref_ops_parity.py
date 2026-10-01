# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: the module functions of `ezdxf.xref` (define, attach, find_xref, embed,
detach, write_block, dxf_info; integration tests test_xref_detach.py and
test_dxf_info_scanning.py; no module function is tested by test_535_xref_basic.py).

Each case is an op-script replayed on named documents (oracle: Python, Rust:
xref_ops_runner); every step yields `{ok: value}` or `{error: ExcTypeName}`, the
written text of every document is compared too (fixed metadata, handles included).
Files for `embed` and `dxf_info` are written by Python into `tmp_path`, both sides
read the very same file.

Uncovered upstream test_535_xref_basic.py functions (entity builders MTEXT/ATTDEF
with MTEXT, polyface, DIMENSION, LEADER, TOLERANCE, HATCH, IMAGE, WIPEOUT, MLINE,
MULTILEADER, UNDERLAY, paperspace layouts and viewports) belong to
test_xref_basic_parity.py / xref.rs (lane R2). `load_paperspace_layout(_into)` needs
paperspace sources, see below.

NOT ported:
- `write_block` with entities owned by a paperspace layout and
  `Loader.load_paperspace_layout(_into)`: `xref.rs` exposes no public
  `LoadEntities(entities, layout)` command, `xref_ops.rs` emulates it through
  `load_block_layout_into`, which rejects paperspace records (LayoutError).
- `embed(load_fn=...)`: a Python callable; the default `ezdxf.readfile` is covered.
- `xref.load_paperspace` / paperspace viewport re-organisation: see above.
"""

from __future__ import annotations

import io
from pathlib import Path

import pytest

import ezdxf
from ezdxf import xref
from ezdxf.entities import factory

from ._bridge import run_rust_runner
from .test_drawing_parity import sort_classes, sort_group_items

POLICIES = {
    "keep": xref.ConflictPolicy.KEEP,
    "xref": xref.ConflictPolicy.XREF_PREFIX,
    "num": xref.ConflictPolicy.NUM_PREFIX,
}
VERSIONS = ["AC1009", "AC1015", "AC1027", "AC1032"]


@pytest.fixture(autouse=True)
def fixed_meta(monkeypatch):
    monkeypatch.setattr(ezdxf.options, "write_fixed_meta_data_for_testing", True)


# -- oracle -------------------------------------------------------------------------


def layout_of(doc, name):
    return doc.modelspace() if name == "msp" else doc.blocks.get(name)


def add_entity(layout, step):
    attribs = {"layer": step["layer"]} if "layer" in step else {}
    kind = step["kind"]
    if kind == "line":
        return layout.add_line((0, 0), (1, 1), dxfattribs=attribs)
    if kind == "circle":
        return layout.add_circle((0, 0), 0.4, dxfattribs=attribs)
    if kind == "point":
        return layout.add_point((0, 0), dxfattribs=attribs)
    if kind == "blockref":
        return layout.add_blockref(step["name"], (0, 0), dxfattribs=attribs)
    if kind == "attdef":
        return layout.add_attdef(step["name"], (0.5, -0.5), height=0.5, dxfattribs=attribs)
    if kind == "polyline":
        return layout.add_polyline2d([(0, 0), (0, 5), (4, 3), (0, 3)], dxfattribs=attribs)
    raise AssertionError(kind)


def virtual_entity(step):
    types = {"line": "LINE", "circle": "CIRCLE", "point": "POINT"}
    attribs = {"layer": step["layer"]} if "layer" in step else {}
    return factory.new(types[step["kind"]], dxfattribs=attribs)


def info_value(info):
    return {
        "release": info.release,
        "version": info.version,
        "encoding": info.encoding,
        "handseed": info.handseed,
        "insert_units": info.insert_units,
        "insert_base": list(info.insert_base),
    }


def run_step(st, step):
    op = step["op"]
    name = step.get("doc", "host")
    docs = st["docs"]
    if op == "new_doc":
        doc = ezdxf.new(step["version"], units=step.get("units", 6))
        if "filename" in step:
            doc.filename = step["filename"]
        docs[name] = doc
    elif op == "layer":
        docs[name].layers.add(step["name"], color=step.get("color", 7))
    elif op == "block":
        blk = docs[name].blocks.new(step["name"])
        if "base_point" in step:
            blk.base_point = step["base_point"]
        if "units" in step:
            blk.units = step["units"]
    elif op == "add":
        add_entity(layout_of(docs[name], step.get("layout", "msp")), step)
    elif op == "virtual":
        st["virtuals"][step["as"]] = virtual_entity(step)
    elif op == "define":
        xref.define(docs[name], step["block"], step["file"], overlay=step.get("overlay", False))
    elif op == "attach":
        kw = {k: step[k] for k in ("insert", "scale", "rotation") if k in step}
        e = xref.attach(docs[name], block_name=step["block"], filename=step["file"], overlay=step.get("overlay", False), **kw)
        d = e.dxf
        return {
            "name": d.get("name"),
            "insert": list(d.get("insert")),
            "rotation": d.get("rotation"),
            "xscale": d.get("xscale"),
            "yscale": d.get("yscale"),
            "zscale": d.get("zscale"),
        }
    elif op == "block_flags":
        blk = docs[name].blocks.get(step["block"])
        d = blk.block.dxf
        return {
            "flags": d.get("flags"),
            "xref_path": d.get("xref_path"),
            "base_point": list(d.get("base_point")),
            "len": len(blk),
        }
    elif op == "find_xref":
        paths = [Path(p) for p in step.get("search_paths", [])]
        return str(xref.find_xref(step["file"], paths))
    elif op == "embed":
        xref.embed(
            docs[name].blocks.get(step["block"]),
            search_paths=step.get("search_paths", []),
            conflict_policy=POLICIES[step.get("policy", "xref")],
        )
    elif op == "detach":
        blk = layout_of(docs[name], step["block"])
        docs[step["as"]] = xref.detach(blk, xref_filename=step["file"], overlay=step.get("overlay", False))
    elif op == "write_block":
        entities = []
        for spec in step["entities"]:
            if "virtual" in spec:
                entities.append(st["virtuals"][spec["virtual"]])
            else:
                entities.append(list(layout_of(docs[name], spec["layout"]))[spec["index"]])
        docs[step["as"]] = xref.write_block(entities, origin=step.get("origin", (0, 0, 0)))
    elif op == "dxf_info":
        return info_value(xref.dxf_info(step["file"]))
    elif op == "records":
        return [r.dxf.name for r in docs[name].block_records]
    else:
        raise AssertionError(op)
    return None


def expected(case):
    st = {"docs": {}, "virtuals": {}}
    out = []
    for step in case["steps"]:
        try:
            out.append({"ok": run_step(st, step)})
        except Exception as e:  # noqa: BLE001 - exception type name is the oracle
            out.append({"error": type(e).__name__})
    texts = {}
    for name, doc in st["docs"].items():
        buf = io.StringIO()
        doc.write(buf)
        texts[name] = sort_classes(sort_group_items(buf.getvalue()))
    return {"steps": out, "docs": texts}


# -- cases --------------------------------------------------------------------------


def doc(version="AC1027", name="host", **kw):
    return {"op": "new_doc", "version": version, "doc": name, **kw}


def flags(block, name="host"):
    return {"op": "block_flags", "block": block, "doc": name}


def flag_block_steps(version):
    """The FLAG block of integration_tests/test_xref_detach.py."""
    steps = [doc(version, units=6)]
    steps += [{"op": "layer", "name": n} for n in ("FLAGS", "FLAG_SYMBOL", "FLAG_ATTRIBS")]
    steps.append({"op": "block", "name": "Flag", "base_point": [2, 1], "units": 4})
    steps.append({"op": "add", "layout": "Flag", "kind": "polyline", "layer": "FLAG_SYMBOL"})
    steps.append({"op": "add", "layout": "Flag", "kind": "circle", "layer": "FLAG_SYMBOL"})
    for tag in ("NAME", "XPOS", "YPOS"):
        steps.append({"op": "add", "layout": "Flag", "kind": "attdef", "name": tag, "layer": "FLAG_ATTRIBS"})
    steps.append({"op": "add", "kind": "blockref", "name": "Flag", "layer": "FLAGS"})
    return steps


def source_file(tmp_path, fname, version, units=6, insbase=None, content=True, prefix=""):
    """Writes an XREF source document, returns its path."""
    sdoc = ezdxf.new(version, units=units)
    sdoc.layers.add(f"{prefix}XLAYER", color=3)
    if insbase is not None:
        sdoc.header["$INSBASE"] = insbase
    if content:
        msp = sdoc.modelspace()
        msp.add_line((0, 0), (5, 5), dxfattribs={"layer": f"{prefix}XLAYER"})
        msp.add_circle((1, 1), 2)
        blk = sdoc.blocks.new("INNER")
        blk.add_line((0, 0), (1, 0))
        msp.add_blockref("INNER", (3, 3))
    path = tmp_path / fname
    sdoc.saveas(path)
    return str(path)


def cases(tmp_path):
    out = []

    def add(case_id, steps):
        out.append({"id": case_id, "steps": steps})

    for v in VERSIONS:
        add(f"define-{v}", [
            doc(v),
            {"op": "define", "block": "X1", "file": "a.dxf"},
            {"op": "define", "block": "X2", "file": "b.dxf", "overlay": True},
            {"op": "define", "block": "X1", "file": "c.dxf"},
            {"op": "define", "block": "x1", "file": "c.dxf"},
            flags("X1"), flags("X2"), {"op": "records"},
        ])
        add(f"attach-{v}", [
            doc(v),
            {"op": "attach", "block": "A1", "file": "a.dxf"},
            {"op": "attach", "block": "A2", "file": "b.dxf", "insert": [1, 2, 3], "scale": 2, "rotation": 45, "overlay": True},
            {"op": "attach", "block": "A3", "file": "c.dxf", "insert": [1.5, -2], "scale": 0.5},
            {"op": "attach", "block": "A4", "file": "d.dxf", "rotation": 30.5},
            {"op": "attach", "block": "A1", "file": "x.dxf"},
            flags("A2"), flags("A4"), {"op": "records"},
        ])
    add("define-existing-block", [
        doc(), {"op": "block", "name": "Taken"},
        {"op": "define", "block": "Taken", "file": "a.dxf"},
        {"op": "attach", "block": "Taken", "file": "a.dxf"},
        {"op": "records"},
    ])

    # find_xref
    folder = tmp_path / "search"
    folder.mkdir()
    (folder / "rel.dxf").write_text("x")
    (folder / "sub").mkdir()
    (folder / "sub" / "deep.dxf").write_text("x")
    (tmp_path / "abs.dxf").write_text("x")
    add("find-xref", [
        {"op": "find_xref", "file": str(tmp_path / "abs.dxf")},
        {"op": "find_xref", "file": "rel.dxf", "search_paths": [str(folder)]},
        {"op": "find_xref", "file": "sub/deep.dxf", "search_paths": [str(folder)]},
        {"op": "find_xref", "file": "other/deep.dxf", "search_paths": [str(folder / "sub")]},
        {"op": "find_xref", "file": "rel.dxf", "search_paths": [str(folder / "rel.dxf")]},
        {"op": "find_xref", "file": "missing.dxf", "search_paths": [str(folder)]},
        {"op": "find_xref", "file": "missing.dxf"},
    ])

    # embed
    for policy in POLICIES:
        for v in ("AC1015", "AC1027"):
            src = source_file(tmp_path, f"src_{v}.dxf", v, insbase=(2, 3, 4))
            host = [doc(v, filename=str(tmp_path / "host.dxf")), {"op": "layer", "name": "XLAYER", "color": 1}]
            add(f"embed-{policy}-{v}", host + [
                {"op": "define", "block": "src", "file": f"src_{v}.dxf"},
                {"op": "embed", "block": "src", "policy": policy},
                flags("src"), {"op": "records"},
            ])
            add(f"embed-searchpath-{policy}-{v}", [doc(v), {"op": "define", "block": "src", "file": f"src_{v}.dxf"},
                {"op": "embed", "block": "src", "policy": policy, "search_paths": [str(tmp_path)]}, flags("src")])
    src = source_file(tmp_path, "src_abs.dxf", "AC1027")
    new_src = source_file(tmp_path, "src_new.dxf", "AC1032")
    add("embed-absolute-path", [doc(), {"op": "define", "block": "ab", "file": src}, {"op": "embed", "block": "ab"}, flags("ab")])
    add("embed-no-insbase-change", [doc("AC1027"), {"op": "define", "block": "ab", "file": src}, {"op": "embed", "block": "ab"}, flags("ab")])
    add("embed-not-xref", [doc(), {"op": "block", "name": "plain"}, {"op": "embed", "block": "plain"}])
    add("embed-overlay-is-no-xref", [doc(), {"op": "define", "block": "ov", "file": src, "overlay": True}, {"op": "embed", "block": "ov"}])
    add("embed-empty-path", [doc(), {"op": "define", "block": "ep", "file": ""}, {"op": "embed", "block": "ep"}])
    add("embed-file-not-found", [doc(), {"op": "define", "block": "nf", "file": "no_such_file.dxf"}, {"op": "embed", "block": "nf"}])
    add("embed-newer-version", [doc("AC1015"), {"op": "define", "block": "nv", "file": new_src}, {"op": "embed", "block": "nv"}])
    add("embed-no-such-block", [doc(), {"op": "embed", "block": "nothing"}])
    add("embed-twice", [doc(), {"op": "define", "block": "ab", "file": src}, {"op": "embed", "block": "ab"}, {"op": "embed", "block": "ab"}])
    add("embed-name-conflict", [doc(), {"op": "block", "name": "INNER"}, {"op": "define", "block": "ab", "file": src},
                                {"op": "embed", "block": "ab", "policy": "xref"}, {"op": "records"}])

    # detach
    for v in ("AC1015", "AC1021", "AC1027", "AC1032"):
        add(f"detach-{v}", flag_block_steps(v) + [
            {"op": "detach", "block": "Flag", "file": "flag_block.dxf", "as": "xdoc"},
            flags("Flag"), {"op": "records", "doc": "xdoc"},
        ])
        add(f"detach-overlay-{v}", flag_block_steps(v) + [
            {"op": "detach", "block": "Flag", "file": "flag_overlay.dxf", "overlay": True, "as": "xdoc"}, flags("Flag"),
        ])
    add("detach-r12", [doc("AC1009"), {"op": "layer", "name": "L1"}, {"op": "block", "name": "B", "base_point": [1, 2]},
                       {"op": "add", "layout": "B", "kind": "line", "layer": "L1"},
                       {"op": "detach", "block": "B", "file": "b.dxf", "as": "xdoc"}, flags("B")])
    add("detach-empty-block", [doc(), {"op": "block", "name": "E"}, {"op": "detach", "block": "E", "file": "e.dxf", "as": "xdoc"}, flags("E")])
    add("detach-nested-ref", [doc(), {"op": "block", "name": "Inner"}, {"op": "add", "layout": "Inner", "kind": "line"},
                              {"op": "block", "name": "Outer"}, {"op": "add", "layout": "Outer", "kind": "blockref", "name": "Inner"},
                              {"op": "add", "kind": "blockref", "name": "Outer"},
                              {"op": "detach", "block": "Outer", "file": "o.dxf", "as": "xdoc"}, flags("Outer"), {"op": "records"},
                              {"op": "records", "doc": "xdoc"}])
    add("detach-modelspace", [doc(), {"op": "add", "kind": "line"}, {"op": "detach", "block": "msp", "file": "m.dxf", "as": "xdoc"}])

    # write_block
    for v in ("AC1009", "AC1015", "AC1027", "AC1032"):
        msp = [doc(v), {"op": "layer", "name": "L1", "color": 2}, {"op": "block", "name": "B"},
               {"op": "add", "layout": "B", "kind": "line"},
               {"op": "add", "kind": "line", "layer": "L1"}, {"op": "add", "kind": "circle"},
               {"op": "add", "kind": "blockref", "name": "B"}, {"op": "add", "kind": "polyline", "layer": "L1"}]
        sel = lambda *i: [{"layout": "msp", "index": n} for n in i]  # noqa: E731
        add(f"write-block-{v}", msp + [{"op": "write_block", "entities": sel(0, 1, 2, 3), "as": "wb"}, {"op": "records", "doc": "wb"}])
        add(f"write-block-origin-{v}", msp + [{"op": "write_block", "entities": sel(1), "origin": [1, 2, 3], "as": "wb"}])
        add(f"write-block-from-block-{v}", msp + [{"op": "write_block", "entities": [{"layout": "B", "index": 0}], "as": "wb"}])
        add(f"write-block-mixed-owners-{v}", msp + [{"op": "write_block", "entities": [{"layout": "B", "index": 0}] + sel(1, 3), "as": "wb"}])
    add("write-block-empty", [doc(), {"op": "write_block", "entities": [], "as": "wb"}])
    add("write-block-virtual", [doc(), {"op": "virtual", "kind": "line", "as": "v"}, {"op": "write_block", "entities": [{"virtual": "v"}], "as": "wb"}])
    add("write-block-units", [doc(units=4), {"op": "add", "kind": "line"}, {"op": "write_block", "entities": [{"layout": "msp", "index": 0}], "as": "wb"}])

    # dxf_info
    for v in VERSIONS:
        for fmt in ("asc", "bin"):
            d = ezdxf.new(v, units=4)
            d.encoding = "cp1253"
            d.header["$INSBASE"] = (10, 20, 30)
            path = tmp_path / f"info_{v}_{fmt}.dxf"
            d.saveas(path, fmt=fmt)
            add(f"dxf-info-{v}-{fmt}", [{"op": "dxf_info", "file": str(path)}])
    not_dxf = tmp_path / "plain.txt"
    not_dxf.write_text("hello\nworld\n")
    add("dxf-info-not-dxf", [{"op": "dxf_info", "file": str(not_dxf)}])
    add("dxf-info-missing", [{"op": "dxf_info", "file": str(tmp_path / "nope.dxf")}])
    add("dxf-info-directory", [{"op": "dxf_info", "file": str(tmp_path)}])
    return out


def normalize(value):
    if isinstance(value, dict) and "docs" in value:
        value = dict(value)
        value["docs"] = {k: sort_classes(sort_group_items(t)) for k, t in value["docs"].items()}
    return value


def test_xref_ops_matches_python(tmp_path):
    case_list = cases(tmp_path)
    results = run_rust_runner(case_list, tmp_path, "dxf-doc", "xref_ops_runner")
    failures = []
    for case in case_list:
        got = results[case["id"]]
        if "ok" not in got:
            failures.append((case["id"], "runner", got))
            continue
        want = expected(case)
        got = normalize(got["ok"])
        if got != want:
            diff = [(i, w, g) for i, (w, g) in enumerate(zip(want["steps"], got["steps"])) if w != g]
            texts = [k for k in want["docs"] if want["docs"][k] != got["docs"].get(k)]
            failures.append((case["id"], diff[:2], texts, sorted(set(want["docs"]) ^ set(got["docs"]))))
    assert not failures, failures[:8]
