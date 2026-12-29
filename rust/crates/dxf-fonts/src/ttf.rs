//! Port of `ezdxf.fonts.ttfonts` (`TTFontRenderer`) on top of `ttf-parser`.
//!
//! # API for call-site crates (do not depend on `ttf-parser` directly)
//!
//! ```ignore
//! // Raw renderer, font units, `kerning` mirrors `TTFontRenderer(font, kerning=..)`:
//! let mut f = dxf_fonts::ttf::TtfFont::from_bytes(bytes, false)?;   // Err: "TTLibError" | "UnsupportedFont"
//! let w: f64 = f.glyph_width('A');                  // advance (hmtx), .notdef width on cmap miss
//! let p: Path2d = f.glyph_path('A');                // raw outline, lines/quadratic/cubic, no flattening
//! let m: Measurements = f.measurements();           // baseline/cap/x/descender from "x", "A", "p"
//! let len = f.text_length("Text", cap_height, width_factor)?;
//! let paths = f.text_glyph_paths("Text", cap_height, width_factor)?;
//!
//! // `TrueTypeFont`/`_UnmanagedTrueTypeFont` equivalent (measurements/space width scaled):
//! let font: dxf_fonts::fonts::CachedFont = dxf_fonts::fonts::sideload_ttf(bytes, cap_height, width_factor)?;
//! font.text_width("abc")?; font.text_width_ex(..)?; font.text_path(..)?; font.text_glyph_paths(..)?;
//! font.space_width(); font.measurements;
//! // Managed lookup by file name: `FontManager::make_ttf_font(name, cap_height, width_factor)`.
//! ```
//!
//! `glyf` outlines are decoded here (not through ttf-parser's outline builder) because
//! ttf-parser starts contours at synthetic midpoints; fontTools starts at the first on-curve
//! point. CFF/OTF outlines (`OTTO`) come from ttf-parser's builder. Deviations: variable fonts
//! (`gvar`) are not applied: `TTFont.getGlyphSet()` is called without a location, so the oracle
//! draws the default instance too (verified, see test_fonts_ttf_parity). Cubic `glyf` points
//! (flag 0x80) are ported. Component point matching (`ARGS_ARE_XY_VALUES` unset) stops the glyph:
//! the oracle raises `AttributeError` there after drawing the earlier components; no system font
//! has such a component, and `outline` has no error channel.

use crate::fonts::{Glyphs, Measurements};
use crate::shapefile::{to_glyph_path, E};
use dxf_math::{Matrix44, Vec3};
use dxf_path::Path;
use dxf_shapes::npshapes::{Path2d, P2};
use std::collections::HashMap;
use ttf_parser::{name::PlatformId, Face, GlyphId, OutlineBuilder, Tag};

pub const TTLIB_ERROR: E = "TTLibError";
pub const UNSUPPORTED_FONT: E = "UnsupportedFont";
pub const ZERO_DIVISION: E = "ZeroDivisionError";

/// `getBestCmap()` default `cmapPreferences`.
const CMAP_PREFERENCES: [(u16, u16); 8] = [(3, 10), (0, 6), (0, 4), (3, 1), (0, 3), (0, 2), (0, 1), (0, 0)];
const NAME_ID_FAMILY: u16 = 1;
const KERN_TAG: Tag = Tag::from_bytes(b"kern");

const MAC_ROMAN_HIGH: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»… ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";

fn platform_num(p: PlatformId) -> u16 {
    match p {
        PlatformId::Unicode => 0,
        PlatformId::Macintosh => 1,
        PlatformId::Iso => 2,
        PlatformId::Windows => 3,
        PlatformId::Custom => 4,
    }
}

/// Builds a `Path` like the oracle's `PathPen` fed by `glyf`/`CFF` draw calls.
struct PathPen {
    path: Path,
    contour_start: P2,
    pending_line: Option<P2>,
    err: Option<E>,
}

impl PathPen {
    fn new() -> PathPen {
        PathPen {
            path: Path::default(),
            contour_start: (0.0, 0.0),
            pending_line: None,
            err: None,
        }
    }

