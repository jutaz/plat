# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: layout core (`BaseLayout.add_entity/unlink/delete/move`, entity
`copy_to_layout/move_to_layout`, `EntityDB.duplicate_entity`, the
`GraphicsFactory.add_*` methods, INSERT attribs) evaluated against Rust.

Python is the oracle. A case builds an empty drawing stand-in (TABLES, BLOCKS,
ENTITIES like `test_blocks_section_parity`), replays an op-script and reports
every step plus the final state as a result or exception type name. Entities
are addressed by handle (handles are deterministic), layouts by block record
name: `*Model_Space`, `*Paper_Space` or a block name.

Upstream scenarios mirrored: tests/test_03_dxf_layouts/test_301, 302, 305, 306
(see the per-case ids). The stand-in has no `Layouts`, so "Layout1" is
replaced by `*Paper_Space` and `doc.layouts.get_layout_by_key` by a stub
that knows the two layout records.
"""

from __future__ import annotations

import hashlib
import io

import pytest
from ezdxf.entities import BlockRecord, DXFTagStorage
from ezdxf.layouts.blocklayout import BlockLayout
from ezdxf.lldxf.const import DXFKeyError
from ezdxf.lldxf.tagwriter import TagWriter

from ._bridge import assert_parity
from ._pyval import decode
from . import test_blocks_section_parity as blocks_module
from .test_blocks_section_parity import build as build_blocks
from .test_blocks_section_parity import entity_view, layout_view, object_view, state
from .test_tables_section_parity import case, dict_of, new, step

PKG = "dxf-doc"
BIN = "layout_runner"
MSP = "*Model_Space"
PSP = "*Paper_Space"

# -- Python oracle ----------------------------------------------------------


def layout_of(record) -> BlockLayout:
    layout = record.block_layout
    return BlockLayout(record) if layout is None else layout


class _Layouts:
    def __init__(self, doc):
        self.doc = doc

    def get_layout_for_entity(self, entity):
        owner = entity.dxf.owner
        if owner is None:
            raise DXFKeyError("No associated layout, owner is None.")
        return self.get_layout_by_key(owner)

    def get_layout_by_key(self, key):
        record = self.doc.entitydb.get(key)
        if (
            isinstance(record, BlockRecord)
            and record.is_alive
            and record.dxf.name.lower() in ("*model_space", "*paper_space")
        ):
            return layout_of(record)
        raise DXFKeyError(key)


def _view_with_xdict_handle(e):
    """The shared `view` types the resolved extension dictionary object and
    fails; report its handle like the unresolved state does."""
    xdict = e.extension_dict
    if xdict is None or isinstance(xdict._xdict, str) or xdict._xdict is None:
        return _plain_view(e)
    saved = xdict._xdict
    xdict._xdict = saved.dxf.handle
    try:
        return _plain_view(e)
    finally:
        xdict._xdict = saved


def _object_view(e):
    out = _plain_object_view(e)
    if "dict" in out:
        out["dict"] = [[k, v.dxf.handle if hasattr(v, "dxf") else v] for k, v in e._data.items()]
    return out


_plain_view = blocks_module.view
_plain_object_view = object_view
blocks_module.view = _view_with_xdict_handle
object_view = _object_view


def build(spec: dict):
    blocks = build_blocks(spec)
    blocks.doc.layouts = _Layouts(blocks.doc)
    return blocks


def export_text(layout, version: str) -> str:
    stream = io.StringIO()
    layout.entity_space.export_dxf(TagWriter(stream, dxfversion=version))
    return stream.getvalue()


def resolve(doc, names, ref):
    """`$name`, `$name#k` (k-th sub-entity), `$name#s` (SEQEND), `@record` or a handle."""
    if ref.startswith("@"):
        return doc.block_records.get(ref[1:])
    if not ref.startswith("$"):
        return doc.entitydb[ref]
    name, _, sub = ref[1:].partition("#")
    e = names[name]
    if not sub:
        return e
    return e.seqend if sub == "s" else e._sub_entities[int(sub)]


def do_step(blocks, s: dict, names: dict):
    doc = blocks.doc
    op = s["op"]

    def layout(key="layout"):
        return layout_of(doc.block_records.get(decode(s[key])))

    def entity(key="handle"):
        return resolve(doc, names, s[key])

    def keep(e):
        if "as" in s:
            names[s["as"]] = e
        return entity_view(e)

    attribs = dict_of(s.get("dxfattribs"))
    if op == "state":
        return state(blocks)
    if op == "add_tag_storage":
        if "text" in s:
            storage = DXFTagStorage.from_text(s["text"])
        else:
            storage = DXFTagStorage()
        return keep(storage)
    if op == "set_units":
        layout().units = decode(s["value"])
        return None
    if op == "units":
        return layout().units
    if op == "layout_for_entity":
        found = doc.layouts.get_layout_for_entity(entity())
        return found.block_record.dxf.handle
    if op == "layout_view":
        return layout_view(doc.block_records.get(decode(s["layout"])))
    if op == "new_block":
        return layout_view(blocks.new(decode(s["name"])).block_record)
    if op == "len":
        return len(layout())
    if op == "db_len":
        return len(doc.entitydb)
    if op == "purge":
        doc.entitydb.purge()
        return None
    if op == "contains":
        return entity() in layout()
    if op == "handles":
        return [[e.dxf.handle, e.dxftype()] for e in layout()]
    if op == "entity":
        return entity_view(entity())
    if op == "alive":
        return entity().is_alive
    if op == "export":
        return export_text(layout(), s["version"])
    if op == "digest":
        text = export_text(layout(), s["version"])
        return [len(text), hashlib.sha256(text.encode("utf-8")).hexdigest()]
    if op == "add":
        return keep(layout().new_entity(s["type"], attribs))
    if op == "add_existing":
        layout().add_entity(entity())
        return None
    if op == "unlink":
        layout().unlink_entity(entity())
        return None
    if op == "delete":
        layout().delete_entity(entity())
        return None
    if op == "delete_all":
        layout().delete_all_entities()
        return None
    if op == "move":
        layout().move_to_layout(entity(), layout("target"))
        return None
    if op == "entity_move":
        source = layout("source") if "source" in s else None
        entity().move_to_layout(layout("target"), source)
        return None
    if op == "set_redraw_order":
        ref = lambda v: resolve(doc, names, v).dxf.handle if v.startswith("$") else v  # noqa: E731
        layout().set_redraw_order([(ref(a), ref(b)) for a, b in s["pairs"]])
        return None
    if op == "get_redraw_order":
        return [list(p) for p in layout().get_redraw_order()]
    if op == "new_xdict":
        entity().new_extension_dict()
        return None
    if op == "xdict_add":
        xdict = entity().get_extension_dict()
        add = xdict.add_xrecord if s["kind"] == "xrecord" else xdict.add_placeholder
        return keep(add(s["name"]))
    if op == "objects":
        return [object_view(e) for e in doc.objects]
    if op == "copy_to_layout":
        return keep(entity().copy_to_layout(layout("target")))
    if op == "duplicate":
        return keep(doc.entitydb.duplicate_entity(entity()))
    if op == "add_attrib":
        kw = {"dxfattribs": attribs}
        if "insert" in s:
            kw["insert"] = decode(s["insert"])
        return keep(entity().add_attrib(decode(s["tag"]), decode(s["text"]), **kw))
    if op == "delete_attrib":
        entity().delete_attrib(decode(s["tag"]), ignore=s.get("ignore", False))
        return None
    if op == "delete_all_attribs":
        entity().delete_all_attribs()
        return None
    if op == "attribs_follow":
        return entity().attribs_follow
    if op == "has_attrib":
        return entity().has_attrib(decode(s["tag"]), search_const=s.get("search_const", False))
    if op == "get_attrib":
        found = entity().get_attrib(decode(s["tag"]), search_const=s.get("search_const", False))
        return None if found is None else entity_view(found)
    if op == "get_attrib_text":
        return entity().get_attrib_text(
            decode(s["tag"]), decode(s.get("default", "")), search_const=s.get("search_const", False)
        )
    if op == "place":
        kw = {k: decode(s[k]) for k in ("insert", "scale", "rotation") if k in s}
        entity().place(**kw)
        return None
    if op == "grid":
        kw = {k: decode(s[k]) for k in ("size", "spacing") if k in s}
        entity().grid(**kw)
        return None
    if op == "add_auto_attribs":
        entity().add_auto_attribs(s.get("values", {}))
        return None
    if op == "add_auto_blockref":
        return keep(layout().add_auto_blockref(decode(s["a"]), decode(s["b"]), s.get("values", {}), dxfattribs=attribs))
    if op == "has_attdef":
        return layout().has_attdef(decode(s["tag"]))
    if op == "get_attdef":
        found = layout().get_attdef(decode(s["tag"]))
        return None if found is None else entity_view(found)
    if op == "get_attdef_text":
        return layout().get_attdef_text(decode(s["tag"]), decode(s.get("default", "")))
    if op == "attdefs":
        return [e.dxf.handle for e in layout().attdefs()]
    factory = getattr(layout(), op, None)
    assert op.startswith("add_") and factory is not None, op
    args = [decode(s[k]) for k in ("a", "b", "c", "d", "e") if k in s]
    kwargs = {k: decode(s[k]) for k in ("height", "rotation", "close") if k in s}
    return keep(factory(*args, dxfattribs=attribs, **kwargs))


class Docs:
    """Document A (`init`) and the optional second document B."""

    def __init__(self, a):
        self.a = a
        self.b = None
        self.names_a: dict = {}
        self.names_b: dict = {}


def docs_step(docs: Docs, s: dict):
    op = s["op"]
    if op == "new_world_b":
        docs.b = build({"kind": "new", "version": s["version"], "seed": s["seed"]})
        return None
    if op == "new_linetype":
        target = docs.b if s.get("world") == "b" else docs.a
        target.doc.linetypes.new(decode(s["name"]))
        return None
    if op == "new_layer":
        target = docs.b if s.get("world") == "b" else docs.a
        layer = target.doc.layers.new(decode(s["name"]), dxfattribs=dict_of(s.get("dxfattribs")))
        return layer.dxf.handle
    if op == "rename_layer":
        docs.a.doc.layers.get(decode(s["name"])).rename(decode(s["new"]))
        return None
    if op == "layer_names":
        return [e.dxf.name for e in docs.a.doc.layers]
    if op == "add_foreign_entity":
        layout = layout_of(docs.a.doc.block_records.get(decode(s["layout"])))
        names = docs.names_a if s.get("src") == "a" else docs.names_b
        source = docs.a if s.get("src") == "a" else docs.b
        entity = resolve(source.doc, names, s["handle"])
        layout.add_foreign_entity(entity, copy=s.get("copy", True))
        added = layout[-1]
        if "as" in s:
            docs.names_a[s["as"]] = added
        return entity_view(added)
    if s.get("world") == "b":
        return do_step(docs.b, s, docs.names_b)
    return do_step(docs.a, s, docs.names_a)


def expected(case_: dict):
    try:
        docs = Docs(build(case_["init"]))
    except Exception as e:  # noqa: BLE001 - the bridge compares type names
        return {"error": type(e).__name__}
    steps = []
    for s in case_["steps"]:
        try:
            steps.append({"ok": docs_step(docs, s)})
        except Exception as e:  # noqa: BLE001
            steps.append({"error": type(e).__name__})
    try:
        final = {"ok": state(docs.a)}
    except Exception as e:  # noqa: BLE001
        final = {"error": type(e).__name__}
    return {"ok": {"steps": steps, "state": final}}


# -- cases ---------------------------------------------------------------------


def on(layout, op, **kw):
    return step(op, layout=layout, **kw)


def at(handle, op, **kw):
    return step(op, handle=handle, **kw)


def f(x):
    return {"float": repr(float(x))}


def run(cases, tmp_path):
    assert_parity(cases, expected, tmp_path, PKG, BIN)


POINTS3 = [[0, 0, 0], [1, 2, 3], [4, 5, 6]]


def factory_steps(layout):
    """One call of every supported `add_*` factory method."""
    return [
        on(layout, "add_point", a=[1, 2]),
        on(layout, "add_line", a=[0, 0], b=[1, 1]),
        on(layout, "add_circle", a=[3, 3], b=5),
        on(layout, "add_arc", a=[3, 3], b=5, c=30, d=60),
        on(layout, "add_arc", a=[3, 3], b=5, c=30, d=60, e=False),
        on(layout, "add_trace", a=[[0, 0], [1, 0], [1, 1], [0, 1]]),
        on(layout, "add_solid", a=[[0, 0], [1, 0], [1, 1]]),
        on(layout, "add_3dface", a=[[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]]),
        on(layout, "add_text", a="text"),
        on(layout, "add_text", a="rot", height=f(2.5), rotation=f(15)),
        on(layout, "add_shape", a="TestShape", b=[1, 2], c=f(3.0)),
        on(layout, "add_blockref", a="TESTBLOCK", b=[0, 0]),
        on(layout, "add_polyline2d", a=[[0, 0], [1, 1], [2, 0]]),
        on(layout, "add_polyline2d", a=[[0, 0], [1, 1], [2, 0]], close=True),
        on(layout, "add_polyline3d", a=POINTS3),
        on(layout, "add_polyline3d", a=POINTS3, close=True, dxfattribs={"layer": "L1", "linetype": "DASHED"}),
    ]


@pytest.mark.parametrize("version", ["AC1009", "AC1015", "AC1024", "AC1032"])
def test_301_factories(tmp_path, version):
    # test_create_line/point/circle/arc/trace/solid/3dface/text/shape
    steps = factory_steps(MSP) + factory_steps(PSP) + [
        on(MSP, "len"),
        on(PSP, "len"),
        step("db_len"),
        on(MSP, "handles"),
        on(MSP, "export", version=version),
        on(PSP, "digest", version=version),
        on(MSP, "layout_view"),
    ]
    run([case(f"factories-{version}", new(version, "1000"), *steps)], tmp_path)


def test_301_factory_errors(tmp_path):
    steps = [
        on(MSP, "add_trace", a=[[0, 0], [1, 0]]),  # DXFValueError after the entity was added
        on(MSP, "add_solid", a=[[0, 0]] * 5),
        on(MSP, "add_3dface", a=[]),
        on(MSP, "add_blockref", a=5, b=[0, 0]),
        on(MSP, "add_blockref", a=None, b=[0, 0]),
        on(MSP, "add_line", a=[0, 0], b="x"),
        on(MSP, "add_circle", a=[0, 0], b="x"),
        on(MSP, "add_circle", a=[0, 0], b=1, dxfattribs={"unknown_attrib": 1}),
        on(MSP, "add", type="LINE", dxfattribs={"layer": "X", "color": 3}),
        on("*NoSuchBlock", "add_point", a=[0, 0]),
        on(MSP, "add", type="NOT_A_TYPE"),
        on(MSP, "len"),
        step("db_len"),
    ]
    run([case("factory-errors", new("AC1015", "1000"), *steps)], tmp_path)


def test_301_delete_polyline3d(tmp_path):
    # test_delete_polyline3d: db gets POLYLINE, 3 VERTEX, SEQEND; delete + purge
    steps = [
        step("db_len"),
        on(MSP, "len"),
        on(MSP, "add_polyline3d", a=POINTS3, **{"as": "p"}),
        on(MSP, "len"),
        step("db_len"),
        at("$p#s", "entity"),
        at("$p", "entity"),
        on(MSP, "handles"),
        on(MSP, "delete", handle="$p"),
        on(MSP, "len"),
        step("db_len"),
        at("$p", "alive"),
        at("$p#1", "alive"),
        at("$p#s", "alive"),
        step("purge"),
        step("db_len"),
        on(MSP, "handles"),
    ]
    run([case("delete-polyline3d", new("AC1015", "1000"), *steps)], tmp_path)


def test_301_unlink_delete(tmp_path):
    steps = [
        on(MSP, "add_line", a=[0, 0], b=[1, 1], **{"as": "l"}),
        on(MSP, "add_polyline3d", a=POINTS3, **{"as": "p"}),
        on(MSP, "add_circle", a=[0, 0], b=1, **{"as": "c"}),
        at("$l", "alive"),
        on(MSP, "unlink", handle="$l"),
        at("$l", "alive"),
        at("$l", "entity"),
        on(MSP, "len"),
        on(MSP, "contains", handle="$l"),
        on(MSP, "unlink", handle="$l"),  # ValueError: not in the space
        on(MSP, "delete", handle="$l"),  # ValueError
        on(PSP, "add_existing", handle="$l"),
        at("$l", "entity"),
        on(PSP, "contains", handle="$l"),
        on(MSP, "unlink", handle="$p"),
        at("$p", "entity"),
        on(MSP, "add_existing", handle="$p"),
        at("$p", "entity"),
        on(MSP, "delete", handle="$p"),
        at("$p", "alive"),
        at("$p#0", "alive"),
        at("$p#s", "alive"),
        at("$p", "entity"),  # AttributeError on a dead entity
        on(MSP, "add_existing", handle="$p"),  # AttributeError
        on(MSP, "delete", handle="$p"),  # dead: no error
        on(MSP, "unlink", handle="$p"),  # dead: nothing happens
        step("db_len"),
        step("purge"),
        step("db_len"),
        on(MSP, "delete_all"),
        on(PSP, "delete_all"),
        on(MSP, "len"),
        on(PSP, "len"),
        step("purge"),
        step("db_len"),
        step("entity", handle="DEAD"),  # KeyError: unknown handle
        on(MSP, "unlink", handle="DEAD"),
    ]
    run([case("unlink-delete", new("AC1015", "1000"), *steps)], tmp_path)


def test_301_cannot_add_non_graphic(tmp_path):
    # test_cannot_add_invalid_dxf_objects: table entries are no graphic entities
    steps = [
        on(MSP, "add_existing", handle="@*Model_Space"),
        on(MSP, "add_existing", handle="@*Paper_Space"),
        on(MSP, "len"),
        step("db_len"),
        on(MSP, "handles"),
    ]
    run([case("non-graphic", new("AC1015", "1000"), *steps)], tmp_path)


def test_301_blocks_as_layouts(tmp_path):
    steps = [
        step("new_block", name="B1"),
        step("new_block", name="B2"),
        on(MSP, "add_line", a=[0, 0], b=[1, 1]),
        on("B1", "add_circle", a=[0, 0], b=1),
        on("B1", "add_polyline2d", a=[[0, 0], [1, 1]]),
        on("B1", "len"),
        on("B2", "len"),
        on("B1", "handles"),
        on("B1", "export", version="AC1015"),
        on("B1", "delete_all"),
        on("B1", "len"),
        step("state"),
    ]
    run([case("blocks", new("AC1015", "1000"), *steps)], tmp_path)


# test_302_block_references


def test_302_block_references(tmp_path):
    steps = [
        on(MSP, "add_blockref", a="TESTBLOCK", b=[0, 0], **{"as": "i"}),
        at("$i", "add_attrib", tag="TAG1", text="Text1", insert=[0, 1], **{"as": "a1"}),
        at("$i", "attribs_follow"),
        at("$i", "has_attrib", tag="TAG1"),
        at("$i", "has_attrib", tag="NOPE"),
        at("$i", "add_attrib", tag="TAG2", text="Text2"),
        at("$i", "entity"),
        on(MSP, "len"),
        step("db_len"),
        at("$i", "delete_attrib", tag="TAG1"),
        at("$i", "delete_attrib", tag="TAG1"),  # DXFKeyError
        at("$i", "delete_attrib", tag="TAG1", ignore=True),
        at("$i", "attribs_follow"),
        at("$i", "add_attrib", tag="A", text="a", dxfattribs={"layer": "X", "flags": 3}),
        at("$i", "add_attrib", tag="B", text="b", insert=[1, 2, 3]),
        at("$i", "entity"),
        at("$i", "delete_all_attribs"),
        at("$i", "delete_all_attribs"),
        at("$i", "attribs_follow"),
        at("$i", "entity"),
        step("db_len"),
        step("purge"),
        step("db_len"),
        on(MSP, "add_line", a=[0, 0], b=[1, 1], **{"as": "l"}),
        at("$l", "add_attrib", tag="T", text="x"),  # AttributeError
        at("$l", "attribs_follow"),
        at("$l", "delete_attrib", tag="T"),
        on(PSP, "add_blockref", a="B", b=[1, 1], **{"as": "pi"}),
        at("$pi", "add_attrib", tag="P", text="p"),
        at("$pi", "entity"),
        on(PSP, "export", version="AC1015"),
        on(PSP, "export", version="AC1009"),
    ]
    run([case("block-references", new("AC1015", "1000"), *steps)], tmp_path)


# test_305_copy_and_move_entity_to_layout

PTS = [[1, 1, 1], [3, 2, -1], [7, 4, 4]]


def test_305_copy_and_move(tmp_path):
    steps = [
        on(MSP, "add_circle", a=[2, 3], b=f(1.5), **{"as": "c"}),
        step("copy_to_layout", handle="$c", target=PSP, **{"as": "c2"}),
        on(MSP, "len"),
        on(PSP, "len"),
        on(MSP, "add_polyline3d", a=PTS, **{"as": "p"}),
        step("copy_to_layout", handle="$p", target=PSP, **{"as": "p2"}),
        on(PSP, "len"),
        step("db_len"),
        on(MSP, "add_circle", a=[2, 3], b=f(1.5), **{"as": "c3"}),
        step("entity_move", handle="$c3", target=PSP),
        at("$c3", "entity"),
        step("entity_move", handle="$p", target=PSP),
        at("$p", "entity"),
        at("$p#0", "entity"),
        at("$p#s", "entity"),
        on(MSP, "len"),
        on(PSP, "len"),
        step("new_block", name="Test1"),
        on(MSP, "add_polyline3d", a=PTS, **{"as": "p3"}),
        step("entity_move", handle="$p3", target="Test1"),
        at("$p3", "entity"),
        step("new_block", name="Test2"),
        step("new_block", name="Test3"),
        on("Test2", "add_polyline3d", a=PTS, **{"as": "p4"}),
        step("entity_move", handle="$p4", target="Test3"),
        on("Test2", "len"),
        on("Test3", "len"),
        step("move", layout="Test3", handle="$p4", target="Test2"),
        on("Test2", "len"),
        on("Test3", "len"),
        step("move", layout="Test3", handle="$p4", target="Test2"),  # DXFValueError
        step("entity_move", handle="$p4", target="Test3", source="Test2"),
        step("entity_move", handle="$p4", target="Test3", source="Test2"),  # DXFValueError
        step("copy_to_layout", handle="$p4", target="Test2"),
        step("copy_to_layout", handle="$p4", target="NoBlock"),
        step("state"),
    ]
    run([case("copy-move", new("AC1015", "1000"), *steps)], tmp_path)


def test_305_entity_move_owner_lookup(tmp_path):
    steps = [
        on(MSP, "add_circle", a=[0, 0], b=1, **{"as": "c"}),
        on(MSP, "unlink", handle="$c"),
        step("entity_move", handle="$c", target=PSP),  # no owner: DXFValueError
        step("entity_move", handle="$c", target=PSP, source=MSP),  # DXFValueError
        step("entity_move", handle="$c", target=PSP, source=PSP),
        on(PSP, "add_existing", handle="$c"),
        step("entity_move", handle="$c", target=MSP),
        step("entity_move", handle="$c", target="NoBlock"),
        step("state"),
    ]
    run([case("move-owner-lookup", new("AC1015", "1000"), *steps)], tmp_path)


# test_306_copy_linked_entities


def test_306_duplicate(tmp_path):
    steps = [
        on(MSP, "add_circle", a=[2, 3], b=f(1.5), dxfattribs={"layer": "test", "color": 4}, **{"as": "c"}),
        step("duplicate", handle="$c", **{"as": "c2"}),
        step("db_len"),
        on(MSP, "add_polyline3d", a=PTS, dxfattribs={"layer": "test", "color": 4}, **{"as": "p"}),
        step("db_len"),
        step("duplicate", handle="$p", **{"as": "p2"}),
        step("db_len"),
        at("$p2", "entity"),
        on(MSP, "add_blockref", a="", b=[3, 4], **{"as": "i"}),
        at("$i", "add_attrib", tag="TAG1", text="content1", insert=[5, 6]),
        at("$i", "add_attrib", tag="TAG2", text="content2", insert=[6, 6]),
        step("db_len"),
        step("duplicate", handle="$i", **{"as": "i2"}),
        step("db_len"),
        step("duplicate", handle="$p#0"),
        step("duplicate", handle="$c"),
        step("copy_to_layout", handle="$i", target=PSP),
        step("copy_to_layout", handle="$p", target=MSP),
        on(MSP, "handles"),
        on(PSP, "handles"),
        step("state"),
    ]
    run([case("duplicate", new("AC1015", "1000"), *steps)], tmp_path)
