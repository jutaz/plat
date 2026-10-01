//! `ezdxf.entities.layer.LayerOverrides` (VIEWPORT layer property overrides
//! kept in the layer extension dictionary) and the `ezdxf.tools.standards`
//! document setup helpers (`setup_linetypes`, `setup_visual_styles`).

use crate::drawing::Drawing;
use crate::entitydb::{ns_err, EntityDb, Id, Obj, Res};
use crate::factories::{self, Attribs};
use crate::layout_core;
use crate::objects::{dict_add, dict_entries, new_object};
use crate::pyval::{PyErr, PyVal};
use crate::tables::LTYPE;
use dxf_codec::tag::{DxfTag, TagValue};
use dxf_codec::text::CompiledItem;
use dxf_tools::colors;
use serde_json::{json, Value};

pub const OVR_ALPHA_KEY: &str = "ADSK_XREC_LAYER_ALPHA_OVR";
pub const OVR_COLOR_KEY: &str = "ADSK_XREC_LAYER_COLOR_OVR";
pub const OVR_LTYPE_KEY: &str = "ADSK_XREC_LAYER_LINETYPE_OVR";
pub const OVR_LW_KEY: &str = "ADSK_XREC_LAYER_LINEWT_OVR";
const OVR_ALPHA_CODE: i32 = 440;
const OVR_COLOR_CODE: i32 = 420;
const OVR_LTYPE_CODE: i32 = 343;
const OVR_LW_CODE: i32 = 91;
const OVR_VP_HANDLE_CODE: i32 = 335;
const OVR_APP_ALPHA: &str = "{ADSK_LYR_ALPHA_OVERRIDE";
const OVR_APP_COLOR: &str = "{ADSK_LYR_COLOR_OVERRIDE";
const OVR_APP_LTYPE: &str = "{ADSK_LYR_LINETYPE_OVERRIDE";
const OVR_APP_LW: &str = "{ADSK_LYR_LINEWT_OVERRIDE";
const ACCM_TRANSPARENCY: &str = "AcCmTransparency";
const REAL_TRANSPARENCY_FLAG: i64 = 0x2000000;
const LINEWEIGHT_BYLAYER: i64 = -1;
const LINEWEIGHT_BYBLOCK: i64 = -2;
const DEFAULT_MAIN_VIEWPORT_ID: i64 = 2;

#[derive(Debug, Clone, PartialEq)]
pub struct OverrideAttributes {
    pub aci: i64,
    pub rgb: Option<[i64; 3]>,
    pub transparency: f64,
    pub linetype: String,
    pub lineweight: i64,
}

fn tool_err(_: dxf_tools::ToolError) -> PyErr {
    PyErr::ValueError
}

fn tag(code: i32, value: TagValue) -> CompiledItem {
    CompiledItem::Tag(DxfTag::new(code, value))
}

/// `layer.get_color()`: `abs(dxf.color)`.
pub fn layer_color(db: &EntityDb, layer: Id) -> Res<i64> {
    let color = db.alive(layer)?.entity.ns.attr("color").map_err(ns_err)?;
    Ok(color.as_i64().ok_or(PyErr::Unsupported)?.abs())
}

/// `default_ovr_settings(layer)`.
fn default_ovr_settings(db: &EntityDb, layer: Id) -> Res<OverrideAttributes> {
    let entity = &db.alive(layer)?.entity;
    let ns = &entity.ns;
    let rgb = if ns.hasattr("true_color") {
        let value = ns.attr("true_color").map_err(ns_err)?.as_i64().ok_or(PyErr::Unsupported)?;
        Some(colors::int2rgb(value as u32).map(i64::from))
    } else {
        None
    };
    let transparency = match entity.get_xdata(ACCM_TRANSPARENCY) {
        Err(_) => 0.0,
        Ok(tags) => {
            let value = tags.first().and_then(|t| t[2].as_i64()).ok_or(PyErr::IndexError)?;
            if value & REAL_TRANSPARENCY_FLAG != 0 {
                colors::transparency2float(value as i32)
            } else {
                0.0
            }
        }
    };
    let linetype = ns.attr("linetype").map_err(ns_err)?.as_str().ok_or(PyErr::Unsupported)?.to_string();
    let lineweight = ns.attr("lineweight").map_err(ns_err)?.as_i64().ok_or(PyErr::Unsupported)?;
    Ok(OverrideAttributes { aci: layer_color(db, layer)?, rgb, transparency, linetype, lineweight })
}

