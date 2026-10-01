//! MTEXT column model (upstream test_247 / test_248): `MTextColumns`, the
//! R2018 embedded object, the R2000..R2013 ACAD XDATA and linked columns.

use dxf_entity::graphic::{transform_mtext, MTextState};
use dxf_math::{Matrix44, Ocs, Vec3};
use dxf_tools::texthelp::{fast_plain_mtext, scale_mtext_inline_commands};
use serde_json::{json, Value};

pub type Res<T> = Result<T, String>;

const DXF2018: &str = "AC1032";
const DEFAULT_CHAR_HEIGHT: f64 = 2.5;
const STATIC: i64 = 1;
const DYNAMIC: i64 = 2;

#[derive(Clone, Debug)]
pub struct Cols {
    pub column_type: i64,
    pub count: i64,
    pub auto_height: bool,
    pub reversed: bool,
    pub defined_height: f64,
    pub width: f64,
    pub gutter: f64,
    pub total_width: f64,
    pub total_height: f64,
    pub linked_handles: Option<Vec<String>>,
    pub heights: Vec<f64>,
}

impl Cols {
    pub fn new() -> Self {
        Cols {
            column_type: STATIC,
            count: 1,
            auto_height: false,
            reversed: false,
            defined_height: 0.0,
            width: 0.0,
            gutter: 0.0,
            total_width: 0.0,
            total_height: 0.0,
            linked_handles: None,
            heights: vec![],
        }
    }

    fn manual(&self) -> bool {
        self.column_type == DYNAMIC && !self.auto_height
    }

    fn auto(&self) -> bool {
        self.column_type == DYNAMIC && self.auto_height
    }

    pub fn update_total_width(&mut self) {
        self.total_width = if self.count > 0 {
            self.count as f64 * self.width + (self.count - 1) as f64 * self.gutter
        } else {
            0.0
        };
    }

    pub fn dump(&self, linked: usize) -> Value {
        json!({
            "column_type": self.column_type, "count": self.count,
            "auto_height": self.auto_height, "reversed_column_flow": self.reversed,
            "defined_height": self.defined_height, "width": self.width,
            "gutter_width": self.gutter, "total_width": self.total_width,
            "total_height": self.total_height, "linked_handles": self.linked_handles,
            "linked_columns": linked, "heights": self.heights,
        })
    }
}

fn column_type(v: i64) -> Res<i64> {
    match v {
        0..=2 => Ok(v),
        _ => Err("ValueError".into()),
    }
}

#[derive(Clone, Debug)]
pub struct Mt {
    pub alive: bool,
    pub handle: Option<String>,
    pub layer: Option<String>,
    pub insert: Option<Vec3>,
    pub text_direction: Option<Vec3>,
    pub rotation: Option<f64>,
    pub width: Option<f64>,
    pub defined_height: Option<f64>,
    pub style: Option<String>,
    pub char_height: Option<f64>,
    pub extrusion: Option<Vec3>,
    pub text: String,
    pub cols: Option<Cols>,
    pub linked: Vec<Mt>,
}

pub type Tag = (i64, Value);

fn f(v: &Value) -> Res<f64> {
    v.as_f64().ok_or_else(|| "TypeError".to_string())
}

fn i(v: &Value) -> Res<i64> {
    v.as_i64().ok_or_else(|| "TypeError".to_string())
}

pub fn vec3(v: &Value) -> Res<Vec3> {
    let a = v.as_array().ok_or("TypeError")?;
    Ok(Vec3::from_xyz(f(&a[0])?, f(&a[1])?, f(&a[2])?))
}