    fn flush(&mut self) -> Result<(), E> {
        if let Some((x, y)) = self.pending_line.take() {
            self.path.line_to(Vec3::from_xyz(x, y, 0.0))?;
        }
        Ok(())
    }

    fn fail(&mut self, e: E) {
        if self.err.is_none() {
            self.err = Some(e);
        }
    }

    fn finish(mut self) -> Result<Path, E> {
        if let Some(e) = self.err.take() {
            return Err(e);
        }
        Ok(self.path)
    }
}

impl OutlineBuilder for PathPen {
    fn move_to(&mut self, x: f32, y: f32) {
        if self.err.is_some() {
            return;
        }
        if let Err(e) = self.flush() {
            self.fail(e);
            return;
        }
        let p = (f64::from(x), f64::from(y));
        self.contour_start = p;
        if let Err(e) = self.path.move_to(Vec3::from_xyz(p.0, p.1, 0.0)) {
            self.fail(e);
        }
    }

    // The final line back to the contour start is implied by `closePath` in the oracle.
    fn line_to(&mut self, x: f32, y: f32) {
        if self.err.is_some() {
            return;
        }
        if let Err(e) = self.flush() {
            self.fail(e);
            return;
        }
        self.pending_line = Some((f64::from(x), f64::from(y)));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        if self.err.is_some() {
            return;
        }
        if let Err(e) = self.flush() {
            self.fail(e);
            return;
        }
        if let Err(e) = self.path.curve3_to(
            Vec3::from_xyz(f64::from(x), f64::from(y), 0.0),
            Vec3::from_xyz(f64::from(x1), f64::from(y1), 0.0),
        ) {
            self.fail(e);
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        if self.err.is_some() {
            return;
        }
        if let Err(e) = self.flush() {
            self.fail(e);
            return;
        }
        if let Err(e) = self.path.curve4_to(
            Vec3::from_xyz(f64::from(x), f64::from(y), 0.0),
            Vec3::from_xyz(f64::from(x1), f64::from(y1), 0.0),
            Vec3::from_xyz(f64::from(x2), f64::from(y2), 0.0),
        ) {
            self.fail(e);
        }
    }

    fn close(&mut self) {
        if self.err.is_some() {
            return;
        }
        if self.pending_line != Some(self.contour_start) {
            if let Err(e) = self.flush() {
                self.fail(e);
                return;
            }
        }
        self.pending_line = None;
        if let Err(e) = self.path.close_sub_path() {
            self.fail(e);
        }
    }
}

const GLYF_TAG: Tag = Tag::from_bytes(b"glyf");
const LOCA_TAG: Tag = Tag::from_bytes(b"loca");
const HEAD_TAG: Tag = Tag::from_bytes(b"head");
const MAX_COMPONENT_DEPTH: u8 = 16;

const ARG_1_AND_2_ARE_WORDS: u16 = 0x1;
const ARGS_ARE_XY_VALUES: u16 = 0x2;
const WE_HAVE_A_SCALE: u16 = 0x8;
const MORE_COMPONENTS: u16 = 0x20;
const WE_HAVE_AN_X_AND_Y_SCALE: u16 = 0x40;
const WE_HAVE_A_TWO_BY_TWO: u16 = 0x80;
const FLAG_ON_CURVE: u8 = 0x1;
const FLAG_CUBIC: u8 = 0x80;
const FLAG_X_SHORT: u8 = 0x2;
const FLAG_Y_SHORT: u8 = 0x4;
const FLAG_REPEAT: u8 = 0x8;
const FLAG_X_SAME: u8 = 0x10;
const FLAG_Y_SAME: u8 = 0x20;

/// fontTools `Transform` as 6-tuple `(xx, xy, yx, yy, dx, dy)`.
type Affine = (f64, f64, f64, f64, f64, f64);
const IDENTITY: Affine = (1.0, 0.0, 0.0, 1.0, 0.0, 0.0);

/// `Transform.transform(other)`.
fn affine_then(me: Affine, other: Affine) -> Affine {
    let (xx1, xy1, yx1, yy1, dx1, dy1) = other;
    let (xx2, xy2, yx2, yy2, dx2, dy2) = me;
    (
        xx1 * xx2 + xy1 * yx2,
        xx1 * xy2 + xy1 * yy2,
        yx1 * xx2 + yy1 * yx2,
        yx1 * xy2 + yy1 * yy2,
        xx2 * dx1 + yx2 * dy1 + dx2,
        xy2 * dx1 + yy2 * dy1 + dy2,
    )
}

struct Rd<'a>(&'a [u8], usize);