fn xdict_of(db: &EntityDb, layer: Id) -> Res<Option<Id>> {
    Ok(db.alive(layer)?.extra.xdict.filter(|&d| db.records[d].entity.alive))
}

/// `ExtensionDict.has_extension_dict` of an entity.
pub fn has_extension_dict(db: &EntityDb, layer: Id) -> Res<bool> {
    Ok(xdict_of(db, layer)?.is_some())
}

fn dict_get(db: &EntityDb, dict: Id, key: &str) -> Option<Id> {
    let Some(Obj::Dict { entries, .. }) = &db.records[dict].extra.obj else { return None };
    let handle = &entries.iter().find(|(k, _)| k == key)?.1;
    db.get(handle).filter(|&id| db.records[id].entity.alive)
}

/// `key in layer.get_extension_dict()`.
pub fn xdict_contains(db: &EntityDb, layer: Id, key: &str) -> Res<bool> {
    let dict = xdict_of(db, layer)?.ok_or(PyErr::AttributeError)?;
    let Some(Obj::Dict { entries, .. }) = &db.records[dict].extra.obj else { return Err(PyErr::Unsupported) };
    Ok(entries.iter().any(|(k, _)| k == key))
}

fn is_valid_layer_color_index(aci: i64) -> bool {
    -256 < aci && aci < 256 && aci != 0
}

fn is_valid_layer_lineweight(lw: i64) -> bool {
    dxf_codec::validate::is_valid_lineweight(&json!(lw)) && lw != LINEWEIGHT_BYLAYER && lw != LINEWEIGHT_BYBLOCK
}

fn is_valid_rgb(rgb: &[i64]) -> bool {
    rgb.len() == 3 && rgb.iter().all(|v| (0..=255).contains(v))
}

/// `LayerOverrides`: the overrides in load / insertion order.
#[derive(Debug, Clone)]
pub struct LayerOverrides {
    layer: Id,
    overrides: Vec<(String, OverrideAttributes)>,
}

impl LayerOverrides {
    /// `layer.get_vp_overrides()`.
    pub fn load(doc: &Drawing, layer: Id) -> Res<Self> {
        let db = &doc.tables.db;
        let mut me = Self { layer, overrides: Vec::new() };
        let Some(xdict) = xdict_of(db, layer)? else { return Ok(me) };
        for (key, code) in [
            (OVR_ALPHA_KEY, OVR_ALPHA_CODE),
            (OVR_COLOR_KEY, OVR_COLOR_CODE),
            (OVR_LTYPE_KEY, OVR_LTYPE_CODE),
            (OVR_LW_KEY, OVR_LW_CODE),
        ] {
            let Some(xrec) = dict_get(db, xdict, key) else { continue };
            let Some(Obj::Xrecord(tags)) = &db.records[xrec].extra.obj else { return Err(PyErr::AttributeError) };
            let find_all = |wanted: i32| -> Vec<TagValue> {
                tags.iter()
                    .filter_map(|t| match t {
                        CompiledItem::Tag(t) if t.code == wanted => Some(t.value.clone()),
                        _ => None,
                    })
                    .collect()
            };
            let handles = find_all(OVR_VP_HANDLE_CODE);
            for (handle, value) in handles.into_iter().zip(find_all(code)) {
                let TagValue::Str(handle) = handle else { return Err(PyErr::TypeError) };
                me.apply_loaded(db, key, &handle, &value)?;
            }
        }
        Ok(me)
    }

    fn index_of(&self, vp: &str) -> Option<usize> {
        self.overrides.iter().position(|(k, _)| k == vp)
    }

