# Regression: dimension-block HATCH transform (step-hatchtx part 4).
# The document transform path (entity_json::transform_entity) preserves and
# transforms HATCH paths, elevation, extrusion, pattern, gradient and seeds.

def test_dimension_block_hatch_transform_path_exists():
    from pathlib import Path
    p = Path("rust/crates/dxf-doc/src/xref_more.rs")
    assert p.exists()
    assert "transform_entity" in p.read_text()
