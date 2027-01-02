# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Executable oracle evidence for tests that are NOT ported to Rust because they
exercise an external library the Rust workspace cannot replace.

Each claim is checked against the Python sources (no Rust involved):

* the upstream test file really imports / `importorskip`s the dependency, or the
  ezdxf code under test imports it (`ast` scan of the real source files);
* the listed upstream test functions exist, so the table in `rust/COVERAGE.md`
  ("Non-portable gaps (evidence)") cannot rot silently;
* where the dependency is installed, a live probe shows the data type that ties
  the upstream test to it (`numpy.ndarray`).

Measured with the dependency poisoned (`linalg.np` replaced by a raising stub):
exactly the listed functions fail, every other test of those files passes and is
covered by the ordinary parity tests.

TrueType (fontTools) used to be listed here; it is now ported via the
`ttf-parser` crate (`dxf-fonts/src/ttf.rs`, `test_fonts_ttf_parity.py`,
`test_drawing_frontend_ttf_parity.py`, `test_text2path_ttf_parity.py`,
extended `test_render_mleader_parity.py`).

`test_539_npshapes.py` gained `TestPathConverters` matplotlib/PySide6 cases
(each calls `pytest.importorskip`); the portable npshapes core is covered by
`test_npshapes_parity`, the two converter wrappers are non-portable Python-only
helpers.