    fn acquire(&mut self, db: &EntityDb, vp: &str) -> Res<usize> {
        if let Some(index) = self.index_of(vp) {
            return Ok(index);
        }
        self.overrides.push((vp.to_string(), default_ovr_settings(db, self.layer)?));
        Ok(self.overrides.len() - 1)
    }

    fn apply_loaded(&mut self, db: &EntityDb, key: &str, vp: &str, value: &TagValue) -> Res<()> {
        let int = |value: &TagValue| match value {
            TagValue::Int(i) => Ok(*i),
            _ => Err(PyErr::TypeError),
        };
        match key {
            OVR_ALPHA_KEY => {
                let index = self.acquire(db, vp)?;
                self.overrides[index].1.transparency = colors::transparency2float(int(value)? as i32);
            }
            OVR_COLOR_KEY => {
                let index = self.acquire(db, vp)?;
                let (kind, data) = colors::decode_raw_value(int(value)? as i32).map_err(tool_err)?;
                let ovr = &mut self.overrides[index].1;
                if kind == colors::COLOR_TYPE_ACI {
                    ovr.aci = i64::from(data);
                } else if kind == colors::COLOR_TYPE_RGB {
                    ovr.rgb = Some(colors::int2rgb(data).map(i64::from));
                }
            }
            OVR_LTYPE_KEY => {
                let TagValue::Str(handle) = value else { return Err(PyErr::TypeError) };
                if let Some(ltype) = db.get(handle) {
                    let name = db.alive(ltype)?.entity.ns.attr("name").map_err(ns_err)?;
                    let index = self.acquire(db, vp)?;
                    self.overrides[index].1.linetype = name.as_str().ok_or(PyErr::Unsupported)?.to_string();
                }
            }
            _ => {
                let index = self.acquire(db, vp)?;
                self.overrides[index].1.lineweight = int(value)?;
            }
        }
        Ok(())
    }

    fn get(&self, db: &EntityDb, vp: &str) -> Res<OverrideAttributes> {
        match self.index_of(vp) {
            Some(index) => Ok(self.overrides[index].1.clone()),
            None => default_ovr_settings(db, self.layer),
        }
    }

    pub fn has_overrides(&self, vp: Option<&str>) -> bool {
        match vp {
            None => !self.overrides.is_empty(),
            Some(vp) => self.index_of(vp).is_some(),
        }
    }

    pub fn set_color(&mut self, doc: &Drawing, vp: &str, value: i64) -> Res<()> {
        if !is_valid_layer_color_index(value) {
            return Err(PyErr::ValueError);
        }
        let index = self.acquire(&doc.tables.db, vp)?;
        self.overrides[index].1.aci = value;
        Ok(())
    }

    pub fn get_color(&self, doc: &Drawing, vp: &str) -> Res<i64> {
        Ok(self.get(&doc.tables.db, vp)?.aci)
    }

    pub fn set_rgb(&mut self, doc: &Drawing, vp: &str, value: Option<Vec<i64>>) -> Res<()> {
        if value.as_deref().is_some_and(|v| !is_valid_rgb(v)) {
            return Err(PyErr::ValueError);
        }
        let index = self.acquire(&doc.tables.db, vp)?;
        self.overrides[index].1.rgb = value.map(|v| [v[0], v[1], v[2]]);
        Ok(())
    }

    pub fn get_rgb(&self, doc: &Drawing, vp: &str) -> Res<Option<[i64; 3]>> {
        Ok(self.get(&doc.tables.db, vp)?.rgb)
    }

    pub fn set_transparency(&mut self, doc: &Drawing, vp: &str, value: f64) -> Res<()> {
        if !(0.0..=1.0).contains(&value) {
            return Err(PyErr::ValueError);
        }
        let index = self.acquire(&doc.tables.db, vp)?;
        self.overrides[index].1.transparency = value;
        Ok(())
    }

    pub fn get_transparency(&self, doc: &Drawing, vp: &str) -> Res<f64> {
        Ok(self.get(&doc.tables.db, vp)?.transparency)
    }

