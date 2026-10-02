# Python test suite -> Rust parity coverage map

Python (`src/ezdxf/`) is the oracle. A Rust-backed parity test lives in
`tests/test_rust_backend/` and compares the oracle with the Rust crates through
the JSON bridge. This file maps every upstream test file under
`tests/test_00_dxf_low_level_structs` .. `tests/test_10_issues` to those tests.

## Current state

- Gate at commit `1d2779a89` (wave 12): **2656 pytest passed**, cargo clean.
- About 290 parity files in `tests/test_rust_backend/` (~2650 parity tests,
  12 waves). Naming: the "Parity test" column gives `<name>` for
  `tests/test_rust_backend/test_<name>_parity.py` (two exceptions are spelled
  out in full).
- Workspace crates (`ls rust/crates`, 23): `dxf-acis`, `dxf-addons`,
  `dxf-addons2`, `dxf-addons3`, `dxf-addons4`, `dxf-addons5`, `dxf-backends`,
  `dxf-codec`, `dxf-dimrender`, `dxf-doc`, `dxf-drawing`, `dxf-edgeminer`,
  `dxf-entity`, `dxf-fonts`, `dxf-lldxf`, `dxf-math`, `dxf-mleader`,
  `dxf-path`, `dxf-render`, `dxf-select`, `dxf-shapes`, `dxf-textlayout`,
  `dxf-tools`.
- Every upstream test file now has a Rust parity counterpart except the three
  files listed as non-portable (708c, 708d, 423). Remaining holes are listed in
  "Remaining gaps".

Status legend (counted per upstream test *file*):

- **covered**: every portable behaviour the file tests is compared against Rust.
  Items that cannot be ported (see "Non-portable gaps") may be excluded and are
  named in the notes; `covered (np subset)` marks files where an evidence-backed
  non-portable subset exists.
- **partial**: a parity test exists, but its docstring or an audit lists
  portable parts that are not compared. The notes say which.
- **non-portable**: the whole file depends on a library or file with no Rust
  counterpart; evidence is linked in "Non-portable gaps (evidence)".

Confidence: the mapping comes from parity docstrings (which name the upstream
file and list what is not ported) plus the heuristic audits
`.scratch/audit2_00_05.md` and `.scratch/audit2_06_10.md`. Those audits are
token matching, not per-assertion proof. They predate wave 12, so some of
their gaps (tag writer 052, loader 042/053, copy/factory, doc misc3) are now
closed and are listed as covered here.

## Summary

| Python suite | Files | covered | partial | non-portable |
|---|---|---|---|---|
| `test_00_dxf_low_level_structs` | 32 | 29 | 3 | 0 |
| `test_01_dxf_entities` | 41 | 38 | 3 | 0 |
| `test_02_dxf_graphics` | 71 | 69 | 2 | 0 |
| `test_03_dxf_layouts` | 13 | 13 | 0 | 0 |
| `test_04_dxf_high_level_structs` | 30 | 24 | 5 | 1 |
| `test_05_tools` | 48 | 43 (2 np subset) | 5 | 0 |
| `test_06_math` | 60 | 60 (1 np subset) | 0 | 0 |
| `test_07_render` | 21 | 16 | 3 | 2 |
| `test_08_addons` | 28 | 25 (1 np subset) | 3 | 0 |
| `test_09_cython_acceleration` | 6 | 6 | 0 | 0 |
| `test_10_issues` | 8 | 7 | 1 | 0 |
| **Total** | 358 | 330 | 25 | 3 |

## Whole-file parity (Drawing track)

`test_drawing_parity.py` runs the repository DXF files
(`examples_dxf/`, `integration_tests/data/`) through `ezdxf.readfile` and
`Drawing::load`:

- **Load**: TABLES, BLOCKS, ENTITIES and OBJECTS as exported after load are
  identical (length + sha256) on every file that Python loads and Rust
  supports. Python raises on 5 files; Rust raises the same exception type.
- **Write**: `Drawing::write_string` (ASCII, R12-R2018, fixed test metadata)
  equals `Drawing.write`. GROUP members and CLASS records are sorted in the
  test because Python iterates hash-seeded sets there.
- Rust reports `Unsupported` (skipped, not passed) for: pre-R2018 MTEXT XDATA
  columns, R13/R14 upgrade, `duplicate_handles`.
- `test_drawing_new_write_parity.py` compares `ezdxf.new(version)` + `write()`
  text exactly for every version.

## test_00_dxf_low_level_structs

