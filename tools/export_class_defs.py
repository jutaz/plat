# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Exports the CLASS definition tables of the CLASSES section as JSON for the
Rust port.

Usage: python tools/export_class_defs.py [output.json]

Default output: rust/crates/dxf-doc/data/class_defs.json. The parity test
`tests/test_rust_backend/test_classes_parity.py` fails if the checked-in file
drifts from `ezdxf.sections.classes`.
"""
from __future__ import annotations

import json
import sys
from pathlib import Path

from ezdxf.sections import classes

DEFAULT_TARGET = (
    Path(__file__).resolve().parent.parent
    / "rust"
    / "crates"
    / "dxf-doc"
    / "data"
    / "class_defs.json"
)


def export_table() -> dict:
    return {
        "definitions": [
            {
                "name": name,
                "cpp_class_name": cpp,
                "app_name": app,
                "flags": flags,
                "was_a_proxy": proxy,
                "is_an_entity": entity,
            }
            for name, (cpp, app, flags, proxy, entity) in classes.CLASS_DEFINITIONS.items()
        ],
        "required": dict(classes.REQUIRED_CLASSES),
        "required_fallback": classes.REQ_R2004,
    }


def render() -> str:
    return json.dumps(export_table(), indent=1) + "\n"


def main() -> None:
    target = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_TARGET
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(render())


if __name__ == "__main__":
    main()
