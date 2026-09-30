# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: BLOCKS section (`BlocksSection`, BLOCK/ENDBLK, BLOCK_RECORD links,
entity spaces, sub-entity linking) evaluated against Rust.

Python is the oracle. Each case builds TABLES + BLOCKS against a stand-in
document (see `test_tables_section_parity`), replays scripted steps and reports
every step plus the final state as a result or exception type name.

Rust loads the entity types listed in `entity_defs.json` (3DFACE, ARC, CIRCLE,
ELLIPSE, LINE, POINT, SEQEND, SHAPE, SOLID, TEXT, TRACE, INSERT, POLYLINE,
VERTEX, BLOCK, ENDBLK); the corpus test compares only files whose BLOCKS
section contains nothing else. Scoped out (documented in rust/README.md):
ATTRIB/ATTDEF, MTEXT, LWPOLYLINE, HATCH, ... (reported `Unsupported`), safe
block deletion, block audit.
"""

from __future__ import annotations

import hashlib
import io
import json
import sys
from pathlib import Path

from ezdxf.entities import factory
from ezdxf.entities.mtext import MText as mtext_cls
from ezdxf.entities.subentity import LinkedEntities
from ezdxf.lldxf import loader
from ezdxf.lldxf.extendedtags import ExtendedTags
from ezdxf.lldxf.tagwriter import TagWriter
from ezdxf.lldxf.tags import internal_tag_compiler
from ezdxf.math import NULLVEC
from ezdxf.sections.blocks import BlocksSection
from ezdxf.sections.entities import EntitySection
from ezdxf.sections.objects import ObjectsSection
from ezdxf.sections.tables import TablesSection

from ._bridge import REPO_ROOT, assert_parity
from ._pyval import decode, typed
from ._tags import freeze_tags
from .test_tables_section_parity import (
    ENDSEC,
    ENDTAB,
    SECTION_HEAD,
    VERSIONS,
    bind_all,
    case,
    corpus,
    dict_of,
    file_facts,
    freeze_value,
    head2000,
    lines,
    rec2000,
    standin,
    step,
    tables12,
    tag_lists_of_file,
    view,
)

PKG = "dxf-doc"
BIN = "blocks_runner"
ENTITY_DEFS = REPO_ROOT / "rust" / "crates" / "dxf-doc" / "data" / "entity_defs.json"

# -- Python oracle ------------------------------------------------------------


def bind_texts(doc, texts):
    return None if texts is None else bind_all(doc, [ExtendedTags.from_text(t) for t in texts])


def build(spec: dict) -> BlocksSection:
    doc = standin(spec)
    kind = spec["kind"]
    if kind == "new":
        doc.tables = TablesSection(doc)
        doc._create_required_block_records()
        doc.blocks = BlocksSection(doc)
        doc.entities = EntitySection(doc)
        doc.objects = ObjectsSection(doc)
        return doc.blocks
    doc.is_loading = True
    if kind == "entities":
        tables = bind_texts(doc, spec["tables"])
        entities = bind_texts(doc, spec.get("entities"))
        blocks = bind_texts(doc, spec["blocks"])
        objects = bind_texts(doc, spec.get("objects"))
    else:
        if kind == "text":
            sections = loader.load_dxf_structure(internal_tag_compiler(spec["text"]), ignore_missing_eof=True)
        else:
            assert kind == "file", kind
            sections = tag_lists_of_file(spec["path"])
        raw = {name: sections.get(name) for name in ("TABLES", "ENTITIES", "BLOCKS", "OBJECTS")}
        tables = None if raw["TABLES"] is None else bind_all(doc, [ExtendedTags(e) for e in raw["TABLES"]])
        entities = None if raw["ENTITIES"] is None or not spec.get("load_entities") else bind_all(doc, [ExtendedTags(e) for e in raw["ENTITIES"]])
        blocks = None if raw["BLOCKS"] is None else bind_all(doc, [ExtendedTags(e) for e in raw["BLOCKS"]])
        objects = None if raw["OBJECTS"] is None or not spec.get("load_objects") else bind_all(doc, [ExtendedTags(e) for e in raw["OBJECTS"]])
    doc.tables = TablesSection(doc, tables)
    doc._create_required_block_records()
    doc.blocks = BlocksSection(doc, blocks)
    doc.entities = EntitySection(doc, entities)
    doc.objects = ObjectsSection(doc, objects)
    return doc.blocks


def _pt(v):
    return None if v is None else [float(v[0]), float(v[1])]


def _edge_view(edge) -> dict:
    kind = edge.type.name
    if kind == "LINE":
        return {"type": "line", "start": _pt(edge.start), "end": _pt(edge.end)}
    if kind == "ARC":
        return {
            "type": "arc", "center": _pt(edge.center), "radius": float(edge.radius),
            "start_angle": float(edge.start_angle), "end_angle": float(edge.end_angle), "ccw": int(edge.ccw),
        }
    if kind == "ELLIPSE":
        return {
            "type": "ellipse", "center": _pt(edge.center), "major_axis": _pt(edge.major_axis),
            "ratio": float(edge.ratio), "start_angle": float(edge.start_angle),
            "end_angle": float(edge.end_angle), "ccw": int(edge.ccw),
        }
    return {
        "type": "spline", "degree": int(edge.degree), "rational": int(edge.rational),
        "periodic": int(edge.periodic), "knots": [float(k) for k in edge.knot_values],
        "control_points": [_pt(p) for p in edge.control_points], "fit_points": [_pt(p) for p in edge.fit_points],
        "weights": [float(w) for w in edge.weights],
        "start_tangent": _pt(edge.start_tangent), "end_tangent": _pt(edge.end_tangent),
    }


def hatch_view(e) -> dict:
    paths = []
    for p in e.paths:
        source = list(p.source_boundary_objects)
        if p.type.name == "POLYLINE":
            paths.append({
                "type": "polyline", "flags": int(p.path_type_flags), "closed": int(p.is_closed),
                "vertices": [[float(v[0]), float(v[1]), float(v[2])] for v in p.vertices], "source": source,
            })
        else:
            paths.append({
                "type": "edges", "flags": int(p.path_type_flags),
                "edges": [_edge_view(edge) for edge in p.edges], "source": source,
            })
    pattern = None
    if e.pattern is not None:
        pattern = [
            {"angle": float(l.angle), "base": _pt(l.base_point), "offset": _pt(l.offset),
             "dashes": [float(d) for d in l.dash_length_items]}
            for l in e.pattern.lines
        ]
    g = e.gradient
    gradient = None
    if g is not None:
        gradient = {
            "kind": int(g.kind), "colors": int(g.number_of_colors), "color1": [int(c) for c in g.color1],
            "aci1": g.aci1, "color2": [int(c) for c in g.color2], "aci2": g.aci2,
            "one_color": int(g.one_color), "rotation": float(g.rotation), "centered": float(g.centered),
            "tint": float(g.tint), "name": g.name,
        }
    return {"paths": paths, "pattern": pattern, "gradient": gradient, "seeds": [_pt(s) for s in e.seeds]}


SURFACE_MATRICES = {
    "EXTRUDEDSURFACE": ["transformation_matrix_extruded_entity", "sweep_entity_transformation_matrix", "path_entity_transformation_matrix"],
    "LOFTEDSURFACE": ["transformation_matrix_lofted_entity"],
    "REVOLVEDSURFACE": ["transformation_matrix_revolved_entity"],
    "SWEPTSURFACE": [
        "transformation_matrix_sweep_entity", "transformation_matrix_path_entity",
        "sweep_entity_transformation_matrix", "path_entity_transformation_matrix",
    ],
}


def entity_view(e) -> dict:
    out = view(e)
    if e.dxftype() == "LWPOLYLINE":
        out["lwpoints"] = [[float(v) for v in p] for p in e.lwpoints]
    elif e.dxftype() in ("IMAGE", "WIPEOUT", "PDFUNDERLAY", "DWFUNDERLAY", "DGNUNDERLAY", "PDFREFERENCE"):
        out["boundary"] = [[float(v[0]), float(v[1])] for v in e.boundary_path]
    elif e.dxftype() in ("SPLINE", "HELIX"):
        out["spline"] = {
            "fit": [[float(x) for x in p] for p in e.fit_points],
            "control": [[float(x) for x in p] for p in e.control_points],
            "knots": [float(x) for x in e.knots],
            "weights": [float(x) for x in e.weights],
        }
    elif e.dxftype() == "ACAD_TABLE":
        out["storage"] = [freeze_tags(t) for t in e.xtags.subclasses[1:]]
        out["embedded"] = None if e.embedded_objects is None else [freeze_tags(t) for t in e.embedded_objects]
    elif e.dxftype() in ("BODY", "REGION", "3DSOLID", "SURFACE"):
        out["sat"] = list(e.sat)
    elif e.dxftype() in SURFACE_MATRICES:
        out["sat"] = list(e.sat)
        out["matrices"] = [[float(x) for x in getattr(e, name)] for name in SURFACE_MATRICES[e.dxftype()]]
    elif e.dxftype() in ("OLE2FRAME", "ACAD_PROXY_ENTITY"):
        raw = e.acdb_ole2frame if e.dxftype() == "OLE2FRAME" else e.acdb_proxy_entity
        out["raw"] = None if raw is None else freeze_tags(raw)
    elif e.dxftype() == "MLINE":
        out["mline"] = [
            {
                "location": [float(x) for x in v.location], "direction": [float(x) for x in v.line_direction],
                "miter": [float(x) for x in v.miter_direction],
                "line": [[float(x) for x in p] for p in v.line_params],
                "fill": [[float(x) for x in p] for p in v.fill_params],
            }
            for v in e.vertices
        ]
    elif e.dxftype() in ("MULTILEADER", "MLEADER"):
        ctx = e.context
        out["mleader"] = {
            "heads": [[int(h.index), h.handle] for h in e.arrow_heads],
            "attribs": [[a.handle, int(a.index), float(a.width), a.text] for a in e.block_attribs],
            "leaders": len(ctx.leaders),
            "lines": [len(d.lines) for d in ctx.leaders],
            "mtext": ctx.mtext is not None,
            "block": ctx.block is not None,
        }
    elif e.dxftype() == "LEADER":
        out["vertices"] = [[float(x) for x in v] for v in e.vertices]
    elif e.dxftype() == "MESH":
        out["mesh"] = {
            "vertices": [[float(x) for x in v] for v in e.vertices],
            "faces": [[int(i) for i in f] for f in e.faces],
            "edges": [int(i) for i in e.edges.values],
            "creases": [float(c) for c in e.creases],
        }
    elif e.dxftype() == "MTEXT":
        out["text"] = e.text
    elif e.dxftype() == "VIEWPORT":
        out["frozen_layers"] = list(e.frozen_layers)
    elif e.dxftype() in ("HATCH", "MPOLYGON"):
        out["hatch"] = hatch_view(e)
    elif e.dxftype() in ("ATTRIB", "ATTDEF"):
        out["xrecord"] = None if e._xrecord is None else freeze_tags(e._xrecord)
        m = e._embedded_mtext
        out["embedded"] = None if m is None else {
            "attribs": [
                [name, freeze_value(mtext_cls, name, value)]
                for name, value in sorted(m.dxf.all_existing_dxf_attribs().items())
                if name not in ("handle", "owner")
            ],
            "text": m.text,
        }
    if isinstance(e, LinkedEntities):
        out["subs"] = [entity_view(s) for s in e._sub_entities if s.is_alive]
        out["seqend"] = view(e.seqend) if e.seqend is not None and e.seqend.is_alive else None
    return out


def layout_view(record) -> dict:
    def alive(e):
        return view(e) if e is not None and e.is_alive else None

    return {
        "record": view(record),
        "block": alive(record.block),
        "endblk": alive(record.endblk),
        "layout": record.block_layout is not None,
        "space": [entity_view(e) for e in record.entity_space],
    }


def state(blocks: BlocksSection) -> dict:
    doc = blocks.doc
    table = doc.block_records
    return {
        "records": [layout_view(r) for r in table],
        "keys": list(table.entries.keys()),
        "db": [[h, e.dxftype()] for h, e in doc.entitydb.items()],
        "seed": str(doc.entitydb.handles),
        "counter": blocks._anonymous_block_counter,
    }


def export_text(blocks: BlocksSection, version: str) -> str:
    stream = io.StringIO()
    blocks.export_dxf(TagWriter(stream, dxfversion=version))
    return stream.getvalue()


def entities_text(blocks: BlocksSection, version: str) -> str:
    # the stand-in document has no layouts: export the modelspace and the
    # *Paper_Space record like `EntitySection.export_dxf` does for the
    # active layout
    doc = blocks.doc
    stream = io.StringIO()
    writer = TagWriter(stream, dxfversion=version)
    writer.write_str("  0\nSECTION\n  2\nENTITIES\n")
    for name in ("*Model_Space", "*Paper_Space"):
        doc.block_records.get(name).entity_space.export_dxf(writer)
    writer.write_tag2(0, "ENDSEC")
    return stream.getvalue()


def object_view(e) -> dict:
    out = view(e)
    name = type(e).__name__
    if name in ("Dictionary", "DictionaryWithDefault"):
        out["dict"] = [[k, v] for k, v in e._data.items()]
        out["value_code"] = e._value_code
    elif name == "SortEntsTable":
        out["table"] = [[k, v] for k, v in e.table.items()]
    elif name == "FieldList":
        out["handles"] = list(e.handles)
    elif name == "Material":
        out["matrices"] = [
            None if m is None else [typed(x) for x in m]
            for m in (
                e.diffuse_mapper_matrix, e.specular_mapper_matrix, e.reflexion_mapper_matrix,
                e.opacity_mapper_matrix, e.bump_mapper_matrix, e.refraction_mapper_matrix,
                e.normal_mapper_matrix,
            )
        ]
    elif name == "DXFGroup":
        out["handles"] = sorted(e._handles)
    elif name == "SpatialFilter":
        cols = lambda m: [typed(x) for i in range(3) for x in m.get_col(i)]  # noqa: E731
        out["vertices"] = [[typed(x) for x in v] for v in e.boundary_vertices]
        out["inverse"] = cols(e.inverse_insert_matrix)
        out["transform"] = cols(e.transform_matrix)
    elif name == "VisualStyle":
        out["xdata"] = freeze_tags(e.acad_xdata)
    elif name == "MLineStyle":
        out["elements"] = [[typed(x) for x in el] for el in e.elements]
    elif name == "XRecord":
        out["payload"] = freeze_tags(e.tags)
    elif name == "DXFTagStorage":
        out["storage"] = [freeze_tags(t) for t in e.xtags.subclasses[1:]]
        out["embedded"] = None if e.embedded_objects is None else [freeze_tags(t) for t in e.embedded_objects]
    return out


def objects_text(blocks: BlocksSection, version: str) -> str:
    stream = io.StringIO()
    blocks.doc.objects.export_dxf(TagWriter(stream, dxfversion=version))
    return stream.getvalue()


def do_step(blocks: BlocksSection, s: dict):
    op = s["op"]
    name = decode(s["name"]) if "name" in s else None
    if op == "objects_export":
        return objects_text(blocks, s["version"])
    if op == "objects_digest":
        text = objects_text(blocks, s["version"])
        return [len(text), hashlib.sha256(text.encode("utf-8")).hexdigest()]
    if op == "objects_len":
        return len(blocks.doc.objects)
    if op == "objects_state":
        return [object_view(e) for e in blocks.doc.objects]
    if op == "entities_export":
        return entities_text(blocks, s["version"])
    if op == "entities_digest":
        text = entities_text(blocks, s["version"])
        return [len(text), hashlib.sha256(text.encode("utf-8")).hexdigest()]
    if op == "entities_len":
        record = blocks.doc.block_records
        return sum(len(record.get(n).entity_space) for n in ("*Model_Space", "*Paper_Space"))
    if op == "export":
        return export_text(blocks, s["version"])
    if op == "digest":
        text = export_text(blocks, s["version"])
        return [len(text), hashlib.sha256(text.encode("utf-8")).hexdigest()]
    if op == "len":
        return len(blocks)
    if op == "block_names":
        return blocks.block_names()
    if op == "contains":
        return name in blocks
    if op in ("getitem", "get"):
        layout = blocks[name] if op == "getitem" else blocks.get(name)
        if layout is None:
            return None
        return [typed(layout.block_record.dxf.handle), typed(layout.block_record.dxf.name)]
    if op == "new":
        base = decode(s["base_point"]) if "base_point" in s else NULLVEC
        return layout_view(blocks.new(name, base, dict_of(s.get("dxfattribs"))).block_record)
    if op == "new_anonymous":
        base = decode(s["base_point"]) if "base_point" in s else NULLVEC
        return layout_view(blocks.new_anonymous_block(s["type_char"], base).block_record)
    if op == "anonymous_name":
        return blocks.anonymous_block_name(s["type_char"])
    if op == "rename":
        blocks.rename_block(name, decode(s["new_name"]))
        return None
    if op == "delete":
        del blocks[name]
        return None
    if op == "state":
        return state(blocks)
    raise AssertionError(op)


def expected(case_: dict):
    try:
        blocks = build(case_["init"])
    except Exception as e:  # noqa: BLE001 - the bridge compares type names
        return {"error": type(e).__name__}
    steps = []
    for s in case_["steps"]:
        try:
            steps.append({"ok": do_step(blocks, s)})
        except Exception as e:  # noqa: BLE001
            steps.append({"error": type(e).__name__})
    try:
        final = {"ok": state(blocks)}
    except Exception as e:  # noqa: BLE001
        final = {"error": type(e).__name__}
    return {"ok": {"steps": steps, "state": final}}


# -- case helpers ---------------------------------------------------------------


def new(version="AC1015", seed="1") -> dict:
    return {"kind": "new", "version": version, "seed": seed}


def text_init(text, version="AC1015", seed="1000", load_entities=False) -> dict:
    return {"kind": "text", "text": text, "version": version, "seed": seed, "load_entities": load_entities}


def entities_init(tables, blocks, version="AC1015", seed="1000") -> dict:
    return {"kind": "entities", "tables": tables, "blocks": blocks, "version": version, "seed": seed}


def exports(versions=VERSIONS) -> list[dict]:
    return [step("export", version=v) for v in versions]


def inspect() -> list[dict]:
    return [step("len"), step("block_names"), step("state")]


# -- fixtures -------------------------------------------------------------------


def ent(dxftype, *subs, layer="0", common=()):
    """Entity spec: `subs` are (subclass marker, [(code, value), ...])."""
    return dxftype, subs, layer, tuple(common)


def render(e, handle, owner, version) -> str:
    dxftype, subs, layer, common = e
    if version == "AC1009":
        pairs = [(0, dxftype), (5, handle), (8, layer), *common]
        xdata = []
        for marker, body in subs:
            if marker == "XDATA":
                xdata += body
            elif marker not in ("AcDbXrecord", None):
                pairs += body
        return lines(*pairs, *xdata)
    pairs = [(0, dxftype), (5, handle), (330, owner), (100, "AcDbEntity"), (8, layer), *common]
    for marker, body in subs:
        pairs += body if marker in (None, "XDATA") else [(100, marker), *body]
    return lines(*pairs)


def block_text(name, handle, owner, version, flags=0, base=(0.0, 0.0, 0.0), layer="0", name3=None) -> str:
    name3 = name if name3 is None else name3
    if version == "AC1009":
        return lines((0, "BLOCK"), (5, handle), (8, layer), (2, name), (70, flags), (10, base[0]), (20, base[1]), (30, base[2]), (3, name3))
    return lines(
        (0, "BLOCK"), (5, handle), (330, owner), (100, "AcDbEntity"), (8, layer), (100, "AcDbBlockBegin"),
        (2, name), (70, flags), (10, base[0]), (20, base[1]), (30, base[2]), (3, name3), (1, ""),
    )


def endblk_text(handle, owner, version) -> str:
    if version == "AC1009":
        return lines((0, "ENDBLK"), (5, handle), (8, "0"))
    return lines((0, "ENDBLK"), (5, handle), (330, owner), (100, "AcDbEntity"), (8, "0"), (100, "AcDbBlockEnd"))


def seqend() -> tuple:
    return ent("SEQEND")


def xyz(code, x, y, z=None):
    pairs = [(code, x), (code + 10, y)]
    if z is not None:
        pairs.append((code + 20, z))
    return pairs


class Fixture:
    """TABLES (BLOCK_RECORD table only) plus BLOCKS text for `version`."""

    def __init__(self, version, blocks, records=None):
        self.version = version
        self.blocks = blocks
        names = records if records is not None else [name for name, _ in blocks]
        self.record_handles = {name: f"{0x20 + i:X}" for i, name in enumerate(names)}
        self.next = 0x100

    def handle(self) -> str:
        self.next += 1
        return f"{self.next:X}"

    def tables(self) -> str:
        if self.version == "AC1009":
            return tables12()
        out = SECTION_HEAD + head2000("LAYER", "2", 3)
        out += rec2000("LAYER", "AcDbLayerTableRecord", "50", "2", (2, "0"), (70, 0), (62, 7), (6, "Continuous"))
        out += rec2000("LAYER", "AcDbLayerTableRecord", "51", "2", (2, "Frozen"), (70, 0), (62, 1), (6, "Continuous"))
        out += rec2000("LAYER", "AcDbLayerTableRecord", "52", "2", (2, "Other"), (70, 0), (62, 2), (6, "Continuous"))
        out += ENDTAB
        out += head2000("BLOCK_RECORD", "1", len(self.record_handles))
        for name, handle in self.record_handles.items():
            out += rec2000("BLOCK_RECORD", "AcDbBlockTableRecord", handle, "1", (2, name), (340, "0"))
        return out + ENDTAB + ENDSEC

    def blocks_text(self) -> str:
        v = self.version
        out = lines((0, "SECTION"), (2, "BLOCKS"))
        for name, content in self.blocks:
            owner = self.record_handles.get(name, "0")
            out += block_text(name, self.handle(), owner, v)
            for e in content:
                out += render(e, self.handle(), owner, v)
            out += endblk_text(self.handle(), owner, v)
        return out + ENDSEC

    def text(self) -> str:
        return self.tables() + self.blocks_text()

    def init(self) -> dict:
        return text_init(self.text(), self.version)


def block_of(*content, name="Blk") -> list:
    return [("*Model_Space", []), ("*Paper_Space", []), (name, list(content))]


# -- entity catalog -------------------------------------------------------------

P1 = [(10, 1.0), (20, 2.0), (30, 3.0)]
V2D = [(10, 1.0), (20, 2.0), (30, 0.0)]

LINE = ent("LINE", ("AcDbLine", [*P1, (11, 4.0), (21, 5.0), (31, 6.0)]))
LINE_STYLED = ent("LINE", ("AcDbLine", [*P1, (11, 4.0), (21, 5.0), (31, 6.0)]), layer="Walls", common=[(6, "DASHED"), (62, 1), (370, 35), (48, 0.5)])
POINT = ent("POINT", ("AcDbPoint", [*P1, (50, 15.0)]))
CIRCLE = ent("CIRCLE", ("AcDbCircle", [*P1, (40, 2.5)]))
ARC = ent("ARC", ("AcDbCircle", [*P1, (40, 2.5)]), ("AcDbArc", [(50, 10.0), (51, 90.0)]))
ELLIPSE = ent("ELLIPSE", ("AcDbEllipse", [*P1, (11, 2.0), (21, 0.0), (31, 0.0), (40, 0.5), (41, 0.0), (42, 6.283185307179586)]))
SHAPE = ent("SHAPE", ("AcDbShape", [(39, 0.5), *P1, (40, 2.0), (2, "shp"), (50, 0.0), (41, 1.0), (51, 0.0)]))
SOLID4 = ent("SOLID", ("AcDbTrace", [(10, 0.0), (20, 0.0), (30, 0.0), (11, 1.0), (21, 0.0), (31, 0.0), (12, 0.0), (22, 1.0), (32, 0.0), (13, 1.0), (23, 1.0), (33, 0.0)]))
SOLID3 = ent("SOLID", ("AcDbTrace", [(10, 0.0), (20, 0.0), (30, 0.0), (11, 1.0), (21, 0.0), (31, 0.0), (12, 0.0), (22, 1.0), (32, 0.0)]))
TRACE = ent("TRACE", ("AcDbTrace", [(10, 0.0), (20, 0.0), (30, 0.0), (11, 1.0), (21, 0.0), (31, 0.0), (12, 0.0), (22, 1.0), (32, 0.0)]))
FACE3D = ent("3DFACE", ("AcDbFace", [(10, 0.0), (20, 0.0), (30, 0.0), (11, 1.0), (21, 0.0), (31, 0.0), (12, 0.0), (22, 1.0), (32, 0.0), (13, 1.0), (23, 1.0), (33, 1.0), (70, 3)]))
TEXT = ent("TEXT", ("AcDbText", [*P1, (40, 2.5), (1, "hello"), (50, 15.0), (41, 0.8), (51, 5.0), (7, "Standard")]), ("AcDbText", [(72, 1), (11, 1.0), (21, 2.0), (31, 3.0), (73, 2)]))
TEXT_MIN = ent("TEXT", ("AcDbText", [(10, 0.0), (20, 0.0), (30, 0.0), (40, 1.0), (1, "x")]), ("AcDbText", []))
INSERT = ent("INSERT", ("AcDbBlockReference", [(2, "Blk1"), *P1, (41, 2.0), (42, 3.0), (43, 4.0), (50, 45.0)]))
INSERT_MULTI = ent("INSERT", ("AcDbMInsertBlock", [(2, "Blk1"), *P1, (70, 3), (71, 2), (44, 1.5), (45, 2.5), (210, 0.0), (220, 0.0), (230, -1.0)]))
INSERT_FOLLOW = ent("INSERT", ("AcDbBlockReference", [(66, 1), (2, "Blk1"), *P1]))


def poly(flags, *, vertices, vertex_flags=0, common=(), extra=()):
    head = ent("POLYLINE", ({0: "AcDb2dPolyline", 8: "AcDb3dPolyline", 16: "AcDbPolygonMesh", 64: "AcDbPolyFaceMesh"}[flags & 88], [(66, 1), (10, 0.0), (20, 0.0), (30, 0.0), (70, flags), *extra]), common=common)
    verts = []
    for i, (x, y, z) in enumerate(vertices):
        body = [(10, x), (20, y), (30, z), (70, vertex_flags)]
        markers = ("AcDbVertex", "AcDb2dVertex")
        if vertex_flags & 192 == 192:
            markers = ("AcDbVertex", "AcDbPolyFaceMeshVertex")
        elif vertex_flags & 128:
            markers = ("AcDbFaceRecord",)
            body = [(10, 0.0), (20, 0.0), (30, 0.0), (70, 128), (71, 1), (72, 2), (73, 3)]
        elif vertex_flags & 64:
            markers = ("AcDbVertex", "AcDbPolygonMeshVertex")
        elif vertex_flags & 32:
            markers = ("AcDbVertex", "AcDb3dPolylineVertex")
        verts.append(ent("VERTEX", *[(m, body if m == markers[-1] else []) for m in markers]))
    return [head, *verts, seqend()]


POLY2D = poly(1, vertices=[(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (1.0, 1.0, 0.0)], extra=[(40, 0.1), (41, 0.2)])
POLY3D = poly(8, vertices=[(0.0, 0.0, 0.0), (1.0, 0.0, 1.0), (1.0, 1.0, 2.0)], vertex_flags=32)
POLYMESH = poly(16, vertices=[(0.0, 0.0, 0.0), (1.0, 0.0, 1.0)], vertex_flags=64, extra=[(71, 2), (72, 1), (73, 2), (74, 3), (75, 6)])
POLYFACE = poly(64, vertices=[(0.0, 0.0, 0.0), (1.0, 0.0, 1.0)], vertex_flags=192) + poly(64, vertices=[(0.0, 0.0, 0.0)], vertex_flags=128)
POLY_EMPTY = [ent("POLYLINE", ("AcDb2dPolyline", [(66, 1), (70, 0)])), seqend()]

LW_POINTS = [(10, 0.0), (20, 0.0), (10, 1.0), (20, 0.0), (40, 0.1), (41, 0.2), (42, 0.5), (10, 1.0), (20, 1.0), (42, -1.0)]
LWPOLY = ent("LWPOLYLINE", ("AcDbPolyline", [(90, 3), (70, 1), (43, 0.5), (38, 1.5), (39, 2.0), *LW_POINTS, (210, 0.0), (220, 0.0), (230, -1.0)]))
LWPOLY_MIN = ent("LWPOLYLINE", ("AcDbPolyline", [(90, 1), (10, 5.0), (20, 6.0)]))
LWPOLY_EMPTY = ent("LWPOLYLINE", ("AcDbPolyline", [(90, 0), (70, 0)]))
LWPOLY_STRAY = ent("LWPOLYLINE", ("AcDbPolyline", [(90, 1), (40, 9.0), (10, 5.0), (20, 6.0), (41, 3.0)]))
LWPOLY_RECOVER = ent("LWPOLYLINE", ("AcDbPolyline", [(90, 1), (62, 3), (8, "Late"), (10, 5.0), (20, 6.0)]))
LWPOLY_NOSUB = ent("LWPOLYLINE")
LWPOLY_PROXY = ent("LWPOLYLINE", ("AcDbPolyline", [(90, 1), (10, 5.0), (20, 6.0)]), common=[(160, 2), (310, "AABB")])
MTEXT_TEXT = ent("MTEXT", ("AcDbMText", [*P1, (40, 2.5), (41, 10.0), (71, 5), (72, 1), (1, "hello\\Pworld"), (7, "Standard"), (50, 15.0), (73, 1), (44, 1.5)]))
MTEXT_MIN = ent("MTEXT", ("AcDbMText", [(10, 0.0), (20, 0.0), (30, 0.0), (1, "")]))
MTEXT_LONG = ent("MTEXT", ("AcDbMText", [*P1, (40, 2.5), (3, "a" * 250), (3, "b" * 250), (1, "tail"), (7, "Standard")]))
MTEXT_CARET = ent("MTEXT", ("AcDbMText", [*P1, (40, 2.5), (3, "c" * 249 + "^"), (1, "d" * 10)]))
MTEXT_CARET_LAST = ent("MTEXT", ("AcDbMText", [*P1, (40, 2.5), (1, "e" * 249 + "^")]))
MTEXT_CR = ent("MTEXT", ("AcDbMText", [*P1, (40, 2.5), (1, "one\r\ntwo\nthree")]))
MTEXT_BADATTR = ent("MTEXT", ("AcDbMText", [*P1, (40, -1.0), (71, 11), (72, 2), (73, 3), (44, 9.0), (90, 99)]))
MTEXT_BG = ent("MTEXT", ("AcDbMText", [*P1, (40, 2.5), (1, "bg"), (90, 3), (63, 2), (45, 1.5), (421, 255), (441, 0)]))
MTEXT_NOSUB = ent("MTEXT")
MTEXT_RECOVER = ent("MTEXT", ("AcDbMText", [*P1, (40, 2.5), (1, "r"), (62, 5)]))
MTEXT_COLUMNS = ent("MTEXT", ("AcDbMText", [*P1, (40, 2.5), (1, "c"), (75, 1), (76, 2)]))
MTEXT_PROXY = ent("MTEXT", ("AcDbMText", [*P1, (40, 2.5), (1, "p")]), common=[(160, 2), (310, "AABB")])

TEXT_PART = [*P1, (40, 2.5), (1, "CONTENT"), (50, 30.0), (7, "Standard")]
ATTDEF = ent("ATTDEF", ("AcDbText", TEXT_PART), ("AcDbAttributeDefinition", [(3, "PROMPT"), (2, "TAG2"), (70, 2)]))
ATTDEF_FULL = ent(
    "ATTDEF",
    ("AcDbText", [*P1, (40, 2.5), (1, "D"), (41, 0.8), (51, 5.0), (71, 2), (72, 1), (11, 1.0), (21, 2.0), (31, 3.0), (210, 0.0), (220, 0.0), (230, -1.0)]),
    ("AcDbAttributeDefinition", [(280, 0), (3, "P"), (2, "T"), (70, 9), (74, 2), (73, 4), (280, 1)]),
)
ATTDEF_MIN = ent("ATTDEF", ("AcDbText", [(10, 0.0), (20, 0.0), (30, 0.0), (40, 1.0), (1, "")]), ("AcDbAttributeDefinition", [(3, ""), (2, "T"), (70, 0)]))
ATTRIB = ent("ATTRIB", ("AcDbText", TEXT_PART), ("AcDbAttribute", [(2, "TAG1"), (70, 0)]))
ATTRIB_FULL = ent(
    "ATTRIB",
    ("AcDbText", [*P1, (40, 2.5), (1, "A"), (72, 1), (11, 1.0), (21, 2.0), (31, 3.0), (71, 4), (210, 0.0), (220, 0.0), (230, -1.0)]),
    ("AcDbAttribute", [(280, 0), (2, "T"), (70, 5), (74, 3), (73, 6), (280, 1)]),
)
ATTRIB_BAD = ent("ATTRIB", ("AcDbText", [*P1, (40, -1.0), (1, "x"), (72, 9), (71, 3)]), ("AcDbAttribute", [(2, "a^"), (70, 0), (74, 9), (280, 5)]))
ATTRIB_RECOVER = ent("ATTRIB", ("AcDbText", TEXT_PART), ("AcDbAttribute", [(2, "T"), (70, 0), (62, 3), (8, "Late")]))
ATTRIB_NOSUB = ent("ATTRIB")
ATTRIB_NO_ATTR = ent("ATTRIB", ("AcDbText", TEXT_PART))
ATTRIB_PROXY = ent("ATTRIB", ("AcDbText", TEXT_PART), ("AcDbAttribute", [(2, "T"), (70, 0)]), common=[(160, 2), (310, "AABB")])
XREC = ("AcDbXrecord", [(280, 1), (70, 2), (70, 0), (70, 1), (340, "ABC"), (10, 1.0), (20, 2.0), (30, 3.0)])
EMBED = (None, [(101, "Embedded Object"), (10, 1.0), (20, 2.0), (30, 0.0), (40, 2.5), (41, 0.0), (71, 1), (72, 5), (3, "x" * 250), (1, "line\\Ptwo"), (7, "Standard"), (73, 1), (44, 1.0)])
ATTRIB_2018 = ent("ATTRIB", ("AcDbText", TEXT_PART), ("AcDbAttribute", [(280, 0), (2, "T"), (70, 0), (73, 0), (74, 0), (280, 0), (71, 2), (72, 0), (11, 1.0), (21, 2.0), (31, 3.0)]), XREC, EMBED)
ATTDEF_2018 = ent("ATTDEF", ("AcDbText", TEXT_PART), ("AcDbAttributeDefinition", [(3, "P"), (2, "T"), (70, 0), (71, 4), (72, 0)]), EMBED)
ATTRIB_XREC = ent("ATTRIB", ("AcDbText", TEXT_PART), ("AcDbAttribute", [(2, "T"), (70, 0)]), XREC)

def mview(*frozen, hide=0, drop=0):
    body = [
        (1001, "ACAD"), (1000, "MVIEW"), (1002, "{"), (1070, 16),
        *xyz(1010, 1.0, 2.0, 3.0), *xyz(1010, 0.0, 0.0, 1.0),
        (1040, 15.0), (1040, 20.0), (1040, 5.0), (1040, 6.0), (1040, 50.0), (1040, 1.0), (1040, -1.0),
        (1070, 2), (1070, 100), (1070, 1), (1070, 1), (1070, 0), (1070, 1), (1070, 0), (1070, 0),
        (1040, 5.0), (1040, 0.5), (1040, 0.25), (1040, 10.0), (1040, 11.0), (1040, 12.0), (1040, 13.0),
        (1070, hide), (1002, "{"), *[(1003, n) for n in frozen], (1002, "}"), (1002, "}"),
    ]
    return body[: len(body) - drop] if drop else body


VP_BODY = [
    (10, 1.0), (20, 2.0), (30, 0.0), (40, 100.0), (41, 50.0), (68, 1), (69, 2),
    (12, 5.0), (22, 6.0), (13, 1.0), (23, 2.0), (14, 5.0), (24, 5.0), (15, 8.0), (25, 8.0),
    (16, 0.0), (26, 0.0), (36, 1.0), (17, 1.0), (27, 2.0), (37, 3.0),
    (42, 55.0), (43, 1.0), (44, -1.0), (45, 30.0), (50, 5.0), (51, 15.0), (72, 200),
]
VP_TAIL = [(90, 32768), (340, "AB"), (1, "plot"), (281, 3), (71, 1), (74, 3), (110, 1.0), (120, 2.0), (130, 3.0),
           (345, "CC"), (346, "DD"), (79, 2), (146, 0.5)]
VIEWPORT = ent("VIEWPORT", ("AcDbViewport", [*VP_BODY, *VP_TAIL]))
VIEWPORT_FROZEN = ent("VIEWPORT", ("AcDbViewport", [*VP_BODY, (331, "51"), (331, "52"), (331, "ZZ"), *VP_TAIL]))
VIEWPORT_2007 = ent("VIEWPORT", ("AcDbViewport", [*VP_BODY, *VP_TAIL, (170, 2), (61, 5), (332, "E1"), (333, "E2"), (348, "E3"), (292, 0), (282, 2), (141, 0.5), (142, 0.6), (63, 1), (421, 2), (431, 3), (361, "F1"), (335, "R1"), (343, "R2")]))
VIEWPORT_MIN = ent("VIEWPORT", ("AcDbViewport", [(10, 0.0), (20, 0.0), (30, 0.0), (40, 1.0), (41, 1.0)]))
VIEWPORT_NOSUB = ent("VIEWPORT")
VIEWPORT_BAD = ent("VIEWPORT", ("AcDbViewport", [*VP_BODY, (281, 9), (79, 9), (71, 3), (111, 0.0), (121, 0.0), (131, 0.0)]))
VIEWPORT_PROXY = ent("VIEWPORT", ("AcDbViewport", VP_BODY), common=[(160, 2), (310, "AABB")])
VIEWPORT_R12 = ent("VIEWPORT", ("", VP_BODY), common=[(1, "x")])
VP12 = lambda *frozen, **kw: ent("VIEWPORT", ("", [*VP_BODY]), ("XDATA", mview(*frozen, **kw)))
VP12_XDATA_SHORT = ent("VIEWPORT", ("", [*VP_BODY]), ("XDATA", mview(drop=20)))
VP12_OTHER_APP = ent("VIEWPORT", ("", [*VP_BODY]), ("XDATA", [(1001, "OTHER"), (1000, "x")]))
VP12_NOXDATA = ent("VIEWPORT", ("", [*VP_BODY]))

HATCH_HEAD = [(10, 0.0), (20, 0.0), (30, 1.5), (210, 0.0), (220, 0.0), (230, 1.0)]


def hatch(paths=(), *, head=None, pattern_name="SOLID", solid=1, style=0, ptype=1, pattern=None, seeds=None,
          gradient=None, extra=(), pixel=None, marker="AcDbHatch", common=(), xdata=()):
    body = [*(HATCH_HEAD if head is None else head), (2, pattern_name), (70, solid), (71, 0)]
    if paths is not None:
        body += [(91, len(paths)), *[t for p in paths for t in p]]
    body += [(75, style), (76, ptype), *extra]
    if pattern is not None:
        body += [(52, 15.0), (41, 2.0), (77, 0), (78, len(pattern)), *[t for p in pattern for t in p]]
    if pixel is not None:
        body += [(47, pixel)]
    if seeds is not None:
        body += [(98, len(seeds)), *[t for x, y in seeds for t in ((10, x), (20, y))]]
    if gradient is not None:
        body += gradient
    subs = [(marker, body)]
    if xdata:
        subs.append(("XDATA", list(xdata)))
    return ent("HATCH", *subs, common=common)


def mpolygon(paths=(), *, solid=0, pattern=None, gradient=None, extra=(), pixel=None, head=None, tail=()):
    body = [(70, 1), *(HATCH_HEAD if head is None else head), (2, "SOLID"), (71, solid)]
    if paths is not None:
        body += [(91, len(paths)), *[t for p in paths for t in p]]
    body += [(76, 1), *extra]
    if pattern is not None:
        body += [(52, 15.0), (41, 2.0), (77, 0)]
    if pixel is not None:
        body += [(47, pixel)]
    if pattern is not None:
        body += [(78, len(pattern)), *[t for p in pattern for t in p]]
    body += [(63, 5), (11, 0.5), (21, 0.25), (99, 1), *tail]
    if gradient is not None:
        body += gradient
    return ent("MPOLYGON", ("AcDbMPolygon", body))


def poly_path(points, closed=1, flags=7, bulges=False, source=(), three_d=False):
    tags = [(92, flags), (72, int(bulges)), (73, closed), (93, len(points))]
    for p in points:
        tags += [(10, p[0]), (20, p[1])]
        if three_d:
            tags += [(30, 0.5)]
        if bulges:
            tags += [(42, p[2] if len(p) > 2 else 0.0)]
    return [*tags, (97, len(source)), *[(330, h) for h in source]]


def edge_path(edges, flags=1, source=()):
    tags = [(92, flags), (93, len(edges))]
    for e in edges:
        tags += e
    return [*tags, (97, len(source)), *[(330, h) for h in source]]


E_LINE = [(72, 1), (10, 0.0), (20, 0.0), (11, 4.0), (21, 0.0)]
E_ARC = [(72, 2), (10, 2.0), (20, 2.0), (40, 2.0), (50, 0.0), (51, 90.0), (73, 1)]
E_ARC_CW = [(72, 2), (10, 2.0), (20, 2.0), (40, 2.0), (50, 30.0), (51, 100.0), (73, 0)]
E_ELLIPSE = [(72, 3), (10, 1.0), (20, 1.0), (11, 2.0), (21, 0.0), (40, 0.5), (50, 0.0), (51, 180.0), (73, 1)]
E_SPLINE = [
    (72, 4), (94, 3), (73, 0), (74, 0), (95, 6), (96, 3),
    *[(40, k) for k in (0.0, 0.0, 0.0, 1.0, 1.0, 1.0)],
    (10, 0.0), (20, 0.0), (10, 1.0), (20, 2.0), (10, 3.0), (20, 0.0),
    (97, 0),
]
E_SPLINE_RAT = [
    (72, 4), (94, 2), (73, 1), (74, 1), (95, 6), (96, 3),
    *[(40, k) for k in (0.0, 0.0, 0.0, 1.0, 1.0, 1.0)],
    (10, 0.0), (20, 0.0), (42, 1.0), (10, 1.0), (20, 2.0), (42, 2.0), (10, 3.0), (20, 0.0), (42, 1.0),
    (97, 0),
]
E_SPLINE_FIT = [
    (72, 4), (94, 3), (73, 0), (74, 0), (95, 6), (96, 3),
    *[(40, k) for k in (0.0, 0.0, 0.0, 1.0, 1.0, 1.0)],
    (10, 0.0), (20, 0.0), (10, 1.0), (20, 2.0), (10, 3.0), (20, 0.0),
    (97, 2), (11, 0.5), (21, 0.5), (11, 2.5), (21, 0.5),
]
E_SPLINE_TANGENTS = [*E_SPLINE_FIT, (12, 1.0), (22, 0.0), (13, 0.0), (23, -1.0)]
E_SPLINE_BADW = [
    (72, 4), (94, 3), (73, 1), (74, 0), (95, 3), (96, 2),
    (40, 0.0), (40, 0.5), (40, 1.0), (10, 0.0), (20, 0.0), (42, 1.0), (10, 1.0), (20, 1.0),
    (97, 0),
]
E_SPLINE_NOKNOTS = [(72, 4), (94, 3), (73, 0), (74, 0), (95, 0), (96, 1), (10, 0.0), (20, 0.0), (97, 0)]
E_UNKNOWN = [(72, 9), (10, 0.0), (20, 0.0)]

SQUARE = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)]
DASHES = [(53, 45.0), (43, 0.0), (44, 0.0), (45, -0.5), (46, 0.5), (79, 2), (49, 0.5), (49, -0.5)]
DASHES_SOLID = [(53, 0.0), (43, 1.0), (44, 2.0), (45, 0.0), (46, 1.0), (79, 0)]
GRADIENT = [
    (450, 1), (451, 0), (460, 0.5), (461, 1.0), (452, 0), (462, 0.3), (453, 2),
    (463, 0.0), (63, 5), (421, 255), (463, 1.0), (63, 7), (421, 16711680), (470, "SPHERICAL"),
]
GRADIENT_ONE = [
    (450, 0), (451, 0), (460, 0.0), (461, 0.0), (452, 1), (462, 0.5), (453, 1),
    (463, 0.0), (421, 65280), (470, "LINEAR"),
]
BGCOLOR = [(1001, "HATCHBACKGROUNDCOLOR"), (1070, 5), (1071, 33554431)]

HATCH_SOLID = hatch([poly_path(SQUARE)], seeds=[(1.0, 1.0)])
HATCH_BULGE = hatch([poly_path([(0.0, 0.0, 0.0), (4.0, 0.0, 0.5), (4.0, 4.0, -0.25)], bulges=True)])
HATCH_3D = hatch([poly_path(SQUARE, three_d=True)])
HATCH_SOURCE = hatch([poly_path(SQUARE, source=["AA", "BB"]), edge_path([E_LINE], source=["CC"])])
HATCH_EDGES = hatch([edge_path([E_LINE, E_ARC, E_ARC_CW, E_ELLIPSE, E_SPLINE, E_UNKNOWN], flags=5)])
HATCH_SPLINES = hatch([edge_path([E_SPLINE_RAT, E_SPLINE_FIT, E_SPLINE_TANGENTS])])
HATCH_MULTI = hatch([poly_path(SQUARE, flags=7), poly_path([(1.0, 1.0), (2.0, 1.0), (2.0, 2.0)], flags=23),
                     edge_path([E_LINE, E_ARC], flags=1)], seeds=[(1.0, 1.0), (5.0, 5.0)])
HATCH_PATTERN = hatch([poly_path(SQUARE)], pattern_name="ANSI31", solid=0, pattern=[DASHES, DASHES_SOLID],
                      seeds=[(2.0, 2.0)], pixel=0.01)
HATCH_PATTERN_EMPTY = hatch([poly_path(SQUARE)], pattern_name="USER", solid=0, pattern=[])
HATCH_GRADIENT = hatch([poly_path(SQUARE)], gradient=GRADIENT, seeds=[(1.0, 1.0)], xdata=BGCOLOR)
HATCH_GRADIENT_ONE = hatch([poly_path(SQUARE)], gradient=GRADIENT_ONE)
HATCH_BOTH = hatch([poly_path(SQUARE)], solid=0, pattern=[DASHES], gradient=GRADIENT)
HATCH_NOPATHS = hatch([])
HATCH_NO91 = hatch(None)
HATCH_BAD_FIRST = hatch([[(93, 1), (92, 1)]])
HATCH_NOSUB = ent("HATCH")
HATCH_NOSUB_EMPTY = hatch([poly_path(SQUARE)], marker="AcDbHatchX")
HATCH_BADATTR = hatch([poly_path(SQUARE)], solid=5, style=9, ptype=7, extra=[(52, 1.0)],
                      head=[(10, 0.0), (20, 0.0), (30, 0.0), (210, 0.0), (220, 0.0), (230, 0.0)])
HATCH_BADW = hatch([edge_path([E_SPLINE_BADW])])
HATCH_NOKNOTS = hatch([edge_path([E_SPLINE_NOKNOTS])])
HATCH_BULGE_FIRST = hatch([[(92, 7), (72, 1), (73, 1), (93, 1), (42, 0.5), (10, 0.0), (20, 0.0), (97, 0)]])
HATCH_NO_SOURCE_COUNT = hatch([[(92, 7), (72, 0), (73, 1), (93, 2), (10, 0.0), (20, 0.0), (10, 1.0), (20, 1.0), (330, "AA")]])
HATCH_PROXY = hatch([poly_path(SQUARE)], common=[(160, 2), (310, "AABB")])
HATCH_XDATA = hatch([poly_path(SQUARE)], xdata=BGCOLOR, common=[(62, 3)])
HATCH_R12 = ent("HATCH", ("", [*HATCH_HEAD, (2, "SOLID")]))

XLINE = ent("XLINE", ("AcDbXline", [*P1, (11, 0.0), (21, 1.0), (31, 0.0)]))
RAY = ent("RAY", ("AcDbXline", [*P1, (11, 1.0), (21, 0.0), (31, 0.0)]), layer="Rays", common=[(62, 3)])
XLINE_NULL_VECTOR = ent("XLINE", ("AcDbXline", [*P1, (11, 0.0), (21, 0.0), (31, 0.0)]))
XLINE_EMPTY = ent("XLINE", ("AcDbXline", []))
XLINE_NOSUB = ent("XLINE")
TOLERANCE = ent("TOLERANCE", ("AcDbFcf", [(3, "STD"), *P1, (1, "{\\Fgdt;j}%%v0.5"), (210, 0.0), (220, 0.0), (230, 1.0), (11, 1.0), (21, 0.0), (31, 0.0)]))
LIGHT = ent("LIGHT", ("AcDbLight", [(90, 1), (1, "L1"), (70, 2), (290, 1), (291, 0), (40, 1.5), *P1, (11, 1.0), (21, 2.0), (31, 3.0), (72, 0), (292, 0), (41, 0.0), (42, 10.0), (50, 20.0), (51, 30.0), (293, 1), (73, 1), (91, 512), (280, 1)]))
SPLINE_SUB = [(70, 8), (71, 3), (72, 8), (73, 4), (74, 2), (42, 1e-9), (12, 1.0), (22, 0.0), (32, 0.0), (13, 0.0), (23, 1.0), (33, 0.0)]
SPLINE_DATA = [(40, float(k)) for k in (0, 0, 0, 0, 1, 1, 1, 1)] + [(41, 1.0)] * 4
SPLINE_CP = [(10, 0.0), (20, 0.0), (30, 0.0), (10, 1.0), (20, 2.0), (30, 0.5), (10, 2.0), (20, 2.0), (30, 0.0), (10, 3.0), (20, 0.0), (30, 1.0)]
SPLINE_FP = [(11, 0.5), (21, 0.5), (31, 0.0), (11, 2.5), (21, 1.0), (31, 0.0)]
SPLINE = ent("SPLINE", ("AcDbSpline", [(210, 0.0), (220, 0.0), (230, 1.0), *SPLINE_SUB, *SPLINE_DATA, *SPLINE_CP, *SPLINE_FP]))
SPLINE_NULL_TANGENT = ent("SPLINE", ("AcDbSpline", [(70, 0), (71, 2), (12, 0.0), (22, 0.0), (32, 0.0), (13, 0.0), (23, 0.0), (33, 0.0), *SPLINE_CP]))
SPLINE_2D = ent("SPLINE", ("AcDbSpline", [(70, 0), (71, 1), (10, 1.0), (20, 2.0), (10, 3.0), (20, 4.0), (11, 5.0), (21, 6.0)]))
SPLINE_EMPTY = ent("SPLINE", ("AcDbSpline", []))
SPLINE_NOSUB = ent("SPLINE")
MLINE_HEAD = [(2, "Standard"), (340, "AB"), (40, 2.0), (70, 1), (71, 3), (72, 2), (73, 2), (10, 0.0), (20, 0.0), (30, 0.0), (210, 0.0), (220, 0.0), (230, 1.0)]
MLINE_V1 = [(11, 0.0), (21, 0.0), (31, 0.0), (12, 1.0), (22, 0.0), (32, 0.0), (13, 0.0), (23, 1.0), (33, 0.0), (74, 3), (41, 0.5), (41, 0.0), (41, 1.0), (75, 0), (74, 2), (41, -0.5), (41, 0.25), (75, 2), (42, 1.0), (42, 2.0)]
MLINE_V2 = [(11, 5.0), (21, 0.0), (31, 0.0), (12, 1.0), (22, 0.0), (32, 0.0), (13, 0.0), (23, 1.0), (33, 0.0), (74, 0), (75, 0), (74, 0), (75, 0)]
OLE_SUB = [(70, 2), (3, "Excel"), (10, 0.0), (20, 0.0), (30, 0.0), (11, 4.0), (21, 3.0), (31, 0.0), (71, 1), (72, 0), (90, 6), (310, "010203"), (310, "FF"), (1, "OLE_END")]
UNDERLAY_SUB = [(340, "AB"), (10, 1.0), (20, 2.0), (30, 3.0), (41, 2.0), (42, 3.0), (43, 4.0), (50, 15.0), (210, 0.0), (220, 0.0), (230, 1.0), (280, 11), (281, 50), (282, 20)]
UNDERLAY_PATH = [(11, 0.0), (21, 0.0), (11, 5.0), (21, 0.0), (11, 5.0), (21, 5.0)]
LEADER_HEAD = [(3, "Standard"), (71, 1), (72, 0), (73, 3), (74, 1), (75, 0), (40, 2.5), (41, 4.0)]
LEADER_VERTS = [(76, 3), (10, 0.0), (20, 0.0), (30, 0.0), (10, 1.0), (20, 1.0), (30, 0.5), (10, 2.0), (20, 1.0), (30, 0.0)]
LEADER_TAIL = [(77, 5), (340, "AB"), (210, 0.0), (220, 0.0), (230, 1.0), (211, 1.0), (221, 0.0), (231, 0.0), (212, 0.5), (222, 0.5), (232, 0.0), (213, 1.5), (223, 0.0), (233, 0.0)]
HELIX_SUB = [(90, 29), (91, 63), (10, 1.0), (20, 1.0), (30, 0.0), (11, 2.0), (21, 1.0), (31, 0.0), (12, 0.0), (22, 0.0), (32, 1.0), (40, 2.0), (41, 3.0), (42, 0.5), (290, 1), (280, 2)]
HELIX = ent("HELIX", ("AcDbSpline", [(70, 8), (71, 3), (73, 2), *SPLINE_CP[:6]]), ("AcDbHelix", HELIX_SUB))
SPLINE_DEGREE = ent("SPLINE", ("AcDbSpline", [(70, 0), (71, 0), (73, 1), (10, 0.0), (20, 0.0), (30, 0.0)]))
IMG_HEAD = [(90, 0), (10, 1.0), (20, 2.0), (30, 0.0), (11, 1.0), (21, 0.0), (31, 0.0), (12, 0.0), (22, 1.0), (32, 0.0), (13, 5.0), (23, 4.0), (340, "AA"), (70, 7), (280, 1), (281, 60), (282, 40), (283, 10), (360, "BB"), (71, 1), (91, 2)]
IMG_RECT = [(14, -0.5), (24, -0.5), (14, 4.5), (24, 3.5)]
IMG_POLY = [(14, -0.5), (24, -0.5), (14, 4.5), (24, -0.5), (14, 4.5), (24, 3.5), (14, -0.5), (24, -0.5)]
IMAGE = ent("IMAGE", ("AcDbRasterImage", [*IMG_HEAD, *IMG_RECT, (290, 1)]))
IMAGE_POLY = ent("IMAGE", ("AcDbRasterImage", [*IMG_HEAD[:-1], (71, 2), (91, 4), *IMG_POLY]))
IMAGE_NO_PATH = ent("IMAGE", ("AcDbRasterImage", IMG_HEAD))
IMAGE_ONE_POINT = ent("IMAGE", ("AcDbRasterImage", [*IMG_HEAD, (14, 1.0), (24, 1.0)]))
IMAGE_EMPTY = ent("IMAGE", ("AcDbRasterImage", []))
IMAGE_NO_SIZE = ent("IMAGE", ("AcDbRasterImage", [(90, 0), (10, 1.0), (20, 2.0), (30, 0.0)]))
IMAGE_BAD_RANGE = ent("IMAGE", ("AcDbRasterImage", [*IMG_HEAD[:15], (281, 300), (282, -5), *IMG_RECT]))
WIPEOUT = ent("WIPEOUT", ("AcDbWipeout", [*IMG_HEAD, *IMG_RECT]))
WIPEOUT_POLY = ent("WIPEOUT", ("AcDbWipeout", [*IMG_HEAD[:-1], (91, 4), *IMG_POLY]), layer="Cover", common=[(62, 2)])
WIPEOUT_NO_PATH = ent("WIPEOUT", ("AcDbWipeout", IMG_HEAD))
DIM_HEAD = [(280, 0), (2, "*D1"), (3, "Standard"), (10, 5.0), (20, 5.0), (30, 0.0), (11, 2.0), (21, 3.0), (31, 0.0), (71, 5), (42, 12.5), (1, "<>")]
DIM_SUB = {
    0: ("AcDbAlignedDimension", [(13, 1.0), (23, 2.0), (33, 0.0), (14, 3.0), (24, 4.0), (34, 0.0), (50, 15.0)]),
    1: ("AcDbAlignedDimension", [(13, 1.0), (23, 2.0), (33, 0.0), (14, 3.0), (24, 4.0), (34, 0.0), (50, 15.0)]),
    2: ("AcDb2LineAngularDimension", [(13, 1.0), (23, 2.0), (33, 0.0), (14, 3.0), (24, 4.0), (34, 0.0), (15, 5.0), (25, 6.0), (35, 0.0), (16, 7.0), (26, 8.0), (36, 0.0)]),
    3: ("AcDbDiametricDimension", [(15, 1.0), (25, 2.0), (35, 0.0), (40, 0.5)]),
    4: ("AcDbRadialDimension", [(15, 1.0), (25, 2.0), (35, 0.0), (40, 0.5)]),
    5: ("AcDb3PointAngularDimension", [(13, 1.0), (23, 2.0), (33, 0.0), (14, 3.0), (24, 4.0), (34, 0.0), (15, 5.0), (25, 6.0), (35, 0.0), (16, 7.0), (26, 8.0), (36, 0.0)]),
    6: ("AcDbOrdinateDimension", [(13, 1.0), (23, 2.0), (33, 0.0), (14, 3.0), (24, 4.0), (34, 0.0)]),
}
def dim(dimtype, *extra):
    kind, tags = DIM_SUB[dimtype]
    head = [t for t in DIM_HEAD if t[0] != 71]
    head.insert(9, (70, dimtype))
    head.insert(10, (71, 5))
    return ent("DIMENSION", ("AcDbDimension", head + list(extra)), (kind, tags))
DIMENSIONS = {f"DIMENSION-{t}": [dim(t)] for t in DIM_SUB}
DIMENSIONS["DIMENSION-flags"] = [dim(0, (51, 0.5))]
DIMENSIONS["DIMENSION-empty"] = [ent("DIMENSION")]
DIMENSIONS["DIMENSION-bad-attach"] = [dim(0, (71, 99), (72, 7), (41, 9.0), (74, 3))]
DIMENSIONS["DIMENSION-linear-rotated"] = [ent("DIMENSION", ("AcDbDimension", [(70, 0), (2, "*D2")]), DIM_SUB[0], ("AcDbRotatedDimension", []))]
DIMENSIONS["DIMENSION-ext"] = [dim(1, (210, 0.0), (220, 1.0), (230, 0.0), (51, 0.5), (52, 0.1), (53, 0.2))]
DIMENSIONS["DIMENSION-null-extrusion"] = [dim(1, (210, 0.0), (220, 0.0), (230, 0.0))]
ARC_DIM = ent("ARC_DIMENSION", ("AcDbDimension", [(2, "*D3"), (10, 1.0), (20, 1.0), (30, 0.0), (11, 2.0), (21, 2.0), (31, 0.0), (70, 5), (71, 5)]),
              ("AcDbArcDimension", [(13, 1.0), (23, 2.0), (33, 0.0), (14, 3.0), (24, 4.0), (34, 0.0), (15, 5.0), (25, 6.0), (35, 0.0), (40, 0.1), (41, 0.2), (70, 1), (71, 0), (16, 1.0), (26, 1.0), (36, 0.0), (17, 2.0), (27, 2.0), (37, 0.0)]))
LARGE_DIM = ent("LARGE_RADIAL_DIMENSION", ("AcDbDimension", [(2, "*D4"), (10, 1.0), (20, 1.0), (30, 0.0), (11, 2.0), (21, 2.0), (31, 0.0), (70, 4)]),
                ("AcDbRadialDimensionLarge", [(13, 1.0), (23, 1.0), (33, 0.0), (14, 2.0), (24, 2.0), (34, 0.0), (15, 3.0), (25, 3.0), (35, 0.0), (40, 0.5)]))
DIMENSIONS["ARC_DIMENSION"] = [ARC_DIM]
DIMENSIONS["LARGE_RADIAL_DIMENSION"] = [LARGE_DIM]
def mesh(verts=((0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (1.0, 1.0, 0.0), (0.0, 1.0, 0.0)), faces=(4, 0, 1, 2, 3), edges=(0, 1, 1, 2, 2, 3, 3, 0),
         creases=(0.0, 0.5, 0.0, 0.1), head=((71, 2), (72, 0), (91, 0)), skip=(), tail=()):
    parts = [*head]
    if 92 not in skip:
        parts.append((92, len(verts)))
        for v in verts:
            parts += [(10, v[0]), (20, v[1])] + ([(30, v[2])] if len(v) > 2 else [])
    if 93 not in skip:
        parts += [(93, len(faces))] + [(90, i) for i in faces]
    if 94 not in skip:
        parts += [(94, len(edges) // 2)] + [(90, i) for i in edges]
    if 95 not in skip:
        parts += [(95, len(creases))] + [(140, c) for c in creases]
    parts += [(90, 0), *tail]
    return ent("MESH", ("AcDbSubDMesh", parts))


def sat_tags(lines):
    from ezdxf.entities.acis import textlines2tags
    from ezdxf.tools import crypt
    return [(t.code, t.value) for t in textlines2tags(crypt.encode(lines))]


SAT = ["ASM BinaryFile4 ", "1 0 1 0", "body $-1 -1 $-1 $1 $-1 #", "long " + "AZaz_@ " * 60 + "   ", "end\t "]


def modeler(dxftype, sat=SAT, head=((70, 1),), tail=(), sub3=None, before=(), sub4=None):
    subs = [("AcDbModelerGeometry", [*head, *before, *sat_tags(sat)])]
    if sub3 is not None:
        subs.append(sub3)
    if sub4 is not None:
        subs.append(sub4)
    return ent(dxftype, *subs)


def matrix(code, start=1.0):
    return [(code, start + i) for i in range(16)]


MAT40, MAT41, MAT42, MAT46, MAT47 = (matrix(c, float(c)) for c in (40, 41, 42, 46, 47))
SURFACE4 = [
    ("EXTRUDEDSURFACE", "AcDbExtrudedSurface", [
        (90, 3), (10, 1.0), (20, 2.0), (30, 3.0), *MAT40, (42, 0.1), (43, 0.2), (44, 0.3), (45, 0.4), (48, 0.5), (49, 0.6),
        *MAT46, *MAT47, (290, 1), (70, 1), (71, 2), (292, 1), (293, 1), (294, 1), (295, 1), (296, 1), (11, 0.0), (21, 1.0), (31, 0.0)]),
    ("LOFTEDSURFACE", "AcDbLoftedSurface", [
        *MAT40, (70, 2), (41, 0.1), (42, 0.2), (43, 0.3), (44, 0.4), (290, 1), (291, 0), (292, 0), (293, 0), (294, 1), (295, 1), (296, 1), (297, 1)]),
    ("REVOLVEDSURFACE", "AcDbRevolvedSurface", [
        (90, 7), (10, 1.0), (20, 2.0), (30, 3.0), (11, 0.0), (21, 0.0), (31, 1.0), (40, 6.28), (41, 0.5), *MAT42,
        (43, 0.1), (44, 1.0), (45, 2.0), (46, 0.3), (290, 1), (291, 1)]),
    ("SWEPTSURFACE", "AcDbSweptSurface", [
        (90, 5), (91, 6), *MAT40, *MAT41, (42, 0.1), (43, 0.2), (44, 0.3), (45, 0.4), (48, 2.0), (49, 0.6), *MAT46, *MAT47,
        (290, 1), (70, 1), (71, 2), (292, 1), (293, 1), (294, 1), (295, 1), (296, 1), (11, 0.0), (21, 1.0), (31, 0.0)]),
]


SOLIDS = {
    "BODY": [modeler("BODY")],
    "REGION": [modeler("REGION")],
    "3DSOLID": [modeler("3DSOLID", sub3=("AcDb3dSolid", [(350, "AB")]))],
    "3DSOLID-no-history": [modeler("3DSOLID", sub3=("AcDb3dSolid", []))],
    "3DSOLID-no-sub3": [modeler("3DSOLID")],
    "3DSOLID-binary-header": [modeler("3DSOLID", head=((290, 1), (2, "{uid}")), sat=[], sub3=("AcDb3dSolid", [(350, "AB")]))],
    "SURFACE": [modeler("SURFACE", sub3=("AcDbSurface", [(71, 4), (72, 5)]))],
    "SURFACE-no-counts": [modeler("SURFACE", sub3=("AcDbSurface", []))],
    **{
        t: [modeler(t, sub3=("AcDbSurface", [(71, 4), (72, 5)]), sub4=(name, body))]
        for t, name, body in SURFACE4
    },
    "EXTRUDEDSURFACE-bad-matrix": [modeler("EXTRUDEDSURFACE", sub3=("AcDbSurface", []), sub4=("AcDbExtrudedSurface", [(90, 1), *[(40, 1.0)] * 15, *MAT46, *MAT47]))],
    "LOFTEDSURFACE-no-sub4": [modeler("LOFTEDSURFACE", sub3=("AcDbSurface", []))],
    "LOFTEDSURFACE-empty-sub4": [modeler("LOFTEDSURFACE", sub3=("AcDbSurface", []), sub4=("AcDbLoftedSurface", []))],
    "SWEPTSURFACE-defaults": [modeler("SWEPTSURFACE", sub3=("AcDbSurface", []), sub4=("AcDbSweptSurface", [*MAT40, *MAT41, *MAT46, *MAT47]))],
    "BODY-empty": [modeler("BODY", sat=[])],
    "BODY-no-sat-subclass": [ent("BODY")],
    "BODY-continuation-first": [ent("BODY", ("AcDbModelerGeometry", [(70, 1), (3, "abc")]))],
}
MESHES = {
    "MESH": [mesh()],
    "MESH-empty-creases": [mesh(creases=())],
    "MESH-long-creases": [mesh(creases=(1.0,) * 6)],
    "MESH-two-faces": [mesh(verts=((0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0), (2, 2, 0)), faces=(3, 0, 1, 2, 3, 2, 3, 4), edges=(0, 1))],
    "MESH-big-index": [mesh(faces=(3, 0, 300, 70000))],
    "MESH-no-faces": [mesh(faces=())],
    "MESH-no-vertices": [mesh(verts=())],
    "MESH-zero-face": [mesh(faces=(0, 3, 0, 1, 2))],
    "MESH-negative-face": [mesh(faces=(3, 0, -1, 2))],
    "MESH-negative-edge": [mesh(edges=(0, -1))],
    "MESH-2d-vertices": [mesh(verts=((0.0, 0.0), (1.0, 1.0)))],
    "MESH-odd-edges": [mesh(edges=(0, 1, 2), creases=(0.3,))],
    "MESH-missing-92": [mesh(skip=(92,))],
    "MESH-missing-93": [mesh(skip=(93,))],
    "MESH-missing-94": [mesh(skip=(94,))],
    "MESH-missing-95": [mesh(skip=(95,))],
    "MESH-no-subclass": [ent("MESH")],
    "MESH-tail": [mesh(tail=((91, 3), (92, 1)))],
    "MESH-props": [mesh(head=((71, 3), (72, 1), (91, 2)))],
}
TABLE_TAGS = [(2, "*T1"), (10, 1.0), (20, 2.0), (30, 0.0)]
ML_HEAD = [(270, 2), (340, "AB"), (90, 5), (170, 1), (91, -1056964608), (171, -2), (290, 1), (291, 1), (41, 3.5), (42, 2.0), (172, 2)]
ML_LINE = [(304, "LEADER_LINE{"), (10, 1.0), (20, 2.0), (30, 0.0), (10, 3.0), (20, 4.0), (30, 0.0), (91, 0), (92, -1056964608), (305, "}")]
ML_LEADER = [(302, "LEADER{"), (290, 1), (291, 1), (10, 5.0), (20, 6.0), (30, 0.0), (11, 1.0), (21, 0.0), (31, 0.0), (90, 0), (40, 2.0), *ML_LINE, (271, 1), (303, "}")]
ML_MTEXT = [(290, 1), (304, "Hello\\PWorld"), (11, 0.0), (21, 0.0), (31, 1.0), (340, "1f"), (12, 1.0), (22, 2.0), (32, 0.0), (13, 1.0), (23, 0.0), (33, 0.0), (42, 0.5), (43, 10.0), (44, 5.0), (45, 1.0), (170, 1), (90, -1056964608), (171, 1), (172, 1), (91, -939524096), (141, 1.5), (92, 0), (291, 0), (292, 0), (173, 0), (293, 0), (142, 0.0), (143, 0.0), (294, 0), (144, 2.0), (144, 3.0), (295, 1)]
ML_BLOCK = [(296, 1), (341, "AC"), (14, 0.0), (24, 0.0), (34, 1.0), (15, 1.0), (25, 1.0), (35, 0.0), (16, 2.0), (26, 2.0), (36, 2.0), (46, 0.5), (93, -1056964608), *[(47, float(v)) for v in (1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1)]]
ML_PLANE = [(110, 0.0), (120, 0.0), (130, 0.0), (111, 1.0), (121, 0.0), (131, 0.0), (112, 0.0), (122, 1.0), (132, 0.0), (297, 0)]
ML_CTX_HEAD = [(300, "CONTEXT_DATA{"), (40, 1.0), (10, 1.0), (20, 1.0), (30, 0.0), (41, 4.0), (140, 4.0), (145, 2.0), (174, 1), (175, 1), (176, 0), (177, 0)]
ML_CTX_TAIL = [(272, 9), (273, 9), (301, "}")]
ML_TAIL = [(342, "CD"), (43, 0.5), (93, -1056964608), (10, 1.0), (20, 1.0), (30, 1.0), (94, 1), (345, "EF"), (94, 2), (345, "F0"), (330, "AA"), (177, 1), (44, 2.0), (302, "attr\\Ptext"), (330, "AB"), (177, 2), (44, 3.0), (302, "x"), (294, 0), (178, 1), (179, 1), (45, 1.0), (271, 1), (295, 0)]


def mleader(*body, dxftype="MULTILEADER"):
    return ent(dxftype, ("AcDbMLeader", [*body]))


def ml_ctx(*inner, head=ML_CTX_HEAD, tail=ML_CTX_TAIL):
    return [*head, *inner, *tail]


SINGLE = {
    **SOLIDS,
    **MESHES,
    "ACAD_TABLE": [ent("ACAD_TABLE", ("AcDbBlockReference", TABLE_TAGS), ("AcDbTable", [(280, 0), (342, "AB"), (91, 2), (92, 2), (141, 1.0), (142, 2.0)]))],
    "ACAD_TABLE-empty": [ent("ACAD_TABLE")],
    "ACAD_TABLE-repeat": [ent("ACAD_TABLE", ("AcDbBlockReference", TABLE_TAGS), ("AcDbTable", [(280, 0), (141, 1.0), (141, 2.0), (301, "CELL"), (302, "x")]))],
    "ELLIPSE-ratio-too-big": [ent("ELLIPSE", ("AcDbEllipse", [*P1, (11, 2.0), (21, 0.0), (31, 0.0), (40, 1.5), (41, 0.0), (42, 6.28)]))],
    "ELLIPSE-ratio-negative": [ent("ELLIPSE", ("AcDbEllipse", [*P1, (11, 2.0), (21, 0.0), (31, 0.0), (40, -0.5), (41, 0.0), (42, 6.28)]))],
    "ELLIPSE-ratio-zero": [ent("ELLIPSE", ("AcDbEllipse", [*P1, (11, 2.0), (21, 0.0), (31, 0.0), (40, 0.0), (41, 0.0), (42, 6.28)]))],
    **DIMENSIONS,
    "IMAGE": [IMAGE],
    "IMAGE-poly": [IMAGE_POLY],
    "IMAGE-no-path": [IMAGE_NO_PATH],
    "IMAGE-one-point": [IMAGE_ONE_POINT],
    "IMAGE-empty": [IMAGE_EMPTY],
    "IMAGE-no-size": [IMAGE_NO_SIZE],
    "IMAGE-bad-range": [IMAGE_BAD_RANGE],
    "WIPEOUT": [WIPEOUT],
    "WIPEOUT-poly": [WIPEOUT_POLY],
    "WIPEOUT-no-path": [WIPEOUT_NO_PATH],
    "SPLINE": [SPLINE],
    "MLEADER-mtext": [mleader(*ML_HEAD[:1], *ml_ctx(*ML_MTEXT, (296, 0), *ML_PLANE, *ML_LEADER), *ML_HEAD[1:], *ML_TAIL)],
    "MLEADER-mtext-type": [mleader(*ML_HEAD[:1], *ml_ctx(*ML_MTEXT, (296, 0), *ML_PLANE, *ML_LEADER), *ML_HEAD[1:], *ML_TAIL, dxftype="MLEADER")],
    "MLEADER-block": [mleader(*ML_HEAD[:1], *ml_ctx((290, 0), *ML_BLOCK, *ML_PLANE, *ML_LEADER, *ML_LEADER), *ML_HEAD[1:], *ML_TAIL)],
    "MLEADER-block-short-matrix": [mleader(*ML_HEAD[:1], *ml_ctx((290, 0), *ML_BLOCK[:-3], *ML_PLANE), *ML_HEAD[1:])],
    "MLEADER-no-context": [mleader(*ML_HEAD)],
    "MLEADER-empty": [mleader()],
    "MLEADER-nosub": [ent("MULTILEADER")],
    "MLEADER-unterminated-leader": [mleader(*ML_HEAD[:1], *ml_ctx(*ML_PLANE, (302, "LEADER{"), (290, 1)), *ML_HEAD[1:], *ML_TAIL)],
    "MLEADER-no-line-end": [mleader(*ML_HEAD[:1], *ml_ctx(*ML_PLANE, (302, "LEADER{"), (304, "LEADER_LINE{"), (10, 1.0), (20, 1.0), (30, 0.0), (303, "}")), *ML_HEAD[1:], *ML_TAIL)],
    "MLEADER-no-301": [mleader(*ML_HEAD[:1], *ML_CTX_HEAD, *ML_PLANE, *ML_HEAD[1:], *ML_TAIL)],
    "MLEADER-no-300": [mleader(*ML_HEAD[:1], (40, 3.0), (301, "}"), *ML_HEAD[1:], *ML_TAIL)],
    "MLEADER-reversed": [mleader(*ML_HEAD[:1], (301, "}"), *ML_PLANE, (300, "CONTEXT_DATA{"), *ML_HEAD[1:], *ML_TAIL)],
    "MLEADER-bad-context-value": [mleader(*ML_HEAD[:1], (300, "OTHER{"), (40, 3.0), (301, "}"), *ML_HEAD[1:])],
    "MLEADER-bad-leader-value": [mleader(*ML_HEAD[:1], *ml_ctx((302, "LEADERS{"), (303, "}")), *ML_HEAD[1:])],
    "MLEADER-bad-line-value": [mleader(*ML_HEAD[:1], *ml_ctx((302, "LEADER{"), (304, "OTHER"), (10, 1.0), (20, 1.0), (30, 0.0), (303, "}")), *ML_HEAD[1:])],
    "MLEADER-nested-leader-in-line": [mleader(*ML_HEAD[:1], *ml_ctx((302, "LEADER{"), (304, "LEADER_LINE{"), (302, "LEADER{"), (303, "}"), (305, "}"), (303, "}")), *ML_HEAD[1:])],
    "MLEADER-two-contexts": [mleader(*ML_HEAD[:1], *ml_ctx(*ML_PLANE), *ml_ctx((40, 7.0), *ML_MTEXT), *ML_HEAD[1:], *ML_TAIL)],
    "MLEADER-2d-vertices": [mleader(*ML_HEAD[:1], *ml_ctx((302, "LEADER{"), (10, 1.0), (20, 2.0), (11, 3.0), (21, 4.0), (12, 1.0), (22, 1.0), (13, 2.0), (23, 2.0), (12, 3.0), (22, 3.0), (304, "LEADER_LINE{"), (10, 1.0), (20, 2.0), (90, 4), (11, 1.0), (21, 1.0), (12, 2.0), (22, 2.0), (11, 3.0), (21, 3.0), (305, "}"), (303, "}")), *ML_HEAD[1:], (10, 1.0), (20, 2.0))],
    "MLEADER-content-restart": [mleader(*ML_HEAD[:1], *ml_ctx((290, 1), (304, "a"), (290, 1), (304, "b"), (296, 1), (341, "1"), (296, 1), (46, 2.0)), *ML_HEAD[1:])],
    "MLEADER-mtext-then-attr": [mleader(*ML_HEAD[:1], *ml_ctx((290, 1), (304, "a"), (40, 5.0), (304, "ignored"), (90, 7)), *ML_HEAD[1:])],
    "MLEADER-strings": [mleader(*ML_HEAD[:1], *ml_ctx((290, 1), (304, "x" * 2100), (340, "zz")), (340, " 1a "), *ML_HEAD[2:], (330, "AA"), (177, 1), (44, 2.0), (302, "y" * 2100))],
    "MLEADER-arrow-dangling": [mleader(*ML_HEAD, (94, 1), (345, "AA"), (94, 3))],
    "MLEADER-arrow-double-index": [mleader(*ML_HEAD, (94, 1), (94, 2), (345, "AA"), (345, "BB"))],
    "MLEADER-attrib-partial": [mleader(*ML_HEAD, (330, "AA"), (330, "AB"), (44, 2.0), (177, 4), (302, "t"))],
    "MLEADER-block-default-rotation": [mleader(*ML_HEAD[:1], *ml_ctx((290, 0), (296, 1), (341, "AC")), *ML_HEAD[1:])],
    "MLEADER-scale-vector-2d": [mleader(*ML_HEAD, (10, 2.0), (20, 3.0))],
    "MLEADER-attrs-int-float": [mleader(*ML_HEAD[:-3], (41, 8), (42, 3), (43, 2), (45, 2))],
    "MLINE": [ent("MLINE", ("AcDbMline", [*MLINE_HEAD, *MLINE_V1, *MLINE_V2]))],
    "MLINE-one-vertex": [ent("MLINE", ("AcDbMline", [*MLINE_HEAD, *MLINE_V1]))],
    "MLINE-no-vertex": [ent("MLINE", ("AcDbMline", MLINE_HEAD))],
    "MLINE-2d": [ent("MLINE", ("AcDbMline", [(70, 2), (11, 0.0), (21, 1.0), (11, 2.0), (21, 3.0), (12, 1.0), (22, 0.0)]))],
    "MLINE-odd-params": [ent("MLINE", ("AcDbMline", [(11, 0.0), (21, 0.0), (31, 0.0), (41, 1.0), (75, 1), (42, 1.0), (42, 2.0), (74, 2), (41, 1.0), (11, 1.0), (21, 1.0), (31, 0.0)]))],
    "MLINE-leading-junk": [ent("MLINE", ("AcDbMline", [(74, 1), (41, 1.0), (75, 1), (42, 1.0), *MLINE_V1, *MLINE_V2]))],
    "MLINE-bad-values": [ent("MLINE", ("AcDbMline", [(40, 0.0), (70, 9), (210, 0.0), (220, 0.0), (230, 0.0), *MLINE_V1, *MLINE_V2]))],
    "MLINE-empty": [ent("MLINE", ("AcDbMline", []))],
    "MLINE-nosub": [ent("MLINE")],
    "OLE2FRAME": [ent("OLE2FRAME", ("AcDbOle2Frame", OLE_SUB))],
    "OLE2FRAME-nodata": [ent("OLE2FRAME", ("AcDbOle2Frame", [(70, 2), (3, "Excel"), (10, 0.0), (20, 0.0), (30, 0.0), (11, 4.0), (21, 3.0), (31, 0.0), (90, 6), (1, "OLE_END")]))],
    "OLE2FRAME-empty": [ent("OLE2FRAME", ("AcDbOle2Frame", []))],
    "OLE2FRAME-nosub": [ent("OLE2FRAME")],
    "ACAD_PROXY_ENTITY": [ent("ACAD_PROXY_ENTITY", ("AcDbProxyEntity", [(90, 498), (91, 500), (92, 3), (310, "010203"), (93, 0), (95, 7), (70, 0)]))],
    "ACAD_PROXY_ENTITY-nodata": [ent("ACAD_PROXY_ENTITY", ("AcDbProxyEntity", [(90, 498), (91, 500), (93, 0), (95, 7), (70, 0)]))],
    "ACAD_PROXY_ENTITY-nosub": [ent("ACAD_PROXY_ENTITY")],
    **{
        t: [ent(t, ("AcDbUnderlayReference", [*UNDERLAY_SUB, *UNDERLAY_PATH]))]
        for t in ("PDFUNDERLAY", "DWFUNDERLAY", "DGNUNDERLAY", "PDFREFERENCE")
    },
    "PDFUNDERLAY-one-point": [ent("PDFUNDERLAY", ("AcDbUnderlayReference", [*UNDERLAY_SUB, (11, 1.0), (21, 1.0)]))],
    "PDFUNDERLAY-no-path": [ent("PDFUNDERLAY", ("AcDbUnderlayReference", UNDERLAY_SUB))],
    "PDFUNDERLAY-3d-path": [ent("PDFUNDERLAY", ("AcDbUnderlayReference", [(11, 0.0), (21, 0.0), (31, 1.0), (11, 1.0), (21, 1.0), (31, 2.0)]))],
    "PDFUNDERLAY-bad-values": [ent("PDFUNDERLAY", ("AcDbUnderlayReference", [(41, 0.0), (43, 0.0), (210, 0.0), (220, 0.0), (230, 0.0), (281, 500), (282, 200), *UNDERLAY_PATH]))],
    "PDFUNDERLAY-empty": [ent("PDFUNDERLAY", ("AcDbUnderlayReference", []))],
    "PDFUNDERLAY-nosub": [ent("PDFUNDERLAY")],
    "LEADER": [ent("LEADER", ("AcDbLeader", [*LEADER_HEAD, *LEADER_VERTS, *LEADER_TAIL]))],
    "LEADER-min": [ent("LEADER", ("AcDbLeader", [(76, 2), (10, 0.0), (20, 0.0), (30, 0.0), (10, 1.0), (20, 1.0), (30, 0.0)]))],
    "LEADER-2d": [ent("LEADER", ("AcDbLeader", [(76, 2), (10, 0.0), (20, 0.0), (10, 1.0), (20, 1.0)]))],
    "LEADER-one-vertex": [ent("LEADER", ("AcDbLeader", [(76, 1), (10, 0.0), (20, 0.0), (30, 0.0)]))],
    "LEADER-no-vertex": [ent("LEADER", ("AcDbLeader", LEADER_HEAD))],
    "LEADER-empty": [ent("LEADER", ("AcDbLeader", []))],
    "LEADER-nosub": [ent("LEADER")],
    "LEADER-bad-values": [ent("LEADER", ("AcDbLeader", [(71, 5), (73, 9), (40, -1.0), (41, 0.0), *LEADER_VERTS]))],
    "HELIX": [HELIX],
    "HELIX-nosub3": [ent("HELIX", ("AcDbSpline", [(70, 8), (71, 3), (73, 2), *SPLINE_CP[:6]]))],
    "HELIX-nosub2": [ent("HELIX", ("AcDbHelix", HELIX_SUB))],
    "HELIX-bad-axis": [ent("HELIX", ("AcDbSpline", [(70, 8), (71, 3), (73, 2), *SPLINE_CP[:6]]), ("AcDbHelix", [(12, 0.0), (22, 0.0), (32, 0.0), (290, 5), (280, 9)]))],
    "SPLINE-null-tangent": [SPLINE_NULL_TANGENT],
    "SPLINE-2d": [SPLINE_2D],
    "SPLINE-empty": [SPLINE_EMPTY],
    "SPLINE-nosub": [SPLINE_NOSUB],
    "SPLINE-degree0": [SPLINE_DEGREE],
    "XLINE": [XLINE],
    "RAY": [RAY],
    "XLINE-null-vector": [XLINE_NULL_VECTOR],
    "XLINE-empty": [XLINE_EMPTY],
    "XLINE-nosub": [XLINE_NOSUB],
    "TOLERANCE": [TOLERANCE],
    "TOLERANCE-empty": [ent("TOLERANCE", ("AcDbFcf", []))],
    "TOLERANCE-nosub": [ent("TOLERANCE")],
    "LIGHT": [LIGHT],
    "LIGHT-empty": [ent("LIGHT", ("AcDbLight", []))],
    "LIGHT-nosub": [ent("LIGHT")],
    "MPOLYGON": [mpolygon([poly_path(SQUARE)])],
    "MPOLYGON-solid": [mpolygon([poly_path(SQUARE)], solid=1)],
    "MPOLYGON-bulge": [mpolygon([poly_path([(0.0, 0.0, 0.0), (4.0, 0.0, 0.5), (4.0, 4.0, -0.25)], bulges=True)])],
    "MPOLYGON-multi": [mpolygon([poly_path(SQUARE, flags=7), poly_path([(1.0, 1.0), (2.0, 1.0), (2.0, 2.0)], flags=23, closed=0)])],
    "MPOLYGON-pattern": [mpolygon([poly_path(SQUARE)], pattern=[DASHES, DASHES_SOLID], pixel=0.5)],
    "MPOLYGON-pattern-empty": [mpolygon([poly_path(SQUARE)], pattern=[])],
    "MPOLYGON-gradient": [mpolygon([poly_path(SQUARE)], solid=1, gradient=GRADIENT)],
    "MPOLYGON-seeds": [mpolygon([poly_path(SQUARE)], tail=[(98, 1), (10, 1.0), (20, 1.0)])],
    "MPOLYGON-edges": [mpolygon([edge_path([E_LINE, E_ARC])])],
    "MPOLYGON-nopaths": [mpolygon([])],
    "MPOLYGON-no91": [mpolygon(None)],
    "MPOLYGON-nosub": [ent("MPOLYGON")],
    "HATCH-solid": [HATCH_SOLID],
    "HATCH-bulge": [HATCH_BULGE],
    "HATCH-3d": [HATCH_3D],
    "HATCH-source": [HATCH_SOURCE],
    "HATCH-edges": [HATCH_EDGES],
    "HATCH-splines": [HATCH_SPLINES],
    "HATCH-multi": [HATCH_MULTI],
    "HATCH-pattern": [HATCH_PATTERN],
    "HATCH-pattern-empty": [HATCH_PATTERN_EMPTY],
    "HATCH-gradient": [HATCH_GRADIENT],
    "HATCH-gradient-one": [HATCH_GRADIENT_ONE],
    "HATCH-both": [HATCH_BOTH],
    "HATCH-nopaths": [HATCH_NOPATHS],
    "HATCH-no91": [HATCH_NO91],
    "HATCH-bad-first": [HATCH_BAD_FIRST],
    "HATCH-nosub": [HATCH_NOSUB],
    "HATCH-wrong-marker": [HATCH_NOSUB_EMPTY],
    "HATCH-badattr": [HATCH_BADATTR],
    "HATCH-bad-weights": [HATCH_BADW],
    "HATCH-no-knots": [HATCH_NOKNOTS],
    "HATCH-bulge-first": [HATCH_BULGE_FIRST],
    "HATCH-no-source-count": [HATCH_NO_SOURCE_COUNT],
    "HATCH-xdata": [HATCH_XDATA],
    "HATCH-r12": [HATCH_R12],
    "VIEWPORT": [VIEWPORT],
    "VIEWPORT-frozen": [VIEWPORT_FROZEN],
    "VIEWPORT-2007": [VIEWPORT_2007],
    "VIEWPORT-min": [VIEWPORT_MIN],
    "VIEWPORT-nosub": [VIEWPORT_NOSUB],
    "VIEWPORT-bad": [VIEWPORT_BAD],
    "VIEWPORT-mview": [VP12()],
    "VIEWPORT-mview-frozen": [VP12("Frozen", "other", "Nope", hide=1)],
    "VIEWPORT-mview-one": [VP12("Frozen")],
    "VIEWPORT-mview-short": [VP12_XDATA_SHORT],
    "VIEWPORT-mview-otherapp": [VP12_OTHER_APP],
    "VIEWPORT-mview-none": [VP12_NOXDATA],
    "ATTDEF": [ATTDEF],
    "ATTDEF-full": [ATTDEF_FULL],
    "ATTDEF-min": [ATTDEF_MIN],
    "ATTRIB": [ATTRIB],
    "ATTRIB-full": [ATTRIB_FULL],
    "ATTRIB-bad": [ATTRIB_BAD],
    "ATTRIB-recover": [ATTRIB_RECOVER],
    "ATTRIB-nosub": [ATTRIB_NOSUB],
    "ATTRIB-no-attr": [ATTRIB_NO_ATTR],
    "ATTRIB-xrecord": [ATTRIB_XREC],
    "ATTRIB-embedded": [ATTRIB_2018],
    "ATTDEF-embedded": [ATTDEF_2018],
    "INSERT-attribs": [INSERT_FOLLOW, ATTRIB, ATTRIB_FULL, seqend()],
    "LWPOLYLINE": [LWPOLY],
    "LWPOLYLINE-min": [LWPOLY_MIN],
    "LWPOLYLINE-empty": [LWPOLY_EMPTY],
    "LWPOLYLINE-stray": [LWPOLY_STRAY],
    "LWPOLYLINE-recover": [LWPOLY_RECOVER],
    "LWPOLYLINE-nosub": [LWPOLY_NOSUB],
    "MTEXT": [MTEXT_TEXT],
    "MTEXT-min": [MTEXT_MIN],
    "MTEXT-long": [MTEXT_LONG],
    "MTEXT-caret": [MTEXT_CARET],
    "MTEXT-caret-last": [MTEXT_CARET_LAST],
    "MTEXT-cr": [MTEXT_CR],
    "MTEXT-badattr": [MTEXT_BADATTR],
    "MTEXT-bg": [MTEXT_BG],
    "MTEXT-nosub": [MTEXT_NOSUB],
    "MTEXT-recover": [MTEXT_RECOVER],
    "MTEXT-columns": [MTEXT_COLUMNS],
    "LINE": [LINE],
    "LINE-styled": [LINE_STYLED],
    "POINT": [POINT],
    "CIRCLE": [CIRCLE],
    "ARC": [ARC],
    "ELLIPSE": [ELLIPSE],
    "SHAPE": [SHAPE],
    "SOLID4": [SOLID4],
    "SOLID3": [SOLID3],
    "TRACE": [TRACE],
    "3DFACE": [FACE3D],
    "TEXT": [TEXT],
    "TEXT-min": [TEXT_MIN],
    "INSERT": [INSERT],
    "INSERT-multi": [INSERT_MULTI],
    "INSERT-follow": [INSERT_FOLLOW, seqend()],
    "POLY2D": POLY2D,
    "POLY3D": POLY3D,
    "POLYMESH": POLYMESH,
    "POLYFACE": POLYFACE,
    "POLY-empty": POLY_EMPTY,
    "mixed": [LINE, INSERT, *POLY2D, CIRCLE, *POLY3D, TEXT],
}


def flat(content) -> list:
    return [e for item in content for e in (item if isinstance(item, list) else [item])]


def fixture(version, content, **kw) -> Fixture:
    return Fixture(version, block_of(*flat(content)), **kw)


# -- tests ------------------------------------------------------------------------


def test_generated_entity_defs_are_current():
    sys.path.insert(0, str(REPO_ROOT / "tools"))
    import export_entity_defs

    assert export_entity_defs.DEFAULT_TARGET.read_text() == export_entity_defs.render()


def test_new_section(tmp_path):
    cases = []
    for version in VERSIONS:
        cases.append(case(f"new/{version}", new(version), *inspect(), *exports()))
    ops = [
        step("new", name="Blk"),
        step("new", name="blk"),
        step("new", name="Other", base_point=[1, 2]),
        step("new", name="Third", base_point=[1.5, 2.5, 3.5], dxfattribs={"flags": 2, "description": "d"}),
        step("new", name="*U9"),
        step("new", name=""),
        step("new", name="a<b"),
        step("new", name=5),
        step("new", name="Bad", dxfattribs={"nope": 1}),
        step("new", name="Bad2", dxfattribs={"flags": "x"}),
        step("new", name="Bad3", base_point=[1]),
        step("new", name="Bad4", dxfattribs={"name": "Other2"}),
        step("contains", name="BLK"),
        step("contains", name="nope"),
        step("contains", name=5),
        step("getitem", name="Blk"),
        step("getitem", name="nope"),
        step("getitem", name=5),
        step("get", name="OTHER"),
        step("get", name="nope"),
        step("get", name=5),
        *inspect(),
        *exports(["AC1009", "AC1015", "AC1027"]),
    ]
    cases.append(case("new/ops", new(), *ops))
    cases.append(case("new/ops-r12", new("AC1009"), *ops))
    cases.append(case("new/seed", new("AC1015", "FF"), step("new", name="a"), step("new", name="b"), *inspect()))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_anonymous_and_rename_delete(tmp_path):
    ops = [
        step("anonymous_name", type_char="U"),
        step("anonymous_name", type_char="U"),
        step("new_anonymous", type_char="U"),
        step("new_anonymous", type_char="D", base_point=[1, 2, 3]),
        step("new", name="*E5"),
        step("new_anonymous", type_char="E"),
        step("new_anonymous", type_char="X"),
        step("state"),
        step("rename", name="a", new_name="b"),
        step("rename", name="nope", new_name="b"),
        step("rename", name="Blk", new_name="Renamed"),
        step("rename", name="Renamed", new_name="blk"),
        step("rename", name="blk", new_name="Other"),
        step("rename", name="Other", new_name=""),
        step("rename", name="Other", new_name="a<b"),
        step("rename", name="Other", new_name="*Model_Space"),
        step("rename", name=5, new_name="x"),
        step("rename", name="Other", new_name=5),
        step("state"),
        step("delete", name="other"),
        step("delete", name="other"),
        step("delete", name=5),
        step("delete", name="*U1"),
        step("new", name="Other"),
        step("state"),
        *exports(["AC1009", "AC1015"]),
    ]
    base = [step("new", name="Blk"), step("new", name="Other")]
    cases = [
        case("ops/new", new(), *base, *ops),
        case("ops/new-r12", new("AC1009"), *base, *ops),
    ]
    fx = fixture("AC1015", [LINE, CIRCLE, *POLY2D])
    cases.append(case("ops/loaded", fx.init(), step("new", name="Blk"), *ops, step("delete", name="Blk"), step("state")))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_loaded_single_entities(tmp_path):
    cases = []
    for version in ("AC1015", "AC1027", "AC1009", "AC1032"):
        for label, content in SINGLE.items():
            if version == "AC1009" and label == "ELLIPSE":
                continue
            # R12 loads 92/310 as proxy graphic data (stays Unsupported)
            if version == "AC1009" and label in ("OLE2FRAME", "ACAD_PROXY_ENTITY"):
                continue
            fx = fixture(version, content)
            cases.append(case(f"single/{version}/{label}", fx.init(), *inspect(), *exports(), step("digest", version=version)))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_r12_elevation_and_names(tmp_path):
    elev = [(38, 5.0)]
    content = [
        ent("CIRCLE", ("", [(10, 1.0), (20, 2.0), *elev, (40, 1.0)])),
        ent("CIRCLE", ("", [(10, 1.0), (20, 2.0), (30, 3.0), *elev, (40, 1.0)])),
        ent("CIRCLE", ("", [(10, 1.0), (20, 2.0), (38, 0.0), (40, 1.0)])),
        ent("ARC", ("", [(10, 1.0), (20, 2.0), *elev, (40, 1.0), (50, 0.0), (51, 90.0)])),
        ent("TEXT", ("", [(10, 1.0), (20, 2.0), (38, 2.5), (40, 1.0), (1, "t"), (72, 1), (11, 3.0), (21, 4.0)])),
        ent("SOLID", ("", [(10, 0.0), (20, 0.0), (11, 1.0), (21, 0.0), (12, 0.0), (22, 1.0), (38, 4.0)])),
        ent("INSERT", ("", [(2, "Blk1"), (10, 1.0), (20, 2.0), (38, 7.0)])),
        ent("SHAPE", ("", [(10, 1.0), (20, 2.0), (38, 8.0), (40, 1.0), (2, "s")])),
        ent("POINT", ("", [(10, 1.0), (20, 2.0), (38, 9.0)])),
        ent("POLYLINE", ("", [(66, 1), (10, 0.0), (20, 0.0), (30, 6.0), (70, 0)])),
        ent("VERTEX", ("", [(10, 0.0), (20, 0.0), (70, 0)])),
        seqend(),
    ]
    names = [("$MODEL_SPACE", []), ("$Paper_Space", []), ("*paper_space0", []), ("Blk", content)]
    out = lines((0, "SECTION"), (2, "BLOCKS"))
    for i, (name, ents) in enumerate(names):
        out += block_text(name, f"{0x100 + 10 * i:X}", "0", "AC1009")
        for j, e in enumerate(ents):
            out += render(e, f"{0x100 + 10 * i + j + 1:X}", "0", "AC1009")
        out += endblk_text(f"{0x100 + 10 * i + 9:X}", "0", "AC1009")
    out += ENDSEC
    cases = [case("r12/elevation", text_init(tables12() + out, "AC1009", "2000"), *inspect(), *exports())]
    cases.append(case("r12/as-2000", text_init(tables12() + out, "AC1015", "2000"), *inspect(), *exports()))
    fx = fixture("AC1015", [CIRCLE])
    fx.blocks = [("*Model_Space", []), ("$PAPER_SPACE", []), ("*Paper_Space1", [LINE]), ("Blk", [])]
    fx.record_handles = {"*Model_Space": "20", "*Paper_Space": "21", "*Paper_Space1": "22", "Blk": "23"}
    cases.append(case("r2000/paper-space-blocks", fx.init(), *inspect(), *exports()))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_block_records_and_names(tmp_path):
    cases = []
    # BLOCK without BLOCK_RECORD (R2000 tables lacking the record)
    fx = fixture("AC1015", [LINE], records=["*Model_Space", "*Paper_Space"])
    cases.append(case("names/missing-record", fx.init(), *inspect(), *exports()))
    # BLOCK_RECORD without BLOCK: orphaned records get a BLOCK
    fx = Fixture("AC1015", [("*Model_Space", []), ("*Paper_Space", [])], records=["*Model_Space", "*Paper_Space", "Orphan"])
    cases.append(case("names/orphan-record", fx.init(), *inspect(), *exports()))
    # duplicate block names reuse the record
    fx = Fixture("AC1015", [("*Model_Space", []), ("*Paper_Space", []), ("Dup", [LINE]), ("dup", [CIRCLE])], records=["*Model_Space", "*Paper_Space", "Dup"])
    cases.append(case("names/duplicate", fx.init(), *inspect(), *exports()))
    # name recovered from the owner block record
    text = fixture("AC1015", [LINE]).text().replace("  2\nBlk\n", "  2\n\n", 1)
    cases.append(case("names/recover-owner", text_init(text), *inspect(), *exports()))
    text = fixture("AC1015", [LINE]).text().replace("  2\nBlk\n", "", 1).replace("  2\nBlk\n", "", 1)
    cases.append(case("names/no-name-tag", text_init(text), *inspect(), *exports()))
    text = fixture("AC1015", [LINE]).text().replace("  2\nBlk\n", "  2\n\n", 1).replace("  3\nBlk\n", "  3\n\n", 1)
    text = text.replace(" 20\nBlk\n", "", 1)
    cases.append(case("names/empty-name-unowned", text_init(text.replace("330\n20\n", "330\n0\n", 3)), *inspect(), *exports()))
    # invalid block names
    for bad in ("a<b", "a>b", "*", "*a<b", "x" * 300):
        text = fixture("AC1015", [LINE]).text().replace("  2\nBlk\n", f"  2\n{bad}\n", 1)
        cases.append(case(f"names/invalid/{bad[:6]}", text_init(text), *inspect()))
    fx = fixture("AC1015", [LINE])
    cases.append(case("names/base-flags", fx.init(), *inspect()))
    text = fixture("AC1015", [LINE]).text().replace(" 70\n0\n", " 70\n2\n", 3)
    cases.append(case("names/flags-cleared", text_init(text), *exports(["AC1015"]), step("state")))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_structure_errors_and_linking(tmp_path):
    def tail(name, *content, version="AC1015"):
        return fixture(version, [*content]).init()

    v = "AC1015"
    fx = Fixture(v, block_of())
    hdr = lines((0, "SECTION"), (2, "BLOCKS"))
    texts = {
        "no-endblk": hdr + block_text("Blk", "101", "20", v) + render(LINE, "102", "20", v) + block_text("Blk2", "103", "21", v) + endblk_text("104", "21", v),
        "endblk-only": hdr + endblk_text("101", "20", v) + block_text("Blk", "102", "20", v) + endblk_text("103", "20", v),
        "block-in-block": hdr + block_text("A", "101", "20", v) + block_text("Blk", "102", "20", v) + render(LINE, "103", "20", v) + endblk_text("104", "20", v),
        "content-outside": hdr + render(LINE, "101", "20", v) + block_text("Blk", "102", "20", v) + endblk_text("103", "20", v) + render(CIRCLE, "104", "20", v),
        "polyline-then-line": hdr + block_text("Blk", "101", "20", v) + render(POLY2D[0], "102", "20", v) + render(LINE, "103", "20", v) + endblk_text("104", "20", v),
        "polyline-no-seqend": hdr + block_text("Blk", "101", "20", v) + render(POLY2D[0], "102", "20", v) + render(POLY2D[1], "103", "20", v) + endblk_text("104", "20", v),
        "polyline-wrong-vertex-order": hdr + block_text("Blk", "101", "20", v) + render(POLY2D[0], "102", "20", v) + render(POLY2D[-1], "103", "20", v) + render(POLY2D[1], "104", "20", v) + endblk_text("105", "20", v),
        "insert-follow-line": hdr + block_text("Blk", "101", "20", v) + render(INSERT_FOLLOW, "102", "20", v) + render(LINE, "103", "20", v) + endblk_text("104", "20", v),
        "insert-follow-seqend": hdr + block_text("Blk", "101", "20", v) + render(INSERT_FOLLOW, "102", "20", v) + render(seqend(), "103", "20", v) + endblk_text("104", "20", v),
        "insert-plain-seqend": hdr + block_text("Blk", "101", "20", v) + render(INSERT, "102", "20", v) + render(seqend(), "103", "20", v) + endblk_text("104", "20", v),
        "seqend-alone": hdr + block_text("Blk", "101", "20", v) + render(seqend(), "102", "20", v) + endblk_text("103", "20", v),
        "two-polylines": hdr + block_text("Blk", "101", "20", v) + "".join(render(e, f"{0x110 + i:X}", "20", v) for i, e in enumerate(POLY2D + POLY3D)) + endblk_text("104", "20", v),
        "empty": hdr,
        "head-only-endsec": hdr + ENDSEC,
        "wrong-head": lines((0, "SECTION"), (2, "ENTITIES")),
    }
    tables = fx.tables()
    cases = []
    for label, blocks in texts.items():
        text = tables + (blocks if blocks.endswith(ENDSEC) else blocks + ENDSEC)
        cases.append(case(f"linking/{label}", text_init(text), *inspect(), *exports()))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_entities_kind(tmp_path):
    v = "AC1015"
    fx = Fixture(v, block_of(LINE))
    tables = [t for t in _split_entities(fx.tables())]
    blocks = [t for t in _split_entities(fx.blocks_text())]
    cases = [
        case("entities/ok", entities_init(tables, blocks), *inspect(), *exports()),
        case("entities/no-blocks", entities_init(tables, None), *inspect(), *exports()),
        case("entities/no-tables", entities_init(None, blocks), *inspect()),
        case("entities/none", entities_init(None, None), *inspect(), *exports()),
        case("entities/empty-blocks", entities_init(tables, []), *inspect()),
        case("entities/wrong-head", entities_init(tables, [lines((0, "SECTION"), (2, "TABLES"))] + blocks[1:]), *inspect()),
        case("entities/not-section", entities_init(tables, blocks[1:]), *inspect()),
        case("entities/head-no-name", entities_init(tables, [lines((0, "SECTION"))] + blocks[1:]), *inspect()),
    ]
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_entities_section(tmp_path):
    def section(v, *items, head=True):
        out = lines((0, "SECTION"), (2, "ENTITIES")) if head else ""
        for i, (e, owner) in enumerate(items):
            out += render(e, f"{0x300 + i:X}", owner, v)
        return out + ENDSEC

    paper = ent("LINE", ("AcDbLine", [*P1, (11, 4.0), (21, 5.0), (31, 6.0)]), common=[(67, 1)])
    cases = []
    for v in VERSIONS:
        fx = Fixture(v, block_of(LINE))
        base = fx.tables() + fx.blocks_text()
        msp, psp = "20", "21"
        variants = {
            "model": [(LINE, msp), (CIRCLE, msp)],
            "paper-owner": [(LINE, psp), (CIRCLE, msp)],
            "paper-flag": [(paper, "0"), (LINE, "0")],
            "owner-beats-flag": [(paper, msp), (LINE, psp)],
            "unknown-owner": [(LINE, "FFFF"), (paper, "FFFF")],
            "polyline": [*[(e, msp) for e in POLY2D]],
            "insert-attribs": [(INSERT_FOLLOW, msp), (seqend(), msp)],
            "viewport-frozen": [(VIEWPORT_FROZEN, psp)],
            "empty": [],
        }
        for label, items in variants.items():
            if label == "viewport-frozen" and v == "AC1009":
                continue
            entities = section(v, *[(e, o) for e, o in items]) if label != "polyline" else section(v, *items)
            cases.append(case(f"entities/{v}/{label}", text_init(base + entities, v, load_entities=True), *inspect(), step("entities_len"), step("entities_export", version=v), *exports([v])))
        cases.append(case(f"entities/{v}/wrong-head", text_init(base + lines((0, "SECTION"), (2, "BLOCKS")) + ENDSEC, v, load_entities=True), step("entities_len")))
        cases.append(case(f"entities/{v}/head-only", text_init(base + lines((0, "SECTION"), (2, "ENTITIES")) + ENDSEC, v, load_entities=True), step("entities_len"), step("entities_export", version=v)))
        cases.append(case(f"entities/{v}/no-section", text_init(base, v, load_entities=True), step("entities_len"), step("entities_export", version=v)))
        cases.append(case(f"entities/{v}/vertex-after-line", text_init(base + section(v, (POLY2D[0], "20"), (LINE, "20")), v, load_entities=True), step("entities_len")))
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def _split_entities(text: str) -> list[str]:
    parts, current = [], []
    pairs = text.split("\n")
    pairs = [(pairs[i], pairs[i + 1]) for i in range(0, len(pairs) - 1, 2)]
    for code, value in pairs:
        if code.strip() == "0":
            if current:
                parts.append(current)
            current = []
        current.append((code, value))
    parts.append(current)
    result = ["".join(f"{c}\n{v}\n" for c, v in p) for p in parts]
    return [r for r in result if not r.startswith("  0\nENDSEC") and not r.startswith("  0\nENDTAB")]


def supported_types() -> set[str]:
    return {"SECTION", *json.loads(ENTITY_DEFS.read_text())["entries"]}


def blocks_supported(path: str, names=("BLOCKS",)) -> bool:
    try:
        sections = tag_lists_of_file(path)
    except Exception:  # noqa: BLE001 - rejected files compare the error instead
        return True
    entities = [e for name in names for e in sections.get(name, [])]
    if not {e[0].value for e in entities} <= supported_types():
        return False
    for e in entities:
        # proxy graphic data (310) stays Unsupported
        if e[0].value not in ("BLOCK", "ENDBLK", "SEQEND") and any(t.code == 310 for t in e):
            return False
        if e[0].value not in ("MTEXT", "LWPOLYLINE", "ATTRIB", "ATTDEF"):
            continue
        # columns (embedded object / ACAD xdata) stay Unsupported
        if any(t.code == 1001 and t.value == "ACAD" for t in e):
            return False
        if e[0].value == "MTEXT" and any(t.code == 101 for t in e):
            return False
    return True


def test_corpus_blocks(tmp_path):
    cases = []
    for path in corpus():
        if not blocks_supported(path):
            continue
        version, seed = file_facts(path)
        init = {"kind": "file", "path": path, "version": version, "seed": seed}
        steps = [step("digest", version=version), step("len"), step("block_names")]
        case_ = case(f"corpus/{'/'.join(Path(path).parts[-2:])}", init, *steps)
        want = expected(case_)
        # Rust strings cannot hold lone surrogates from undecodable bytes
        if "ok" in want and want["ok"]["steps"][0] == {"error": "UnicodeEncodeError"}:
            continue
        cases.append(case_)
    assert len(cases) > 20
    assert_parity(cases, expected, tmp_path, PKG, BIN)


def test_corpus_entities(tmp_path):
    cases = []
    for path in corpus():
        if not blocks_supported(path, ("BLOCKS", "ENTITIES")):
            continue
        version, seed = file_facts(path)
        init = {"kind": "file", "path": path, "version": version, "seed": seed, "load_entities": True}
        steps = [step("entities_digest", version=version), step("entities_len"), step("digest", version=version)]
        case_ = case(f"corpus/{'/'.join(Path(path).parts[-2:])}", init, *steps)
        want = expected(case_)
        if "ok" in want and {"error": "UnicodeEncodeError"} in want["ok"]["steps"]:
            continue
        cases.append(case_)
    assert len(cases) > 20
    assert_parity(cases, expected, tmp_path, PKG, BIN)
