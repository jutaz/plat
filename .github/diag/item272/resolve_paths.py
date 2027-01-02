#!/usr/bin/env python3
"""Resolve dxf-render test binary, direct rlibs, and all Cargo artifact dirs."""
import json
import pathlib
import shlex
import sys

DIRECT_RLIBS = ("dxf_math", "dxf_render")
LIB_SUFFIXES = (".rlib", ".rmeta", ".so", ".dylib")


def main():
    if len(sys.argv) != 4:
        raise SystemExit(
            "usage: resolve_paths.py CARGO_JSONL OUT_ENV OUT_DEPENDENCY_DIRS"
        )
    cargo_jsonl = pathlib.Path(sys.argv[1])
    out_env = pathlib.Path(sys.argv[2])
    out_deps = pathlib.Path(sys.argv[3])
    testbins = []
    direct = {name: [] for name in DIRECT_RLIBS}
    dependency_dirs = set()

    for line in cargo_jsonl.read_text(
        encoding="utf-8", errors="replace"
    ).splitlines():
        try:
            item = json.loads(line)
        except json.JSONDecodeError:
            continue
        if item.get("reason") != "compiler-artifact":
            continue
        target = item.get("target") or {}
        name = str(target.get("name", "")).replace("-", "_")
        profile = item.get("profile") or {}
        target_kind = target.get("kind") or []
        filenames = [
            str(path)
            for path in (item.get("filenames") or [])
            if isinstance(path, str)
        ]
        executable = item.get("executable")
        if (
            name == "dxf_render"
            and profile.get("test") is True
            and isinstance(executable, str)
        ):
            testbins.append(executable)
        if (
            name in direct
            and profile.get("test") is not True
            and "lib" in target_kind
        ):
            for filename in filenames:
                if filename.endswith(".rlib"):
                    direct[name].append(filename)
        for filename in filenames:
            if filename.endswith(LIB_SUFFIXES):
                dependency_dirs.add(str(pathlib.Path(filename).parent))

    errors = []
    testbins = sorted(set(testbins))
    if len(testbins) != 1:
        errors.append(f"expected one dxf_render test binary, got {testbins}")
    resolved_direct = {}
    for name, paths in direct.items():
        unique = sorted(set(paths))
        if len(unique) != 1:
            errors.append(f"expected one normal {name} rlib, got {unique}")
        else:
            resolved_direct[name] = unique[0]
    dirs = sorted(dependency_dirs)
    if not dirs:
        errors.append("no dependency artifact directories found")
    for path in testbins + list(resolved_direct.values()) + dirs:
        if not pathlib.Path(path).exists():
            errors.append(f"missing artifact path: {path}")
    if errors:
        raise SystemExit("UNSAFE paths: " + "; ".join(errors))

    dirs_text = "\n".join(dirs) + "\n"
    out_deps.write_text(dirs_text, encoding="utf-8")
    out_env.write_text(
        "\n".join(
            [
                f"TESTBIN={shlex.quote(testbins[0])}",
                f"DXF_MATH_RLIB={shlex.quote(resolved_direct['dxf_math'])}",
                f"DXF_RENDER_RLIB={shlex.quote(resolved_direct['dxf_render'])}",
                f"RUST_DEPENDENCY_DIRS_FILE={shlex.quote(str(out_deps))}",
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    print(out_env.read_text(encoding="utf-8"), end="")
    print(f"dependency_artifact_dirs={len(dirs)}")
    for directory in dirs:
        print(f"dependency_artifact_dir={directory}")


if __name__ == "__main__":
    main()
