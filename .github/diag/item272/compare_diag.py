#!/usr/bin/env python3
"""Item 272: compare Python and Rust traces, expected bits, and native result."""
import ast
import hashlib
import json
import pathlib
import re
import sys

SCHEMA = "item272-weighted-spline-trace-v1"
BASE_COMMIT = "76a975c792d41c66f3ca062aaa72636361595fac"
UPSTREAM_COMMIT = "5e3dc6c95cc0c010243dc56c20975f461d65e858"
FIXTURE_SHA256 = "45859e99305aeea0057af9d8e4b786aa030c7dde64eab02cadb7eb4b5fe0b12f"
TRACE_LEAF_CAP = 700
MISMATCH_LIMIT = 32
NATIVE_DIFF_LIMIT = 16
CURVE16_KEYS = (
    "coeffs",
    "branch",
    "D",
    "sqrtD",
    "arg_s",
    "arg_t",
    "S",
    "T",
    "root_formula",
    "cubic_equation_roots",
    "intersection_points",
    "x",
)


def leaves(value):
    if isinstance(value, dict):
        return sum(leaves(v) for v in value.values())
    if isinstance(value, list):
        return sum(leaves(v) for v in value)
    return 1


def read_text(path):
    try:
        return path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return None


def parse_expected(source_text):
    if source_text is None:
        return None
    match = re.search(
        r"const CONTROL_EXPECTED: \[SegmentBits; 10\] = \[(.*?)\n    \];",
        source_text,
        re.S,
    )
    if not match:
        return None
    rows = re.findall(r"\[([^\]]+)\]", match.group(1))
    parsed = []
    for row in rows:
        values = [
            f"{int(value.strip(), 16):016x}"
            for value in row.split(",")
            if value.strip()
        ]
        parsed.append(values)
    if len(parsed) != 10 or any(len(row) != 6 for row in parsed):
        return None
    return parsed


def collect_diffs(left, right, path, diffs):
    if len(diffs) >= MISMATCH_LIMIT:
        return
    if type(left) is not type(right):
        diffs.append(f"{path}: type {type(left).__name__} != {type(right).__name__}")
        return
    if isinstance(left, dict):
        for key in sorted(set(left) | set(right)):
            if len(diffs) >= MISMATCH_LIMIT:
                return
            if key not in left:
                diffs.append(f"{path}.{key}: missing on left")
            elif key not in right:
                diffs.append(f"{path}.{key}: missing on right")
            else:
                collect_diffs(left[key], right[key], f"{path}.{key}", diffs)
        return
    if isinstance(left, list):
        if len(left) != len(right):
            diffs.append(f"{path}: length {len(left)} != {len(right)}")
        for index in range(min(len(left), len(right))):
            if len(diffs) >= MISMATCH_LIMIT:
                return
            collect_diffs(
                left[index], right[index], f"{path}[{index}]", diffs
            )
        return
    if left != right:
        diffs.append(f"{path}: {left!r} != {right!r}")


def normalize_segments(segments):
    if not isinstance(segments, list):
        return None
    normalized = []
    for row in segments:
        if not isinstance(row, list):
            return None
        if len(row) == 2 and all(
            isinstance(endpoint, list) and len(endpoint) == 3
            for endpoint in row
        ):
            flat = list(row[0]) + list(row[1])
        elif len(row) == 6:
            flat = list(row)
        else:
            return None
        if not all(isinstance(bit, str) for bit in flat):
            return None
        normalized.append(flat)
    return normalized


def segments_match_expected(segments, expected):
    normalized = normalize_segments(segments)
    return (
        normalized is not None
        and expected is not None
        and normalized == expected
    )


def segment_expected_diffs(segments, expected, limit=8):
    normalized = normalize_segments(segments)
    if normalized is None or expected is None:
        return ["shape_or_expected_unavailable"]
    diffs = []
    if len(normalized) != len(expected):
        diffs.append(f"rows: {len(normalized)} != {len(expected)}")
    for si, (nrow, erow) in enumerate(zip(normalized, expected)):
        if not isinstance(erow, list) or len(erow) != 6:
            diffs.append(f"seg={si} expected_shape")
            continue
        for ci, (nv, ev) in enumerate(zip(nrow, erow)):
            if nv != ev:
                diffs.append(
                    f"seg={si} comp={ci} trace={nv} expected={ev}"
                )
                if len(diffs) >= limit:
                    return diffs
    return diffs


