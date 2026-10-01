# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: addons/acadctb.py (806) against Rust `dxf-addons2`.

Op-scripts drive one table (CTB/STB) + one free PlotStyle; every op
returns a JSON value (style/table dumps, strings, `{"error": Name}`).
Files cross as hex of the bytes; the Rust writer emits stored-block zlib
(valid but not byte-identical to CPython), so written files are
compared by header + decompressed body and re-read by Python.
"""

from __future__ import annotations

import io
import zlib
from pathlib import Path

import pytest

from ezdxf.addons import acadctb as A

from ._bridge import assert_parity, run_rust_runner

PKG, BIN = "dxf-addons2", "addons2_runner"
HERE = Path(__file__).resolve().parent.parent / "test_08_addons"
CTB = (HERE / "ctbtest.ctb").read_bytes()
STB = (HERE / "stbtest.stb").read_bytes()

CASES: list[dict] = []


def script(*ops):
    CASES.append({"id": f"ctb:{len(CASES)}", "fn": "ctb", "args": [list(ops)]})


def dump_style(s):
    try:
        color = list(s.color) if s.color is not None else None
    except AttributeError:
        color = None
    return {
        "parent": s.parent is not None,
        "index": s.index,
        "name": s.name,
        "localized_name": s.localized_name,
        "description": s.description,
        "_color": s._color,
        "_mode_color": getattr(s, "_mode_color", None),
        "_color_type": s._color_type,
        "color": color,
        "color_type": s.color_type,
        "color_policy": s._color_policy,
        "dithering": s.dithering,
        "grayscale": s.grayscale,
        "named_color": s.named_color,
        "has_object_color": s.has_object_color(),
        "aci": s.aci,
        "physical_pen_number": s.physical_pen_number,
        "virtual_pen_number": s.virtual_pen_number,
        "screen": s.screen,
        "linepattern_size": s.linepattern_size,
        "linetype": s.linetype,
        "adaptive_linetype": s.adaptive_linetype,
        "lineweight": s.lineweight,
        "end_style": s.end_style,
        "join_style": s.join_style,
        "fill_style": s.fill_style,
    }


def dump_table(t):
    if isinstance(t, A.NamedPlotStyles):
        styles = [[k, dump_style(v)] for k, v in t.items()]
    else:
        styles = [dump_style(s) for s in t]
    return {
        "description": t.description,
        "scale_factor": t.scale_factor,
        "apply_factor": t.apply_factor,
        "units": t.custom_lineweight_display_units,
        "lineweights": list(t.lineweights),
        "styles": styles,
    }


def pyfile(t):
    b = io.BytesIO()
    t.write(b)
    return b.getvalue()


def pyfile_std(t):
    """Python writer output re-headed with 4-byte `<LLL` (what AutoCAD files
    have). On LP64 `struct.pack("LLL")` writes 24 bytes, so `write` output
    is NOT readable by `_decompress` (reads at offset 60): upstream quirk."""
    import struct

    raw = pyfile(t)
    _a, n, c = struct.unpack("<QQQ", raw[48:72])
    comp = raw[72:]
    return raw[:48] + struct.pack("<LLL", zlib.adler32(comp), n, c) + comp


def run_ops(ops):
    table = None
    free = None
    out = []
    for op in ops:
        name = op[0]
        try:
            out.append(do_op(name, op, locals_ := {"table": table, "free": free}))
            table, free = locals_["table"], locals_["free"]
        except Exception as e:  # noqa: BLE001 - oracle error names
            table, free = locals_["table"], locals_["free"]
            out.append({"error": type(e).__name__})
    return out


def do_op(name, op, st):
    table = st["table"]
    if name == "new_table":
        st["table"] = A.NamedPlotStyles(op[2]) if op[1] == "stb" else A.ColorDependentPlotStyles(op[2])
        return None
    if name == "load":
        data = bytes.fromhex(op[1])
        fname = op[2]
        # file IO replaced by in-memory bytes: same dispatch as `load`
        if fname.lower().endswith(".ctb"):
            st["table"] = A._read_ctb(io.BytesIO(data))
        elif fname.lower().endswith(".stb"):
            st["table"] = A._read_stb(io.BytesIO(data))
        else:
            raise ValueError(fname)
        return dump_table(st["table"])
    if name == "free":
        st["free"] = A.PlotStyle(op[1], op[2])
        return None
    if name == "on":
        key, sub = op[1], op[2]
        s = st["free"] if key == "free" else table[key]
        res = None
        if sub == "dump":
            pass
        elif sub == "set_color":
            s.color = tuple(op[3])
        elif sub == "set_object_color":
            s.set_object_color()
        elif sub in ("dithering", "grayscale", "named_color"):
            setattr(s, sub, op[3])
        elif sub == "color_type":
            s.color_type = op[3]
        elif sub == "set_lineweight":
            s.set_lineweight(op[3])
        elif sub == "get_lineweight":
            res = s.get_lineweight()
        elif sub == "write":
            fp = io.StringIO()
            s.write(fp)
            res = fp.getvalue()
        else:
            raise AssertionError(sub)
        return res if res is not None else dump_style(s)
    if name == "new_style":
        loc = op[3] if len(op) > 3 else None
        if isinstance(table, A.NamedPlotStyles):
            return dump_style(table.new_style(op[1], dict(op[2]), loc))
        return dump_style(table.new_style(op[1], dict(op[2])))
    if name == "get_style":
        return dump_style(table[op[1]])
    if name == "table_lineweight":
        return table.get_lineweight(op[1])
    if name == "get_lineweight_index":
        return table.get_lineweight_index(op[1])
    if name == "set_table_lineweight":
        return table.set_table_lineweight(op[1], op[2])
    if name == "get_table_lineweight":
        return table.get_table_lineweight(op[1])
    if name in ("write_header", "write_aci_table", "write_lineweights", "write_content"):
        fp = io.StringIO()
        getattr(table, name if name == "write_content" else "_" + name)(fp)
        return fp.getvalue()
    if name == "write_roundtrip":
        raw = pyfile(table)
        body = A._decompress(io.BytesIO(raw)).decode()
        return [raw[:48].hex(), body, len(raw) > 60]
    if name == "keys":
        return list(table.keys())
    if name == "del":
        del table[op[1]]
        return None
    if name == "parse":
        table.parse(op[1])
        return None
    if name == "dump":
        return dump_table(table)
    if name == "parser":
        return A.PlotStyleFileParser(op[1]).data
    if name == "color_name":
        return A.color_name(op[1])
    if name == "get_bool":
        return A.get_bool(op[1])
    if name == "int2color":
        return list(A.int2color(op[1]))
    if name == "color2int":
        return A.color2int(*op[1:5])
    if name == "mode_color2int":
        return A.mode_color2int(*op[1:5])
    raise AssertionError(name)


FULL = dict(
    description="memo", color_policy=3, physical_pen_number=7, virtual_pen_number=8,
    screen=99, linepattern_size=0.7, linetype=17, adaptive_linetype=False,
    lineweight=19, end_style=1, join_style=2, fill_style=3,
)

# --- TestPlotStyle
script(["free", 0, FULL], ["on", "free", "dump"], ["on", "free", "write"])
script(["free", 0, {}], ["on", "free", "write"], ["on", "free", "set_color", [123, 23, 77]],
       ["on", "free", "write"], ["on", "free", "set_object_color"], ["on", "free", "dump"])
script(["free", 0, {}], ["on", "free", "dithering", False], ["on", "free", "grayscale", True],
       ["on", "free", "named_color", True], ["on", "free", "dithering", True],
       ["on", "free", "grayscale", False], ["on", "free", "named_color", False])
script(["free", 3, {"color": -1006632961}], ["on", "free", "dump"])
script(["free", 3, {"color": 5}], ["on", "free", "dump"], ["on", "free", "write"])
script(["free", 3, {"color": 5, "mode_color": 77}], ["on", "free", "dump"], ["on", "free", "write"])
script(["free", "7", {"name": 12, "screen": "55", "linepattern_size": "1.25", "adaptive_linetype": "false"}],
       ["on", "free", "dump"])
script(["free", 0, {"adaptive_linetype": "falsch"}])
script(["free", 0, {"screen": "abc"}])
script(["free", 0, {"linepattern_size": 1e-7}], ["on", "free", "write"])
script(["free", 0, {"linepattern_size": 1e22}], ["on", "free", "write"])
script(["free", 0, {}], ["on", "free", "set_lineweight", 0.5], ["on", "free", "get_lineweight"])
# --- CTB table
script(["new_table", "ctb", "TestCase"], ["new_style", 3, {"description": "TestCase"}], ["get_style", 3])
script(["new_table", "ctb", "TestCase"], ["new_style", 4, {}], ["on", 4, "set_color", [123, 17, 99]],
       ["get_style", 4])
script(["new_table", "ctb", "T"], ["new_style", 5, {}], ["on", 5, "set_lineweight", 0.7],
       ["table_lineweight", 5], ["on", 5, "set_lineweight", 0.0], ["table_lineweight", 5],
       ["on", 5, "get_lineweight"])
script(["new_table", "ctb", ""], ["get_style", 0])
script(["new_table", "ctb", ""], ["get_style", 256])
script(["new_table", "ctb", ""], ["new_style", 300, {}])
script(["new_table", "ctb", ""], ["get_style", 1], ["get_style", 255], ["get_style", 255])
script(["new_table", "ctb", ""], ["get_lineweight_index", 0.5], ["get_lineweight_index", 0.51],
       ["get_lineweight_index", 0.51], ["get_lineweight_index", 0.7], ["get_table_lineweight", 13])
script(["new_table", "ctb", ""], ["set_table_lineweight", 7, 1.7], ["get_table_lineweight", 7],
       ["set_table_lineweight", 34, 7.77], ["get_table_lineweight", 27], ["set_table_lineweight", -1, 3.3],
       ["get_table_lineweight", -1], ["get_table_lineweight", 99], ["set_table_lineweight", -99, 1.0])
script(["new_table", "ctb", ""], ["write_header"], ["write_aci_table"], ["write_lineweights"], ["write_content"])
script(["new_table", "ctb", "desc"], ["new_style", 2, FULL], ["new_style", 9, {"color": 77}],
       ["on", 9, "set_color", [1, 2, 3]], ["write_content"], ["write_roundtrip"])
script(["new_table", "ctb", ""], ["on", 1, "set_lineweight", 12.345], ["on", 2, "set_lineweight", 0.3],
       ["write_lineweights"], ["dump"])
# --- STB table
script(["new_table", "stb", "TestCase"], ["new_style", "ezdxf", {"description": "TestCase"}],
       ["get_style", "ezdxf"])
script(["new_table", "stb", ""], ["new_style", "mozman2", {}], ["on", "mozman2", "set_color", [123, 17, 99]],
       ["get_style", "mozman2"])
script(["new_table", "stb", ""], ["new_style", "m5", {}], ["on", "m5", "set_lineweight", 0.7],
       ["table_lineweight", "m5"], ["on", "m5", "set_lineweight", 0.0], ["table_lineweight", "m5"])
script(["new_table", "stb", ""], ["new_style", "b", {}, "Local B"], ["new_style", "a", FULL],
       ["new_style", "Normal2", {}], ["keys"], ["write_header"], ["write_content"], ["keys"], ["dump"])
script(["new_table", "stb", ""], ["new_style", "Normal", {"screen": 5}], ["keys"], ["dump"])
script(["new_table", "stb", ""], ["get_style", "Normal"], ["on", "Normal", "set_lineweight", 0.5],
       ["del", "Normal"], ["del", "nope"], ["new_style", "x", {}], ["del", "x"], ["keys"])
script(["new_table", "stb", ""], ["get_style", "missing"])
script(["new_table", "stb", ""], ["write_roundtrip"])
script(["new_table", "stb", "TestSTB"], ["new_style", "q", {"color": 99}], ["write_roundtrip"])
# --- files
script(["load", CTB.hex(), "ctbtest.ctb"], ["get_style", 1], ["get_style", 3], ["dump"])
script(["load", STB.hex(), "stbtest.stb"], ["get_style", "Normal"], ["get_style", "Style_1"],
       ["get_style", "mozman"], ["keys"], ["dump"])
script(["load", CTB.hex(), "x.CTB"], ["load", STB.hex(), "x.STB"])
script(["load", CTB.hex(), "x.txt"])
script(["load", CTB.hex(), "x.stb"])
script(["load", STB.hex(), "x.ctb"])
script(["load", "", "x.ctb"])
script(["load", CTB[:80].hex(), "x.ctb"])
script(["load", (CTB[:60] + b"\x00\x01\x02\x03").hex(), "x.ctb"])
script(["load", (CTB[:-3]).hex(), "x.ctb"])
script(["load", (CTB[:70] + bytes([CTB[70] ^ 0xFF]) + CTB[71:]).hex(), "x.ctb"])


def _py_written(named, fill):
    t = A.NamedPlotStyles("py") if named else A.ColorDependentPlotStyles("py")
    fill(t)
    return pyfile_std(t)


for named, fn, fill in [
    (False, "a.ctb", lambda t: (t.new_style(2, FULL), t[2].set_lineweight(0.33))),
    (True, "a.stb", lambda t: (t.new_style("zz", FULL), t.new_style("aa", {"color": 5}))),
    (False, "b.ctb", lambda t: None),
]:
    script(["load", _py_written(named, fill).hex(), fn], ["dump"])
# python-written: same bytes also valid for the stricter "wrong kind" parse
script(["load", _py_written(False, lambda t: None).hex(), "a.stb"])
# --- parser / parse
UNK = r"""custom_lineweight_table{
 0=0.0076200000000 (+7.Z+"8V?S_LC )
 1=0.0254
 6=0.17780000000   (  44F=@";"QC\\SM0)
 7=0.2
 10=0.35560000000 (44F=@";"UC_SN )
 11=0.4
}
"""
script(["parser", UNK])
script(["parser", ""], ["parser", "a=1\n\n\nb=2"], ["parser", "a=1\na=2"], ["parser", "x{\n y=\"s\n}\n"])
script(["parser", "x{\n y=1\n"], ["parser", "novalue"], ["parser", "a=b=c\n"], ["parser", "  a  =  1  \n"],
       ["parser", "a{\n b{\n c=1\n }\n d=2\n}\n"], ["parser", "a=(x)\n"], ["parser", "a=1 (x)\n"],
       ["parser", "\n\na=1\n"], ["parser", "a=1\r\nb=2\r\n"])
script(["new_table", "ctb", ""], ["parse", UNK], ["dump"])
script(["new_table", "ctb", ""], ["parse", "description=\"hello\nscale_factor=2.5\napply_factor=true\n"
                                   "custom_lineweight_display_units=1\n"], ["dump"])
script(["new_table", "ctb", ""], ["parse", ""], ["dump"])
script(["new_table", "ctb", ""], ["parse", "scale_factor=abc\n"])
script(["new_table", "ctb", ""], ["parse", "apply_factor=maybe\n"])
script(["new_table", "ctb", ""], ["parse", "custom_lineweight_table{\n 5=1.0\n}\n"])
script(["new_table", "ctb", ""], ["parse", "custom_lineweight_table{\n 0=1.0\n 1=2.0\n 1=3.0\n}\n"], ["dump"])
script(["new_table", "ctb", ""], ["parse", "custom_lineweight_table{\n -1=1.0\n 0=2.0\n}\n"], ["dump"])
script(["new_table", "ctb", ""], ["parse", "plot_style{\n 3{\n  name=\"nm\n  screen=40\n }\n}\n"], ["get_style", 4])
script(["new_table", "stb", ""], ["parse", "plot_style{\n 3{\n  name=\"nm\n  screen=40\n  color=99\n }\n}\n"],
       ["keys"], ["dump"])
script(["new_table", "ctb", ""], ["parse", "plot_style{\n 300{\n  name=\"nm\n }\n}\n"])
script(["new_table", "ctb", ""], ["parse", "plot_style=5\n"])
# --- functions
script(["color_name", 0], ["color_name", 254], ["get_bool", "true"], ["get_bool", "FALSE"], ["get_bool", "falsch"])
script(["int2color", 0], ["int2color", -1], ["int2color", 0xC2EB8714], ["int2color", -1006632961],
       ["color2int", 235, 135, 20, 0xC2], ["color2int", 0, 0, 0, 0], ["color2int", 255, 255, 255, 0xC3],
       ["mode_color2int", 235, 135, 20, 0xC2], ["mode_color2int", 0, 0, 0, 0xC3])


def expected(case):
    return run_ops(case["args"][0])


def test_acadctb_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)


def test_rust_written_file_matches_python_layout(tmp_path):
    import struct

    variants = [("ctb", []), ("stb", []), ("ctb", [["new_style", 2, FULL]]), ("stb", [["new_style", "k", FULL]])]
    cases = [
        {"id": f"w{i}", "fn": "ctb", "args": [[["new_table", kind, "rust"], *extra, ["write_hex"]]]}
        for i, (kind, extra) in enumerate(variants)
    ]
    got = run_rust_runner(cases, tmp_path, PKG, BIN)
    for i, (kind, extra) in enumerate(variants):
        raw = bytes.fromhex(got[f"w{i}"][-1])
        t = A.NamedPlotStyles("rust") if kind == "stb" else A.ColorDependentPlotStyles("rust")
        for e in extra:
            do_op(e[0], e, {"table": t, "free": None})
        want = pyfile(t)
        assert raw[:48] == want[:48]
        adler, n, clen = struct.unpack("<QQQ", raw[48:72])
        wadler, wn, _ = struct.unpack("<QQQ", want[48:72])
        assert n == wn
        assert clen == len(raw) - 72 and adler == zlib.adler32(raw[72:])
        assert zlib.decompress(raw[72:]) == zlib.decompress(want[72:])
