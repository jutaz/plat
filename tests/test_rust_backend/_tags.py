# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Shared oracle helpers: freeze/thaw tag structures to JSON-safe shapes."""

from __future__ import annotations

from io import StringIO

from ezdxf.lldxf import types
from ezdxf.lldxf.tagwriter import TagWriter


def freeze_tag(tag) -> list:
    """One tag -> [kind, code, value] triple."""
    if isinstance(tag, types.DXFBinaryTag):
        return ["binary", tag.code, tag.tostring()]
    if isinstance(tag, types.DXFVertex):
        return ["vertex", tag.code, list(tag.value)]
    return ["tag", tag.code, tag.value]


def freeze_tags(tags) -> list:
    return [freeze_tag(tag) for tag in tags]


def thaw(triple) -> object:
    """[kind, code, value] triple -> tag object."""
    kind, code, value = triple
    if kind == "vertex":
        return types.DXFVertex(code, value)
    if kind == "binary":
        return types.DXFBinaryTag.from_string(code, value)
    return types.DXFTag(code, value)


def thaw_all(items: list) -> list:
    return [thaw(triple) for triple in items]


def freeze_struct(xtags) -> dict:
    """ExtendedTags -> JSON-safe structure."""
    return {
        "subclasses": [freeze_tags(s) for s in xtags.subclasses],
        "appdata": [freeze_tags(a) for a in xtags.appdata],
        "xdata": [freeze_tags(x) for x in xtags.xdata],
        "embedded": (
            None
            if xtags.embedded_objects is None
            else [freeze_tags(e) for e in xtags.embedded_objects]
        ),
    }


def write_all(tags: list) -> str:
    stream = StringIO()
    TagWriter(stream).write_tags(tags)
    result = stream.getvalue()
    stream.close()
    return result