impl Rd<'_> {
    fn u8(&mut self) -> Option<u8> {
        let v = *self.0.get(self.1)?;
        self.1 += 1;
        Some(v)
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes([self.u8()?, self.u8()?]))
    }
    fn i16(&mut self) -> Option<i16> {
        self.u16().map(|v| v as i16)
    }
}

fn v3(p: P2) -> Vec3 {
    Vec3::from_xyz(p.0, p.1, 0.0)
}

fn mid(a: P2, b: P2) -> P2 {
    (0.5 * (a.0 + b.0), 0.5 * (a.1 + b.1))
}

/// `BasePen.qCurveTo` with an on-curve end point (or `None` for all-off-curve contours).
fn q_curve_to(path: &mut Path, points: &[P2], implied_start: bool) -> Result<(), E> {
    let mut pts = points.to_vec();
    if implied_start {
        let start = mid(pts[pts.len() - 1], pts[0]);
        path.move_to(v3(start))?;
        pts.push(start);
    }
    let n = pts.len() - 1;
    for i in 0..n.saturating_sub(1) {
        path.curve3_to(v3(mid(pts[i], pts[i + 1])), v3(pts[i]))?;
    }
    path.curve3_to(v3(pts[n]), v3(pts[n - 1]))?;
    Ok(())
}

/// Glyph point: position, on-curve flag, cubic flag (`flagCubic`, OpenType glyf cubic proposal).
type GlyphPoint = (P2, bool, bool);

fn curve_to(path: &mut Path, p1: P2, p2: P2, p3: P2) -> Result<(), E> {
    path.curve4_to(v3(p3), v3(p1), v3(p2))
}

