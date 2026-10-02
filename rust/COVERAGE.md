# Python test suite -> Rust parity coverage map

Python (`src/ezdxf/`) is the oracle. A Rust-backed parity test lives in
`tests/test_rust_backend/` and compares the oracle with the Rust crates through
the JSON bridge. This file maps every Python test directory to those tests.

Status legend:

- **covered**: the behaviour the Python module tests is compared against Rust.
- **partial**: only a scoped subset is compared (scope stated in the parity
  test's docstring and in `README.md`).
- **not ported**: no Rust implementation and no parity test yet. This is work
  that remains, not a justified gap, unless the row says *non-portable*.

The goal (every module of the suite green against Rust) is **not reached**.
Whole-file load and write are in place; the math, tools, render and addon
layers are mostly not ported. The counts below are from
`find tests/<dir> -name 'test_*.py'`.

## Status update (commit 6e3489420, gate 1909 passed + cargo clean)

The status columns in the tables below pre-date several waves and are STALE.
The goal is still **not reached**. Added since those tables were written:
crates `dxf-edgeminer`, `dxf-acis` (SAT/SAB/entities/mesh/cache), `dxf-shapes`,
`dxf-path`, `dxf-render` (forms, mesh builders, menger/sierpinski), `dxf-addons`
(binpacking, genetic, pycsg, hpgl2 PE, drawing layout), `dxf-backends`
(hpgl2/json/svg/plotter, crc), `dxf-lldxf`, `dxf-fonts` (SHX/SHP, LFF),
`dxf-select` (select, zoom, edgesmith subset), `dxf-addons2` (acadctb, drawing
properties pure part); in `dxf-doc`: `Drawing::new`, layout core, query/groupby,
virtual layout, auditor subset, blkrefs, layer rename, xref (conflict + blocks);
in `dxf-entity`: entity ops, extents/disassemble/make_path, transform/explode.

Known non-portable (evidence in parity-test docstrings): TrueType metrics
(fontTools, 515a, TTF part of 523), matplotlib/Qt path tools (708c/708d),
CPython hash-seed ordering, Python object identity, numpy `Matrix`/`NumpySolver`.

Still open (uncovered or partial; no gap is yet documented as justified):
- test_07: 704/704a/712 dimension rendering, 713/714 mleader builder/render,
  715 hatching, 701 block creation, layout `render_*` parts of 703/707.
- test_08: 800, 802, 803, 804, 811a/b/c, 812, 813, 814, 815, 818 meshex,
  820 openscad, 807 loader, 810 RenderContext part, 823 `Page.from_dxf_layout`.
- test_04: 425, 429 xclip, 403/404b/409/411/413/415/422/426 collection APIs.
- test_02: 215 (angular/radial/ordinate dims), 216/217 dimension render, 229a/b,
  230a/b, 232a/b/d/e, 236, 237, 243, 247, 248 columns.
- test_00/01/05/06/10: 041 group_tags, 056, 141, 142, 114, 138, 508 read_zip,
  518, 658, 666, xref (535 beyond blocks), issues 557/574/589/873, 06 partials.

## Summary

| Python suite | Modules | Rust parity status |
|---|---|---|
| `test_00_dxf_low_level_structs` | 32 | tag/xtags/validator/front end covered, remaining modules not ported (per-module table below) |
| `test_01_dxf_entities` | 41 | mostly covered/partial |
| `test_02_dxf_graphics` | 71 | entity load/export/transform covered or partial, extras not ported |
| `test_03_dxf_layouts` | 13 | not ported as modules; layout loading covered indirectly |
| `test_04_dxf_high_level_structs` | 30 | sections covered, Drawing API modules not ported |
| `test_05_tools` | 48 | SAT codec only |
| `test_06_math` | 60 | covered/partial per-module table below (scoped gaps: 604 numpy `Matrix`/`NumpySolver`, 629 tuple-immutability, 658 `path.tools` half, prebuilt-`rtree` pass-through, `PassTroughUCS` angle queries) |
| `test_07_render` | 21 | not ported |
| `test_08_addons` | 28 | not ported |
| `test_09_cython_acceleration` | 6 | vec2/vec3 backends only |
| `test_10_issues` | 8 | not ported |
| whole-file (`readfile`/`write`) | repo DXF corpus | covered for the loadable, supported files, see below |

## Whole-file parity (Drawing track)

`test_drawing_parity.py` runs the 80 repository DXF files
(`examples_dxf/`, `integration_tests/data/`) through `ezdxf.readfile` and
`Drawing::load`:

- **Load**: TABLES, BLOCKS, ENTITIES and OBJECTS as exported after load are
  identical (length + sha256) on every file that Python loads and Rust
  supports (>= 64 files pinned). Python raises on 5 files; Rust raises the
  same exception type on those.
- **Write**: `Drawing::write_string` (ASCII, R12-R2018, fixed test metadata)
  equals `Drawing.write` on >= 64 files. Normalisation in the test:
  GROUP members and CLASS records are sorted, because Python iterates hash-seeded
  sets there.
- Rust reports `Unsupported` (skipped, not passed) for: pre-R2018 MTEXT XDATA
  columns (5 files), R13/R14 upgrade (4 files), `duplicate_handles`.

## test_00_dxf_low_level_structs

| Python module | Rust parity test | Status |
|---|---|---|
| 001_dxf_types | `test_tag_parity` | covered |
| 003_dxf_binary_tag | `test_tag_parity`, `test_frontend_parity` | partial |
| 011_codepage, 016_encoding, 056_special_string_decoding | `test_frontend_parity` | partial (undecodable bytes -> U+FFFD, see README) |
| 015_entity_structure_validator | `test_validate_parity` | covered |
| 040_tags | `test_text_parity` | covered |
| 042_tags_loader, 051_load_dxf_structure | `test_frontend_parity` (corpus + error paths) | covered |
| 050_extended_tags | `test_xtags_parity` | covered |
| 052_tag_writer | `test_text_parity` (ASCII) | partial (binary writer not ported) |
| 054_dxfattr | `test_ns_parity`, `test_pipeline_parity` | partial |
| 055_recover_loader | `test_frontend_parity` (recover01/02 error parity only) | partial |
| 012_crypt | `test_acis_parity` (SAT text codec) | partial |
| 053_embedded_object_tags | `test_drawing_parity` (MTEXT R2018 columns) | partial |
| 002, 004, 005, 010, 013, 014, 018, 019, 020, 021, 022, 023, 024, 041, 043, 057, 058 | none | not ported |

## test_01_dxf_entities

| Python module | Rust parity test | Status |
|---|---|---|
| 101_dxfnamespace | `test_ns_parity`, `test_pipeline_parity` | covered |
| 102_appdata, 103_reactors, 105_xdata, 110_dxfentity | `test_entity_parity` | covered |
| 104_extension_dict | `test_drawing_parity` (resolution on load/export) | partial |
| 111_unknown_dxf_entity | `test_field_parity`, `test_tablestyle_parity` (DXFTagStorage semantics) | partial |
| 112a_dxfgfx, 112b_dxfobj | entity lanes below | partial |
| 113_dxfclass, 405 | `test_classes_parity`, `test_struct_parity` | covered |
| 114_factory | `test_objects_section_parity` (type dispatch) | partial |
| 116_dictionary | `test_view_dict_parity` | covered |
| 117-124 table entries | `test_tables_parity`, `test_block_tables_parity`, `test_dimstyle_parity`, `test_appid_geodata_parity`, `test_view_dict_parity` | covered (scoped exclusions: complex LTYPE, layer transparency/XDATA, acad arrow blocks) |
| 125_image_def, 126_image_def_reactor | `test_imagedef_parity` | partial (IMAGEDEF<->IMAGE reactor binding needs a document, not ported) |
| 127_raster_variables, 129_xrecord, 130_id_buffer, 131_field_list, 132_layer_filter, 133_sun, 134_material, 135_geo_data, 136_vba_project, 137_sortentstable, 138_setup_visual_styles, 140_block_record | `test_field_parity`, `test_xrecord_parity`, `test_idbuffer_parity`, `test_fieldlist_parity`, `test_sun_parity`, `test_material_parity`, `test_appid_geodata_parity`, `test_struct_parity`, `test_visualstyle_parity`, `test_block_tables_parity` | covered |
| 143_spatial_filter | `test_miscobj_parity` | covered |
| 144_roundtrip_xrecord | `test_xrecord_parity`, whole-file round trip | covered |
| 115_new_empty_drawing, 128_pdf_definition, 139_user_record, 141_layer_vp_override, 142_copy_strategy | none | not ported |

## test_02_dxf_graphics

Covered or partial by an entity parity test (each docstring lists its scope):
200 line, 201 point, 202 circle, 203 arc, 204 shape, 205 solid, 206 text,
207 attdef, 208 attrib, 209 vertex + 210 polyline (`test_polyline_parity`),
211 viewport, 212 insert, 213 minsert (`test_insert_parity`), 214 block
(`test_blockseq_parity`), 215 dimension (linear/aligned only, plus
`test_tabledim_parity` for ARC_DIMENSION/LARGE_RADIAL_DIMENSION), 218 mesh
polyline, 219 generics, 220 lwpolyline (`_1` only), 221 ellipse, 222 xline,
223 ray, 224 group, 225 mtext, 226 spline, 227/228 mesh, 229a hatch,
230 image, 231 underlay, 232a/232b acis (SAT), 233 helix, 234 light,
235 leader, 236 multileader, 237 mline, 238 tolerance, 239 proxy graphic
(`test_drawing_parity` corpus), 240 arc dimension, 244 large radial dimension,
245 wipeout, 247 mtext columns R2018, 248 mpolygon, 252 acad proxy entity,
253 ole2frame (`test_miscobj_parity`).

Not ported: 210_polyline_explode/vertex_attributes/2, 216/217 dimlines
(render), 220_lwpolyline_2/3/explode, 226_spline_with_linear_segments,
229b/229c hatch extended and transformations, 230b image_in_layout_context,
231_underlay_2 (map_resources/xref cloning), 232c-e acis surface/copy/
transform, 241 hyperlink, 242 random_transform, 243 replace_entity,
246 spline_audit, 248_mtext_linked_columns_R2000_to_R2013 (XDATA columns),
249 boundary_paths, 250 virtual_boundary_path_entities, 251 upright,
254 get_font_name.

## test_03_dxf_layouts

Layout loading, block linking and entity spaces are exercised through
`test_blocks_section_parity`, `test_layout_parity` and `test_drawing_parity`.
The modules themselves (300 layout, 301, 302, 303, 304, 305, 306, 307 groupby,
308 query, 309 query_parser, 311, 312 virtual_layout, 313 redraw_order) have
no dedicated Rust parity test: **not ported**. Query/groupby are pure Python
API surface over entity lists and would sit above a Rust `Drawing` API that
does not exist yet.

## test_04_dxf_high_level_structs

| Python module | Rust parity test | Status |
|---|---|---|
| 401_headersection | `test_header_parity` | covered |
| 402_classessection, 405_classes | `test_classes_parity` | covered |
| 403_entity_database | `test_drawing_parity` (handles, seed) | partial |
| 404a_tables | `test_tables_section_parity` | covered |
| 404b_object_collections | `test_objects_section_parity`, `test_drawing_parity` | partial |
| 406_blocks_section | `test_blocks_section_parity` | covered (safe delete_block, block audit not ported) |
| 407_entity_section | `test_drawing_parity`, `test_blocks_section_parity` | covered |
| 408_objects_section | `test_objects_section_parity` | covered |
| 409_create_objects | `test_objects_section_parity` | partial |
| 411_acds_data | `test_drawing_parity` (SAB export from ACDSDATA) | partial |
| 413_dxfgroups | `test_idbuffer_parity`, `test_drawing_parity` | partial |
| 415_layout_management | `test_layout_parity`, `test_drawing_parity` | partial |
| 420_load_dxf_file, 422_drawing_object | `test_drawing_parity` (load + write) | partial |
| 425_limits_and_extents, 426_ezdxf_metadata | `test_drawing_parity` write test (fixed metadata) | partial (real clock/GUID metadata is nondeterministic and not compared) |
| 410_table, 412_rename_layer, 414, 416a/b, 417_bbox, 418_copy_entities, 421_new_drawings, 423_read_proe_r2004, 424_audit, 427_appsettings, 428_r12_name_translator, 429_xclip | none | not ported |

`424_audit` and `429_xclip`: audit walks live Python object graphs and reports
through `Auditor`; a Rust port needs the full `Drawing` mutation API first.
Not shown to be non-portable; it is queued behind the API.

## test_05_tools, test_07_render, test_08_addons, test_09, test_10

- `test_06_math` (partial): `test_vec2_parity`, `test_vec3_parity`,
  `test_mat4_parity` cover 602/603/605; `test_bulge_parity` covers 601;
  `test_construct2d_parity` covers the pure-float parts of 600, 609, 662, 663
  plus 606 (`convex_hull_2d`, incl. the `cx_set*` datasets)
  (`math_runner` bin in `dxf-math`); `test_construct_parity` covers 608, 613, 617
  and the mercator tools (incl. the 666 WGS84 roundtrips); `test_construct3d_parity` covers the vector-only part
  of 614 (incl. `BarycentricCoordinates`); `test_constructions_parity` covers 641, 642, 644, 646;
  `test_box_parity` 643; `test_arc_parity` 645; `test_bbox_parity` 640;
  `test_ucs_parity` 610/611 (OCS/UCS, vector parts);
  `test_ucs_passthrough_parity` covers 612 (angle queries out of scope:
  `PassTroughUCS` returns angles verbatim); `test_ellipse_parity`
  648/650 (ConstructionEllipse + module helpers; entity `transform` lane
  untouched) and 615 (`rytz_axis_construction`); `test_plane_parity`
  616/659/660 (Plane, split_polygon_by_plane, line/ray-polygon intersections);
  `test_face_normal_parity` covers 661 (`front_faces_intersect_face_normal`
  exact counts, `is_face_normal_pointing_outwards`, degenerate-normal
  errors; `round(v, 6)` via format/parse, probed identical to CPython);
  658 is split: its `construct3d` half (`inscribe_circle_tangent_length`,
  `bending_angle`) is already covered by `test_construct3d_parity`, the
  `ezdxf.path.tools` half (`chamfer`, `chamfer2`, `fillet`,
  `polygonal_fillet`) returns `Path` objects and stays **not ported**
  behind a future path lane;
  `test_ocstransform_parity` covers 647 (`OCSTransform`);
  `test_wcs_insert_parity` covers the `WCSTransform`/`InsertCoordinateSystem`
  remainder of `transformtools.py` (no dedicated `test_06_math` module); `test_euler_parity`
  covers 631 incl. `bspline()` (solved points at 1e-9, Gauss vs LAPACK);
  `test_linalg_parity` covers 604 (legacy gauss/LU/tridiagonal solvers,
  banded detect/compact/LU/solve, quadratic/cubic equations, binomial
  coefficient; the numpy-backed `Matrix` container and `NumpySolver` are
  **not ported**); `test_parametrize_parity` covers the pure `parametrize`
  helpers and knot generators behind 624 (t-vectors, arc distances, tangent
  estimators incl. the bezier-tridiagonal path, averaged/natural/double
  knots; `test_interp_parity` covers the 624 interpolation solvers
  (structure exact, solved geometry at tolerance: Gauss vs LAPACK
  ~1e-12); `test_bezier_parity`
  the Bezier3P/Bezier4P (3D) and cubic arc parts of 630/632 (Cython classes are
  the oracle); `test_beziern_parity` covers the generic 629 `Bezier`
  (2D/3D points, `t ** n` via C `pow`; tuple-immutability is Python API
  surface and is not ported). `test_construction_polyline_parity`
  covers 651 (`ConstructionPolyline`), 652 (`ApproxParamT` over the ported
  Bezier/BSpline samplers, incl. the non-normalized 652 twin) and 653
  (2D/3D polyline intersections, order-insensitive compare);
  `test_rtree_parity` covers 654 (`RTree` build/queries/`box_split`/
  leaf stats exactly; the three `avg_*` statistics at rel_tol=1e-9
  since the oracle uses exact rational `statistics` arithmetic);
  `test_dbscan_parity` covers 655 (well-separated/noise/duplicate
  fixtures at several radii/min_points, order-insensitive compare plus
  a shuffle-stability proof that the partition is pop-order
  independent; the prebuilt-`rtree` pass-through is out of scope);
  `test_kmeans_parity` covers 656 (`k_means` end to end at several
  seeds/k, both `average_*` helpers at rel_tol=1e-12, k-domain
  errors; seeds are pinned non-negative ints replicated through a
  CPython MT19937/`sample`/float+tuple-hash port unit-probed against
  the live oracle);
  `test_earcut_parity` covers 657 (exact triangle sequences for the
  2D driver incl. holes/Steiner/degenerate rings/all POLYGON_DATA0
  edge cases/seeded random shapes, plus the OCS-backed 3D wrapper);
  `test_greiner_hormann_parity` covers 619 (line_intersection unit cases,
  union/intersection/difference incl. the DATA_1094 regression, set-wise
  polygon compare);
  `test_clipping_parity` covers 618 (convex/rect/concave line+polyline
  paths, Cohen-Sutherland, intersection helpers, inverted-polygon
  construction) and the 664/665 line/polyline paths (polygon-polygon
  Greiner-Hormann 619 stays **not ported**);
- `test_05_tools`: `test_acis_parity` covers the SAT text codec of
  `529_acis_sat`; `test_tools_misc_parity` covers 500 (`DrawingUnits`,
  `PaperSpaceUnits`, `conversion_factor` incl. TypeError/ValueError
  paths, `unit_name`, `decode`), 501/502/525 (RGB/RGBA conversions,
  raw-color codec, transparency, ACI table, luminance) via a new
  `dxf-tools` crate + `tools_runner` bridge, 504
  (`suppress_zeros`) and 542 (`take2`, `pairwise`; the
  `close=True` identical-object skip is pinned oracle-side as
  non-portable); `test_binstream_parity` covers 510/511
  (`ByteStream`/`BitStream` full reader surface via op scripts, string
  codecs, DWG helpers, hex helpers; codec/error-name map in the test
  docstring); `test_calendar_parity` covers the 013 juliandate module
  (exact round-trips incl. the upstream second-preservation sweep),
  the document-free `handle` surface (generator op scripts,
  `safe_handle` without a doc) and the 518 guid shape (values are
  OS-random, pattern asserted both sides); `test_pattern_index_parity`
  covers 503 (`Index` incl. slice normalization) and 512 (ISO table
  loads, rotated/scaled patterns, .pat parsing, analyser queries);
  `test_mtext_tools_parity` covers 519/520/521 (editor op-scripts incl.
  int/float number kinds, paragraph `:g` formatting, bullet lists;
  full parser token streams with per-token context snapshots; caret
  decoding; custom initial parser contexts out of scope);
  `test_scanner_parity` covers 522 (the already-ported scanner's
  public surface incl. error paths);
  `test_text_helpers_parity` covers the document-free `tools/text.py`
  helpers (plain_text/fast_plain_mtext/plain_mtext, chunking, escaping,
  angle helpers, `scale_mtext_inline_commands`, `leading`);
  `test_edgeminer_parity` covers 546 (deposit, loops, chains, wrapping;
  set-order-dependent "any" results compared by canonical form; 547
  edgesmith needs entities, **not ported**);
  `test_acis_sat/sab/entities_parity` cover 529/530/531 (SAT/SAB codec,
  entity model, load/export; mesh 532 needs the `ezdxf.render` mesh
  builders, 545 needs a DXF Body entity — **not ported**);
  `test_npshapes_parity` / `test_clipping_portal_parity` cover 539/541
  (Cython scalar transforms are bit-exact; the pure-Python `np.matmul`
  fallback differs in ~390/400 random cases so it is isclose-only;
  `to_qpainter_path`/`to_matplotlib_path`/`orient_paths` out of scope);
  `test_difftags_parity`, `test_misc_tools_parity` cover 528 (difflib
  incl. autojunk), 534, 506, 509 (stream paths), 544 (`points()` only)
  and 527 (GfxAttribs validation/str/items; header/entity-bound parts
  **not ported**).
  Still **not ported**: fonts 515a-c/533/540, text layout 517, text size
  523, xref 535/536, zoom 516, reorder 513, 524, 526, 537, 543, 547.
- `test_07_render`, `test_08_addons`, `test_10_issues`: **not ported**.
- `test_09_cython_acceleration`: the Rust backend is wired through the vec2/
  vec3 parity tests only.

## Justified non-portable gaps

Only these have evidence today:

- Hash-seeded set iteration order (GROUP members, required CLASS records):
  Python output is not deterministic across runs, so the tests compare sorted
  order and Rust writes a deterministic order.
- `write` with the real clock/GUID: output differs on every call by design;
  compared only with `options.write_fixed_meta_data_for_testing`.
- Lone-surrogate `surrogateescape` decoding and integers beyond `i64`: Rust
  strings/ints cannot hold them (README "Known divergences").
- `matplotlib`/`PySide` path tools (`708c`, `708d`) depend on GUI/plotting
  libraries that have no Rust counterpart in the port.

## Non-portable gaps (evidence)

Executable evidence: `tests/test_rust_backend/test_nonportable_evidence.py`
(AST scan of the upstream tests and ezdxf sources, existence of every listed
function). "Depends" was measured by poisoning the dependency (`TTFont` /
`ezdxf.math.linalg.np` replaced by a raising stub) and running the upstream
file: exactly the listed functions fail, all others pass and are ported.

| Upstream file | Dependency | Test functions that need it | Rest of the file |
|---|---|---|---|
| `test_515a_fonts_truetype.py` | `fontTools.ttLib.TTFont` | `test_get_font_measurement`, `test_get_font_measurement_for_shx_fonts`, `TestTrueTypeFont.*` (5) | font tables / `FontFace` / `FontMeasurements` / `MonospaceFont` pass without it |
| `test_523_text_size.py` (TTF part) | `fontTools` (`OpenSans-Regular.ttf` via `make_font`) | `test_support_for_text_size`, `test_mtext_size_for_height_0`, `..._of_a_single_char`, `..._of_a_string`, `test_estimate_mtext_extents`, `test_mtext_size_of_2_lines[x2]` | `text_size` with `MonospaceFont` (ported) |
| `test_708c_matplotlib_path_tools.py` | `matplotlib.path.Path` (`importorskip`, whole file) | all 6 `TestNumpyPath2dToMatplotlibPath.*` | `test_orient_paths` is pure `npshapes.orient_paths` (see `test_backends_json_parity`) |
| `test_708d_qpainter_path_tools.py` | `PySide6` QPainterPath (`importorskip`, whole file) | all 6 `TestNumpyPath2dToQPainterPath.*` | none |
| `test_539_npshapes.py` | none | none: the file has no QPainter/matplotlib test (claim "qpainter part" is false); portable, covered by `test_npshapes_parity` | all |
| `test_604_linalg.py` | `numpy.ndarray` storage of `linalg.Matrix` / `NumpySolver` | 24 tests using `Matrix` (getter/setter/row/col/freeze/transpose/add/sub/diag/identity, matrix solvers, tridiagonal) | `test_gauss_vector_solver`, `test_LU_decomposition_solve_vector`, `test_determinant` pass without numpy; legacy solvers ported by `test_linalg_parity` |
| `test_815_dxf_browser.py` | `PySide6` (`importorskip`, whole file) | `TestDXFTagsModel.*` (3), `test_setup_dxf_structure_model` (Qt models) | data model, tag compiler, history, search index ported by `test_addons_browser_parity` |
| `test_803_entities_to_code.py` | `black` | none: upstream tests never call `black()` / `black_code_str()`; only `Code.black_code_str` itself is unported | all ported |
| `test_818_meshex.py`, `test_820_openscad.py` | `zipfile` / `subprocess` + external OpenSCAD | none: upstream tests never call `export_ifcZIP`, `*_readfile`, `openscad.run/is_installed` | all ported (`test_addons_meshex_openscad_parity`) |

Regex relations (`?`, `!?`, test_308/309) are no longer a gap: Python `re` is
reimplemented as `dxf_tools::pure_tools::pyre` (backtracking engine, `re.match`
semantics, `$` appended like ezdxf does) and compared with `re` on ~700 generated
pattern/text sets in `test_query_regex_parity`. `\d` is ASCII-only in Rust.
