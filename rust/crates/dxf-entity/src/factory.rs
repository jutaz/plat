//! Entity class registry of `ezdxf.entities.factory` (`ENTITY_CLASSES`).

/// DXF type of the default class (`DXFTagStorage`).
pub const DEFAULT_CLASS: &str = "DXFENTITY";

/// The registered DXF types, sorted.
pub const ENTITY_CLASSES: [&str; 93] = [
    "3DFACE", "3DSOLID", "ACAD_PROXY_ENTITY", "ACAD_TABLE", "ACDBDICTIONARYWDFLT",
    "ACDBPLACEHOLDER", "APPID", "ARC", "ARC_DIMENSION", "ATTDEF", "ATTRIB", "BLOCK",
    "BLOCK_RECORD", "BODY", "CIRCLE", "CLASS", "DGNDEFINITION", "DGNUNDERLAY", "DICTIONARY",
    "DICTIONARYVAR", "DIMENSION", "DIMSTYLE", "DWFDEFINITION", "DWFUNDERLAY", "ELLIPSE",
    "ENDBLK", "EXTRUDEDSURFACE", "FIELDLIST", "GEODATA", "GROUP", "HATCH", "HELIX", "IDBUFFER",
    "IMAGE", "IMAGEDEF", "IMAGEDEF_REACTOR", "INSERT", "LARGE_RADIAL_DIMENSION", "LAYER",
    "LAYER_FILTER", "LAYOUT", "LEADER", "LIGHT", "LINE", "LOFTEDSURFACE", "LTYPE", "LWPOLYLINE",
    "MATERIAL", "MESH", "MLEADER", "MLEADERSTYLE", "MLINE", "MLINESTYLE", "MPOLYGON", "MTEXT",
    "MULTILEADER", "OLE2FRAME", "PDFDEFINITION", "PDFREFERENCE", "PDFUNDERLAY", "PLANESURFACE", "PLOTSETTINGS",
    "POINT", "POLYLINE", "RASTERVARIABLES", "RAY", "REGION", "REVOLVEDSURFACE", "SEQEND",
    "SHAPE", "SOLID", "SORTENTSTABLE", "SPATIAL_FILTER", "SPLINE", "STYLE", "SUN", "SURFACE",
    "SWEPTSURFACE", "TABLE", "TEXT", "TOLERANCE", "TRACE", "UCS", "VBA_PROJECT", "VERTEX",
    "VIEW", "VIEWPORT", "VISUALSTYLE", "VPORT", "WIPEOUT", "WIPEOUTVARIABLES", "XLINE", "XRECORD",
];

/// `dxftype in ENTITY_CLASSES`.
pub fn is_registered(dxftype: &str) -> bool {
    ENTITY_CLASSES.binary_search(&dxftype).is_ok()
}

/// `factory.cls(dxftype).DXFTYPE`: unknown types fall back to the default class.
pub fn class_dxftype(dxftype: &str) -> &str {
    if is_registered(dxftype) {
        dxftype
    } else {
        DEFAULT_CLASS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_is_sorted_and_resolves() {
        assert!(ENTITY_CLASSES.windows(2).all(|w| w[0] < w[1]));
        assert!(is_registered("BLOCK_RECORD"));
        assert_eq!(class_dxftype("FOO"), DEFAULT_CLASS);
    }
}