    pub fn set_linetype(&mut self, doc: &Drawing, vp: &str, value: &str) -> Res<()> {
        if !doc.tables.has(LTYPE, &PyVal::Str(value.to_string()))? {
            return Err(PyErr::ValueError);
        }
        let index = self.acquire(&doc.tables.db, vp)?;
        self.overrides[index].1.linetype = value.to_string();
        Ok(())
    }

    pub fn get_linetype(&self, doc: &Drawing, vp: &str) -> Res<String> {
        Ok(self.get(&doc.tables.db, vp)?.linetype)
    }

    pub fn set_lineweight(&mut self, doc: &Drawing, vp: &str, value: i64) -> Res<()> {
        if !is_valid_layer_lineweight(value) {
            return Err(PyErr::ValueError);
        }
        let index = self.acquire(&doc.tables.db, vp)?;
        self.overrides[index].1.lineweight = value;
        Ok(())
    }

    pub fn get_lineweight(&self, doc: &Drawing, vp: &str) -> Res<i64> {
        Ok(self.get(&doc.tables.db, vp)?.lineweight)
    }

    pub fn discard(&mut self, vp: Option<&str>) {
        match vp {
            None => self.overrides.clear(),
            Some(vp) => self.overrides.retain(|(k, _)| k != vp),
        }
    }

    /// `LayerOverrides.commit` = `store_layer_overrides`.
    pub fn commit(&self, doc: &mut Drawing) -> Res<()> {
        let layer = self.layer;
        let (alphas, colors_, ltypes, weights) = {
            let db = &doc.tables.db;
            let exist: Vec<&(String, OverrideAttributes)> =
                self.overrides.iter().filter(|(vp, _)| db.get(vp).is_some_and(|id| db.records[id].entity.alive)).collect();
            let default = default_ovr_settings(db, layer)?;
            let alphas: Vec<(TagValue, String)> = exist
                .iter()
                .filter(|(_, o)| o.transparency != default.transparency)
                .map(|(vp, o)| (TagValue::Int(i64::from(colors::float2transparency(o.transparency))), vp.clone()))
                .collect();
            let mut colors_ = Vec::new();
            for (vp, o) in &exist {
                if o.aci == default.aci && o.rgb == default.rgb {
                    continue;
                }
                let raw = match o.rgb {
                    None => colors::encode_raw_int(o.aci).map_err(tool_err)?,
                    Some(rgb) => colors::encode_raw_rgb(rgb),
                };
                colors_.push((TagValue::Int(i64::from(raw)), vp.clone()));
            }
            let mut ltypes = Vec::new();
            for (vp, o) in &exist {
                if o.linetype == default.linetype {
                    continue;
                }
                let ltype = doc.tables.get(LTYPE, &PyVal::Str(o.linetype.clone()))?[0];
                let handle = db.handle_of(ltype)?.ok_or(PyErr::Unsupported)?;
                ltypes.push((TagValue::Str(handle), vp.clone()));
            }
            let weights: Vec<(TagValue, String)> = exist
                .iter()
                .filter(|(_, o)| o.lineweight != default.lineweight)
                .map(|(vp, o)| (TagValue::Int(o.lineweight), vp.clone()))
                .collect();
            (alphas, colors_, ltypes, weights)
        };
        for (key, app, code, data) in [
            (OVR_ALPHA_KEY, OVR_APP_ALPHA, OVR_ALPHA_CODE, alphas),
            (OVR_COLOR_KEY, OVR_APP_COLOR, OVR_COLOR_CODE, colors_),
            (OVR_LTYPE_KEY, OVR_APP_LTYPE, OVR_LTYPE_CODE, ltypes),
            (OVR_LW_KEY, OVR_APP_LW, OVR_LW_CODE, weights),
        ] {
            if data.is_empty() {
                del_xdict_tags(&mut doc.tables.db, layer, key)?;
                continue;
            }
            let mut tags = Vec::new();
            for (value, vp) in data {
                tags.push(tag(102, TagValue::Str(app.to_string())));
                tags.push(tag(OVR_VP_HANDLE_CODE, TagValue::Str(vp)));
                tags.push(tag(code, value));
                tags.push(tag(102, TagValue::Str("}".to_string())));
            }
            set_xdict_tags(doc, layer, key, tags)?;
        }
        Ok(())
    }
}