| Upstream module | Parity test(s) | Status | Notes |
|---|---|---|---|
| 001_dxf_types | tag | covered | |
| 002_dxf_vertex | lldxf_tags | covered | |
| 003_dxf_binary_tag | lldxf_loader_api | covered | |
| 004_dxf_value | lldxf_tags | covered | |
| 005_packed_tags | lldxf_packed | covered | |
| 010_binary_data | lldxf_smallmods | covered | |
| 011_codepage | lldxf_smallmods | covered | |
| 012_crypt | acis, gfx_acis | partial | no dedicated test; the SAT text codec uses `crypt` and is compared indirectly |
| 013_juliandate | calendar | covered | |
| 014_multi_tags_text | lldxf_tags | covered | |
| 015_entity_structure_validator | validate | covered | audit2 flags 7 xdata/appdata-structure cases as unverified |
| 016_encoding | lldxf_tags_api | covered | lone-surrogate `surrogateescape` is non-portable |
| 018_handle | calendar | partial | `HandleGenerator` next/str/seed; copy/reset ops not in the script (audit2) |
| 019_complex_line_type | lldxf_ltype, table_entries_more | covered | |
| 020_validators_and_fixer | lldxf_validator | covered | |
| 021_fix_line_coordinates | lldxf_tags | covered | |
| 022_set_flag_state | lldxf_tags | covered | |
| 023_fix_invalid_located_group_codes | lldxf_smallmods, lldxf_recover | covered | |
| 024_render_tag | lldxf_tags | covered | |
| 040_tags | lldxf_tags_api, text | covered | |
| 041_group_tags | lldxf_group_encoding (+ `lldxf_group_encoding_text` fixture) | covered | |
| 042_tags_loader | lldxf_loader_api | covered | |
| 043_filter_invalid_point_codes | lldxf_tags | covered | |
| 050_extended_tags | lldxf_xtags_api, xtags | covered | |
| 051_load_dxf_structure | frontend, addons_browser | partial | corpus + error paths and browser use; the 8 upstream fixtures are not individually mapped |
| 052_tag_writer | lldxf_tagwriter, text | covered | `BinaryTagWriter` is not tested upstream |
| 053_embedded_object_tags | lldxf_loader_api | covered | |
| 054_dxfattr | lldxf_smallmods | covered | |
| 055_recover_loader | lldxf_recover | covered | every upstream assertion is a case |
| 056_special_string_decoding | lldxf_group_encoding | covered | lone surrogates non-portable |
| 057_group_code_mapping | lldxf_tags | covered | |
| 058_json_tags | lldxf_tags, lldxf_smallmods | covered | |

## test_01_dxf_entities

| Upstream module | Parity test(s) | Status | Notes |
|---|---|---|---|
| 101_dxfnamespace | ns, pipeline, entity_more | partial | callbacks/setter events need a live entity (ns docstring); `if_fast_load_*` and `export_dxf_attribute` unverified |
| 102_appdata | entity_more, entity | covered | |
| 103_reactors | entity_more, entity | covered | |
| 104_extension_dict | extension_dict_api | covered | all 13 tests |
| 105_xdata | xdata_api | covered | |
| 110_dxfentity | entity, entity_more, dxfentity_more | covered | `is` identity asserts non-portable |
| 111_unknown_dxf_entity | field, tablestyle, objects_section | partial | DXFTagStorage load/export only; `wrapped_mtext_*`, `virtual_entities` protocol unverified |
| 112a_dxfgfx, 112b_dxfobj | dxfgfx_api | covered | `is` identity asserts non-portable |
| 113_dxfclass | classes, struct | covered | |
| 114_factory | entity_factory | covered | |
| 115_new_empty_drawing | drawing_new_write, doc_misc_leftovers | covered | whole new-drawing text compared per version |
| 116_dictionary | dictionary_api, view_dict | covered | |
| 117_layer_table_entry | tables, table_entries_more | covered | |
| 118_appid_table_entry | appid_geodata, tables_section | covered | |
| 119_ucs_table_entry | block_tables, tables_section | covered | |
| 120_style_table_entry | tables, table_entries_more | covered | `Textstyle.make_font` (host font lookup) not ported |
| 121_ltype_table_entry | tables, table_entries_more | covered | |
| 122_vport_table_entry | block_tables | covered | |
| 123_view_table_entry | view_dict | covered | |
| 124_dimstyle_table_entry | dimstyle, entity_doc_binding | partial | handles and load/export; `set_text_format`, `set_dimline_format`, `set_extline_format` helpers unverified (audit2) |
| 125_image_def, 126_image_def_reactor | imagedef, image_doc, entity_doc_binding | covered | |
| 127_raster_variables | field, struct | covered | |
| 128_pdf_definition | imagedef | covered | |
| 129_xrecord | xrecord | covered | |
| 130_id_buffer | idbuffer, object_registry | covered | |
| 131_field_list | fieldlist, entity_doc_binding | covered | |
| 132_layer_filter | fieldlist, object_registry | covered | |
| 133_sun | sun | covered | |
| 134_material | material | covered | |
| 135_geo_data | appid_geodata, object_registry, geodata_xml | covered | DOCTYPE internal subsets in GEODATA XML not ported (geodata_xml docstring) |
| 136_vba_project | struct, object_registry | covered | |
| 137_sortentstable | xrecord, entity_doc_binding | covered | |
| 138_setup_visual_styles | visual_styles_setup, visualstyle | covered | |
| 139_user_record | entity_ops_misc | covered | |
| 140_block_record | block_tables | covered | |
| 141_layer_vp_override | layer_vp_override | covered | |
| 142_copy_strategy | entity_copy_strategy | covered | |
| 143_spatial_filter | miscobj, xclip | covered | |
| 144_roundtrip_xrecord | roundtrip_xrecord, xdata_api | covered | |

