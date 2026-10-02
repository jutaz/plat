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

Measured with the dependency poisoned (`TTFont` / `linalg.np` replaced by a
raising stub): exactly the listed functions fail, every other test of those
files passes and is covered by the ordinary parity tests.

Verified NOT non-portable: test_539_npshapes.py has no QPainter/matplotlib test
(it only imports ezdxf.npshapes, numpy based, ported by test_npshapes_parity).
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
    "test_05_tools/test_515a_fonts_truetype.py": (
        "fontTools",
        [
            "test_get_font_measurement",
            "test_get_font_measurement_for_shx_fonts",
            "TestTrueTypeFont.test_space_width",
            "TestTrueTypeFont.test_text_width",
            "TestTrueTypeFont.test_text_width_ex",
            "TestTrueTypeFont.test_text_path",
            "TestTrueTypeFont.test_text_path_ex",
        ],
    ),
    "test_05_tools/test_523_text_size.py": (
        "fontTools",
        [
            "test_support_for_text_size",
            "test_mtext_size_for_height_0",
            "test_mtext_size_of_a_single_char",
            "test_mtext_size_of_a_string",
            "test_estimate_mtext_extents",
            "test_mtext_size_of_2_lines",
        ],
    ),
    "test_07_render/test_713_mleader_builder.py": (
        "fontTools",
        ["TestMultiLeaderMTextBuilder.test_set_content"],
    ),
    "test_07_render/test_714_mleader_render_engine.py": (
        "fontTools",
        ["TestRenderEngine.test_add_mtext_content"],
    ),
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
            "test_matrix_getter",
            "test_matrix_setter",
            "test_row",
            "test_set_row",
            "test_set_row_error",
            "test_col",
            "test_set_col",
            "test_set_col_error",
            "test_freeze_matrix",
            "test_transpose",
            "test_add",
            "test_iadd",
            "test_sub",
            "test_set_diag_below",
            "test_set_diag_iterable",
            "test_identity",
            "test_gauss_matrix_solver",
            "test_gauss_jordan_vector_solver",
            "test_gauss_jordan_matrix_solver",
            "test_gauss_jordan_inverse",
            "test_LU_decomposition_solve_matrix",
            "test_LU_decomposition_inverse",
            "test_tridiagonal_vector_solver",
            "test_tridiagonal_matrix_solver",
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
    "fontTools": [("fonts/ttfonts.py", "from fontTools.ttLib import TTFont")],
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


def test_fonttools_is_what_515a_and_523_measure():
    assert "fontTools" in _imports(SRC / "fonts" / "ttfonts.py")
    assert 'make_font("DejaVuSans.ttf"' in _text(
        TESTS / "test_05_tools/test_515a_fonts_truetype.py"
    )
    assert 'font="OpenSans-Regular.ttf"' in _text(
        TESTS / "test_05_tools/test_523_text_size.py"
    )


def test_numpy_matrix_storage_is_ndarray():
    np = pytest.importorskip("numpy")
    from ezdxf.math.linalg import Matrix

    assert "Matrix(" in _text(TESTS / "test_06_math/test_604_linalg.py")
    assert isinstance(Matrix([[1, 2], [3, 4]]).matrix, np.ndarray)


def test_539_has_no_qpainter_or_matplotlib_part():
    text = _text(TESTS / "test_05_tools/test_539_npshapes.py")
    assert "PySide6" not in text and "QPainter" not in text
    assert "matplotlib" not in text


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
    # the upstream tests call none of these entry points
    for rel in (
        "test_08_addons/test_818_meshex.py",
        "test_08_addons/test_820_openscad.py",
    ):
        text = _text(TESTS / rel)
        for name in ("is_installed", "get_openscad_path", "openscad.run", "export_ifcZIP", "readfile"):
            assert name not in text, (rel, name)