/// `Glyph.draw()` of a simple glyph: one contour.
fn draw_contour(path: &mut Path, contour: &[GlyphPoint]) -> Result<(), E> {
    let Some(first_on) = contour.iter().position(|c| c.1) else {
        let pts: Vec<P2> = contour.iter().map(|c| c.0).collect();
        if contour.iter().all(|c| c.2) && pts.len() % 2 == 0 {
            let count = pts.len();
            path.move_to(v3(mid(pts[count - 1], pts[0])))?;
            for i in (0..count).step_by(2) {
                let (p1, p2, p4) = (
                    pts[i],
                    pts[i + 1],
                    pts[if i + 2 < count { i + 2 } else { 0 }],
                );
                curve_to(path, p1, p2, mid(p2, p4))?;
            }
        } else {
            q_curve_to(path, &pts, true)?;
        }
        path.close_sub_path()?;
        return Ok(());
    };
    let mut rest: Vec<GlyphPoint> = contour[first_on + 1..]
        .iter()
        .chain(&contour[..=first_on])
        .copied()
        .collect();
    path.move_to(v3(rest[rest.len() - 1].0))?;
    while !rest.is_empty() {
        let next_on = rest
            .iter()
            .position(|c| c.1)
            .expect("contour ends in an on-curve point")
            + 1;
        if next_on == 1 {
            if rest.len() > 1 {
                path.line_to(v3(rest[0].0))?;
            }
        } else {
            let pts: Vec<P2> = rest[..next_on].iter().map(|c| c.0).collect();
            if rest[..next_on - 1].iter().any(|c| c.2) && next_on >= 3 && (next_on - 1) % 2 == 0 {
                for i in (0..next_on - 3).step_by(2) {
                    curve_to(path, pts[i], pts[i + 1], mid(pts[i + 1], pts[i + 2]))?;
                }
                curve_to(path, pts[next_on - 3], pts[next_on - 2], pts[next_on - 1])?;
            } else {
                q_curve_to(path, &pts, false)?;
            }
        }
        rest.drain(..next_on);
    }
    path.close_sub_path()?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kerning {
    /// `NoKerning`
    None,
    /// `KerningTable`; values are 0 when the font has no format-0 subtable.
    Table,
}

pub struct TtfFont {
    data: Vec<u8>,
    cmap_subtable: u16,
    kerning: Kerning,
    measurements: Measurements,
    space_width: f64,
    notdef_width: f64,
    path_cache: HashMap<char, Path2d>,
    width_cache: HashMap<char, f64>,
}

impl TtfFont {
    /// `TTFontRenderer(TTFont(data, fontNumber=0), kerning)`.
    pub fn from_bytes(data: Vec<u8>, kerning: bool) -> Result<TtfFont, E> {
        let (cmap_subtable, has_kern) = {
            let face = Face::parse(&data, 0).map_err(|_| TTLIB_ERROR)?;
            let cmap = face.tables().cmap.ok_or(UNSUPPORTED_FONT)?;
            let ids: Vec<(u16, u16)> = (0..cmap.subtables.len())
                .map(|i| cmap.subtables.get(i).map(|s| (platform_num(s.platform_id), s.encoding_id)).unwrap_or((u16::MAX, 0)))
                .collect();
            let idx = CMAP_PREFERENCES
                .iter()
                .find_map(|pref| ids.iter().position(|id| id == pref))
                .ok_or(UNSUPPORTED_FONT)?;
            (idx as u16, face.raw_face().table(KERN_TAG).is_some())
        };
        let mut f = TtfFont {
            data,
            cmap_subtable,
            kerning: if kerning && has_kern { Kerning::Table } else { Kerning::None },
            measurements: Measurements { baseline: 0.0, cap_height: 0.0, x_height: 0.0, descender_height: 0.0 },
            space_width: 0.0,
            notdef_width: 0.0,
            path_cache: HashMap::new(),
            width_cache: HashMap::new(),
        };
        f.notdef_width = f.advance(GlyphId(0));
        f.measurements = f.detect_measurements()?;
        f.space_width = f.glyph_width(' ');
        Ok(f)
    }

    fn face(&self) -> Face<'_> {
        Face::parse(&self.data, 0).expect("validated by from_bytes")
    }

    fn advance(&self, gid: GlyphId) -> f64 {
        self.face().glyph_hor_advance(gid).map_or(0.0, f64::from)
    }

    /// Glyph id of `char` in the best cmap, `None` for a cmap miss.
    pub fn glyph_id(&self, c: char) -> Option<u16> {
        let face = self.face();
        let sub = face.tables().cmap?.subtables.get(self.cmap_subtable)?;
        sub.glyph_index(c as u32).map(|g| g.0)
    }

    fn glyph_or_notdef(&self, c: char) -> GlyphId {
        GlyphId(self.glyph_id(c).unwrap_or(0))
    }

    pub fn font_name(&self) -> String {
        let face = self.face();
        let names = face.names();
        for i in 0..names.len() {
            let Some(rec) = names.get(i) else { continue };
            if rec.name_id == NAME_ID_FAMILY {
                return decode_name(platform_num(rec.platform_id), rec.encoding_id, rec.name);
            }
        }
        "unknown".to_string()
    }

    /// Raw (font unit) measurements.
    pub fn measurements(&self) -> Measurements {
        self.measurements
    }

    pub fn space_width(&self) -> f64 {
        self.space_width
    }

    pub fn has_kerning_table(&self) -> bool {
        self.kerning == Kerning::Table
    }

    fn detect_measurements(&mut self) -> Result<Measurements, E> {
        let (x_min, x_max) = y_extents(&self.glyph_path('x')?);
        let baseline = x_min;
        let x_height = x_max - baseline;
        let (_, a_max) = y_extents(&self.glyph_path('A')?);
        let cap_height = a_max - baseline;
        let (p_min, _) = y_extents(&self.glyph_path('p')?);
        let descender_height = baseline - p_min;
        Ok(Measurements {
            baseline,
            cap_height,
            x_height,
            descender_height,
        })
    }

    /// `1.0 / cap_height * cap_height_arg`; `ZeroDivisionError` for fonts without cap height.
    pub fn scaling_factor(&self, cap_height: f64) -> Result<f64, E> {
        if self.measurements.cap_height == 0.0 {
            return Err(ZERO_DIVISION);
        }
        Ok(1.0 / self.measurements.cap_height * cap_height)
    }

    /// Raw glyph width without scaling (`.notdef` width on cmap miss).
    pub fn glyph_width(&mut self, c: char) -> f64 {
        if let Some(&w) = self.width_cache.get(&c) {
            return w;
        }
        let w = match self.glyph_id(c) {
            Some(g) => self.advance(GlyphId(g)),
            None => self.notdef_width,
        };
        self.width_cache.insert(c, w);
        w
    }

    /// Raw glyph outline without scaling (`.notdef` outline on cmap miss).
    pub fn glyph_path(&mut self, c: char) -> Result<Path2d, E> {
        if let Some(p) = self.path_cache.get(&c) {
            return Ok(p.clone());
        }
        let gid = self.glyph_or_notdef(c);
        let path = self.outline(gid)?;
        self.path_cache.insert(c, path.clone());
        Ok(path)
    }

    fn outline(&self, gid: GlyphId) -> Result<Path2d, E> {
        let face = self.face();
        if face.tables().cff.is_some() {
            let mut pen = PathPen::new();
            let _ = face.outline_glyph(gid, &mut pen);
            let path = pen.finish()?;
            return to_glyph_path(&path).map_err(|_| "invalid glyph path");
        }
        let mut path = Path::default();
        let top_offset = face
            .glyph_hor_side_bearing(gid)
            .zip(
                self.glyf_slice(&face, gid)
                    .and_then(|d| d.get(2..4).map(|b| i16::from_be_bytes([b[0], b[1]]))),
            )
            .map_or(0.0, |(lsb, x_min)| f64::from(lsb) - f64::from(x_min));
        self.draw_glyf(&face, gid, IDENTITY, top_offset, 0, &mut path)?;
        to_glyph_path(&path).map_err(|_| "invalid glyph path")
    }

    fn glyf_slice<'a>(&self, face: &Face<'a>, gid: GlyphId) -> Option<&'a [u8]> {
        let raw = face.raw_face();
        let glyf = raw.table(GLYF_TAG)?;
        let loca = raw.table(LOCA_TAG)?;
        let long = i16::from_be_bytes(raw.table(HEAD_TAG)?.get(50..52)?.try_into().ok()?) != 0;
        let i = usize::from(gid.0);
        let (a, b) = if long {
            let at = |k: usize| loca.get(k * 4..k * 4 + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize);
            (at(i)?, at(i + 1)?)
        } else {
            let at = |k: usize| loca.get(k * 2..k * 2 + 2).map(|b| usize::from(u16::from_be_bytes([b[0], b[1]])) * 2);
            (at(i)?, at(i + 1)?)
        };
        if b <= a {
            return None;
        }
        glyf.get(a..b)
    }

    fn draw_glyf(
        &self,
        face: &Face<'_>,
        gid: GlyphId,
        t: Affine,
        offset: f64,
        depth: u8,
        path: &mut Path,
    ) -> Result<(), E> {
        if depth > MAX_COMPONENT_DEPTH {
            return Ok(());
        }
        let Some(data) = self.glyf_slice(face, gid) else {
            return Ok(());
        };
        let mut r = Rd(data, 0);
        let Some(n_contours) = r.i16() else {
            return Ok(());
        };
        r.1 = 10;
        if n_contours < 0 {
            self.draw_components(face, &mut r, t, depth, path)?;
            return Ok(());
        }
        Self::draw_simple(&mut r, n_contours as usize, t, offset, path)
    }

    fn draw_simple(
        r: &mut Rd,
        n_contours: usize,
        t: Affine,
        offset: f64,
        path: &mut Path,
    ) -> Result<(), E> {
        let Some(end_pts) = (0..n_contours)
            .map(|_| r.u16().map(usize::from))
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(());
        };
        let total = end_pts.last().map_or(0, |e| e + 1);
        let Some(instr) = r.u16() else {
            return Ok(());
        };
        r.1 += usize::from(instr);
        let mut flags = Vec::with_capacity(total);
        while flags.len() < total {
            let Some(f) = r.u8() else {
                return Ok(());
            };
            flags.push(f);
            if f & FLAG_REPEAT != 0 {
                let Some(rep) = r.u8() else {
                    return Ok(());
                };
                for _ in 0..rep {
                    flags.push(f);
                }
            }
        }
        flags.truncate(total);
        let mut coords = |short: u8, same: u8| -> Option<Vec<f64>> {
            let mut v = 0i32;
            flags
                .iter()
                .map(|&f| {
                    if f & short != 0 {
                        let d = i32::from(r.u8()?);
                        v += if f & same != 0 { d } else { -d };
                    } else if f & same == 0 {
                        v += i32::from(r.i16()?);
                    }
                    Some(f64::from(v))
                })
                .collect()
        };
        let (Some(xs), Some(ys)) = (coords(FLAG_X_SHORT, FLAG_X_SAME), coords(FLAG_Y_SHORT, FLAG_Y_SAME)) else {
            return Ok(());
        };
        let pts: Vec<GlyphPoint> = (0..total)
            .map(|i| {
                let (x, y) = (xs[i] + offset, ys[i]);
                let (xx, xy, yx, yy, dx, dy) = t;
                (
                    (xx * x + yx * y + dx, xy * x + yy * y + dy),
                    flags[i] & FLAG_ON_CURVE != 0,
                    flags[i] & FLAG_CUBIC != 0,
                )
            })
            .collect();
        let mut start = 0;
        for end in end_pts {
            draw_contour(path, &pts[start..=end])?;
            start = end + 1;
        }
        Ok(())
    }

    fn draw_components(
        &self,
        face: &Face<'_>,
        r: &mut Rd,
        t: Affine,
        depth: u8,
        path: &mut Path,
    ) -> Result<(), E> {
        loop {
            let Some(flags) = r.u16() else {
                return Ok(());
            };
            let Some(comp_id) = r.u16() else {
                return Ok(());
            };
            let comp = GlyphId(comp_id);
            let (dx, dy) = if flags & ARG_1_AND_2_ARE_WORDS != 0 {
                let (Some(x), Some(y)) = (r.i16(), r.i16()) else {
                    return Ok(());
                };
                (f64::from(x), f64::from(y))
            } else {
                let (Some(x), Some(y)) = (r.u8(), r.u8()) else {
                    return Ok(());
                };
                (f64::from(x as i8), f64::from(y as i8))
            };
            if flags & ARGS_ARE_XY_VALUES == 0 {
                return Ok(());
            }
            let f14 = |r: &mut Rd| r.i16().map(|v| f64::from(v) / 16384.0);
            let (xx, xy, yx, yy) = if flags & WE_HAVE_A_SCALE != 0 {
                let Some(s) = f14(r) else {
                    return Ok(());
                };
                (s, 0.0, 0.0, s)
            } else if flags & WE_HAVE_AN_X_AND_Y_SCALE != 0 {
                let (Some(a), Some(d)) = (f14(r), f14(r)) else {
                    return Ok(());
                };
                (a, 0.0, 0.0, d)
            } else if flags & WE_HAVE_A_TWO_BY_TWO != 0 {
                let (Some(xx), Some(xy), Some(yx), Some(yy)) = (f14(r), f14(r), f14(r), f14(r)) else {
                    return Ok(());
                };
                (xx, xy, yx, yy)
            } else {
                (1.0, 0.0, 0.0, 1.0)
            };
            self.draw_glyf(
                face,
                comp,
                affine_then(t, (xx, xy, yx, yy, dx, dy)),
                0.0,
                depth + 1,
                path,
            )?;
            if flags & MORE_COMPONENTS == 0 {
                return Ok(());
            }
        }
    }

    /// `KerningTable.get`: format 0 pair value in font units, `0.0` for misses.
    pub fn kerning(&self, c0: Option<char>, c1: char) -> f64 {
        if self.kerning == Kerning::None {
            return 0.0;
        }
        let (Some(c0), Some(g0), Some(g1)) = (c0, c0.and_then(|c| self.glyph_id(c)), self.glyph_id(c1)) else {
            return 0.0;
        };
        let _ = c0;
        let face = self.face();
        let Some(kern) = face.tables().kern else { return 0.0 };
        for sub in kern.subtables {
            if let ttf_parser::kern::Format::Format0(s) = sub.format {
                return s.glyphs_kerning(GlyphId(g0), GlyphId(g1)).map_or(0.0, f64::from);
            }
        }
        0.0
    }

    pub fn text_length(&mut self, s: &str, cap_height: f64, width_factor: f64) -> Result<f64, E> {
        let scale = self.scaling_factor(cap_height)?;
        if self.kerning == Kerning::Table {
            let mut length = 0.0;
            let mut c0 = None;
            for c1 in s.chars() {
                length += self.kerning(c0, c1) + self.glyph_width(c1);
                c0 = Some(c1);
            }
            return Ok(length * scale * width_factor);
        }
        let sum: f64 = s.chars().map(|c| self.glyph_width(c)).sum();
        Ok(sum * scale * width_factor)
    }

    pub fn text_glyph_paths(&mut self, s: &str, cap_height: f64, width_factor: f64) -> Result<Vec<Path2d>, E> {
        let resize = self.scaling_factor(cap_height)?;
        let y_factor = resize;
        let x_factor = resize * width_factor;
        let mut m = Matrix44::scale(x_factor, Some(y_factor), Some(1.0)).as_array();
        m[13] = -self.measurements.baseline * y_factor;
        let mut out = vec![];
        let mut x_offset = 0.0;
        let mut prev = None;
        for c in s.chars() {
            if self.kerning == Kerning::Table {
                x_offset += self.kerning(prev, c) * x_factor;
            }
            m[12] = x_offset;
            let mut glyph = self.glyph_path(c)?;
            glyph.transform_inplace(&m).map_err(|e| e.name())?;
            if glyph.len() > 0 {
                out.push(glyph);
            }
            x_offset += self.glyph_width(c) * x_factor;
            prev = Some(c);
        }
        Ok(out)
    }

    pub fn text_path(&mut self, s: &str, cap_height: f64, width_factor: f64) -> Result<Path2d, E> {
        let paths = self.text_glyph_paths(s, cap_height, width_factor)?;
        if paths.is_empty() {
            return Ok(Path2d::empty());
        }
        Path2d::concatenate(&paths).map_err(|e| e.name())
    }
}