def curve16_summary(trace):
    if not isinstance(trace, dict):
        return None
    hits = trace.get("curve_hits_y05")
    if not isinstance(hits, list):
        return None
    for hit in hits:
        if isinstance(hit, dict) and hit.get("curve_index") == 16:
            return {key: hit.get(key) for key in CURVE16_KEYS}
    return None


def load_trace(path):
    text = read_text(path)
    if text is None:
        return None, f"missing: {path.name}"
    try:
        data = json.loads(text)
    except json.JSONDecodeError as exc:
        return None, f"invalid JSON {path.name}: {exc}"
    return data, None


def read_status(status_dir, name):
    value = read_text(status_dir / f"{name}.rc")
    if value is None:
        return "missing"
    return value.strip()


def parse_native_stdout(text):
    if not text:
        return {"test_line": None, "diff_count": None, "diffs": [], "right_matches_expected": None}
    test_line = None
    diff_count = None
    diffs = []
    right_matches_expected = None
    expected = None
    lines = text.splitlines()
    for line in lines:
        if "test hatching::tests::control_point_weights_and_explicit_knots_match_python_exact_bits" in line:
            test_line = line.strip()
    for index, line in enumerate(lines):
        if "assertion `left == right` failed" not in line:
            continue
        try:
            left = ast.literal_eval(lines[index + 1].split("left: ", 1)[1].strip())
            right = ast.literal_eval(lines[index + 2].split("right: ", 1)[1].strip())
        except Exception as exc:  # preserve parse failure
            diffs.append(f"parse_error: {exc}")
            break
        all_diffs = []
        for si, (lrow, rrow) in enumerate(zip(left, right)):
            for ci, (lv, rv) in enumerate(zip(lrow, rrow)):
                if lv != rv:
                    all_diffs.append(
                        f"seg={si} comp={ci} left={lv:016x} right={rv:016x}"
                    )
        diff_count = len(all_diffs)
        diffs = all_diffs[:NATIVE_DIFF_LIMIT]
        if expected is not None:
            expected_int = [
                [int(value, 16) for value in row] for row in expected
            ]
            right_matches_expected = right == expected_int
        break
    return {
        "test_line": test_line,
        "diff_count": diff_count,
        "diffs": diffs,
        "right_matches_expected": right_matches_expected,
    }