## test_02_dxf_graphics

| Upstream module | Parity test(s) | Status | Notes |
|---|---|---|---|
| 200_line | line | covered | |
| 201_point | point_arc | covered | |
| 202_circle | circle | covered | |
| 203_arc | point_arc | covered | |
| 204_shape | shape | covered | |
| 205_solid | solid, miscobj | covered | 3DFACE via miscobj |
| 206_text | text_entity, gfx_misc_entities | covered | |
| 207_attdef, 208_attrib | attrib, gfx_misc_doc2 | covered | embedded MTEXT via gfx_misc_doc2 |
| 209_vertex | polyline, polyline_api | covered | |
| 210_polyline_1/2/explode/vertex_attributes | polyline, polyline_api, entity_ops_polyline | covered | |
| 211_viewport | viewport, viewport_api | covered | |
| 212_insert | insert | covered | |
| 213_minsert | insert, blocks_section | partial | MINSERT marker/load/export; `mcount`, spacing and attribute transformation tests unverified |
| 214_block | blockseq | covered | malformed BLOCK/ENDBLK fixtures unverified |
| 215_dimension | dimension, render_dimension, render_dimension_doc | covered | |
| 216_dimlines_R12, 217_dimlines_R2000 | render_dimension, render_dimension_radial, render_dimension_doc | covered | |
| 218_poly_line_mesh_face | polyline_api | covered | |
| 219_dxf_r2000_generics | doc_misc3 | covered | |
| 220_lwpolyline_1 | lwpolyline | covered | |
| 220_lwpolyline_2/3/explode | lwpolyline, entity_ops_polyline | covered | |
| 221_ellipse, 222_xline, 223_ray | ellipse_xline | covered | |
| 224_group | idbuffer, doc_collections, doc_layouts_groups | covered | |
| 225_mtext | mtext, gfx_misc_entities | covered | |
| 226_spline, 226_spline_with_linear_segments | spline, gfx_misc_entities, gfx_misc_doc2 | covered | |
| 227_mesh_packed_data | entity_more, mesh | covered | |
| 228_mesh | mesh, gfx_misc_entities, gfx_misc_doc | covered | |
| 229a_hatch_dxf_interface, 229b_hatch_extended | hatch, hatch_doc | covered | pattern line coordinates compare count + z only (oracle jitters the origin randomly) |
| 229c_hatch_transformations | explode_transform, entity_ops_hatch | partial | entity-level transform only; `edge_path_transform_interface` and OCS/WCS mirror tests unverified |
| 230a, 230b image | image, image_doc | covered | |
| 231_underlay, 231_underlay_2 | underlay, image_doc | covered | |
| 232a add_acis, 232b export, 232c surface | acis, acis_doc, gfx_acis | covered | |
| 232d acis_copy, 232e acis_transform | acis_doc | covered | `copy.sat is SAT` identity non-portable |
| 233_helix | helix | covered | |
| 234_light | light | covered | |
| 235_leader | leader, gfx_misc_doc2 | covered | |
| 236_multileader | multileader, gfx_mleader_mline | covered | |
| 237_mline | mline, mline_api, gfx_mleader_mline | covered | |
| 238_tolerance | tolerance | covered | |
| 239_proxy_graphic | proxygraphic | covered | |
| 240_arc_dimension, 244_large_radial_dimension | tabledim, render_dimension_radial | covered | LARGE_RADIAL_DIMENSION has no renderer in the oracle |
| 241_hyperlink | entity_ops_misc | covered | |
| 242_random_transform | explode_transform | covered | deterministic matrices instead of random ones |
| 243_replace_entity | replace_entity | covered | |
| 245_wipeout | wipeout, image_doc | covered | `add_wipeout([])` (infinite extents) cannot cross JSON |
| 246_spline_audit, 254_get_font_name | spline_audit | covered | |
| 247_mtext_columns_R2018, 248_mtext_linked_columns | mtext_columns_mpolygon | covered | entity registry checks via entity_factory |
| 248_mpolygon | mpolygon, mtext_columns_mpolygon | covered | |
| 249_boundary_paths | entity_ops_hatch, entity_more | covered | |
| 250_virtual_boundary_path_entities, 251_upright | entity_ops_upright | covered | |
| 252_acad_proxy_entity | acad_proxy | covered | |
| 253_ole2frame | miscobj | covered | |

