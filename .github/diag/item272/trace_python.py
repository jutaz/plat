#!/usr/bin/env python3
"""Item 272: trace the weighted spline fixture with compiled upstream Python."""
import hashlib
import json
import math
import pathlib
import platform
import struct
import sys

SCHEMA = "item272-weighted-spline-trace-v1"
UPSTREAM_COMMIT = "5e3dc6c95cc0c010243dc56c20975f461d65e858"


def bits(value):
    if value is None:
        return None
    raw = struct.unpack("<Q", struct.pack("<d", float(value)))[0]
    return f"{raw:016x}"


def v2bits(point):
    return [bits(point.x), bits(point.y)]


def v3bits(point):
    return [bits(point.x), bits(point.y), bits(point.z)]


def maps_paths():
    libm = sorted(
        {
            line.split()[-1]
            for line in pathlib.Path("/proc/self/maps").read_text().splitlines()
            if "libm.so" in line and line.split()
        }
    )
    libc = sorted(
        {
            line.split()[-1]
            for line in pathlib.Path("/proc/self/maps").read_text().splitlines()
            if "libc.so" in line and line.split()
        }
    )
    return libm, libc


def main():
    if len(sys.argv) != 4:
        raise SystemExit(
            "usage: trace_python.py VARIANT FIXTURE_JSON OUTPUT_JSON"
        )
    variant = sys.argv[1]
    if variant not in ("control_none", "control_tangents"):
        raise SystemExit(f"unknown variant: {variant}")
    fixture_path = pathlib.Path(sys.argv[2])
    output_path = pathlib.Path(sys.argv[3])
    fixture_bytes = fixture_path.read_bytes()
    data = json.loads(fixture_bytes.decode("utf-8"))

    sys.dont_write_bytecode = True
    import ezdxf
    from ezdxf.acc import USE_C_EXT
    from ezdxf.entities import Hatch
    from ezdxf.entities.pattern import Pattern as HatchPatternDefinition
    from ezdxf.entities.pattern import PatternLine as DPatternLine
    from ezdxf.math import Vec2, Vec3
    from ezdxf.math import bspline as bspline_mod
    from ezdxf.math import curvetools, linalg
    from ezdxf.render import hatching

    loaded_libm, loaded_libc = maps_paths()
    meta = {
        "python": sys.version,
        "executable": sys.executable,
        "platform": platform.platform(),
        "libc_ver": list(platform.libc_ver()),
        "ezdxf_version": ezdxf.__version__,
        "ezdxf_file": str(pathlib.Path(ezdxf.__file__).resolve()),
        "use_c_ext": bool(USE_C_EXT),
        "vec2_module": Vec2.__module__,
        "vec3_module": Vec3.__module__,
        "bspline_class_module": bspline_mod.BSpline.__module__,
        "bspline_module_file": str(pathlib.Path(bspline_mod.__file__).resolve()),
        "hatching_module_file": str(pathlib.Path(hatching.__file__).resolve()),
        "math_cbrt_exists": hasattr(math, "cbrt"),
        "fixture_sha256": hashlib.sha256(fixture_bytes).hexdigest(),
        "loaded_libm_paths": loaded_libm,
        "loaded_libc_paths": loaded_libc,
    }
    c_ext_ok = bool(USE_C_EXT) and Vec2.__module__ == "ezdxf.acc.vector"
    source_ok = pathlib.Path(meta["ezdxf_file"]) == (
        pathlib.Path.cwd() / "src/ezdxf/__init__.py"
    ).resolve()
    if not c_ext_ok or not source_ok:
        reason = (
            "compiled C extension is not active or source is not the checkout"
        )
        meta["error"] = reason
        output_path.write_text(
            json.dumps(
                {
                    "schema": SCHEMA,
                    "side": "python",
                    "variant": variant,
                    "upstream_commit": UPSTREAM_COMMIT,
                    "meta": meta,
                    "inputs": None,
                    "trace": None,
                    "error": reason,
                },
                indent=1,
            )
            + "\n",
            encoding="utf-8",
        )
        raise SystemExit(2)

    pat = data["pattern_line"]
    spline = data["spline"]
    tangents = data["tangents"]
    start_tangent = None
    end_tangent = None
    if variant == "control_tangents":
        start_tangent = tangents["start"]
        end_tangent = tangents["end"]

    inputs = {
        "pattern_line": {
            "angle": bits(pat["angle"]),
            "base_point": v2bits(Vec2(pat["base_point"])),
            "offset": v2bits(Vec2(pat["offset"])),
            "dash_length_items": [bits(v) for v in pat["dash_length_items"]],
        },
        "spline": {
            "control_points": [
                v3bits(Vec3(*point)) for point in spline["control_points"]
            ],
            "degree": spline["degree"],
            "knots": [bits(v) for v in spline["knots"]],
            "weights": [bits(v) for v in spline["weights"]],
        },
        "tangents": {
            "start": v2bits(Vec2(start_tangent))
            if start_tangent is not None
            else None,
            "end": v2bits(Vec2(end_tangent))
            if end_tangent is not None
            else None,
        },
        "hatch": {
            "handle": "H1",
            "solid_fill": False,
            "has_pattern": True,
            "elevation": v3bits(Vec3(0.0, 0.0, 0.0)),
            "extrusion": v3bits(Vec3(0.0, 0.0, 1.0)),
            "jiggle_origin": False,
            "entity_kind": "Hatch",
            "max_intersections": "9223372036854775807",
        },
    }

    hatch = Hatch.new(handle="H1")
    hatch.dxf.solid_fill = 0
    hatch.dxf.elevation = Vec3(0.0, 0.0, 0.0)
    hatch.dxf.extrusion = Vec3(0.0, 0.0, 1.0)
    pattern = HatchPatternDefinition()
    line = DPatternLine()
    line.angle = pat["angle"]
    line.base_point = Vec2(pat["base_point"])
    line.offset = Vec2(pat["offset"])
    line.dash_length_items = list(pat["dash_length_items"])
    pattern.lines = [line]
    hatch.pattern = pattern
    hatch.paths.clear()
    edge_path = hatch.paths.add_edge_path()
    spline_kwargs = {
        "control_points": spline["control_points"],
        "degree": spline["degree"],
        "knot_values": spline["knots"],
        "weights": spline["weights"],
    }
    if variant == "control_tangents":
        spline_kwargs["start_tangent"] = start_tangent
        spline_kwargs["end_tangent"] = end_tangent
    edge_path.add_spline(**spline_kwargs)
    segments = [
        [v3bits(start), v3bits(end)]
        for start, end in hatching.hatch_entity(hatch, jiggle_origin=False)
    ]

    bs = bspline_mod.BSpline(
        control_points=[Vec3(*point) for point in spline["control_points"]],
        order=spline["degree"] + 1,
        knots=spline["knots"],
        weights=spline["weights"],
    )
    point0 = bs.point(0.0)
    params = list(bs.approximation_params(4))
    points = list(bs.points(params))
    curves = list(bs.cubic_bezier_approximation(4, None))
    curve_bits = [[v3bits(cp) for cp in c.control_points] for c in curves]

    direction = Vec2.from_deg_angle(pat["angle"])
    baseline = hatching.HatchBaseLine(
        origin=Vec2(pat["base_point"]),
        direction=direction,
        offset=Vec2(pat["offset"]),
        line_pattern=pat["dash_length_items"],
    )

    curve_hits = []
    for curve_index, curve in enumerate(curves):
        dists = [baseline.signed_distance(p) for p in curve.control_points]
        for distance in hatching._iter_hatch_line_distances(
            dists, baseline.normal_distance
        ):
            if distance != 0.5:
                continue
            hatch_line = baseline.hatch_line(distance)
            p0 = hatch_line.origin
            p1 = hatch_line.origin + hatch_line.direction
            ray = p1 - p0
            cp2 = [Vec2(p) for p in curve.control_points]
            shifted = [cp - p0 for cp in cp2]
            bx = curvetools._bezier4poly(
                shifted[0].x, shifted[1].x, shifted[2].x, shifted[3].x
            )
            by = curvetools._bezier4poly(
                shifted[0].y, shifted[1].y, shifted[2].y, shifted[3].y
            )
            coeffs = [
                ray.y * bx[i] - ray.x * by[i] for i in range(4)
            ]
            cubic_roots = list(linalg.cubic_equation(*coeffs))
            intersection_params = list(
                curvetools._intersection_params_2d(p0, p1, cp2)
            )
            intersection_points = list(
                curvetools.intersection_ray_cubic_bezier_2d(p0, p1, curve)
            )
            a, b, cc, dd = coeffs
            scale = max(abs(a), abs(b), abs(cc), abs(dd))
            a_norm = a / scale
            b_norm = b / scale
            c_norm = cc / scale
            d_norm = dd / scale
            av = b_norm / a_norm
            bv = c_norm / a_norm
            cv = d_norm / a_norm
            aa = av * av
            a3 = av / 3.0
            q = (3.0 * bv - aa) / 9.0
            r = (9.0 * av * bv - 27.0 * cv - 2.0 * (aa * av)) / 54.0
            qqq = q * q * q
            disc = qqq + r * r
            if disc > 0.0:
                branch = "cbrt"
                d_sign = 1
                sqrt_disc = math.sqrt(disc)
                arg_s = r + sqrt_disc
                arg_t = r - sqrt_disc
                s_value = linalg._cbrt(arg_s)
                t_value = linalg._cbrt(arg_t)
                root_formula = -a3 + s_value + t_value
                argument = None
                theta = None
                sqrtq2 = None
                root_trig = None
            elif disc == 0.0:
                branch = "zero"
                d_sign = 0
                sqrt_disc = None
                arg_s = None
                arg_t = None
                s_value = None
                t_value = None
                root_formula = None
                argument = None
                theta = None
                sqrtq2 = None
                root_trig = None
            else:
                branch = "trig"
                d_sign = -1
                sqrt_disc = None
                arg_s = None
                arg_t = None
                s_value = None
                t_value = None
                root_formula = None
                argument = max(-1.0, min(1.0, r / math.sqrt(-qqq)))
                theta = math.acos(argument)
                sqrtq2 = math.sqrt(-q) * 2.0
                root_trig = [
                    sqrtq2 * math.cos(theta / 3.0) - a3,
                    sqrtq2 * math.cos((theta + 2.0 * math.pi) / 3.0) - a3,
                    sqrtq2 * math.cos((theta + 4.0 * math.pi) / 3.0) - a3,
                ]
            x_value = intersection_points[0].x if intersection_points else None
            curve_hits.append(
                {
                    "curve_index": curve_index,
                    "distance": bits(distance),
                    "p0": v2bits(p0),
                    "p1": v2bits(p1),
                    "ray": v2bits(ray),
                    "bezier_x": [bits(v) for v in bx],
                    "bezier_y": [bits(v) for v in by],
                    "coeffs": [bits(v) for v in coeffs],
                    "scale": bits(scale),
                    "a_norm": bits(a_norm),
                    "b_norm": bits(b_norm),
                    "c_norm": bits(c_norm),
                    "d_norm": bits(d_norm),
                    "A": bits(av),
                    "B": bits(bv),
                    "C": bits(cv),
                    "AA": bits(aa),
                    "A3": bits(a3),
                    "Q": bits(q),
                    "R": bits(r),
                    "QQQ": bits(qqq),
                    "D": bits(disc),
                    "D_sign": d_sign,
                    "branch": branch,
                    "sqrtD": bits(sqrt_disc),
                    "arg_s": bits(arg_s),
                    "arg_t": bits(arg_t),
                    "S": bits(s_value),
                    "T": bits(t_value),
                    "root_formula": bits(root_formula),
                    "argument": bits(argument),
                    "theta": bits(theta),
                    "sqrtQ2": bits(sqrtq2),
                    "root_trig": [bits(v) for v in root_trig]
                    if root_trig is not None
                    else None,
                    "cubic_equation_roots": [bits(v) for v in cubic_roots],
                    "intersection_params": [
                        bits(v) for v in intersection_params
                    ],
                    "intersection_points": [
                        v2bits(p) for p in intersection_points
                    ],
                    "x": bits(x_value),
                }
            )

    output = {
        "schema": SCHEMA,
        "side": "python",
        "variant": variant,
        "upstream_commit": UPSTREAM_COMMIT,
        "meta": meta,
        "inputs": inputs,
        "trace": {
            "failure": None,
            "segments": segments,
            "points0": v3bits(point0),
            "approximation_params": [bits(v) for v in params],
            "approximation_points": [v3bits(p) for p in points],
            "curves": curve_bits,
            "curve_hits_y05": curve_hits,
        },
    }
    output_path.write_text(
        json.dumps(output, indent=1) + "\n", encoding="utf-8"
    )


if __name__ == "__main__":
    main()