pub fn jv(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn tag_text(t: &Tag) -> &str {
    t.1.as_str().unwrap_or("")
}

/// Returns (start, end) like `find_begin_and_end_of_encoded_xdata_tags`;
/// Ok(None) is NotFoundException, Err the DXFStructureError.
fn find_range(name: &str, tags: &[Tag]) -> Res<Option<(usize, usize)>> {
    let begin = format!("{name}_BEGIN");
    let end_name = format!("{name}_END");
    let (mut start, mut end) = (None, None);
    for (index, t) in tags.iter().enumerate() {
        if t.0 != 1000 {
            continue;
        }
        if tag_text(t) == begin {
            start = Some(index);
        } else if tag_text(t) == end_name {
            end = Some(index + 1);
            break;
        }
    }
    match (start, end) {
        (None, Some(_)) => Err("DXFStructureError".into()),
        (None, None) => Ok(None),
        (Some(_), None) => Err("DXFStructureError".into()),
        (Some(s), Some(e)) => Ok(Some((s, e))),
    }
}

fn load_column_info(tags: &[Tag]) -> Res<Option<Cols>> {
    let Some((start, end)) = find_range("ACAD_MTEXT_COLUMN_INFO", tags)? else {
        return Ok(None);
    };
    let mut cols = Cols::new();
    let mut height_count = 0;
    let mut group_code: Option<Value> = None;
    for (code, value) in &tags[start + 1..end] {
        if height_count > 0 {
            if *code == 1040 {
                cols.heights.push(f(value)?);
                height_count -= 1;
                continue;
            }
            height_count = 0;
        }
        let Some(gc) = group_code.take() else {
            group_code = Some(value.clone());
            continue;
        };
        match gc.as_i64() {
            Some(75) => cols.column_type = column_type(i(value)?)?,
            Some(79) => cols.auto_height = i(value)? != 0,
            Some(76) => cols.count = i(value)?,
            Some(78) => cols.reversed = i(value)? != 0,
            Some(48) => cols.width = f(value)?,
            Some(49) => cols.gutter = f(value)?,
            Some(50) => height_count = i(value)?,
            _ => {}
        }
    }
    Ok(Some(cols))
}

fn load_handles(tags: &[Tag]) -> Res<Vec<String>> {
    let Some((start, end)) = find_range("ACAD_MTEXT_COLUMNS", tags)? else {
        return Ok(vec![]);
    };
    Ok(tags[start..end].iter().filter(|t| t.0 == 1005).map(|t| tag_text(t).to_string()).collect())
}

fn load_defined_height(tags: &[Tag]) -> Res<f64> {
    let Some((start, end)) = find_range("ACAD_MTEXT_DEFINED_HEIGHT", tags)? else {
        return Ok(0.0);
    };
    let mut height = 0.0;
    for t in &tags[start..end] {
        if t.0 == 1040 {
            height = f(&t.1)?;
        }
    }
    Ok(height)
}

/// `load_columns_from_xdata`; `acad` is the ACAD XDATA group or None.
pub fn load_columns_from_xdata(acad: Option<&[Tag]>) -> Res<Option<Cols>> {
    let Some(acad) = acad else {
        return Ok(None);
    };
    let mut cols = match load_column_info(acad) {
        Ok(Some(c)) => c,
        Ok(None) => return Ok(None),
        Err(e) if e == "DXFStructureError" => return Ok(None),
        Err(e) => return Err(e),
    };
    cols.linked_handles = load_handles(acad).ok();
    cols.update_total_width();
    if !cols.heights.is_empty() {
        cols.total_height = cols.heights.iter().cloned().fold(f64::MIN, f64::max);
    } else {
        cols.defined_height = load_defined_height(acad).unwrap_or(cols.defined_height);
        cols.total_height = cols.defined_height;
    }
    Ok(Some(cols))
}

impl Mt {
    pub fn fresh() -> Self {
        Mt {
            alive: true,
            handle: None,
            layer: None,
            insert: None,
            text_direction: None,
            rotation: None,
            width: None,
            defined_height: None,
            style: None,
            char_height: None,
            extrusion: None,
            text: String::new(),
            cols: None,
            linked: vec![],
        }
    }

    pub fn new() -> Self {
        let mut m = Mt::fresh();
        m.layer = Some("0".into());
        m
    }

    fn eff_insert(&self) -> Vec3 {
        self.insert.unwrap_or(Vec3::from_xyz(0.0, 0.0, 0.0))
    }

    fn eff_dir(&self) -> Vec3 {
        self.text_direction.unwrap_or(Vec3::from_xyz(1.0, 0.0, 0.0))
    }

    fn eff_extrusion(&self) -> Vec3 {
        self.extrusion.unwrap_or(Vec3::from_xyz(0.0, 0.0, 1.0))
    }

    /// `load_columns_from_embedded_object`.
    pub fn load_embedded(&mut self, tags: &[Tag]) -> Res<()> {
        let mut cols = Cols::new();
        let (has_insert, has_dir, has_width) =
            (self.insert.is_some(), self.text_direction.is_some(), self.width.is_some());
        for (code, v) in tags {
            match *code {
                10 if !has_dir => {
                    self.text_direction = Some(vec3(v)?);
                    self.rotation = None;
                }
                11 if !has_insert => self.insert = Some(vec3(v)?),
                40 if !has_width => self.width = Some(f(v)?),
                41 => {
                    cols.defined_height = f(v)?;
                    self.defined_height = Some(cols.defined_height);
                }
                42 => cols.total_width = f(v)?,
                43 => cols.total_height = f(v)?,
                44 => cols.width = f(v)?,
                45 => cols.gutter = f(v)?,
                71 => cols.column_type = column_type(i(v)?)?,
                72 => cols.count = i(v)?,
                73 => cols.auto_height = i(v)? != 0,
                74 => cols.reversed = i(v)? != 0,
                46 => cols.heights.push(f(v)?),
                _ => {}
            }
        }
        if cols.count == 0 {
            if !cols.heights.is_empty() {
                cols.count = cols.heights.len() as i64;
            } else if cols.total_width > 0.0 {
                let wg = (cols.width + cols.gutter).abs();
                if wg > 1e-6 {
                    cols.count = ((cols.total_width + cols.gutter) / wg).round_ties_even() as i64;
                }
            }
        }
        self.cols = Some(cols);
        Ok(())
    }

    pub fn export_embedded(&self) -> Res<Vec<Value>> {
        let c = self.cols.as_ref().ok_or("AssertionError")?;
        let (d, p) = (self.eff_dir(), self.eff_insert());
        let width = self.width.ok_or("DXFValueError")?;
        let mut t = vec![
            json!([101, "Embedded Object"]),
            json!([70, 1]),
            json!([10, d.x]), json!([20, d.y]), json!([30, d.z]),
            json!([11, p.x]), json!([21, p.y]), json!([31, p.z]),
            json!([40, width]),
            json!([41, c.defined_height]),
            json!([42, c.total_width]),
            json!([43, c.total_height]),
            json!([71, c.column_type]),
            json!([72, if c.auto() { 0 } else { c.count }]),
            json!([44, c.width]),
            json!([45, c.gutter]),
            json!([73, c.auto_height as i64]),
            json!([74, c.reversed as i64]),
        ];
        t.extend(c.heights.iter().map(|h| json!([46, h])));
        Ok(t)
    }

    fn handles(&self) -> Res<Vec<String>> {
        let c = self.cols.as_ref().ok_or("AssertionError")?;
        if let Some(h) = c.linked_handles.as_ref().filter(|h| !h.is_empty()) {
            return Ok(h.clone());
        }
        let mut out = vec![];
        for col in &self.linked {
            if !col.alive {
                return Err("DXFStructureError".into());
            }
            out.push(col.handle.clone().ok_or("DXFStructureError")?);
        }
        Ok(out)
    }

    /// `set_column_xdata`: the ACAD group including the leading (1001, ACAD).
    pub fn set_column_xdata(&self) -> Res<Vec<Value>> {
        let c = self.cols.as_ref().ok_or("AssertionError")?;
        let mut t = vec![
            json!([1001, "ACAD"]),
            json!([1000, "ACAD_MTEXT_COLUMN_INFO_BEGIN"]),
            json!([1070, 75]), json!([1070, c.column_type]),
            json!([1070, 79]), json!([1070, c.auto_height as i64]),
            json!([1070, 76]), json!([1070, c.count]),
            json!([1070, 78]), json!([1070, c.reversed as i64]),
            json!([1070, 48]), json!([1040, c.width]),
            json!([1070, 49]), json!([1040, c.gutter]),
        ];
        if c.manual() {
            t.push(json!([1070, 50]));
            t.push(json!([1070, c.heights.len()]));
            t.extend(c.heights.iter().map(|h| json!([1040, h])));
        }
        t.push(json!([1000, "ACAD_MTEXT_COLUMN_INFO_END"]));
        t.push(json!([1000, "ACAD_MTEXT_COLUMNS_BEGIN"]));
        t.push(json!([1070, 47]));
        t.push(json!([1070, c.count]));
        t.extend(self.handles()?.iter().map(|h| json!([1005, h])));
        t.push(json!([1000, "ACAD_MTEXT_COLUMNS_END"]));
        if !c.manual() {
            t.push(json!([1000, "ACAD_MTEXT_DEFINED_HEIGHT_BEGIN"]));
            t.push(json!([1070, 46]));
            t.push(json!([1040, c.defined_height]));
            t.push(json!([1000, "ACAD_MTEXT_DEFINED_HEIGHT_END"]));
        }
        Ok(t)
    }

    pub fn setup_columns(&mut self, mut cols: Cols, linked: bool) -> Res<()> {
        if cols.column_type == 0 || cols.count <= 0 || cols.width <= 0.0 || cols.gutter < 0.0 {
            return Err("AssertionError".into());
        }
        if self.cols.is_some() {
            return Err("DXFStructureError".into());
        }
        self.width = Some(cols.width);
        self.defined_height = Some(cols.defined_height);
        if cols.total_height < 1e-6 {
            cols.total_height = cols.defined_height;
        }
        if cols.total_width < 1e-6 {
            cols.update_total_width();
        }
        let (count, offset_len) = (cols.count, cols.width + cols.gutter);
        self.cols = Some(cols);
        if linked {
            let mut insert = self.insert.unwrap_or(Vec3::from_xyz(0.0, 0.0, 0.0));
            let default_dir = Vec3::from_deg_angle(self.rotation.unwrap_or(0.0), 1.0);
            let offset = self.text_direction.unwrap_or(default_dir).normalize(offset_len);
            for _ in 0..count - 1 {
                insert = insert.add(offset);
                let mut col = self.attrs_clone();
                col.insert = Some(insert);
                self.linked.push(col);
            }
        }
        Ok(())
    }

    fn attrs_clone(&self) -> Mt {
        let mut m = self.clone();
        m.handle = None;
        m.text = String::new();
        m.cols = None;
        m.linked = vec![];
        m
    }

    pub fn sync_common_attribs(&mut self) {
        let src = self.clone();
        for col in &mut self.linked {
            if src.layer.is_some() {
                col.layer = src.layer.clone();
            }
            if src.width.is_some() {
                col.width = src.width;
            }
            if src.defined_height.is_some() {
                col.defined_height = src.defined_height;
            }
            if src.style.is_some() {
                col.style = src.style.clone();
            }
            if src.char_height.is_some() {
                col.char_height = src.char_height;
            }
            if src.text_direction.is_some() {
                col.text_direction = src.text_direction;
            }
            if src.rotation.is_some() {
                col.rotation = src.rotation;
            }
            if src.extrusion.is_some() {
                col.extrusion = src.extrusion;
            }
        }
    }

    pub fn preprocess_export(&mut self, version: &str) -> bool {
        if self.cols.is_some() && version < DXF2018 {
            if !self.linked.iter().all(|c| c.alive) {
                return false;
            }
            self.sync_common_attribs();
        }
        true
    }

    pub fn transform(&mut self, m: &Matrix44) -> Res<()> {
        let extrusion = self.eff_extrusion();
        let old_dir = match self.text_direction {
            Some(d) => d,
            None => Ocs::new(extrusion).to_wcs(Vec3::from_deg_angle(self.rotation.unwrap_or(0.0), 1.0)),
        };
        let state = MTextState {
            insert: self.eff_insert(),
            char_height: self.char_height.unwrap_or(DEFAULT_CHAR_HEIGHT),
            width: self.width,
            text_direction: Some(old_dir),
            rotation: None,
            extrusion,
        };
        let old_h = state.char_height;
        let t = transform_mtext(state, String::new(), m)?;
        let new_h = t.char_height;
        let close = (old_h - new_h).abs() <= 1e-9 * old_h.abs().max(new_h.abs());
        if !close && old_h.abs() > 1e-12 {
            self.text = scale_mtext_inline_commands(&self.text, new_h / old_h);
        }
        self.rotation = None;
        self.char_height = Some(t.char_height);
        self.width = t.width;
        self.insert = Some(t.insert);
        self.text_direction = Some(t.text_direction);
        self.extrusion = Some(t.extrusion);
        if self.cols.is_some() {
            let vertical = extrusion.cross(old_dir);
            let mag = |v: Vec3| {
                let r = m.transform_direction(v.x, v.y, v.z);
                Vec3::from_xyz(r[0], r[1], r[2]).magnitude()
            };
            let (hs, vs) = (mag(old_dir.normalize(1.0)), mag(vertical.normalize(1.0)));
            let c = self.cols.as_mut().unwrap();
            c.width *= hs;
            c.gutter *= hs;
            c.total_width *= hs;
            c.total_height *= vs;
            c.defined_height *= vs;
            c.heights.iter_mut().for_each(|h| *h *= vs);
            for col in &mut self.linked {
                col.transform(m)?;
            }
        }
        Ok(())
    }

    pub fn all_raw(&self) -> String {
        let mut s = self.text.clone();
        if self.cols.is_some() {
            self.linked.iter().for_each(|c| s.push_str(&c.text));
        }
        s
    }

    pub fn all_plain(&self, split: bool) -> Value {
        let own = |t: &str| fast_plain_mtext(t, true);
        if !split {
            let mut parts = vec![own(&self.text).join("\n")];
            if self.cols.is_some() {
                parts.extend(self.linked.iter().map(|c| own(&c.text).join("\n")));
            }
            return json!(parts.concat());
        }
        let mut content = own(&self.text);
        if self.cols.is_some() {
            if content.last().map(String::as_str) == Some("") {
                content.pop();
            }
            for c in &self.linked {
                content.extend(own(&c.text));
                if content.last().map(String::as_str) == Some("") {
                    content.pop();
                }
            }
        }
        json!(content)
    }

    pub fn dump(&self) -> Value {
        if !self.alive {
            return json!({"alive": false});
        }
        json!({
            "insert": jv(self.eff_insert()), "has_insert": self.insert.is_some(),
            "text_direction": jv(self.eff_dir()), "has_text_direction": self.text_direction.is_some(),
            "rotation": self.rotation, "width": self.width,
            "defined_height": self.defined_height,
            "style": self.style.clone().unwrap_or_else(|| "Standard".into()),
            "char_height": self.char_height.unwrap_or(DEFAULT_CHAR_HEIGHT),
            "extrusion": jv(self.eff_extrusion()), "text": self.text,
            "columns": self.cols.as_ref().map(|c| c.dump(self.linked.len())),
            "linked": self.linked.iter().map(Mt::dump).collect::<Vec<_>>(),
        })
    }
}