## test_03_dxf_layouts

| Upstream module | Parity test(s) | Status | Notes |
|---|---|---|---|
| 300_layout | layout_core_layouts, layout_core_blockref, layouts_leftovers | covered | |
| 301_add_gfx_to_layout | layout_core_entities, layout_core_blockref | covered | `post_bind_hook` (user DXFGraphic subclass) non-portable |
| 302_block_references | layout_core_blockref, layout_core_attribs, layout_core_entities | covered | |
| 303_auto_block_references | layout_core_blockref, layout_core_attribs | covered | |
| 304_new_entity_space | layout_core_layouts | covered | |
| 305_copy_and_move_entity_to_layout, 306_copy_linked_entities | layout_core_entities, layout_core_layouts | covered | |
| 307_groupby, 308_query | layout_query | covered | `filter(lambda)` replaced by a `dxftype` filter (cannot cross the bridge) |
| 309_query_parser | pure_tools, query_regex | covered | `\d` is ASCII-only in the Rust regex engine |
| 311_add_foreign_entity, 313_redraw_order | layout_core_xdict | covered | |
| 312_virtual_layout | layout_query, doc_misc3 | covered | |

## test_04_dxf_high_level_structs

| Upstream module | Parity test(s) | Status | Notes |
|---|---|---|---|
| 401_headersection | header | covered | custom properties, validators, corpus round trip |
| 402_classessection | classes | covered | |
| 403_entity_database | doc_collections | covered | |
| 404a_tables | tables_section | partial | layer/ltype/style/etc. covered; `Textstyles` shape-file ops (add/get/find/discard_shape_files, ~9 tests) have no parity case (audit2) |
| 404b_object_collections | doc_collections | covered | |
| 405_classes | classes | covered | |
| 406_blocks_section | blocks_section, doc_misc_leftovers | covered | |
| 407_entity_section | blocks_section, drawing | covered | |
| 408_objects_section | objects_section, doc_misc_leftovers | covered | |
| 409_create_objects | doc_collections | covered | |
| 410_table | tables_section | partial | `create_vport_table`, invalid table entry load unverified |
| 411_acds_data | acds | covered | |
| 412_rename_layer | doc_layer_rename | covered | |
| 413_dxfgroups, 415_layout_management | doc_layouts_groups | covered | |
| 414_block_reference_content | explode_doc, explode_insert, issue_414_1078 | partial | rotated/stretched curves, `skipped_entities_callback`, `virtual_entities_from_block_ref_*` unverified |
| 416a_disassemble, 416b_recursive_decompose | extents_all, primitives_more, extents_polyline_more | partial | TEXT/MTEXT TrueType metrics, fit-point SPLINE not covered (extents_all docstring) |
| 417_bbox | bbox_cache, extents_all | covered | |
| 418_copy_entities | doc_misc3, layout_core_xdict | covered | |
| 420_load_dxf_file, 421_new_drawings | drawing, doc_misc_leftovers, drawing_new_write | covered | |
| 422_drawing_object, 426_ezdxf_metadata | doc_drawing_object | covered | `TESTCOPY` fixture unused upstream |
| 423_read_proe_r2004 | doc_misc_leftovers (documents the gap) | non-portable | needs `ProE_AC1018.dxf` (external file, `EZDXF_TEST_FILES` empty) |
| 424_audit | audit | covered | every test_424 case ported |
| 425_limits_and_extents | limits_extents | covered | |
| 427_appsettings | drawing_new_appsettings | covered | |
| 428_r12_name_translator | pure_tools | covered | |
| 429_xclip | xclip | covered | |

## test_05_tools

