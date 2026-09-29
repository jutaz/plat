# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Exports HEADER_VAR_MAP as JSON for the Rust port.

Usage: python tools/export_header_vars.py [output.json]

Default output: rust/crates/dxf-doc/data/header_vars.json. The parity test
`tests/test_rust_backend/test_header_parity.py` fails if the checked-in file
drifts from `ezdxf.sections.headervars`.
"""
from __future__ import annotations

import json
import sys
from pathlib import Path

from ezdxf.lldxf import hdrvars
from ezdxf.sections.headervars import HEADER_VAR_MAP

DEFAULT_TARGET = (
    Path(__file__).resolve().parent.parent
    / "rust"
    / "crates"
    / "dxf-doc"
    / "data"
    / "header_vars.json"
)


def factory_kind(name: str, vardef: hdrvars.HeaderVarDef) -> str:
    factory = vardef.factory
    if factory is hdrvars.Point2D:
        return "point2d"
    if factory is hdrvars.Point3D:
        return "point3d"
    assert factory.func is hdrvars.SingleValue and not factory.args, name
    assert factory.keywords == {"code": vardef.code}, name
    assert vardef.code != 10, name
    return "single"


def export_table() -> list[dict]:
    table = []
    for name, vardef in HEADER_VAR_MAP.items():
        assert name == vardef.name
        default = vardef.default
        if isinstance(default, tuple):
            default = list(default)
        table.append(
            {
                "name": name,
                "code": vardef.code,
                "kind": factory_kind(name, vardef),
                "mindxf": vardef.mindxf,
                "maxdxf": vardef.maxdxf,
                "priority": vardef.priority,
                "default": default,
            }
        )
    return table


def render() -> str:
    return json.dumps(export_table(), indent=1) + "\n"


def main() -> None:
    target = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_TARGET
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(render())


if __name__ == "__main__":
    main()