/// `(min_y, max_y)` of the control vertices (`BoundingBox2d(path.control_vertices())`).
fn y_extents(p: &Path2d) -> (f64, f64) {
    let mut it = p.v.iter().map(|v| v.1);
    let first = it.next().unwrap_or(0.0);
    it.fold((first, first), |(lo, hi), y| (lo.min(y), hi.max(y)))
}

fn decode_name(platform: u16, encoding: u16, raw: &[u8]) -> String {
    let is_utf16 = platform == 0 || (platform == 3 && matches!(encoding, 0 | 1 | 10));
    if is_utf16 {
        let units: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&units);
    }
    if platform == 1 && encoding == 0 {
        let high: Vec<char> = MAC_ROMAN_HIGH.chars().collect();
        return raw.iter().map(|&b| if b < 128 { b as char } else { high[usize::from(b) - 128] }).collect();
    }
    raw.iter().map(|&b| b as char).collect()
}

impl Glyphs for TtfFont {
    fn raw_space_width(&self) -> f64 {
        self.space_width
    }

    fn raw_measurements(&self) -> Measurements {
        self.measurements
    }

    fn scaling_factor(&self, cap_height: f64) -> f64 {
        TtfFont::scaling_factor(self, cap_height).unwrap_or(f64::NAN)
    }

    fn text_length(&mut self, text: &str, cap_height: f64, width_factor: f64) -> Result<f64, E> {
        TtfFont::text_length(self, text, cap_height, width_factor)
    }

    fn glyph_paths(&mut self, text: &str, cap_height: f64, width_factor: f64) -> Result<Vec<Path2d>, E> {
        self.text_glyph_paths(text, cap_height, width_factor)
    }

    fn text_path(&mut self, text: &str, cap_height: f64, width_factor: f64) -> Result<Path2d, E> {
        TtfFont::text_path(self, text, cap_height, width_factor)
    }
}