| Upstream module | Parity test(s) | Status | Notes |
|---|---|---|---|
| 500_units | tools_misc | covered | |
| 501_truecolor, 502_raw_color, 525_transparency | tools_misc | covered | |
| 503_indexing, 512_pattern | pattern_index | covered | |
| 504_suppress_zeros, 542_itertools | tools_misc | covered | `take2(close=True)` identity skip is non-portable |
| 506_version, 509_comments, 534_dwg_info | misc_tools | covered | |
| 508_read_zip | readzip | covered | |
| 510_byte_stream, 511_bit_stream | binstream | covered | |
| 513_reorder_entities | pure_tools | covered | |
| 514_text | text_helpers, textline, mtext_tools | partial | only the `MonospaceFont` path; TrueType metrics are non-portable |
| 515a_fonts_truetype | fonts_tables | covered (np subset) | 7 `fontTools` tests non-portable ([evidence](#non-portable-gaps-evidence)) |
| 515b_fonts_shapefiles, 515c_fonts_lff | fonts_manager, fonts_shapefile, fonts_lff | covered | |
| 516_zoom | zoom | partial | VIEWPORT as zoom content and stateful zoom sequences not covered (zoom docstring) |
| 517_text_layout | text_layout, lldxf_layout | covered | |
| 518_header_guid | wgs84_guid, calendar | covered | GUID is OS-random: pattern asserted both sides |
| 519_mtext_editor, 520_mtext_context, 521_mtext_parser | mtext_tools, scanner | covered | |
| 522_text_scanner | scanner | covered | |
| 523_text_size | fonts_tables, textline | covered (np subset) | TTF `OpenSans` tests non-portable |
| 524_block_reference_manager | doc_blkrefs, render_dimension_doc | covered | |
| 526_explode | explode_insert, render_dimension_doc | covered | |
| 527_gfxattribs | misc_tools, tools_leftovers2 | covered | |
| 528_difftags | difftags | covered | |
| 529_acis_sat, 530_acis_sab, 531_acis_entities | acis_sat, acis_sab, acis_entities | covered | entity-graph cycles/AttributeError paths documented as not mirrored |
| 532_acis_mesh | acis_mesh, acis_entities, render_leftovers | partial | `from_dxf_entity` (needs DXF entities) not covered; audit2 lists `non_manifold_detection` / `for_partner_coedges` as unverified |
| 533_shapefiles, 540_lff_parser | fonts_shapefile, fonts_lff | covered | |
| 535_xref_basic | xref_basic, xref_entities, xref_more, xref_remainder | covered | |
| 536_xref_conflict | xref_conflict, xref_ops | covered | |
| 537_transform | explode_transform | covered | |
| 538_scale_mtext_inline_commands | text_helpers | covered | |
| 539_npshapes | npshapes | covered | no QPainter/matplotlib test in the file |
| 541_clipping_portal | clipping_portal, tools_gaps | covered | |
| 543_select | select | covered | |
| 544_revcloud | misc_tools | partial | `points()` only; `add_entity`/`is_revcloud` need a layout |
| 545_acis_cache | acis_mesh, tools_gaps | covered | |
| 546_edgeminer | edgeminer | covered | set-order results compared canonically |
| 547_edgesmith | edgesmith, tools_leftovers2 | partial | edge helpers, chain/lwpolyline, loops covered; audit2 lists `create_polyline2d`, `create_path`, closed-ellipse cases as unverified |

## test_06_math

| Upstream module | Parity test(s) | Status | Notes |
|---|---|---|---|
| 600_base, 606_convexhull, 609_point_on_line, 662_is_convex_polygon_2d | construct2d | covered | |
| 601_bulge | bulge | covered | |
| 602_vec3 | vec3, math_more | covered | |
| 603_vec2 | vec2 | covered | |
| 604_banded_matrix | linalg | covered | |
| 604_linalg | linalg | covered (np subset) | 24 tests on numpy `Matrix`/`NumpySolver` non-portable ([evidence](#non-portable-gaps-evidence)) |
| 605_matrix44 | mat4, cython_matrix44 | covered | |
| 607_perlin_noise | perlin, perlin_more | covered | |
| 608, 613, 617 | construct, math_cython | covered | |
| 610_ocs, 611_ucs | ucs, math_more | covered | |
| 612_ucs_pass_trough | ucs_passthrough, math_more | covered | |
| 614_construct_3d, 663_is_axes_aligned_rectange | construct3d, math_leftovers | covered | |
| 615_rytz_axis, 648_construction_ellipse, 650_elliptic_arc_span | ellipse | covered | |
| 616_plane, 659, 660 | plane | covered | |
| 618_clipping | clipping, clipping_edge_touch | covered | |
| 619_greiner_hormann | greiner_hormann | covered | |
| 620_knot, 627_bspline_basis | bspline | covered | |
| 621_bspline | bspline_curve, bspline_more | covered | `from_nurbs_python_curve` needs optional `geomdl` (not installed) |
| 622_bsplineu, 623_rbspline | bspline_factories, bspline_more | covered | |
| 624_global_bspline_interpolation | interp, parametrize | covered | Gauss vs LAPACK: structure exact, solved geometry ~1e-12 |
| 626_local_bspline_interpolation | local_cubic | covered | |
| 628_bspline_tools | bspline_tools | covered | |
| 629_bezier | beziern | covered | tuple-immutability test is Python API surface |
| 630a, 630b, 632_bezier3p | bezier, math_leftovers | covered | |
| 631_euler_spiral | euler | covered | |
| 640_bbox | bbox | covered | |
| 641_construction_ray, 642_line, 644_circle, 646_offset_vertices_2d | constructions | covered | |
| 643_construction_box | box | covered | |
| 645_construction_arc | arc, math_more | covered | |
| 647_transform_tools | ocstransform, wcs_insert | covered | |
| 651, 652, 653 | construction_polyline | covered | |
| 654_rtree | rtree | covered | `avg_*` stats at rel_tol=1e-9 |
| 655_dbscan | dbscan | covered | prebuilt-`rtree` argument pass-through out of scope |
| 656_k_means | kmeans | covered | CPython MT19937/hash replicated |
| 657_mapbox_earcut | earcut | covered | |
| 658_bevel_tools | path_bevel, construct3d | covered | |
| 661_is_face_normal_pointing_outwards | face_normal | covered | |
| 664, 665 clipping polygons | clipping_polygons, clipping | covered | |
| 666_wgs84_transform | wgs84_guid, math_cython | covered | |

(Grouped rows count one per upstream file; the 60 files of this directory are
all represented above.)

## test_07_render

| Upstream module | Parity test(s) | Status | Notes |
|---|---|---|---|
| 701_arrows | render_small_arrows, layout_api | covered | `ARROWS.create_block` via layout_api |
| 702_render_forms | forms, render_more | covered | |
| 703_mesh_builder | mesh_builder, render_meshbuilder_more, render_leftovers, menger | covered | |
| 704_render_linear_dimension, 704a_render_measurement_text | render_dimension | covered | |
| 705_shape, 706_random_path, 709_linetype_renderer | render_small_core | covered | |
| 707_trace | render_small_trace, render_leftovers | covered | |
| 708a_path | path_core, path_user_data_hatch, path_hatch_state, path_entity_convert | partial | audit2: `converter.from_hatch_polyline_path` (2 tests) has no direct token; `from_hatch_boundary_path` polyline/edge paths are covered |
| 708b_path_tools | path_tools, path_entity_convert | covered | |
| 708c_matplotlib_path_tools | none | non-portable | `matplotlib` ([evidence](#non-portable-gaps-evidence)); `orient_paths` ported in backends_json |
| 708d_qpainter_path_tools | none | non-portable | `PySide6` ([evidence](#non-portable-gaps-evidence)) |
| 708e_path_shapes | path_shapes | covered | |
| 708f_path_nesting | path_nesting | covered | |
| 711_points | render_small_point | covered | |
| 712_render_curved_dimension | render_dimension, render_more | covered | `detect_closer_defpoint` in render_more |
| 713_mleader_builder, 714_mleader_render_engine | render_mleader | partial | MTEXT builds with a non-monospace (TrueType) style answer `Unsupported`; only the `*monospace` style is compared; `add_leader_line` not exercised upstream |
| 715_hatching | render_hatching, render_more | covered | random `jiggle_origin` and `terminate` callback not ported |
| 715_issue_747_explode_3d_dim | render_dimension_doc | covered | |

## test_08_addons

| Upstream module | Parity test(s) | Status | Notes |
|---|---|---|---|
| 800_mtext_surrogate | addons_mtext_surrogate, mtxpl | covered | `__getitem__` of method names has no JSON form |
| 801_r12spline | addons_r12spline, addons_more | covered | |
| 802_table_painter | addons_tablepainter | covered | |
| 803_entities_to_code | addons_dxf2code | covered | `black()` not called by upstream tests |
| 804_importer | addons_importer | covered | |
| 805_pycsg | addons_pycsg | covered | |
| 806_acadctb | addons2_acadctb | covered | Rust CTB/STB writer uses stored deflate: compared by header + decompressed body |
| 807_dwg_loader_basics | addons_dwg_loader, backends_crc | covered | `skip_next_if` `eval()` supports a subset only |
| 810_drawing_properties | addons2_properties, drawing_context | covered | |
| 811a_drawing_frontend | drawing_frontend_draw, drawing_frontend_draw2, drawing_frontend | partial | TrueType TEXT/MTEXT, IMAGE pixel loading, VIEWPORT status>1 content raise `NotImplementedError`/`Unsupported` in Rust |
| 811b_drawing_recorder | drawing_recorder | partial | `test_2d_text_as_filled_paths` (TrueType) non-portable; `is` asserts excluded |
| 811c_viewport_processing | drawing_recorder | covered | |
| 812_drawing_graphic_proxy | drawing_frontend, proxygraphic, issue_873 | covered | |
| 813_geo_interface | addons_geo | covered | edge-path hatch branch and SPLINE fit points not in the spec format |
| 814_text2path | addons_text2path, text2path_entities | partial | stroke fonts and `*monospace` only; TrueType outlines and TrueType hatches non-portable |
| 815_dxf_browser | addons_browser | covered (np subset) | Qt models non-portable ([evidence](#non-portable-gaps-evidence)) |
| 816_bin_packing | addons_binpacking, addons_more | covered | |
| 817_genetic_algorithm | addons_genetic, addons_more | covered | `time.perf_counter` options not ported |
| 818_meshex, 820_openscad | addons_meshex_openscad | covered | zip/subprocess functions not called by upstream tests |
| 819_menger_sponge | menger | covered | `render` out of scope, geometry compared |
| 821_hpgl2, 821_hpgl2_polygon_encoded | backends_hpgl2, addons_hpgl2_pe | covered | |
| 823_drawing_layout | addons_layout, drawing_layout_page | covered | |
| 824_svg_drawing_backend | backends_svg, backends_more | covered | |
| 825_hpgl2_drawing_backend | backends_hpgl2_drawing, backends_more | covered | |
| 826_custom_json_backend, 827_geojson_backend | backends_json, backends_more | covered | |

## test_09_cython_acceleration

| Upstream module | Parity test(s) | Status | Notes |
|---|---|---|---|
| 901_acc_vec2, 902_acc_vec3, 905_acc_bezier3p | math_cython, vec2, vec3, bezier | covered | |
| 903_acc_matrix44 | cython_matrix44, mat4 | covered | |
| 904_acc_bezier4p | cython_bezier4p, bezier | covered | |
| 906_acc_bspline | bspline_more | covered | |

## test_10_issues

| Upstream module | Parity test(s) | Status | Notes |
|---|---|---|---|
| issue_414, issue_1078 bbox_calculation | issue_414_1078 | covered | |
| issue_557_reload_dimension_text_style | issue_557 | covered | |
| issue_574_flattening_error | issue_574 | covered | |
| issue_589_incorrect_virtual_face3d | issue_589 | covered | |
| issue_749_text_layout | issue_749, mtxpl | partial | MTEXT token stream and `*monospace` explode compared; the 7-entity count needs TrueType widths |
| issue_873_circle_inverted_normal | issue_873 | covered | |
| issue_1284_spline_knot_imprecision | addons_bspline_1284 | covered | |

## Remaining gaps

Portable work still not compared (from the table above and the heuristic
audits `.scratch/audit2_00_05.md`, `.scratch/audit2_06_10.md`; audit items are
unverified per assertion and may be false positives):

- 404a: `Textstyles` shape-file API (`add_shape_file`, `get_shape_file`,
  `find_shape_file`, `discard_shape_files`, ~9 tests); getattr sugar unverified.
- 410 `create_vport_table` / invalid table entry; 414 rotated/stretched curve
  and `skipped_entities_callback`; 416a/b TEXT/MTEXT, fit-point SPLINE (only
  the TrueType part is non-portable).
- 708a `converter.from_hatch_polyline_path` direct cases.
- 811a/811b: Rust `Unsupported` for IMAGE pixel loading, VIEWPORT status>1
  content; per-call push/pop counts are covered in render_more, depth in draw.
- 532 `non_manifold_detection`, `for_partner_coedges`, `from_dxf_entity`;
  544 `add_entity`/`is_revcloud`; 547 `create_polyline2d`/`create_path`/closed
  ellipses; 516 VIEWPORT zoom content.
- 213 minsert `mcount`/spacing/attrib transform; 229c edge-path transform
  interface; 101 `if_fast_load_*`; 111 `wrapped_mtext_*`; 124 setter helpers.
- 012 crypt (no dedicated test), 018 `HandleGenerator.copy/reset`,
  051 loader fixtures.
- 713/714 and 814 with TrueType styles (blocked by missing TrueType metrics;
  see non-portable `fontTools`).
- Low priority: private helpers only reachable through public output
  (803 `_fmt_*`, 806 `_write_*`), 802 `render_cell_background`,
  810 `inside_block_reference` property not asserted directly.

Known divergences (Rust differs from the oracle by design, tests compensate):

- `dxf-math` `EllipseGeom::transform` and `ConstructionEllipse.transform` are
  separate local copies of the transform logic; they are compared, not shared.
- Rust CTB/STB writer emits stored-deflate zlib (valid, not byte-identical to
  CPython); tests compare header + decompressed body and re-read with Python.
- Hatch pattern origin jitter is random in the oracle (`jiggle_origin`); tests
  compare line counts and z values for pattern lines, triangles exactly.
- Others are documented in `rust/README.md` "Known divergences" (e.g. `\d` is
  ASCII-only in the Rust regex engine).

## Non-portable gaps (evidence)

Executable evidence: `tests/test_rust_backend/test_nonportable_evidence.py`
(AST scan of the upstream tests and ezdxf sources, existence of every listed
function; both files verified to exist). "Depends" was measured by poisoning
the dependency (`TTFont` / `ezdxf.math.linalg.np` replaced by a raising stub)
and running the upstream file: exactly the listed functions fail, all others
pass and are ported.

| Upstream file | Dependency | Test functions that need it | Rest of the file |
|---|---|---|---|
| `test_515a_fonts_truetype.py` | `fontTools.ttLib.TTFont` | `test_get_font_measurement`, `test_get_font_measurement_for_shx_fonts`, `TestTrueTypeFont.*` (5) | font tables / `FontFace` / `FontMeasurements` / `MonospaceFont` pass without it |
| `test_523_text_size.py` (TTF part) | `fontTools` (`OpenSans-Regular.ttf` via `make_font`) | `test_support_for_text_size`, `test_mtext_size_for_height_0`, `..._of_a_single_char`, `..._of_a_string`, `test_estimate_mtext_extents`, `test_mtext_size_of_2_lines[x2]` | `text_size` with `MonospaceFont` (ported) |
| `test_708c_matplotlib_path_tools.py` | `matplotlib.path.Path` (`importorskip`, whole file) | all 6 `TestNumpyPath2dToMatplotlibPath.*` | `test_orient_paths` is pure `npshapes.orient_paths` (see `test_backends_json_parity`) |
| `test_708d_qpainter_path_tools.py` | `PySide6` QPainterPath (`importorskip`, whole file) | all 6 `TestNumpyPath2dToQPainterPath.*` | none |
| `test_539_npshapes.py` | none | none: the file has no QPainter/matplotlib test; portable, covered by `test_npshapes_parity` | all |
| `test_604_linalg.py` | `numpy.ndarray` storage of `linalg.Matrix` / `NumpySolver` | 24 tests using `Matrix` (getter/setter/row/col/freeze/transpose/add/sub/diag/identity, matrix solvers, tridiagonal) | `test_gauss_vector_solver`, `test_LU_decomposition_solve_vector`, `test_determinant` pass without numpy; legacy solvers ported by `test_linalg_parity` |
| `test_815_dxf_browser.py` | `PySide6` (`importorskip`, whole file) | `TestDXFTagsModel.*` (3), `test_setup_dxf_structure_model` (Qt models) | data model, tag compiler, history, search index ported by `test_addons_browser_parity` |
| `test_803_entities_to_code.py` | `black` | none: upstream tests never call `black()` / `black_code_str()`; only `Code.black_code_str` itself is unported | all ported |
| `test_818_meshex.py`, `test_820_openscad.py` | `zipfile` / `subprocess` + external OpenSCAD | none: upstream tests never call `export_ifcZIP`, `*_readfile`, `openscad.run/is_installed` | all ported (`test_addons_meshex_openscad_parity`) |

Non-portable items with docstring evidence only (no executable check):

| Item | Evidence |
|---|---|
| Hash-seeded set iteration order (GROUP members, CLASS records, `dxf_types_in_use`), dbscan/edgeminer pop order | Python output not deterministic; tests sort or normalise: `test_drawing_parity`, `test_classes_parity`, `test_dbscan_parity` (shuffle-stability), `test_edgeminer_parity` |
| `write` with real clock/GUID; `guid()` is OS-random | compared only with `write_fixed_meta_data_for_testing` (`test_drawing_new_write_parity`) or by pattern (`test_wgs84_guid_parity`, `test_calendar_parity`) |
| Lone-surrogate `surrogateescape`, integers beyond `i64`, CJK code pages via `encoding_rs` | `test_lldxf_group_encoding_parity`, `test_lldxf_recover_parity`, `test_acis_sab_parity`, README "Known divergences" |
| Python object identity (`is`, `copy.sat is SAT`), user subclasses (`post_bind_hook`), `__getitem__` bound methods | `test_dxfgfx_api_parity`, `test_acis_doc_parity`, `test_doc_misc_leftovers_parity`, `test_addons_mtext_surrogate_parity` |
| `test_423_read_proe_r2004` external file | `test_doc_misc_leftovers_parity` (`EZDXF_TEST_FILES` empty) |
| TrueType metrics beyond 515a/523 (TEXT/MTEXT extents, text2path outlines, `Textstyle.make_font`, 749 count, 811b text-as-paths) | `test_fonts_tables_parity`, `test_textline_parity`, `test_addons_text2path_parity`, `test_issue_749_parity`, `test_drawing_frontend_draw_parity`, `test_table_entries_more_parity` |
| `BSpline.from_nurbs_python_curve` (optional `geomdl`) | `test_bspline_more_parity` |
| `time.perf_counter` options of the genetic optimizer | `test_addons_genetic_parity` |
| `DXFTagsModel`/Qt models of 815 | executable evidence above + `test_addons_browser_parity` |

Regex relations (`?`, `!?`, test_308/309) are no longer a gap: Python `re` is
reimplemented as `dxf_tools::pure_tools::pyre` (backtracking engine, `re.match`
semantics, `$` appended like ezdxf does) and compared with `re` on ~700 generated
pattern/text sets in `test_query_regex_parity`. `\d` is ASCII-only in Rust.
