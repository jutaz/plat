# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `Spline.audit` (upstream test_246_spline_audit.py) and
`get_font_name` (test_254_get_font_name.py) through the Rust `Auditor`.

Op-scripts are replayed on a fresh `ezdxf.new()` (oracle) and by the Rust
`audit_runner`; after every step fixes, errors and the spline state are
compared. The pure helpers `required_fit_points`, `required_control_points`
and `uniform_knot_vector` of the upstream test only feed the case generator
here (the math parity tests cover them in Rust).
"""

from __future__ import annotations

import pytest

import ezdxf
from ezdxf.audit import Auditor
from ezdxf.entities import DXFEntity, factory, get_font_name
from ezdxf.math import required_control_points, required_fit_points, uniform_knot_vector

from ._bridge import run_rust_runner


def new_spline(as_="s"):
    return [
        {"op": "new_entity", "as": as_, "type": "SPLINE"},
        {"op": "add_entity", "as": as_, "ref": as_, "layout": "msp"},
    ]


def fit_points(n):
    return [[x, 0, 0] for x in range(n)]


def data(fit=(), control=(), knots=(), weights=(), ref="s"):
    return {
        "op": "spline_data", "ref": ref,
        "fit_points": list(fit),
        "control_points": [[x, 0, 0] for x in control],
        "knots": list(knots),
        "weights": list(weights),
    }


def degree(value):
    return {"op": "bypass", "ref": "s", "key": "degree", "value": value}


AUDIT = {"op": "audit_entity", "ref": "s"}
TRASH = {"op": "empty_trashcan"}
COUNTS = {"op": "spline_counts", "ref": "s"}

CASES: dict[str, list] = {
    "no_points": [*new_spline(), AUDIT, COUNTS, TRASH],
    "degree_zero": [*new_spline(), degree(0), AUDIT, TRASH],
    "degree_negative": [*new_spline(), degree(-2), data(fit=fit_points(5)), AUDIT, TRASH],
    "fit_knots": [*new_spline(), data(fit=fit_points(4), knots=[1, 2, 3, 4]), AUDIT, COUNTS, TRASH],
    "fit_weights": [*new_spline(), data(fit=fit_points(4), weights=[1, 2, 2, 1]), AUDIT, COUNTS, TRASH],
    "fit_knots_weights": [
        *new_spline(), data(fit=fit_points(4), knots=[1, 2, 3, 4], weights=[1, 2, 2, 1]), AUDIT, COUNTS, TRASH,
    ],
    "control_over_fit": [
        *new_spline(),
        data(fit=fit_points(1), control=range(4), knots=uniform_knot_vector(4, 4)),
        AUDIT, COUNTS, TRASH,
    ],
}
for _deg in [1, 2, 3, 4, 5, 6]:
    order = _deg + 1
    required = required_fit_points(order, tangents=True)
    for n in (required - 1, required, required + 1):
        CASES[f"fit_count_d{_deg}_n{n}"] = [
            *new_spline(), degree(_deg), data(fit=fit_points(n)), AUDIT, COUNTS, TRASH,
        ]
    required = required_control_points(order)
    knots = uniform_knot_vector(required, order)
    for n in (required - 1, required):
        CASES[f"ctrl_count_d{_deg}_n{n}"] = [
            *new_spline(), degree(_deg), data(control=range(n)), AUDIT, COUNTS, TRASH,
        ]
    CASES[f"knot_count_d{_deg}"] = [
        *new_spline(), degree(_deg), data(control=range(required), knots=[1, 2, 3]), AUDIT, COUNTS, TRASH,
    ]
    CASES[f"knot_count_ok_d{_deg}"] = [
        *new_spline(), degree(_deg), data(control=range(required), knots=knots), AUDIT, COUNTS, TRASH,
    ]
    CASES[f"weight_count_d{_deg}"] = [
        *new_spline(), degree(_deg),
        data(control=range(required), knots=knots, weights=list(range(required - 1))),
        AUDIT, COUNTS, TRASH,
    ]
    CASES[f"weight_count_ok_d{_deg}"] = [
        *new_spline(), degree(_deg),
        data(control=range(required), knots=knots, weights=list(range(required))),
        AUDIT, COUNTS, TRASH,
    ]

FONT_CASES: dict[str, list] = {
    "nodoc": [{"op": "font_name", "nodoc": True}],
    "text": [
        {"op": "new_style", "name": "ARIAL", "font": "arial.ttf"},
        {"op": "add_text", "as": "t", "layout": "msp", "a": "abc", "dxfattribs": {"style": "ARIAL"}},
        {"op": "font_name", "ref": "t"},
    ],
    "text_default_style": [
        {"op": "add_text", "as": "t", "layout": "msp", "a": "abc"},
        {"op": "font_name", "ref": "t"},
    ],
    "undefined_style": [
        {"op": "add_text", "as": "t", "layout": "msp", "a": "abc", "dxfattribs": {"style": "UNDEFINED"}},
        {"op": "font_name", "ref": "t"},
    ],
    "mtext": [
        {"op": "new_style", "name": "ARIAL", "font": "arial.ttf"},
        {"op": "new_mtext_styled", "as": "m", "layout": "msp", "text": "abc", "style": "ARIAL"},
        {"op": "font_name", "ref": "m"},
    ],
    "no_style_support": [
        {"op": "add_line", "as": "l", "layout": "msp", "a": [0, 0], "b": [1, 0]},
        {"op": "font_name", "ref": "l"},
    ],
}


class Oracle:
    def __init__(self):
        self.doc = ezdxf.new()
        self.auditor = Auditor(self.doc)
        self.names = {}

    def step(self, s):
        op, doc = s["op"], self.doc
        if op == "new_entity":
            self.names[s["as"]] = factory.new(s["type"], doc=doc)
        elif op == "add_entity":
            doc.modelspace().add_entity(self.names[s["ref"]])
        elif op == "bypass":
            self.names[s["ref"]].dxf.__dict__[s["key"]] = s["value"]
        elif op == "spline_data":
            e = self.names[s["ref"]]
            e.fit_points = s["fit_points"]
            e.control_points = s["control_points"]
            e.knots = s["knots"]
            e.weights = s["weights"]
        elif op == "spline_counts":
            e = self.names[s["ref"]]
            return [len(e.fit_points), len(e.control_points), len(e.knots), len(e.weights)]
        elif op == "audit_entity":
            self.names[s["ref"]].audit(self.auditor)
        elif op == "empty_trashcan":
            self.auditor.empty_trashcan()
        elif op == "new_style":
            doc.styles.add(s["name"], font=s["font"])
        elif op == "add_text":
            self.names[s["as"]] = doc.modelspace().add_text(s["a"], dxfattribs=s.get("dxfattribs"))
        elif op == "add_line":
            self.names[s["as"]] = doc.modelspace().add_line(s["a"], s["b"])
        elif op == "new_mtext_styled":
            self.names[s["as"]] = doc.modelspace().add_mtext(s["text"], dxfattribs={"style": s["style"]})
        elif op == "font_name":
            entity = DXFEntity() if s.get("nodoc") else self.names[s["ref"]]
            return get_font_name(entity)
        else:
            raise AssertionError(op)
        return None


def expected(steps):
    oracle = Oracle()
    out = []
    for s in steps:
        result = oracle.step(s)
        out.append({
            "result": {"ok": result},
            "fixes": [[e.code, e.message] for e in oracle.auditor.fixes],
            "errors": [[e.code, e.message] for e in oracle.auditor.errors],
        })
    return out


@pytest.fixture(autouse=True)
def fixed_meta(monkeypatch):
    monkeypatch.setattr(ezdxf.options, "write_fixed_meta_data_for_testing", True)


def test_spline_audit_and_font_name_match(tmp_path):
    scripts = {**CASES, **{f"font_{k}": v for k, v in FONT_CASES.items()}}
    cases = [{"id": k, "version": "R2000", "steps": v} for k, v in scripts.items()]
    results = run_rust_runner(cases, tmp_path, "dxf-doc", "audit_runner")
    for key, steps in scripts.items():
        assert "ok" in results[key], (key, results[key])
        want, got = expected(steps), results[key]["ok"]
        assert len(want) == len(got), key
        for w, g in zip(want, got):
            assert g["result"] == w["result"], (key, w, g)
            assert g["fixes"] == w["fixes"], (key, w, g)
            assert g["errors"] == w["errors"], (key, w, g)


def test_font_names_upstream_values(tmp_path):
    cases = [{"id": k, "version": "R2000", "steps": v} for k, v in FONT_CASES.items()]
    results = run_rust_runner(cases, tmp_path, "dxf-doc", "audit_runner")
    assert results["nodoc"]["ok"][0]["result"] == {"ok": "txt"}
    assert results["text"]["ok"][2]["result"] == {"ok": "arial.ttf"}
    assert results["undefined_style"]["ok"][1]["result"] == {"ok": "txt"}
    assert results["mtext"]["ok"][2]["result"] == {"ok": "arial.ttf"}
