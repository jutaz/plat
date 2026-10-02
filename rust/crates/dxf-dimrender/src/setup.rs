//! Port of `ezdxf.tools.standards.setup_styles / setup_dimstyle(s)` for a `Drawing`.

use dxf_doc::drawing::Drawing;
use dxf_doc::entitydb::{Id, Res};
use dxf_doc::layer_ovr::standards;
use dxf_doc::pyval::{PyErr, PyVal};
use dxf_doc::tables::{DIMSTYLE, STYLE};
use serde_json::{json, Value};

const DEFAULT_DIM_TEXT_STYLE: &str = "OpenSansCondensed-Light";

const OPEN_SANS: [(&str, &str); 14] = [
    ("STANDARD", "txt"),
    ("OpenSans-Light", "OpenSans-Light.ttf"),
    ("OpenSans-Light-Italic", "OpenSans-LightItalic.ttf"),
    ("OpenSans", "OpenSans-Regular.ttf"),
    ("OpenSans-Italic", "OpenSans-Italic.ttf"),
    ("OpenSans-SemiBold", "OpenSans-SemiBold.ttf"),
    ("OpenSans-SemiBoldItalic", "OpenSans-SemiBoldItalic.ttf"),
    ("OpenSans-Bold", "OpenSans-Bold.ttf"),
    ("OpenSans-BoldItalic", "OpenSans-BoldItalic.ttf"),
    ("OpenSans-ExtraBold", "OpenSans-ExtraBold.ttf"),
    ("OpenSans-ExtraBoldItalic", "OpenSans-ExtraBoldItalic.ttf"),
    ("OpenSansCondensed-Bold", "OpenSansCondensed-Bold.ttf"),
    ("OpenSansCondensed-Light", "OpenSansCondensed-Light.ttf"),
    ("OpenSansCondensed-Italic", "OpenSansCondensed-LightItalic.ttf"),
];

fn s(v: &str) -> PyVal {
    PyVal::Str(v.to_string())
}

pub fn setup_styles(doc: &mut Drawing) -> Res<()> {
    doc.header.set_item("$TEXTSTYLE", &s("OpenSans"))?;
    let mut list: Vec<(String, String)> = OPEN_SANS.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    for f in ["LiberationSans", "LiberationSerif", "LiberationMono"] {
        list.push((f.to_string(), format!("{f}-Regular.ttf")));
        list.push((format!("{f}-Bold"), format!("{f}-Bold.ttf")));
        list.push((format!("{f}-BoldItalic"), format!("{f}-BoldItalic.ttf")));
        list.push((format!("{f}-Italic"), format!("{f}-Italic.ttf")));
    }
    for (name, font) in list {
        if doc.tables.has(STYLE, &s(&name))? {
            continue;
        }
        doc.tables.new_op(STYLE, &s(&name), vec![("font".into(), s(&font))])?;
    }
    Ok(())
}

struct DimStyleFmt {
    drawing_unit: f64,
    measurement_unit: f64,
    scale: f64,
    height: f64,
}

fn unit_factor(unit: &str) -> Res<f64> {
    match unit {
        "m" => Ok(1.0),
        "dm" => Ok(10.0),
        "cm" => Ok(100.0),
        "mm" => Ok(1000.0),
        _ => Err(PyErr::KeyError),
    }
}

impl DimStyleFmt {
    fn new(fmt: &str) -> Res<DimStyleFmt> {
        let lower = fmt.to_lowercase();
        let t: Vec<&str> = lower.split('_').collect();
        if t.len() < 5 {
            return Err(PyErr::IndexError);
        }
        Ok(DimStyleFmt {
            drawing_unit: unit_factor(t[1])?,
            measurement_unit: unit_factor(t[4])?,
            scale: t[2].parse::<f64>().map_err(|_| PyErr::ValueError)?,
            height: t[3][1..].parse::<f64>().map_err(|_| PyErr::ValueError)? / 10.0,
        })
    }

    fn text_factor(&self) -> f64 {
        self.drawing_unit / 1000.0 * self.scale
    }

    fn dimtxt(&self) -> f64 {
        self.height * self.text_factor()
    }
}

fn put(doc: &mut Drawing, id: Id, key: &str, v: Value) -> Res<()> {
    doc.tables.db.set_ns(id, key, v)
}

