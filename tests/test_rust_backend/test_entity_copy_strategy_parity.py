# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `ezdxf.entities.copy` (upstream test_142_copy_strategy.py).

Op-scripts replayed on `ezdxf.new()` (oracle) and `Drawing::new` (Rust,
`dxf-doc` `copy_factory_runner`). Ported: test_basic_copy,
test_ignore_errors_in_linked_entities,
test_raise_copy_not_supported_exception; `line2 is not line` becomes a `same`
step. Extra cases cover every `CopySettings` flag.
"""

from __future__ import annotations

from ._copy_factory_oracle import check, script

LINE = {"op": "add_line", "a": [0, 0], "b": [10, 0], "as": "line"}


def attr(ref, key):
    return {"op": "attr", "ref": ref, "key": key}


def copy(ref="line", as_="clone", **settings):
    return {"op": "copy", "ref": ref, "as": as_, "settings": settings}


def unknown_in_xdict():
    return [
        {"op": "new_xdict", "ref": "line"},
        {"op": "xdict_add_unknown", "ref": "line", "key": "MyKey"},
    ]


def cases():
    return [
        script(
            "basic_copy",
            {**LINE, "dxfattribs": {"layer": "MyLayer"}},
            copy(),
            {"op": "same", "a": "line", "b": "clone"},
            attr("clone", "start"),
            attr("clone", "end"),
            attr("clone", "layer"),
            attr("clone", "handle"),
            attr("clone", "owner"),
            {"op": "is_virtual", "ref": "clone"},
            {"op": "in_db", "ref": "line"},
        ),
        script(
            "ignore_errors_in_linked_entities",
            LINE,
            *unknown_in_xdict(),
            {"op": "copy", "ref": "line", "as": "clone"},
            {"op": "xdict_keys", "ref": "line"},
            {"op": "xdict_keys", "ref": "clone"},
        ),
        script(
            "raise_copy_not_supported",
            LINE,
            *unknown_in_xdict(),
            copy(ignore_copy_errors_in_linked_entities=False),
            {"op": "is_alive", "ref": "clone"},
        ),
        script(
            "xdict_entries_are_copied",
            LINE,
            {"op": "new_xdict", "ref": "line"},
            {"op": "xdict_add", "ref": "line", "key": "MyKey", "kind": "xrecord"},
            copy(),
            {"op": "xdict_keys", "ref": "clone"},
            {"op": "has_extension_dict", "ref": "clone"},
        ),
        script(
            "no_extension_dict_copy",
            LINE,
            {"op": "new_xdict", "ref": "line"},
            copy(copy_extension_dict=False),
            {"op": "has_extension_dict", "ref": "clone"},
            {"op": "has_extension_dict", "ref": "line"},
        ),
        script(
            "keep_handles",
            LINE,
            copy(reset_handles=False),
            attr("clone", "handle"),
            attr("clone", "owner"),
            {"op": "in_db", "ref": "clone"},
        ),
        script(
            "reactors",
            LINE,
            {"op": "set_reactors", "ref": "line", "handles": ["FF", "A"]},
            copy("line", "dropped"),
            {"op": "get_reactors", "ref": "dropped"},
            copy("line", "kept", copy_reactors=True),
            {"op": "get_reactors", "ref": "kept"},
        ),
        script(
            "xdata",
            LINE,
            {"op": "set_xdata", "ref": "line", "appid": "MYAPP", "tags": [[1000, "text"], [1040, 1.5]]},
            copy("line", "kept"),
            {"op": "get_xdata", "ref": "kept", "appid": "MYAPP"},
            copy("line", "dropped", copy_xdata=False),
            {"op": "has_xdata", "ref": "dropped", "appid": "MYAPP"},
            {"op": "set_xdata", "ref": "kept", "appid": "MYAPP", "tags": [[1000, "changed"]]},
            {"op": "get_xdata", "ref": "line", "appid": "MYAPP"},
        ),
        script(
            "appdata",
            LINE,
            {"op": "set_app_data", "ref": "line", "appid": "MYAPP", "tags": [[330, "ABC"]]},
            copy("line", "kept"),
            {"op": "get_app_data", "ref": "kept", "appid": "MYAPP"},
            copy("line", "dropped", copy_appdata=False),
            {"op": "has_app_data", "ref": "dropped", "appid": "MYAPP"},
        ),
        script(
            "source_of_copy",
            LINE,
            copy("line", "with_source"),
            {"op": "is_copy", "ref": "with_source"},
            {"op": "source_is", "ref": "with_source", "other": "line"},
            copy("line", "without", set_source_of_copy=False),
            {"op": "is_copy", "ref": "without"},
            {"op": "is_copy", "ref": "line"},
            {"op": "destroy", "ref": "line"},
            {"op": "is_copy", "ref": "with_source"},
        ),
        script(
            "copy_of_copy_and_virtual",
            {"op": "new", "type": "POINT", "as": "virtual"},
            copy("virtual", "c1"),
            copy("c1", "c2"),
            {"op": "dxftype", "ref": "c2"},
            attr("c2", "handle"),
            {"op": "is_virtual", "ref": "c2"},
        ),
        script(
            "copy_destroyed",
            LINE,
            {"op": "destroy", "ref": "line"},
            copy(),
        ),
        script(
            "copy_modification_isolated",
            LINE,
            copy(),
            {"op": "set", "ref": "clone", "key": "layer", "value": "Other"},
            attr("line", "layer"),
            attr("clone", "layer"),
        ),
        {"id": "settings_default", "fn": "settings", "args": [{}]},
        {"id": "settings_each_flag", "fn": "settings", "args": [{"copy_reactors": True, "copy_xdata": False}]},
        {"id": "settings_unknown_keyword", "fn": "settings", "args": [{"bogus": True}]},
    ]


def test_142_copy_strategy(tmp_path):
    check(cases(), tmp_path)