def main():
    if len(sys.argv) not in (2, 3):
        raise SystemExit("usage: compare_diag.py DIAG_DIR [HATCHING_RS]")
    diag_dir = pathlib.Path(sys.argv[1])
    hatching_rs = (
        pathlib.Path(sys.argv[2])
        if len(sys.argv) == 3
        else pathlib.Path("rust/crates/dxf-render/src/hatching.rs")
    )
    fixture_path = pathlib.Path(
        ".github/diag/item272/control_fixture.json"
    )
    status_dir = diag_dir / "status"
    traces_dir = diag_dir / "traces"
    native_dir = diag_dir / "native"

    fixture_text = read_text(fixture_path)
    fixture_sha256 = (
        hashlib.sha256(fixture_text.encode("utf-8")).hexdigest()
        if fixture_text is not None
        else None
    )
    expected = parse_expected(read_text(hatching_rs))
    status = {
        name: read_status(status_dir, name)
        for name in (
            "precheck",
            "python_build",
            "rust_build",
            "resolve_paths",
            "rust_trace_build",
            "python_control_none",
            "python_control_tangents",
            "rust_control_none",
            "rust_control_tangents",
            "native",
        )
    }
    trace_paths = {
        ("python", "control_none"): traces_dir / "python_control_none.json",
        ("python", "control_tangents"): traces_dir / "python_control_tangents.json",
        ("rust", "control_none"): traces_dir / "rust_control_none.json",
        ("rust", "control_tangents"): traces_dir / "rust_control_tangents.json",
    }
    traces = {}
    load_errors = []
    leaf_counts = {}
    for (side, variant), path in trace_paths.items():
        data, error = load_trace(path)
        traces[(side, variant)] = data
        if error:
            load_errors.append(error)
        if data is not None:
            leaf_counts[f"{side}_{variant}"] = leaves(data)

    variants_report = {}
    ok = True
    if expected is None:
        ok = False
    if fixture_sha256 != FIXTURE_SHA256:
        ok = False
    if load_errors:
        ok = False
    if not leaf_counts or any(
        count > TRACE_LEAF_CAP for count in leaf_counts.values()
    ):
        ok = False
    if any(value != "0" for value in status.values()):
        ok = False

    for variant in ("control_none", "control_tangents"):
        python_trace = traces[(("python", variant))]
        rust_trace = traces[(("rust", variant))]
        mismatch = []
        if python_trace is not None and rust_trace is not None:
            collect_diffs(
                python_trace.get("inputs"),
                rust_trace.get("inputs"),
                "inputs",
                mismatch,
            )
            collect_diffs(
                python_trace.get("trace"),
                rust_trace.get("trace"),
                "trace",
                mismatch,
            )
            if python_trace.get("schema") != SCHEMA or rust_trace.get("schema") != SCHEMA:
                mismatch.append("schema mismatch")
            if python_trace.get("side") != "python" or rust_trace.get("side") != "rust":
                mismatch.append("side mismatch")
            if python_trace.get("variant") != variant or rust_trace.get("variant") != variant:
                mismatch.append("variant mismatch")
            if python_trace.get("upstream_commit") != UPSTREAM_COMMIT:
                mismatch.append("python upstream_commit mismatch")
            if rust_trace.get("upstream_commit") != UPSTREAM_COMMIT:
                mismatch.append("rust upstream_commit mismatch")
            if not (python_trace.get("meta") or {}).get("use_c_ext"):
                mismatch.append("python use_c_ext is not true")
            if (python_trace.get("meta") or {}).get("fixture_sha256") != FIXTURE_SHA256:
                mismatch.append("python fixture sha mismatch")
        else:
            mismatch.append("trace missing")

        py_segments = (
            (python_trace.get("trace") or {}).get("segments")
            if python_trace
            else None
        )
        rs_segments = (
            (rust_trace.get("trace") or {}).get("segments")
            if rust_trace
            else None
        )
        py_segments_match = segments_match_expected(py_segments, expected)
        rs_segments_match = segments_match_expected(rs_segments, expected)
        if mismatch or not py_segments_match or not rs_segments_match:
            ok = False
        variants_report[variant] = {
            "python_rc": status[f"python_{variant}"],
            "rust_rc": status[f"rust_{variant}"],
            "python_segments_match_expected": py_segments_match,
            "rust_segments_match_expected": rs_segments_match,
            "python_segment_diffs": segment_expected_diffs(
                py_segments, expected
            ),
            "rust_segment_diffs": segment_expected_diffs(
                rs_segments, expected
            ),
            "trace_equal": not mismatch,
            "mismatch_count": len(mismatch),
            "first_mismatches": mismatch[:MISMATCH_LIMIT],
            "python_curve16": curve16_summary(
                python_trace.get("trace") if python_trace else None
            ),
            "rust_curve16": curve16_summary(
                rust_trace.get("trace") if rust_trace else None
            ),
        }

    native_stdout = read_text(native_dir / "exact.stdout.txt")
    native_parsed = parse_native_stdout(native_stdout)
    if expected is not None:
        expected_int = [[int(value, 16) for value in row] for row in expected]
        native_parsed["right_matches_expected"] = None
        for line in (native_stdout or "").splitlines():
            if " right: " in line:
                try:
                    right = ast.literal_eval(line.split("right: ", 1)[1].strip())
                    native_parsed["right_matches_expected"] = right == expected_int
                except Exception:
                    pass
                break
    if status["native"] != "0":
        ok = False

    report = {
        "schema": "item272-weighted-spline-compare-v1",
        "base_commit": BASE_COMMIT,
        "upstream_commit": UPSTREAM_COMMIT,
        "fixture_sha256": fixture_sha256,
        "fixture_sha_expected": FIXTURE_SHA256,
        "expected_source": str(hatching_rs),
        "expected_segments": expected,
        "trace_leaf_counts": leaf_counts,
        "trace_leaf_cap": TRACE_LEAF_CAP,
        "status": status,
        "load_errors": load_errors,
        "variants": variants_report,
        "native": {
            "rc": status["native"],
            **native_parsed,
        },
        "ok": ok,
    }
    output = json.dumps(report, indent=2) + "\n"
    (diag_dir / "report.json").write_text(output, encoding="utf-8")
    print(output, end="")
    if not ok:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
