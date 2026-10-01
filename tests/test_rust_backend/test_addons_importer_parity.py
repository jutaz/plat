# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.addons.importer.Importer` (upstream test_804_importer.py).

Each case ships a source and a target document as DXF text (R12 and R2000,
built exactly like the upstream fixtures) plus a list of importer operations.
Both sides reload the text, run the operations and dump the target document
(modelspace and block entities, layer colors, linetypes with their style
handle target, text styles, shape file entries); errors compare by exception
type name.

DIMENSION import follows the oracle: the copy keeps no geometry block, the
resources of the source geometry block content (arrow blocks, layers, styles)
are registered; DIMSTYLE import registers its style, linetype and arrow
resources and `finalize` creates the missing arrow blocks. Paperspace layouts
are recreated with the source LAYOUT attributes.
"""

from __future__ import annotations

import io

import ezdxf
from ezdxf.addons.importer import Importer

from ._bridge import assert_parity


def build_block(dwg, name):
    block = dwg.blocks.new(name=name)
    block.add_line((0, 0), (10, 0))
    block.add_circle((0, 0), radius=5)
    return block


def source_text(version):
    dwg = ezdxf.new(version)
    dwg.linetypes.new(
        "BORDER",
        dxfattribs={
            "description": "Border square ----[]-----[]----[]-----[]----[]--",
            "length": 1.45,
            "pattern": "A,.25,-.1,[132,ltypeshp.shx,x=-.1,s=.1],-.1,1",
        },
    )
    dwg.linetypes.new(
        "GAS",
        dxfattribs={
            "description": "Gas ----GAS----GAS----GAS----GAS----GAS----GAS--",
            "length": 1,
            "pattern": 'A,.5,-.2,["GAS",STANDARD,S=.1,U=0.0,X=-0.1,Y=-.05],-.25',
        },
    )
    dwg.layers.new("Test", dxfattribs={"color": 17})
    dwg.layers.new("TestConflict", dxfattribs={"color": 18})
    msp = dwg.modelspace()
    msp.add_line((0, 0), (10, 0))
    msp.add_circle((0, 0), radius=5)
    msp.add_line((0, 1), (10, 1), dxfattribs={"linetype": "BORDER"})
    msp.add_line((0, 2), (10, 2), dxfattribs={"linetype": "GAS"})
    msp.add_blockref("TestBlock", insert=(0, 0))
    msp.add_blockref("ConflictBlock", insert=(0, 0))
    build_block(dwg, "TestBlock")
    build_block(dwg, "ConflictBlock")
    block = build_block(dwg, "RefToConflictBlock")
    block.add_blockref("ConflictBlock", insert=(0, 0))
    return _text(dwg)


def target_text(version):
    dwg = ezdxf.new(version)
    dwg.layers.new("TestConflict", dxfattribs={"color": 19})
    conflict_block = build_block(dwg, "ConflictBlock")
    conflict_block.add_circle((1, 1), radius=7)
    return _text(dwg)


def _text(dwg):
    out = io.StringIO()
    dwg.write(out)
    return out.getvalue()


def polyline_source():
    dwg = ezdxf.new()
    dwg.modelspace().add_polyline3d([(0, 0), (3, 0), (3, 3), (0, 3)])
    return _text(dwg)


def insert_source():
    dwg = ezdxf.new()
    dwg.blocks.new("Test")
    insert = dwg.modelspace().add_blockref("Test", insert=(0, 0))
    insert.add_attrib("A1", "text1")
    insert.add_attrib("A2", "text2")
    return _text(dwg)


def misc_source():
    dwg = ezdxf.new()
    dwg.layers.new("Red", dxfattribs={"color": 1, "linetype": "GAS"})
    dwg.linetypes.new(
        "GAS",
        dxfattribs={"description": "Gas", "length": 1, "pattern": 'A,.5,-.2,["GAS",STANDARD,S=.1,U=0.0,X=-0.1,Y=-.05],-.25'},
    )
    dwg.styles.new("Mono", dxfattribs={"font": "cour.ttf"})
    msp = dwg.modelspace()
    msp.add_text("hello", dxfattribs={"style": "Mono", "layer": "Red"})
    msp.add_point((1, 1), dxfattribs={"layer": "Red", "linetype": "GAS"})
    msp.add_line((0, 0), (1, 1), dxfattribs={"layer": "Missing"})
    msp.add_hatch().paths.add_polyline_path([(0, 0), (1, 0), (1, 1)])
    return _text(dwg)


def dimension_source():
    dwg = ezdxf.new("R2000", setup=True)
    dwg.layers.new("DIML", dxfattribs={"color": 3})
    dwg.dimstyles.new(
        "ARCH",
        dxfattribs={"dimblk": "ARCHTICK", "dimblk1": "OPEN", "dimldrblk": "MyArrow", "dimltype": "DASHED"},
    )
    dwg.blocks.new("MyArrow").add_circle((0, 0), 1)
    msp = dwg.modelspace()
    msp.add_linear_dim(base=(0, 3), p1=(0, 0), p2=(5, 0), dimstyle="EZDXF", dxfattribs={"layer": "DIML"}).render()
    msp.add_linear_dim(base=(0, 3), p1=(0, 0), p2=(5, 0), dimstyle="ARCH").render()
    msp.add_leader([(0, 0), (1, 1)], dimstyle="ARCH")
    return _text(dwg)


def layout_source():
    dwg = ezdxf.new("R2000")
    ps = dwg.layout("Layout1")
    ps.add_line((0, 0), (1, 1))
    other = dwg.layouts.new("Second", dxfattribs={"plot_rotation": 1})
    other.add_circle((0, 0), 2, dxfattribs={"layer": "PS"})
    dwg.layers.new("PS")
    dwg.layouts.new("Third").add_text("t")
    return _text(dwg)


def layout_target():
    dwg = ezdxf.new("R2000")
    dwg.layouts.new("Second")
    return _text(dwg)


def _ops(*ops):
    return list(ops)


def _case(id, source, target, *ops):
    return {"id": id, "suite": "importer", "source": source, "target": target, "ops": list(ops)}


FIN = {"op": "finalize"}
STATE = {"op": "state"}
CASES = []
for _v in ("R12", "R2000"):
    _s, _t = source_text(_v), target_text(_v)

    def add(name, *ops, _s=_s, _t=_t, _v=_v):
        CASES.append(_case(f"{name}_{_v}", _s, _t, *ops, FIN, STATE))

    add("simple_modelspace", {"op": "import_modelspace"})
    add("tables_no_conflict", {"op": "import_table", "name": "layers"})
    add("tables_conflict_discard", {"op": "import_table", "name": "layers", "replace": False})
    add("tables_conflict_replace", {"op": "import_table", "name": "layers", "replace": True})
    add("table_entries_subset", {"op": "import_table", "name": "layers", "entries": ["Test", "Nope"]})
    add("table_linetypes_styles", {"op": "import_table", "name": "linetypes"}, {"op": "import_table", "name": "styles"})
    add("table_unsupported_name", {"op": "import_table", "name": "blocks"})
    add("block_no_conflict", {"op": "import_block", "name": "TestBlock"})
    add("block_conflict_discard", {"op": "import_blocks", "names": ["ConflictBlock"], "rename": False})
    add("block_conflict_rename", {"op": "import_blocks", "names": ["ConflictBlock"], "rename": True})
    add("block_missing", {"op": "import_block", "name": "NoSuchBlock"})
    add("block_cached", {"op": "import_block", "name": "ConflictBlock", "rename": True}, {"op": "import_block", "name": "ConflictBlock", "rename": False})
    add(
        "block_rename_resolve_ref",
        {"op": "import_blocks", "names": ["ConflictBlock"], "rename": True},
        {"op": "import_entities", "type": "INSERT"},
    )
    add("block_rename_resolve_ref_in_block", {"op": "import_source_blocks", "rename": True})
    add("complex_linetype_border", {"op": "import_entities", "type": "LINE", "linetype": "BORDER"})
    add("complex_linetype_gas", {"op": "import_entities", "type": "LINE", "linetype": "GAS"})

CASES += [
    _case("polyline", polyline_source(), target_text("R2000"), {"op": "import_modelspace"}, STATE),
    _case("insert_attribs", insert_source(), target_text("R2000"), {"op": "import_modelspace"}, STATE),
    _case("insert_attribs_finalize", insert_source(), target_text("R2000"), {"op": "import_modelspace"}, FIN, STATE),
    _case(
        "misc_resources",
        misc_source(),
        target_text("R2000"),
        {"op": "import_modelspace"},
        FIN,
        STATE,
    ),
    _case("dimension_modelspace", dimension_source(), target_text("R2000"), {"op": "import_modelspace"}, FIN, STATE),
    _case("dimstyle_table", dimension_source(), target_text("R2000"), {"op": "import_table", "name": "dimstyles"}, FIN, STATE),
    _case(
        "dimstyle_entry",
        dimension_source(),
        target_text("R2000"),
        {"op": "import_table", "name": "dimstyles", "entries": ["ARCH"]},
        FIN,
        STATE,
    ),
    _case("paperspace_one", layout_source(), layout_target(), {"op": "import_paperspace_layout", "name": "Second"}, FIN, STATE),
    _case("paperspace_all", layout_source(), layout_target(), {"op": "import_paperspace_layouts"}, FIN, STATE),
    _case("paperspace_model", layout_source(), layout_target(), {"op": "import_paperspace_layout", "name": "Model"}, STATE),
    _case("paperspace_missing", layout_source(), layout_target(), {"op": "import_paperspace_layout", "name": "Nope"}, STATE),
    _case("recreate_model", layout_source(), layout_target(), {"op": "recreate_source_layout", "name": "model"}, STATE),
    _case("recreate_twice", layout_source(), layout_target(), {"op": "recreate_source_layout", "name": "Second"}, {"op": "recreate_source_layout", "name": "Second"}, STATE),
    _case("misc_unsupported_type_filter", misc_source(), target_text("R2000"), {"op": "import_entities", "type": "NOPE"}, FIN, STATE),
]


def _entities(layout):
    out = []
    for e in layout:
        d = {"type": e.dxftype(), "layer": e.dxf.get("layer"), "linetype": e.dxf.get("linetype")}
        if e.dxftype() == "INSERT":
            d["name"] = e.dxf.name
        if e.dxftype() == "DIMENSION":
            d["geometry"] = e.dxf.get("geometry")
            d["has_insert"] = e.dxf.hasattr("insert")
        if e.dxftype() in ("INSERT", "POLYLINE"):
            subs = e.attribs if e.dxftype() == "INSERT" else e.vertices
            d["subs"] = len(subs)
            d["seqend_layer"] = e.seqend.dxf.get("layer") if e.seqend is not None else None
        out.append(d)
    return out


def _state(doc):
    linetypes = {}
    for lt in doc.linetypes:
        style = None
        if lt.pattern_tags.is_complex_type():
            found = doc.entitydb.get(lt.pattern_tags.get_style_handle())
            style = {
                "name": found.dxf.name if found is not None else None,
                "font": found.dxf.font if found is not None else None,
                "known": found is not None,
            }
        linetypes[lt.dxf.name] = style
    layouts = []
    for name in doc.layouts.names_in_taborder():
        layout = doc.layouts.get(name)
        dxf = layout.dxf_layout.dxf
        layouts.append(
            {
                "name": name,
                "taborder": dxf.taborder,
                "plot_layout_flags": dxf.plot_layout_flags,
                "paper_width": dxf.paper_width,
                "paper_height": dxf.paper_height,
                "plot_rotation": dxf.plot_rotation,
                "entities": _entities(layout),
            }
        )
    return {
        "dimstyles": sorted(d.dxf.name for d in doc.dimstyles),
        "layouts": layouts,
        "modelspace": _entities(doc.modelspace()),
        "layers": {layer.dxf.name: layer.dxf.color for layer in doc.layers},
        "linetypes": linetypes,
        "styles": [s.dxf.name for s in doc.styles],
        "shx": list(doc.styles.shx_files.keys()),
        "blocks": {b.name: _entities(b) for b in doc.blocks if not b.name.startswith("*")},
    }


def _op(imp, op):
    name = op["op"]
    rename, replace = op.get("rename", False), op.get("replace", False)
    if name == "import_modelspace":
        imp.import_modelspace()
    elif name == "import_table":
        imp.import_table(op["name"], entries=op.get("entries", "*"), replace=replace)
    elif name == "import_blocks":
        imp.import_blocks(op["names"], rename=rename)
    elif name == "import_source_blocks":
        imp.import_blocks([b.name for b in imp.source.blocks if not b.is_any_layout], rename=rename)
    elif name == "import_block":
        return imp.import_block(op["name"], rename=rename)
    elif name == "import_entities":
        entities = [e for e in imp.source.modelspace() if e.dxftype() == op["type"]]
        if "linetype" in op:
            entities = [e for e in entities if e.dxf.get("linetype", "BYLAYER") == op["linetype"]]
        imp.import_entities(entities)
    elif name == "import_paperspace_layout":
        return imp.import_paperspace_layout(op["name"]).name
    elif name == "import_paperspace_layouts":
        imp.import_paperspace_layouts()
    elif name == "recreate_source_layout":
        return imp.recreate_source_layout(op["name"]).name
    elif name == "finalize":
        imp.finalize()
    elif name == "state":
        return _state(imp.target)
    else:
        raise AssertionError(name)
    return None


def oracle_case(case):
    source = ezdxf.read(io.StringIO(case["source"]))
    target = ezdxf.read(io.StringIO(case["target"]))
    imp = Importer(source, target)
    out = []
    for op in case["ops"]:
        try:
            out.append(_op(imp, op))
        except Exception as e:  # noqa: BLE001 - error type name crosses the bridge
            out.append({"error": type(e).__name__})
    return {"ok": out}


def test_804_importer(tmp_path):
    assert_parity(CASES, oracle_case, tmp_path, pkg="dxf-addons3", bin="addons3_runner")