fn set_xdict_tags(doc: &mut Drawing, layer: Id, key: &str, tags: Vec<CompiledItem>) -> Res<()> {
    let db = &mut doc.tables.db;
    let xdict = match xdict_of(db, layer)? {
        Some(xdict) => xdict,
        None => {
            layout_core::new_extension_dict(db, &mut doc.objects, layer)?;
            xdict_of(db, layer)?.ok_or(PyErr::AssertionError)?
        }
    };
    let existing = dict_get(db, xdict, key).filter(|&x| matches!(db.records[x].extra.obj, Some(Obj::Xrecord(_))));
    let xrec = match existing {
        Some(xrec) => xrec,
        None => {
            let xrec = layout_core::xdict_add(db, &mut doc.objects, layer, key, "xrecord")?;
            db.set_ns(xrec, "cloning", json!(1))?;
            xrec
        }
    };
    db.alive_mut(xrec)?.extra.obj = Some(Obj::Xrecord(tags));
    Ok(())
}

fn del_xdict_tags(db: &mut EntityDb, layer: Id, key: &str) -> Res<()> {
    let Some(xdict) = xdict_of(db, layer)? else { return Ok(()) };
    if let Some(xrec) = dict_get(db, xdict, key) {
        db.destroy_tree(xrec);
        dict_entries(db, xdict)?.retain(|(k, _)| k != key);
    }
    Ok(())
}

/// `Paperspace.add_viewport` on the named layout.
pub fn add_viewport(
    doc: &mut Drawing,
    layout: &str,
    center: &[f64],
    size: [f64; 2],
    view_center_point: &[f64],
    view_height: f64,
    status: i64,
) -> Res<Id> {
    let record = doc
        .layouts
        .iter()
        .find(|(k, _)| *k == layout.to_uppercase())
        .map(|(_, l)| l.block_record)
        .ok_or(PyErr::KeyError)?;
    let floats = |v: &[f64]| PyVal::List(v.iter().map(|&x| PyVal::Float(x)).collect());
    let attribs: Attribs = vec![
        ("center".into(), floats(center)),
        ("width".into(), PyVal::Float(size[0])),
        ("height".into(), PyVal::Float(size[1])),
        ("status".into(), PyVal::Int(status)),
        ("layer".into(), PyVal::Str("VIEWPORTS".into())),
        ("view_center_point".into(), floats(view_center_point)),
        ("view_height".into(), PyVal::Float(view_height)),
    ];
    let db = &mut doc.tables.db;
    let id = factories::new_entity(db, record, "VIEWPORT", &attribs)?;
    let mut next = DEFAULT_MAIN_VIEWPORT_ID;
    let mut max: Option<i64> = None;
    for vp in layout_core::entities(db, record) {
        if vp == id || db.records[vp].entity.dxftype != "VIEWPORT" {
            continue;
        }
        let vp_id = db.records[vp].entity.ns.attr("id").map_err(ns_err)?.as_i64().ok_or(PyErr::Unsupported)?;
        max = Some(max.map_or(vp_id, |m| m.max(vp_id)));
    }
    if let Some(m) = max {
        next = m + 1;
    }
    db.set_ns(id, "id", json!(next))?;
    Ok(id)
}

/// `doc.objects.new_entity(dxftype, dxfattribs)`.
pub fn objects_new_entity(doc: &mut Drawing, dxftype: &str, attribs: &[(String, Value)]) -> Res<Id> {
    let all: Vec<(&str, Value)> = attribs.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    new_object(&mut doc.tables.db, &mut doc.objects, dxftype, &all)
}

/// Keys of a DICTIONARY object in insertion order.
pub fn dict_keys(doc: &mut Drawing, dict: Id) -> Res<Vec<String>> {
    Ok(dict_entries(&mut doc.tables.db, dict)?.iter().map(|(k, _)| k.clone()).collect())
}

/// `ezdxf.tools.standards` setup functions.
pub mod standards {
    use super::*;
    use crate::drawing::required_dict_pub;
    use std::sync::OnceLock;