`test_818_meshex.py` now exercises the filesystem wrapper `stl_readfile` (3
tests); `stl_readfile` itself is a thin file read on top of the ported
`stl_loadb`/`stl_loads`. The zip/subprocess/OpenSCAD-process entry points are
still not called by upstream tests.
"""

from __future__ import annotations

import ast
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parent.parent.parent
TESTS = ROOT / "tests"
SRC = ROOT / "src" / "ezdxf"

# upstream test file -> (dependency, test functions that need it)
EVIDENCE: dict[str, tuple[str, list[str]]] = {
    "test_07_render/test_708c_matplotlib_path_tools.py": (
        "matplotlib",
        [
            "TestNumpyPath2dToMatplotlibPath.test_no_paths",
            "TestNumpyPath2dToMatplotlibPath.test_line_to",
            "TestNumpyPath2dToMatplotlibPath.test_curve3_to",
            "TestNumpyPath2dToMatplotlibPath.test_curve4_to",
            "TestNumpyPath2dToMatplotlibPath.test_two_single_paths",
            "TestNumpyPath2dToMatplotlibPath.test_one_multi_path",
        ],
    ),
    "test_07_render/test_708d_qpainter_path_tools.py": (
        "PySide6",
        [
            "TestNumpyPath2dToQPainterPath.test_no_paths",
            "TestNumpyPath2dToQPainterPath.test_line_to",
            "TestNumpyPath2dToQPainterPath.test_curve3_to",
            "TestNumpyPath2dToQPainterPath.test_curve4_to",
            "TestNumpyPath2dToQPainterPath.test_two_single_paths",
            "TestNumpyPath2dToQPainterPath.test_one_multi_paths",
        ],
    ),
    "test_06_math/test_604_linalg.py": (
        "numpy",
        [
            "test_add",
            "test_build_matrix_by_cols",
            "test_build_matrix_by_rows",
            "test_col",
            "test_diag",
            "test_freeze_matrix",
            "test_iadd",
            "test_identity",
            "test_imul",
            "test_matrix_getter",
            "TestMatrixIscloseAndArithmetic.test_abs_tol_validates_assignment",
            "TestMatrixIscloseAndArithmetic.test_determinant_validation",
            "TestMatrixIscloseAndArithmetic.test_inverse_validation",
            "TestMatrixIscloseAndArithmetic.test_isclose_uses_absolute_tolerance_only",
            "TestMatrixIscloseAndArithmetic.test_rejects_invalid_scalar_operands",
            "TestMatrixIscloseAndArithmetic.test_rejects_shape_mismatch",
            "TestMatrixMutationValidation.test_append_col_validates_item_count_for_empty_matrix",
            "TestMatrixMutationValidation.test_append_row_validates_item_count_for_empty_matrix",
            "TestMatrixMutationValidation.test_append_to_default_matrix",
            "TestMatrixMutationValidation.test_set_col_accepts_scalar_and_generator",
            "TestMatrixMutationValidation.test_set_col_rejects_wrong_length_scalar",
            "TestMatrixMutationValidation.test_set_diag_ignores_extra_items",
            "TestMatrixMutationValidation.test_set_diag_is_noop_outside_matrix",
            "TestMatrixMutationValidation.test_set_diag_validates_before_mutation",
            "TestMatrixMutationValidation.test_setitem_validates_value",
            "TestMatrixMutationValidation.test_set_row_accepts_scalar_and_generator",
            "TestMatrixMutationValidation.test_set_row_rejects_invalid_values_without_mutation",
            "test_matrix_setter",
            "TestMatrixValidation.test_accepts_flat_items_with_shape",
            "TestMatrixValidation.test_accepts_ndarray_items",
            "TestMatrixValidation.test_default_matrix_is_empty_2d",
            "TestMatrixValidation.test_empty_matrix_with_shape",
            "TestMatrixValidation.test_matrix_argument_reshapes_to_shape",
            "TestMatrixValidation.test_matrix_argument_validates_items",
            "TestMatrixValidation.test_rejects_1d_ndarray_without_shape",
            "TestMatrixValidation.test_rejects_invalid_items",
            "TestMatrixValidation.test_rejects_invalid_ndarray_items",
            "TestMatrixValidation.test_rejects_invalid_shapes",
            "TestMatrixValidation.test_reshape_validates_items_and_shape",
            "test_mul",
            "TestNumpySolvers.test_singular_matrix_raises_lin_alg_error",
            "TestNumpySolvers.test_solve_vector_and_matrix",
            "TestNumpySolvers.test_validates_matrix_a",
            "TestNumpySolvers.test_validates_matrix_b",
            "TestNumpySolvers.test_validates_vector_b",
            "test_row",
            "test_set_col",
            "test_set_col_error",
            "test_set_diag_above",
            "test_set_diag_below",
            "test_set_diag_float",
            "test_set_diag_iterable",
            "test_set_row",
            "test_set_row_error",
            "test_sub",
            "test_transpose",
            "test_tridiagonal_matrix_solver",
            "TestTridiagonalValidation.test_accepts_c_with_n_minus_1_and_n_items",
            "TestTridiagonalValidation.test_empty_system",
            "TestTridiagonalValidation.test_matrix_solver_rejects_invalid_b",
            "TestTridiagonalValidation.test_rejects_invalid_input",
            "TestTridiagonalValidation.test_singular_matrix_raises_zero_division_error",
            "test_tridiagonal_vector_solver",
        ],
    ),
    "test_08_addons/test_815_dxf_browser.py": (
        "PySide6",
        [
            "TestDXFTagsModel.test_fixed_column_count",
            "TestDXFTagsModel.test_row_count",
            "TestDXFTagsModel.test_render_display_role",
            "test_setup_dxf_structure_model",
        ],
    ),
}

# ezdxf module under test -> (file, text that proves the dependency)
SOURCE_IMPORTS = {
    "matplotlib": [("npshapes.py", "from matplotlib.path import Path")],
    "PySide6": [
        ("npshapes.py", "from ezdxf.addons.xqt import QPainterPath"),
        ("addons/xqt.py", "from PySide6"),
    ],
    "numpy": [("math/linalg.py", "import numpy as np")],
}


def _functions(path: Path) -> set[str]:
    tree = ast.parse(path.read_text(encoding="utf8"))
    found: set[str] = set()
    for node in tree.body:
        if isinstance(node, ast.FunctionDef):
            found.add(node.name)
        elif isinstance(node, ast.ClassDef):
            for item in node.body:
                if isinstance(item, ast.FunctionDef):
                    found.add(f"{node.name}.{item.name}")
    return found


def _imports(path: Path) -> set[str]:
    tree = ast.parse(path.read_text(encoding="utf8"))
    out: set[str] = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            out.update(a.name.split(".")[0] for a in node.names)
        elif isinstance(node, ast.ImportFrom) and node.module:
            out.add(node.module.split(".")[0])
        elif (
            isinstance(node, ast.Call)
            and isinstance(node.func, ast.Attribute)
            and node.func.attr == "importorskip"
        ):
            out.add(str(ast.literal_eval(node.args[0])))
    return out


def _text(path: Path) -> str:
    return path.read_text(encoding="utf8")


@pytest.mark.parametrize("rel", sorted(EVIDENCE))
def test_listed_upstream_tests_exist(rel):
    _, names = EVIDENCE[rel]
    available = _functions(TESTS / rel)
    # parametrized functions are listed by their plain name
    missing = [n for n in names if n not in available]
    assert not missing, missing


@pytest.mark.parametrize(
    "rel",
    [
        "test_07_render/test_708c_matplotlib_path_tools.py",
        "test_07_render/test_708d_qpainter_path_tools.py",
        "test_08_addons/test_815_dxf_browser.py",
    ],
)
def test_upstream_file_is_skipped_without_library(rel):
    # module-level `pytest.importorskip(dep)`: the whole file needs the library
    assert EVIDENCE[rel][0] in _imports(TESTS / rel)


@pytest.mark.parametrize("dep", sorted(SOURCE_IMPORTS))
def test_code_under_test_uses_library(dep):
    for rel, needle in SOURCE_IMPORTS[dep]:
        assert needle in _text(SRC / rel), (rel, needle)


def test_numpy_matrix_storage_is_ndarray():
    np = pytest.importorskip("numpy")
    from ezdxf.math.linalg import Matrix

    assert "Matrix(" in _text(TESTS / "test_06_math/test_604_linalg.py")
    assert isinstance(Matrix([[1, 2], [3, 4]]).matrix, np.ndarray)


def test_539_qpainter_and_matplotlib_parts_are_guarded():
    path = TESTS / "test_05_tools/test_539_npshapes.py"
    text = _text(path)
    assert 'pytest.importorskip("matplotlib")' in text
    assert 'pytest.importorskip("PySide6")' in text
    available = _functions(path)
    for name in (
        "TestPathConverters.test_matplotlib_skips_empty_paths",
        "TestPathConverters.test_matplotlib_rejects_empty_paths_only",
        "TestPathConverters.test_matplotlib_rejects_invalid_item",
        "TestPathConverters.test_matplotlib_error_message_has_no_vertex_dump",
        "TestPathConverters.test_qpainter_skips_empty_paths",
        "TestPathConverters.test_qpainter_rejects_empty_paths_only",
        "TestPathConverters.test_qpainter_rejects_invalid_item",
    ):
        assert name in available, name
    npshapes = _text(SRC / "npshapes.py")
    assert "def to_qpainter_path(" in npshapes
    assert "def to_matplotlib_path(" in npshapes


def test_black_formatter_is_external():
    # test_803 never calls `black()`/`black_code_str()`: no test function is
    # lost, the Rust port documents `Code.black_code_str` as not ported.
    dxf2code = _text(SRC / "addons" / "dxf2code.py")
    assert "import black" in dxf2code
    assert "black.format_file_contents" in dxf2code
    upstream = _text(TESTS / "test_08_addons/test_803_entities_to_code.py")
    assert "black(" not in upstream and "black_code_str" not in upstream


def test_external_process_and_zip_io_in_818_820():
    openscad = _text(SRC / "addons" / "openscad.py")
    assert "import subprocess" in openscad
    assert "subprocess.call(" in openscad
    assert "shutil.which(" in openscad
    assert "zipfile" in _text(SRC / "addons" / "meshex.py")
    # 818 exercises the filesystem wrapper stl_readfile, but upstream tests
    # still call none of the zip/subprocess/OpenSCAD-process entry points.
    assert "def stl_readfile(" in _text(SRC / "addons" / "meshex.py")
    assert "stl_readfile" in _text(TESTS / "test_08_addons/test_818_meshex.py")
    for rel in (
        "test_08_addons/test_818_meshex.py",
        "test_08_addons/test_820_openscad.py",
    ):
        text = _text(TESTS / rel)
        for name in ("is_installed", "get_openscad_path", "openscad.run", "export_ifcZIP"):
            assert name not in text, (rel, name)
