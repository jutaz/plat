# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.addons.hpgl2 against Rust (mirrors test_821_hpgl2).

Covers tokenizer (`hpgl2_commands`, `pe_encode/pe_decode`), `Page` (op-scripts),
`Plotter`/`Interpreter` end-to-end on byte streams (recorded polylines and paths,
pen/page/property state, errors, unimplemented commands), `arc_angles`,
`sweeping_angle`, `placement_matrix`. Bytes cross as hex. Paths cross as
{start, commands}. Not covered: Recorder/Player (need NumpyPath2d replay, no
upstream test), viewer, api.to_dxf/to_svg (Drawing/pymupdf).
Python is the oracle, exceptions by type name.
"""

from __future__ import annotations

from ezdxf.addons.hpgl2 import interpreter as _ip
from ezdxf.addons.hpgl2 import plotter as _pl
from ezdxf.addons.hpgl2 import tokenizer as _tk


class api:  # `hpgl2.api` pulls in PyMuPDF/PIL; same objects, imported directly
    hpgl2_commands = staticmethod(_tk.hpgl2_commands)
    Plotter = _pl.Plotter
    Interpreter = _ip.Interpreter

from ezdxf.addons.hpgl2.backend import Backend, placement_matrix
from ezdxf.addons.hpgl2.page import Page
from ezdxf.addons.hpgl2.plotter import arc_angles, sweeping_angle
from ezdxf.addons.hpgl2.tokenizer import fractional_bits, pe_decode, pe_encode
from ezdxf.math import BoundingBox2d

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def hp(s: bytes) -> bytes:
    return b"\x1b%1B" + s


def cmds(s: bytes) -> None:
    case("hpgl_commands", s.hex())


def plot(s: bytes, enter: bool = True) -> None:
    case("hpgl_plot", (hp(s) if enter else s).hex())


# --- tokenizer (TestTokenizer, test_parse_*, test_skip_all_pcl5) ---
cmds(b"\x1b%-1BBP;IN;DF;LA1,4,2,6;FT1;PS38812,33987;IP0,0,38812,33987;PU;PA0,0;PUSP0PG;")
cmds(b"\x1b%0Axxxxx\x1b%1Ayyyy\x1b%-1BBPIN\x1b%-1Aescape***\x1b%1BDF")
for e in (b"\x1b%-1B", b"\x1b%0B", b"\x1b%1B", b"\x1b%2B", b"\x1b%3B", b"\x1b%4B", b"\x1b%-4B"):
    cmds(e + b"BP;")
for s in (b"IN;PU;PD;", b"IN;PU;PD", b"INPUPD", b"IN PU PD", b" INPU PD"):
    cmds(hp(s))
for s in (b"PETEST", b"PUPETEST;PD", b"PUPUPETEST;PD"):
    cmds(hp(s))
cmds(hp(b"PA;PA2000,8000"))
cmds(hp(b"PUSP0PG"))
cmds(hp(b"PExxxxx\r\nxxxxx;"))
cmds(b"ANYTEXT;IN;BP;")
cmds(hp(b"LB MY label PA381,0SI0.125,0.25DI0,1;"))
cmds(hp(b"LBMY label PA381,0SI0.125,0.25DI0,1;"))
for s in (
    b"DT\x04LB Tue Dec 18 16:20:05 2001 \x04PA381,0SI0.125,0.25DI0,1;",
    b"DT\x04,0LB Tue Dec 18 16:20:05 2001 \x04PA381,0SI0.125,0.25DI0,1;",
    b"DT\x04,1;LB Tue Dec 18 16:20:05 2001 \x04PA381,0SI0.125,0.25DI0,1;",
    b"DT\x04LB MY label\x04DTLB My other label ",
    b"DT\x04LB MY label\x04DT;LB My other label ",
    b'LB"text; with; quotes"PA1,1;',
    b'PA"x;y',
    b"P",
    b"PU",
    b"PUP",
    b"",
    b"\x1b%1B",
    b"PU;\x1b%0Bxx;PD;",
    b"\xc3\xa4\xc3\xa4;",
    b"PU\xff;",
):
    cmds(hp(s))
for s in (b"BPIN;PU", b"BP;IN;PU1,2", b"INPS;PU", b"IN;PS;PD", b"INDF;", b"IN;DF", b"BP", b"%1BBP;", b"zz%1B\x1b%1BIN;"):
    cmds(s)

# --- PE encode/decode, fractional bits ---
for v in (0, 1, -1, 63, 64, -64, 1000, -1000, 123456, 0.5, 2.5, 3.5, -0.5, 1e6):
    for fb in (0, 1, 3, 10):
        for base in (64, 32):
            case("hpgl_pe_encode", v, fb, base)
for dp in (0, 1, 2, 3, 4, 6, 0.5, 1.5, 2.5):
    case("hpgl_fractional_bits", dp)
for s in (b"7=U^xGIh", b"TEST", b"", b"?", b">", b"_", b"~~~~", b"@@@A", b"\x00", b"abc?def"):
    for fb in (0, 2):
        for base in (64, 32):
            for start in (0, 1):
                case("hpgl_pe_decode", s.hex(), fb, base, start)

# --- Page (TestPageCoordinates, anisotropic, isotropic) ---
case("hpgl_page", 1000, 1000, ["set_ucs", [500, 500], 2, 3], ["page_point", 0, 0], ["page_point", 10, 10],
     ["page_vector", 0, 0], ["page_vector", 10, 10], ["scale_length", 7])
SP = ["set_scaling_points", [100, 100], [200, 200]]
case("hpgl_page", 1000, 1000, SP, ["aniso", -10, 10, -10, 10], ["page_point", 0, 0], ["page_point", -10, -10],
     ["page_point", 10, 10])
case("hpgl_page", 1000, 1000, SP, ["aniso", -10, 10, -20, 20], ["page_point", 0, 0], ["page_point", -10, -20],
     ["page_point", 10, 20])
case("hpgl_page", 1000, 1000, SP, ["aniso", 10, -10, 20, -20], ["page_point", 0, 0], ["page_point", 10, 20],
     ["page_point", -10, -20])
case("hpgl_page", 1000, 1000, SP, ["aniso", 5, 5, 0, 0])
for win in ([0, 20, 0, 10], [0, 10, 0, 20], [0, 20, 10, 0], [20, 0, 0, 10], [3, 3, 1, 2]):
    for lb in ([], [0, 0], [1, 1], [0.25, 0.75]):
        case("hpgl_page", 1000, 1000, SP, ["iso", *win, *lb], ["page_point", 0, 0], ["page_point", 5, 5],
             ["page_point", 20, 10])
case("hpgl_page", 1000, 1000, ["rel1", 0.1, 0.2], ["rel2", 0.1, 0.2, 0.9, 0.8], ["page_point", 1, 1])
case("hpgl_page", 1000, 800, ["rel2", 0.1, 0.2, 0.9, 0.8], ["aniso", 0, 100, 0, 100], ["apply_scaling_factors", 2, 0.5],
     ["page_point", 3, 4], ["reset"], ["page_point", 3, 4])
case("hpgl_page", 10, 10, ["set_ucs", [0, 0], 1e-7, 1.0000000001], ["page_point", 3, 4])

# --- arc_angles / sweeping_angle ---
for args in ((0, 360, 5), (0, -360, 5), (10, 90, 0), (0, 90, 1000), (0, 1, 5), (0, 2.5, 5), (0, 7.5, 5),
             (0, 0, 5), (0, 360, 0.1), (0, 360, 180), (45, -90, 7), (0, 3.9, 5), (0, 360, float("nan"))):
    if args[2] != args[2]:
        continue
    case("hpgl_arc_angles", *args)
for args in ((0, 45, 90), (90, 45, 0), (330, 0, 30), (330, 180, 30), (30, 0, 330), (30, 180, 330),
             (-30, 0, 30), (720, 10, 725), (0, 0, 0), (10, 10, 10)):
    case("hpgl_sweeping_angle", *args)

# --- placement_matrix (TestPlacementMatrix) ---
case("hpgl_placement", [[10, 10], [20, 20]], 1, 1, 0)
case("hpgl_placement", [[-10, -10], [-20, -20]], 1, 1, 0)
case("hpgl_placement", [[10, 10], [20, 40]], 1, 1, 90)
case("hpgl_placement", [[10, 10], [20, 40]], 2, 0.5, 33)
case("hpgl_placement", [[10, 10], [20, 40]], 0, 1e-10, -45)
case("hpgl_placement", [[10, 10], [20, 40]], -1, 1, 180)
case("hpgl_placement", [], 1, 1, 0)

# --- Plotter/Interpreter (TestRenderEngine) ---
for s in (
    b"PD;PA2000,8000;", b"PU;PA2000,8000;", b"SP7;", b"PC3,20,30,40;PW0.18,3;SP3;", b"PW0.18,2;", b"PW0.18;",
    b"PC2,20,30,40;", b"FT3,80,45;", b"FT10,37;", b"FT;", b"FT1;", b"FT4,10,5;", b"FT2;", b"FT3,80,45;IP0,0,100,100;SC0,10,0,10;FT3,80,45;",
    b"PA1000,1000;PR500,-500;", b"PD2000,8000,4000,2000,5000,5000;", b"PD;BZ2000,8000,4000,2000,5000,5000;",
    b"PU;BZ2000,8000,4000,2000,5000,5000;", b"PD;BR1,2,3,4,5,6,7,8,9,1,2;", b"PU;PA2000,8000;PD;CI500;",
    b"PU100,100;PD;AA200,100,-180;", b"PU100,100;PD;AR100,0,-180;", b"PU100,100;PD;AT200,200,300,100;",
    b"PU100,100;PD;AT200,0,300,100;", b"PU100,100;PD;RT100,100,200,0;", b"PE7=U^xGIh;", b"PE<=U^xGIh;",
    b"PD;AA0,0,0;", b"PU;PD;AT1,1,2,2;", b"PD;AT0,0,1,1,2,2;", b"PD;AA100,100,90,0.1;", b"PD;AA100,100,90,500;",
    b"PD;CI5,1;", b"CI;", b"CI;PA1,1", b"PD;PA1,1,5,5;PU;PA3,3;", b"PD;PR1,1,2,2,3,3;PA;PD1,1;",
    b"PC1,2,3;", b"PC1,a,3,4;", b"PW;", b"PWx;", b"PW0.5,x;", b"SP;", b"SPx;", b"NP8;", b"NP;",
    b"PS;", b"PS4000;", b"PS4000,3000;PA100,100;PD;PA200,200;", b"IP;", b"IP1,2;", b"IP10,10,110,110;PA5,5;PD;PA6,6;",
    b"IR;", b"IR10,10;", b"IR10,10,90,90;PA5,5;PD;PA6,6;", b"IR1,2,3;", b"IR-5,500;",
    b"SC;", b"SC1,2,3;", b"SC0,10,0,10;PA5,5;PD;PA6,6;", b"SC0,10,0,10,1;PA5,5;PD;PA6,6;",
    b"SC0,10,0,10,1,0,100;PA5,5;PD;PA6,6;", b"SC1,3,5,7,2;PA1,1;PD;PA2,2;", b"SC0,10,0,10,0;",
    b"MC1;", b"MC0;", b"MC;", b"IN;DF;XX;QQ;1;LB hi\x03;",
    b"PM0;PA0,0,100,0,100,100;PM1;PA0,100,0,0;PM2;FP;", b"PM0;PD;PA100,0,100,100,0,100;PM2;EP;",
    b"PM0;PD;PA100,0,100,100,0,100;PM1;PA200,200,300,200,300,300;PM2;FP1;EP;",
    b"PM0;PD;PA100,0,100,100;PM2;FP2;", b"PM;PD;PA10,10;PM2;FP;", b"PD;PM0;BZ1,1,2,2,3,3;PM2;EP;",
    b"PD;PM0;PA10,10,20,20;PM1;PA30,30,40,40;PM2;FP;EP;", b"PD;PM0;CI10;PM2;EP;", b"PD;PM0;PA1,1;PM2;FP;",
    b"PD;PM0;PA1,1,1,1;PM1;PA1,1,1,1,2,2;PM2;EP;", b"FP;", b"EP;",
    b"PD;PM0;AA10,10,90;PM1;PA0,0,5,5;PM2;FP;",
    b"PE:\x40;", b"PE>?;", b"PE;", b"PE=?;", b"PE<<;", b"PE:;",
    b"PA0,0;PD;PA1e3,1e3;PA1_0,5;PA-0,+5;PA 7 ,3;",
    b"PD;PA1,2,3;PU;PR5;",
    b"PW0.3,2;PC2,1,2,3;SP2;PD;PA1,1;SP5;PA2,2;SP2;PW0.7,2;SP2;",
    b"FT10,37;PM0;PD;PA10,0,10,10;PM2;FP;", b"FT10,150;PM0;PD;PA10,0,10,10;PM2;FP;",
    b"FT3,80,45;PM0;PD;PA10,0,10,10;PM2;FP;", b"FT2;PM0;PD;PA10,0,10,10;PM2;FP;", b"FT0;",
    b"FT1.9;", b"FTx;", b"FT3,abc,2;",
):
    plot(s)
plot(b"PD;PA1,1;", enter=False)
plot(b"IN;PD;PA1,1;", enter=False)
plot(b"\x1b%1BPE\xc3\xa4;")
plot(b"\x1b%1BP\xc3\xa4;")
# PE encoded polyline round trips
for pts in ([(1, 2), (3, -4)], [(100, 200), (-50, 5000)]):
    enc = b"".join(pe_encode(v, 0, 64) for p in pts for v in p)
    plot(b"PE" + enc + b";")
    plot(b"PE=" + enc + b";")
    plot(b"PE<" + enc + b";")
    plot(b"PE>" + pe_encode(2, 0, 64) + enc + b";")
    plot(b"PE:" + pe_encode(3, 0, 64) + enc + b";")
plot(b"PE7=U^xGIh;PE7:IIIUU;")


def _rec_json(records):
    return records


class RecBackend(Backend):
    def __init__(self):
        self.records = []

    def draw_polyline(self, properties, points) -> None:
        self.records.append(["P", [[p.x, p.y] for p in points]])

    def draw_paths(self, properties, paths, filled: bool) -> None:
        self.records.append(["F" if filled else "O", [path_json(p) for p in paths]])


def vec_json(v):
    return [float(v.x), float(v.y), float(v.z)]


def path_json(p):
    cmds_ = []
    for c in p.commands():
        t = int(c.type)
        entry = [t, vec_json(c.end)]
        if t == 2:
            entry.append(vec_json(c.ctrl))
        elif t == 3:
            entry.append(vec_json(c.ctrl1))
            entry.append(vec_json(c.ctrl2))
        cmds_.append(entry)
    return {"start": vec_json(p.start), "commands": cmds_}


def rgb_json(c):
    return None if c is None else [c.r, c.g, c.b]


def pen_json(p):
    return [p.index, p.width, None if p.color == api_rgb_none() else rgb_json(p.color)]


def api_rgb_none():
    from ezdxf.addons.hpgl2.properties import RGB_NONE

    return RGB_NONE


def props_json(p):
    def col(c):
        return None if c is api_rgb_none() else rgb_json(c)

    return {
        "pen_index": p.pen_index,
        "pen_color": col(p.pen_color),
        "pen_width": p.pen_width,
        "fill_type": int(p.fill_type),
        "fill_method": int(p.fill_method),
        "hatch_angle": p.fill_hatch_line_angle,
        "hatch_spacing": p.fill_hatch_line_spacing,
        "shading": p.fill_shading_density,
        "max_pen_count": p.max_pen_count,
        "pen_table": [[k, [v.index, v.width, col(v.color)]] for k, v in p.pen_table.items()],
        "resolve_pen_color": rgb_json(p.resolve_pen_color()),
        "resolve_fill_color": rgb_json(p.resolve_fill_color()),
    }


def page_json(p):
    return {
        "size": [p.size_x, p.size_y],
        "p1": [p.p1.x, p.p1.y],
        "p2": [p.p2.x, p.p2.y],
        "user_scaling": p.user_scaling,
        "scale": [p.user_scale_x, p.user_scale_y],
        "origin": [p.user_origin.x, p.user_origin.y],
    }


def py_plot(b: bytes):
    commands = api.hpgl2_commands(b)
    backend = RecBackend()
    ip = api.Interpreter(api.Plotter(backend))
    ip.run(commands)
    pl = ip.plotter
    loc = pl.page_location
    return {
        "records": backend.records,
        "user_location": [pl.user_location.x, pl.user_location.y],
        "page_location": [loc.x, loc.y],
        "pen_down": pl.is_pen_down,
        "absolute": pl.is_absolute_mode,
        "polygon_mode": pl.is_polygon_mode,
        "merge_control": pl.has_merge_control,
        "page": page_json(pl.page),
        "properties": props_json(pl.properties),
        "errors": ip.errors,
        "not_implemented": sorted(ip.not_implemented_commands),
    }


def py_page(size_x, size_y, *ops):
    from ezdxf.math import Vec2

    page = Page(size_x, size_y)
    out = []
    for op in ops:
        name = op[0]
        a = op[1:]
        if name == "set_ucs":
            page.set_ucs(Vec2(*a[0]), a[1], a[2])
        elif name == "set_scaling_points":
            page.set_scaling_points(Vec2(*a[0]), Vec2(*a[1]))
        elif name == "apply_scaling_factors":
            page.apply_scaling_factors(*a)
        elif name == "rel1":
            page.set_scaling_points_relative_1(*a)
        elif name == "rel2":
            page.set_scaling_points_relative_2(*a)
        elif name == "reset":
            page.reset_scaling()
        elif name == "iso":
            page.set_isotropic_scaling(*a)
        elif name == "aniso":
            page.set_anisotropic_scaling(*a)
        elif name == "page_point":
            v = page.page_point(*a)
            out.append([v.x, v.y])
            continue
        elif name == "page_vector":
            v = page.page_vector(*a)
            out.append([v.x, v.y])
            continue
        elif name == "scale_length":
            out.append(list(page.scale_length(*a)))
            continue
        out.append(page_json(page))
    return out


def _lax(v):
    """JSON has no ints/floats distinction in comparison; normalise ints."""
    return v


def err_of(fn):
    try:
        return fn()
    except Exception as e:  # noqa: BLE001 - oracle exception name crosses the bridge
        return {"error": type(e).__name__}


def py_placement(pts, sx, sy, rot):
    bbox = BoundingBox2d(pts)
    return list(placement_matrix(bbox, sx, sy, rot))


def expected(c: dict):
    fn, a = c["fn"], c["args"]

    def run():
        if fn == "hpgl_commands":
            return [[x.name, [b.hex() for b in x.args]] for x in api.hpgl2_commands(bytes.fromhex(a[0]))]
        if fn == "hpgl_plot":
            return py_plot(bytes.fromhex(a[0]))
        if fn == "hpgl_page":
            return py_page(*a)
        if fn == "hpgl_arc_angles":
            return list(arc_angles(*a))
        if fn == "hpgl_sweeping_angle":
            return sweeping_angle(*a)
        if fn == "hpgl_placement":
            return py_placement(*a)
        if fn == "hpgl_pe_encode":
            return pe_encode(a[0], a[1], a[2]).hex()
        if fn == "hpgl_pe_decode":
            v, i = pe_decode(bytes.fromhex(a[0]), a[1], a[2], a[3])
            return [v, i]
        if fn == "hpgl_fractional_bits":
            return fractional_bits(a[0])
        raise AssertionError(fn)

    return err_of(run)


def test_hpgl2_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-backends", "backends_runner")
