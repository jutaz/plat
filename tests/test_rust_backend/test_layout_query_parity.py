# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: test_307 (groupby), test_308 (EntityQuery) and test_312
(VirtualLayout) evaluated against Rust, on top of the layout op-script of
`test_layout_core_entities_parity`.

Query steps (`q*`) keep named `EntityQuery` objects, `v_*` steps keep named
`VirtualLayout`s. Entities are reported as `[dxftype, handle, name]` where
`name` is the smallest `$name` bound to the entity. Python `set` order is
arbitrary, set operation results are reported sorted.

The regex relations (`?`, `!?`) and `EntityQuery.match` run on the pyre regex
engine. Not covered: `query.filter(lambda)`, which cannot cross the bridge, is
replaced by a `dxftype` filter.
"""

from __future__ import annotations

import operator

import pytest
from ezdxf import audit
from ezdxf.groupby import groupby
from ezdxf.layouts import VirtualLayout
from ezdxf.query import EntityQuery

from . import test_layout_core_entities_parity as core
from ._bridge import assert_parity
from ._pyval import decode, typed
from .test_layout_core_entities_parity import MSP, PSP, at, case, new, on, step
from .test_tables_section_parity import dict_of

CMP = {
    "eq": operator.eq,
    "ne": operator.ne,
    "lt": operator.lt,
    "gt": operator.gt,
    "le": operator.le,
    "ge": operator.ge,
}
SETOPS = {
    "union": EntityQuery.union,
    "intersection": EntityQuery.intersection,
    "difference": EntityQuery.difference,
    "symmetric_difference": EntityQuery.symmetric_difference,
}


class QDocs(core.Docs):
    def __init__(self, a):
        super().__init__(a)
        self.queries: dict = {}
        self.virtuals: dict = {}


def name_of(docs, e):
    found = [k for k, v in docs.names_a.items() if v is e]
    return min(found) if found else None


def describe(docs, e):
    handle = e.dxf.handle if e.is_alive else "<dead>"
    return [e.dxftype(), handle, name_of(docs, e)]


def describe_all(docs, entities, sort=False):
    out = [describe(docs, e) for e in entities]
    return sorted(out, key=lambda v: str(v).replace("'", '"').replace("None", "null")) if sort else out


def source(docs, s):
    src = s["src"]
    if "layout" in src:
        return list(core.layout_of(docs.a.doc.block_records.get(decode(src["layout"]))))
    if "vl" in src:
        return list(docs.virtuals[src["vl"]])
    if "q" in src:
        return list(docs.queries[src["q"]].entities)
    return [core.resolve(docs.a.doc, docs.names_a, r) for r in src["refs"]]


def store(docs, s, query):
    out = describe_all(docs, query.entities)
    if "as" in s:
        docs.queries[s["as"]] = query
    return out


def query_op(docs, s):
    op = s["op"]
    doc = docs.a.doc
    if op == "destroy":
        core.resolve(doc, docs.names_a, s["handle"]).destroy()
        return None
    if op == "q":
        return store(docs, s, EntityQuery(source(docs, s), s.get("query", "*")))
    if op == "q_get":
        return store(docs, s, docs.queries[s["q"]][s["attr"]])
    if op == "q_cmp":
        q = docs.queries[s["q"]]
        return store(docs, s, CMP[s["cmp"]](q, decode(s["value"])))
    if op == "q_match":
        return store(docs, s, docs.queries[s["q"]].match(decode(s["pattern"])))
    if op == "q_ignore_case":
        docs.queries[s["q"]].ignore_case = s.get("value", True)
        return None
    if op == "q_setitem":
        docs.queries[s["q"]][s["key"]] = decode(s["value"])
        return None
    if op == "q_delitem":
        del docs.queries[s["q"]][s["key"]]
        return None
    if op == "q_set_op":
        result = SETOPS[s["kind"]](docs.queries[s["q"]], docs.queries[s["other"]])
        out = describe_all(docs, result.entities, sort=True)
        if "as" in s:
            docs.queries[s["as"]] = result
        return out
    if op == "q_query":
        return store(docs, s, docs.queries[s["q"]].query(s["query"]))
    if op in ("q_extend", "q_remove"):
        q = docs.queries[s["q"]]
        if op == "q_extend":
            q.extend(source(docs, s), s.get("query", "*"))
        else:
            q.remove(s.get("query", "*"))
        return describe_all(docs, q.entities, sort=True)
    if op == "q_purge":
        docs.queries[s["q"]].purge()
        return None
    if op == "q_list":
        return describe_all(docs, docs.queries[s["q"]], sort=s.get("sorted", False))
    if op == "q_len":
        return len(docs.queries[s["q"]])
    if op in ("q_first", "q_last"):
        e = getattr(docs.queries[s["q"]], op[2:])
        return None if e is None else describe(docs, e)
    if op == "q_selected":
        return docs.queries[s["q"]].selected_dxf_attribute
    if op == "q_filter":
        q = docs.queries[s["q"]]
        return store(docs, s, q.filter(lambda e: e.dxftype() == s["dxftype"]))
    if op == "q_groupby":
        key = None
        if "key" in s:
            names = s["key"]
            key = lambda e: tuple(getattr(e.dxf, n) for n in names)  # noqa: E731
        groups = groupby(source(docs, s), s.get("dxfattrib", ""), key)
        return [[typed(k), describe_all(docs, v)] for k, v in groups.items()]
    if op == "v_new":
        docs.virtuals[s["name"]] = VirtualLayout()
        return None
    return virtual_op(docs, s)


def virtual_op(docs, s):
    op = s["op"]
    vl = docs.virtuals[s["vl"]]

    def keep(e):
        if "as" in s:
            docs.names_a[s["as"]] = e
        return core.entity_view(e)

    if op == "v_len":
        return len(vl)
    if op == "v_list":
        return describe_all(docs, list(vl))
    if op == "v_new_entity":
        return keep(vl.new_entity(s["type"], dict_of(s.get("dxfattribs"))))
    if op == "v_add_entity":
        vl.add_entity(core.resolve(docs.a.doc, docs.names_a, s["handle"]))
        return None
    if op == "v_delete":
        vl.delete_entity(core.resolve(docs.a.doc, docs.names_a, s["handle"]))
        return None
    if op == "v_delete_all":
        vl.delete_all_entities()
        return None
    if op == "v_purge":
        vl.purge()
        return None
    if op in ("v_copy_all", "v_move_all"):
        target = core.layout_of(docs.a.doc.block_records.get(decode(s["target"])))
        getattr(vl, "copy_all_to_layout" if op == "v_copy_all" else "move_all_to_layout")(target)
        return None
    if op == "v_audit":
        e = core.resolve(docs.a.doc, docs.names_a, s["handle"])
        auditor = audit.audit(e, docs.a.doc)
        return [auditor.has_errors, auditor.has_fixes]
    factory = getattr(vl, op[2:], None)
    assert op.startswith("v_add_") and factory is not None, op
    args = [decode(s[k]) for k in ("a", "b", "c", "d", "e") if k in s]
    kwargs = {k: decode(s[k]) for k in ("height", "rotation", "close") if k in s}
    return keep(factory(*args, dxfattribs=dict_of(s.get("dxfattribs")), **kwargs))


def docs_step(docs, s):
    op = s["op"]
    if op.startswith("q_") or op.startswith("v_") or op in ("q", "destroy"):
        return query_op(docs, s)
    return core.docs_step(docs, s)


def expected(case_):
    try:
        docs = QDocs(core.build(case_["init"]))
    except Exception as e:  # noqa: BLE001
        return {"error": type(e).__name__}
    steps = []
    for s in case_["steps"]:
        try:
            steps.append({"ok": docs_step(docs, s)})
        except Exception as e:  # noqa: BLE001
            steps.append({"error": type(e).__name__})
    try:
        final = {"ok": core.state(docs.a)}
    except Exception as e:  # noqa: BLE001
        final = {"error": type(e).__name__}
    return {"ok": {"steps": steps, "state": final}}


def run(cases, tmp_path):
    assert_parity(cases, expected, tmp_path, core.PKG, core.BIN)


def q(name, src, query="*", **kw):
    return step("q", src=src, query=query, **{"as": name}, **kw)


def qs(op, name, **kw):
    return step(op, q=name, **kw)


LAYER_STEPS = [
    on(MSP, "add_line", a=[0, 0], b=[10, 0], dxfattribs={"layer": "lay_lines", "color": 7}, **{"as": "line"}),
    on(
        MSP,
        "add_polyline2d",
        a=[[0, 0], [3, 1], [7, 4], [10, 0]],
        dxfattribs={"layer": "lay_lines", "color": 6},
        **{"as": "poly"},
    ),
    on(MSP, "add_text", a="TEST", dxfattribs={"layer": "lay_text", "color": 6}, **{"as": "text"}),
    on(MSP, "add_text", a="TEST2", dxfattribs={"layer": "lay_text2", "color": 6}),
    on(MSP, "add_circle", a=[0, 0], b=1, dxfattribs={"layer": "π"}, **{"as": "circle"}),
]
ML = {"layout": MSP}


def test_307_groupby(tmp_path):
    steps = LAYER_STEPS + [
        step("q_groupby", src=ML, dxfattrib="layer"),
        step("q_groupby", src=ML, dxfattrib="xxx"),
        step("q_groupby", src=ML, key=["color", "layer"]),
        step("q_groupby", src=ML, key=["color", "xxx"]),
        step("q_groupby", src=ML, dxfattrib="color"),
        step("q_groupby", src=ML, dxfattrib="layer", key=["layer"]),
        step("q_groupby", src=ML),
        step("q_groupby", src={"refs": []}, dxfattrib="layer"),
        step("q_groupby", src={"refs": []}),
        step("destroy", handle="$text"),
        step("q_groupby", src={"refs": ["$line", "$text", "$poly"]}, dxfattrib="layer"),
        step("q_groupby", src=ML, dxfattrib="linetype"),
        step("q_groupby", src=ML, dxfattrib="ltscale"),
        q("all", ML),
        step("q_groupby", src={"q": "all"}, dxfattrib="layer"),
        step("state"),
    ]
    run([case("groupby", new("AC1032", "1000"), *steps)], tmp_path)


def test_308_query_select(tmp_path):
    queries = [
        "*",
        "LINE",
        "LINE CIRCLE",
        "* !LINE",
        "POINT",
        '*[layer=="lay_lines"]',
        '*[layer=="π"]',
        '* !LINE[layer=="lay_lines"]',
        '*[layer=="lay"]',
        '*[mozman!="TEST"]',
        '*[layer=="lay_lines" & color==7]',
        '*[layer=="lay_lines" & color==7 | color==6]',
        '*[layer=="lay_lines" & (color==7 | color==6)]',
        '*[(layer=="lay_lines" | layer=="lay_text") & !color==7]',
        '*[layer=="LAY_lines"]i',
        "*[color==6]i",
        "*[color<7]",
        "*[color>=7]",
        "*[color!=7]",
        "*[color<=6.5]",
        '*[layer<"lay_t"]',
        '*[color=="6"]',
        '*[color<"6"]',
        "*[radius==1]",
        "*[linetype==\"BYLAYER\"]",
        "*[ltscale==1]",
        "*[invisible==0]",
        "*[style=='Standard']",
        "*[text=='TEST']",
        "LINE[",
        "LINE[layer=",
        "[layer==1]",
        "",
    ]
    steps = LAYER_STEPS + [q(f"q{i}", ML, text) for i, text in enumerate(queries)]
    steps += [
        qs("q_first", "q0"),
        qs("q_last", "q0"),
        qs("q_len", "q0"),
        qs("q_first", "q4"),
        step("destroy", handle="$line"),
        qs("q_len", "q0"),
        qs("q_list", "q0"),
        qs("q_purge", "q0"),
        qs("q_len", "q0"),
        qs("q_first", "q0"),
        q("fresh", ML, "*[layer==\"lay_lines\"]"),
        step("q", src={"refs": []}, **{"as": "empty"}),
        qs("q_first", "empty"),
        qs("q_last", "empty"),
        step("state"),
    ]
    run([case("query-select", new("AC1032", "1000"), *steps)], tmp_path)


def test_308_query_methods(tmp_path):
    steps = LAYER_STEPS + [
        q("all", ML),
        step("q", src={"refs": []}, **{"as": "dup"}),
        qs("q_extend", "dup", src=ML),
        qs("q_extend", "dup", src=ML),
        qs("q_len", "dup"),
        step("q", src={"refs": []}, **{"as": "grow"}),
        qs("q_extend", "grow", src=ML, query="LINE"),
        qs("q_extend", "grow", src=ML, query="TEXT[color==6]"),
        qs("q_extend", "grow", src=ML, query="LINE"),
        qs("q_remove", "grow", query="LINE"),
        qs("q_remove", "grow"),
        step("q_query", q="all", query="TEXT", **{"as": "texts"}),
        step("q_query", q="all", query="TEXT[", **{"as": "bad"}),
        qs("q_filter", "all", dxftype="CIRCLE", **{"as": "circles"}),
        qs("q_list", "circles"),
        step("q_groupby", src={"q": "texts"}, key=["color", "layer"]),
        step("state"),
    ]
    run([case("query-methods", new("AC1032", "1000"), *steps)], tmp_path)


def test_308_query_getitem_and_operators(tmp_path):
    steps = [
        on(MSP, "add_line", a=[0, 0], b=[1, 1], dxfattribs={"layer": "Lay1", "color": 1}, **{"as": "line"}),
        on(MSP, "add_text", a="T", dxfattribs={"layer": "Lay2", "color": 2}, **{"as": "text"}),
        on(MSP, "add_circle", a=[0, 0], b=1, dxfattribs={"layer": "lay_circle"}, **{"as": "circle"}),
        q("all", ML),
        step("q_get", q="all", attr="start", **{"as": "starts"}),
        qs("q_selected", "starts"),
        step("q_get", q="all", attr="center", **{"as": "centers"}),
        step("q_get", q="all", attr="layer", **{"as": "layers"}),
        step("q_get", q="all", attr="xxx", **{"as": "nothing"}),
        step("q_get", q="all", attr="text", **{"as": "texts"}),
        qs("q_selected", "all"),
        step("q_cmp", q="all", cmp="eq", value="Lay1"),  # no selected attribute: TypeError
        step("q_cmp", q="layers", cmp="eq", value="Lay1", **{"as": "r1"}),
        qs("q_selected", "r1"),
        step("q_cmp", q="layers", cmp="ne", value="Lay1"),
        step("q_cmp", q="layers", cmp="eq", value="LAY1"),
        qs("q_ignore_case", "layers", value=False),
        step("q_cmp", q="layers", cmp="eq", value="LAY1"),
        step("q_cmp", q="layers", cmp="eq", value="Lay1"),
        step("q_cmp", q="layers", cmp="lt", value="Lay2"),
        step("q_cmp", q="layers", cmp="ge", value="Lay2"),
        step("q_cmp", q="layers", cmp="lt", value=3),  # str < int: TypeError
        step("q_cmp", q="layers", cmp="eq", value=3),
        step("q_get", q="all", attr="color", **{"as": "colors"}),
        step("q_cmp", q="colors", cmp="lt", value=2),
        step("q_cmp", q="colors", cmp="gt", value=1),
        step("q_cmp", q="colors", cmp="le", value=2),
        step("q_cmp", q="colors", cmp="ge", value=1),
        step("q_cmp", q="colors", cmp="eq", value=1),
        step("q_cmp", q="colors", cmp="ne", value=1),
        step("q_cmp", q="colors", cmp="eq", value={"float": "2.0"}),
        step("q_cmp", q="colors", cmp="lt", value="x"),  # int < str: TypeError
        step("q_cmp", q="centers", cmp="lt", value=[1, 0]),  # vector ordering: TypeError
        step("q_cmp", q="centers", cmp="gt", value=[1, 0]),
        step("q_cmp", q="centers", cmp="le", value=[1, 0]),
        step("q_cmp", q="centers", cmp="ge", value=[1, 0]),
        step("q_get", q="all", attr="lineweight", **{"as": "lw"}),
        step("q_cmp", q="lw", cmp="eq", value=-1),
        step("q_get", q="all", attr="ltscale", **{"as": "lt"}),
        step("q_cmp", q="lt", cmp="eq", value=1),
        step("q_get", q="all", attr="true_color", **{"as": "tc"}),
        step("q_cmp", q="tc", cmp="eq", value=0),
        step("q_get", q="all", attr="invisible", **{"as": "inv"}),
        step("q_cmp", q="inv", cmp="eq", value=0),
        step("q_get", q="all", attr="linetype", **{"as": "ltype"}),
        step("q_cmp", q="ltype", cmp="eq", value="bylayer"),
        step("state"),
    ]
    run([case("query-operators", new("AC1032", "1000"), *steps)], tmp_path)


def test_308_regex_relations_and_match(tmp_path):
    steps = [
        on(MSP, "add_line", a=[0, 0], b=[1, 1], dxfattribs={"layer": "Lay1", "color": 1}, **{"as": "line"}),
        on(MSP, "add_text", a="T", dxfattribs={"layer": "Lay2", "color": 2}, **{"as": "text"}),
        on(MSP, "add_circle", a=[0, 0], b=1, dxfattribs={"layer": "lay_circle"}, **{"as": "circle"}),
        q("all", ML),
        step("q_get", q="all", attr="layer", **{"as": "layers"}),
        step("q_match", q="layers", pattern="Lay\\d"),
        step("q_match", q="layers", pattern="Lay"),
        step("q_match", q="layers", pattern="lay.*"),
        step("q_match", q="layers", pattern="Lay[12]$"),
        step("q_match", q="layers", pattern="^(Lay1|lay_circle)", **{"as": "m"}),
        qs("q_selected", "m"),
        qs("q_ignore_case", "layers", value=True),
        step("q_match", q="layers", pattern="lay\\d"),
        step("q_match", q="layers", pattern="LAY.*"),
        step("q_match", q="layers", pattern="("),
        step("q_get", q="all", attr="color", **{"as": "colors"}),
        step("q_match", q="colors", pattern="1"),
        step("q_match", q="all", pattern=".*"),
        q("rx1", ML, "*[layer ? 'Lay\\d']"),
        q("rx2", ML, "*[layer !? 'Lay\\d']"),
        q("rx3", ML, "*[layer ? 'lay.*']"),
        q("rx4", ML, "LINE[layer ? 'Lay']"),
        q("rx5", ML, "*[layer ? '(']"),
        q("rx6", ML, "*[layer !? '^lay_.*$']"),
        step("state"),
    ]
    run([case("query-match", new("AC1032", "1000"), *steps)], tmp_path)


def test_308_set_operations(tmp_path):
    steps = [
        on(MSP, "add_line", a=[0, 0], b=[1, 1], dxfattribs={"layer": "line", "color": 1}, **{"as": "line"}),
        on(MSP, "add_circle", a=[0, 0], b=1, dxfattribs={"layer": "circle", "color": 2}, **{"as": "circle"}),
        on(MSP, "add_text", a="T", dxfattribs={"layer": "text", "color": 3}, **{"as": "text"}),
        on(PSP, "add_arc", a=[0, 0], b=1, c=0, d=90, dxfattribs={"layer": "arc", "color": 4}, **{"as": "arc"}),
        q("base", ML),
        q("lines", ML, "LINE"),
        q("other", {"layout": PSP}),
        step("q_set_op", q="base", other="other", kind="union", **{"as": "u"}),
        step("q_set_op", q="base", other="base", kind="union"),
        step("q_set_op", q="base", other="lines", kind="difference"),
        step("q_set_op", q="base", other="lines", kind="intersection"),
        step("q_set_op", q="base", other="other", kind="intersection"),
        step("q_set_op", q="lines", other="other", kind="union", **{"as": "lo"}),
        step("q_set_op", q="base", other="lo", kind="symmetric_difference"),
        step("q_get", q="base", attr="layer", **{"as": "layers"}),
        step("q_get", q="base", attr="color", **{"as": "colors"}),
        step("q_cmp", q="layers", cmp="eq", value="line", **{"as": "a"}),
        step("q_cmp", q="colors", cmp="eq", value=2, **{"as": "b"}),
        step("q_set_op", q="a", other="b", kind="union"),
        step("state"),
    ]
    run([case("set-ops", new("AC1032", "1000"), *steps)], tmp_path)


def test_308_set_and_delete_attributes(tmp_path):
    steps = [
        on(MSP, "add_line", a=[0, 0], b=[1, 1], **{"as": "line"}),
        on(MSP, "add_circle", a=[0, 0], b=1, **{"as": "circle"}),
        on(MSP, "add_text", a="T", **{"as": "text"}),
        q("all", ML),
        step("q_setitem", q="all", key="layer", value="MyLayer"),
        step("q_cmp", q="all", cmp="eq", value="x"),
        step("entity", handle="$line"),
        step("q_setitem", q="all", key="text", value="MyText"),
        step("entity", handle="$text"),
        step("q_setitem", q="all", key="start", value="InvalidVertex"),
        step("q_setitem", q="all", key="color", value="red"),
        step("q_setitem", q="all", key="color", value=3),
        step("q_setitem", q="all", key="unknown", value=3),
        step("q_delitem", q="all", key="layer"),
        step("entity", handle="$circle"),
        step("q_delitem", q="all", key="unknown"),
        step("destroy", handle="$circle"),
        step("q_setitem", q="all", key="layer", value="Dead"),
        step("q_delitem", q="all", key="layer"),
        step("state"),
    ]
    run([case("set-del-attribs", new("AC1032", "1000"), *steps)], tmp_path)


def test_308_unbound_entities(tmp_path):
    # EntityQuery over virtual entities (test_308 uses `Text()`, `Line()`)
    steps = [
        step("v_new", name="v"),
        step("v_add_text", vl="v", a="a", **{"as": "t1"}),
        step("v_add_text", vl="v", a="b", **{"as": "t2"}),
        step("v_add_line", vl="v", a=[0, 0], b=[1, 1], **{"as": "l"}),
        step("v_add_arc", vl="v", a=[0, 0], b=1, c=0, d=90, **{"as": "arc"}),
        step("q", src={"vl": "v"}, **{"as": "all"}),
        step("q", src={"vl": "v"}, query="TEXT", **{"as": "texts"}),
        qs("q_remove", "all", query="TEXT"),
        qs("q_len", "all"),
        step("q", src={"vl": "v"}, query="*[style=='Standard']", **{"as": "std"}),
        qs("q_list", "std", sorted=True),
        step("q", src={"vl": "v"}, **{"as": "all2"}),
        step("destroy", handle="$t1"),
        qs("q_len", "all2"),
        qs("q_list", "all2"),
        qs("q_purge", "all2"),
        qs("q_len", "all2"),
        step("q_setitem", q="all2", key="layer", value="MyLayer"),
        step("q_get", q="all2", attr="layer", **{"as": "layers"}),
        step("q_cmp", q="layers", cmp="eq", value="mylayer"),
        step("q_groupby", src={"vl": "v"}, dxfattrib="layer"),
        step("state"),
    ]
    run([case("query-unbound", new("AC1032", "1000"), *steps)], tmp_path)


@pytest.mark.parametrize("version", ["AC1015", "AC1032"])
def test_312_virtual_layout(tmp_path, version):
    steps = [
        step("v_new", name="v"),
        step("v_add_line", vl="v", a=[0, 0], b=[1, 0], **{"as": "line"}),
        step("v_add_circle", vl="v", a=[0, 0], b=2),
        step("v_add_point", vl="v", a=[0, 0], **{"as": "pt"}),
        step("v_len", vl="v"),
        step("entity", handle="$line"),
        step("v_delete", vl="v", handle="$pt"),
        step("v_len", vl="v"),
        step("alive", handle="$pt"),
        step("v_delete", vl="v", handle="$pt"),  # not in the space: ValueError
        step("v_add_point", vl="v", a=[1, 1], **{"as": "pt2"}),
        step("destroy", handle="$pt2"),
        step("v_len", vl="v"),
        step("v_list", vl="v"),
        step("v_purge", vl="v"),
        step("v_len", vl="v"),
        step("v_add_entity", vl="v", handle="$pt2"),  # destroyed: AssertionError
        step("v_add_entity", vl="v", handle="$pt"),
        step("v_len", vl="v"),
        step("v_new_entity", vl="v", type="LINE", dxfattribs={"layer": "X"}, **{"as": "nl"}),
        step("v_new_entity", vl="v", type="NOT_A_TYPE"),
        step("v_add_text", vl="v", a="hello", height={"float": "2.5"}, rotation={"float": "15"}),
        step("v_add_polyline2d", vl="v", a=[[0, 0], [1, 1], [2, 0]], close=True, **{"as": "p2"}),
        step("v_add_blockref", vl="v", a="B", b=[0, 0]),
        step("v_add_trace", vl="v", a=[[0, 0], [1, 0]]),
        step("v_add_line", vl="v", a=[0, 0], b="x"),
        step("v_delete_all", vl="v"),
        step("v_len", vl="v"),
        step("alive", handle="$line"),
        step("v_delete_all", vl="nothing"),
        step("state"),
    ]
    run([case(f"virtual-{version}", new(version, "1000"), *steps)], tmp_path)


def test_312_copy_and_move_all(tmp_path):
    steps = [
        step("v_new", name="v"),
        step("v_add_point", vl="v", a=[0, 0], **{"as": "pt"}),
        step("v_copy_all", vl="v", target=MSP),
        on(MSP, "handles"),
        step("v_len", vl="v"),
        on(MSP, "add_point", a=[9, 9], **{"as": "real"}),
        step("v_add_entity", vl="v", handle="$real"),  # bound entity in a virtual layout
        step("v_len", vl="v"),
        step("v_move_all", vl="v", target=PSP),
        step("v_len", vl="v"),
        on(PSP, "handles"),
        on(PSP, "layout_view"),
        step("entity", handle="$pt"),
        step("db_len"),
        step("state"),
    ]
    run([case("virtual-copy-move", new("AC1032", "1000"), *steps)], tmp_path)


def test_312_compound_entities(tmp_path):
    steps = [
        step("v_new", name="v"),
        step("v_add_polyline3d", vl="v", a=[[0, 0, 0], [1, 0, 0], [1, 1, 0]], **{"as": "poly"}),
        step("v_add_blockref", vl="v", a="B", b=[0, 0], **{"as": "ins"}),
        step("entity", handle="$poly"),
        step("v_copy_all", vl="v", target=MSP),
        step("db_len"),
        on(MSP, "handles"),
        on(MSP, "layout_view"),
        step("v_len", vl="v"),
        step("entity", handle="$poly"),
        step("v_move_all", vl="v", target=PSP),
        step("v_len", vl="v"),
        step("db_len"),
        step("entity", handle="$poly"),
        step("entity", handle="$ins"),
        on(PSP, "handles"),
        step("state"),
    ]
    run([case("virtual-compound", new("AC1032", "1000"), *steps)], tmp_path)