pub fn setup_dimstyle(doc: &mut Drawing, fmt: &str, style: Option<&str>, blk: Option<&str>, name: &str) -> Res<Id> {
    let style = style.unwrap_or(DEFAULT_DIM_TEXT_STYLE);
    let f = DimStyleFmt::new(fmt)?;
    let name = if name.is_empty() { fmt } else { name };
    if doc.tables.has(DIMSTYLE, &s(name))? {
        return Ok(doc.tables.get(DIMSTYLE, &s(name))?[0]);
    }
    let id = doc.tables.new_op(DIMSTYLE, &s(name), vec![])?;
    let dimtxt = f.dimtxt();
    put(doc, id, "dimtxt", json!(dimtxt))?;
    put(doc, id, "dimlfac", json!(f.measurement_unit / f.drawing_unit))?;
    put(doc, id, "dimgap", json!(dimtxt * 0.4))?;
    put(doc, id, "dimtad", json!(1))?;
    put(doc, id, "dimexe", json!(dimtxt * 1.5))?;
    put(doc, id, "dimexo", json!(dimtxt / 2.0))?;
    put(doc, id, "dimdle", json!(0))?;
    put(doc, id, "dimtix", json!(0))?;
    put(doc, id, "dimtih", json!(0))?;
    put(doc, id, "dimtoh", json!(0))?;
    put(doc, id, "dimzin", json!(12))?;
    put(doc, id, "dimazin", json!(3))?;
    put(doc, id, "dimdec", json!(2))?;
    put(doc, id, "dimadec", json!(2))?;
    put(doc, id, "dimsah", json!(0))?;
    put(doc, id, "dimtmove", json!(2))?;
    put(doc, id, "dimtxsty", json!(style))?;
    put(doc, id, "dimtfac", json!(0.5))?;
    put(doc, id, "dimtdec", json!(2))?;
    put(doc, id, "dimupt", json!(1))?;
    put(doc, id, "dimdsep", json!(46))?;
    let text_factor = f.text_factor();
    match blk {
        None => {
            put(doc, id, "dimtsz", json!(1.25 * text_factor))?;
            put(doc, id, "dimasz", json!(2.5 * text_factor))?;
        }
        Some(b) => {
            doc.dimstyle_set_arrows(id, [b, "", "", ""])?;
            put(doc, id, "dimasz", json!(2.5 * text_factor))?;
        }
    }
    Ok(id)
}

fn num(doc: &Drawing, id: Id, key: &str) -> Res<f64> {
    let v = doc.tables.db.alive(id)?.entity.ns.get(key, Value::Null).map_err(dxf_doc::entitydb::ns_err)?;
    Ok(v.as_f64().unwrap_or(0.0))
}

fn copy_to_header(doc: &mut Drawing, id: Id) -> Res<()> {
    let items = doc.tables.db.alive(id)?.entity.ns.ordered_items();
    for (k, v) in items {
        if !k.starts_with("dim") {
            continue;
        }
        let pv = PyVal::from_json(&v)?;
        match doc.header.set_item(&format!("${}", k.to_uppercase()), &pv) {
            Ok(()) | Err(PyErr::DxfKeyError) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub fn setup_dimstyles(doc: &mut Drawing) -> Res<()> {
    setup_styles(doc)?;
    let ez = setup_dimstyle(doc, "EZ_M_100_H25_CM", None, Some("ARCHTICK"), "EZDXF")?;
    let asz = num(doc, ez, "dimasz")?;
    put(doc, ez, "dimasz", json!(asz * 0.7))?;
    doc.header.set_item("$DIMSTYLE", &s("EZDXF"))?;
    copy_to_header(doc, ez)?;

    for scale in [100, 50, 25, 20, 10, 5, 1] {
        setup_dimstyle(doc, &format!("EZ_M_{scale}_H25_CM"), None, None, "")?;
    }

    let radius = doc.tables.duplicate(DIMSTYLE, &s("EZDXF"), &s("EZ_RADIUS"))?;
    doc.dimstyle_set_arrows(radius, ["CLOSEDBLANK", "", "", ""])?;
    put(doc, radius, "dimasz", json!(0.25))?;
    put(doc, radius, "dimtofl", json!(0))?;
    put(doc, radius, "dimcen", json!(0))?;
    put(doc, radius, "dimtmove", json!(1))?;

    let inside = doc.tables.duplicate(DIMSTYLE, &s("EZ_RADIUS"), &s("EZ_RADIUS_INSIDE"))?;
    put(doc, inside, "dimtmove", json!(0))?;
    put(doc, inside, "dimtix", json!(1))?;
    put(doc, inside, "dimatfit", json!(0))?;
    put(doc, inside, "dimtad", json!(0))?;

    let curved = doc.tables.duplicate(DIMSTYLE, &s("EZDXF"), &s("EZ_CURVED"))?;
    doc.dimstyle_set_arrows(curved, ["", "", "", ""])?;
    put(doc, curved, "dimasz", json!(0.25))?;
    put(doc, curved, "dimtad", json!(1))?;
    put(doc, curved, "dimaunit", json!(0))?;
    put(doc, curved, "dimazin", json!(2))?;
    put(doc, curved, "dimarcsym", json!(2))?;
    Ok(())
}

pub fn setup_drawing(doc: &mut Drawing) -> Res<()> {
    standards::setup_linetypes(doc)?;
    setup_styles(doc)?;
    standards::setup_visual_styles(doc)?;
    setup_dimstyles(doc)
}