    const RAW: &str = include_str!("../data/setup_standards.json");
    const ISO_LTYPE_FACTOR: f64 = 2.54;
    const DXF2013: &str = "AC1027";
    const VISUAL_STYLE_DICT: &str = "ACAD_VISUALSTYLE";

    fn data() -> &'static Value {
        static DATA: OnceLock<Value> = OnceLock::new();
        DATA.get_or_init(|| serde_json::from_str(RAW).expect("setup_standards.json"))
    }

    /// CPython `round(v, 3)`.
    fn round3(v: f64) -> f64 {
        format!("{v:.3}").parse().unwrap_or(v)
    }

    /// `setup_linetypes(doc)`.
    pub fn setup_linetypes(doc: &mut Drawing) -> Res<()> {
        let measurement = doc.header.get("$MEASUREMENT", PyVal::Int(1));
        let metric = match measurement {
            PyVal::Int(i) => i != 0,
            PyVal::Bool(b) => b,
            PyVal::Float(f) => f != 0.0,
            _ => true,
        };
        let factor = if metric { ISO_LTYPE_FACTOR } else { 1.0 };
        for entry in data()["ltypes"].as_array().expect("ltypes") {
            let name = PyVal::Str(entry[0].as_str().expect("name").to_string());
            if doc.tables.has(LTYPE, &name)? {
                continue;
            }
            let pattern: Vec<PyVal> =
                entry[2].as_array().expect("pattern").iter().map(|e| PyVal::Float(round3(e.as_f64().expect("elem") * factor))).collect();
            let attribs = vec![
                ("description".to_string(), PyVal::Str(entry[1].as_str().expect("desc").to_string())),
                ("pattern".to_string(), PyVal::List(pattern)),
            ];
            doc.tables.new_op(LTYPE, &name, attribs)?;
        }
        Ok(())
    }

    fn style_attribs(pairs: &Value, owner: &str) -> Vec<(String, Value)> {
        let mut attribs: Vec<(String, Value)> =
            pairs.as_array().expect("pairs").iter().map(|p| (p[0].as_str().expect("key").to_string(), p[1].clone())).collect();
        attribs.push(("owner".to_string(), json!(owner)));
        attribs
    }

    /// `setup_visual_styles(doc)`.
    pub fn setup_visual_styles(doc: &mut Drawing) -> Res<()> {
        let dict = required_dict_pub(&mut doc.tables.db, doc.rootdict, VISUAL_STYLE_DICT)?;
        let owner = doc.tables.db.handle_of(dict)?.ok_or(PyErr::Unsupported)?;
        let r2013 = doc.version.as_str() >= DXF2013;
        let styles = &data()[if r2013 { "r2013" } else { "r2000" }];
        for style in styles.as_array().expect("styles") {
            let (pairs, xdata) = if r2013 { (&style[1], Some(&style[2])) } else { (style, None) };
            let attribs = style_attribs(pairs, &owner);
            let key = if r2013 {
                style[0].as_str().expect("key").to_string()
            } else {
                pairs.as_array().expect("pairs").iter().find(|p| p[0] == "description").map(|p| p[1].as_str().expect("desc").to_string()).expect("description")
            };
            let all: Vec<(&str, Value)> = attribs.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
            let id = new_object(&mut doc.tables.db, &mut doc.objects, "VISUALSTYLE", &all)?;
            let record = doc.tables.db.alive_mut(id)?;
            record.entity.reactors.insert(owner.clone());
            if let Some(xdata) = xdata {
                let items = xdata
                    .as_array()
                    .expect("xdata")
                    .iter()
                    .map(|t| {
                        let value = TagValue::from_json(&t[1]).map_err(|_| PyErr::ValueError)?;
                        Ok(tag(t[0].as_i64().expect("code") as i32, value))
                    })
                    .collect::<Res<Vec<_>>>()?;
                record.extra.obj = Some(Obj::VStyle(items));
            }
            dict_add(&mut doc.tables.db, dict, &key, id)?;
        }
        Ok(())
    }
}
