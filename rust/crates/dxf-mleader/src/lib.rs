//! Geometry operations of the MLEADER context tree that need the math layer:
//! `transform`, `set_scale`, `apply_conversion_factor` and the BlockData
//! `matrix44` property of `src/ezdxf/entities/mleader.py`.

pub mod builder;
pub mod doc;
pub mod mtext_doc;
pub mod mline;
pub mod mtext_columns;
pub mod mtext_size;
pub mod render;

use dxf_doc::mleader::{BlockData, Break, Context, LeaderData, LeaderLine, MTextData};
use dxf_math::ocs::{OcsTransform, WcsTransform};
use dxf_math::{Matrix44, Vec3};
use dxf_tools::texthelp::scale_mtext_inline_commands;

pub type Arr = [f64; 3];
pub type Fail = &'static str;

const ZERO_DIVISION: Fail = "ZeroDivisionError";
const Z_AXIS: Arr = [0.0, 0.0, 1.0];

fn v(a: Arr) -> Vec3 {
    Vec3::from_xyz(a[0], a[1], a[2])
}

fn a(v: Vec3) -> Arr {
    [v.x, v.y, v.z]
}

fn point(m: &Matrix44, p: Arr) -> Arr {
    m.transform(p[0], p[1], p[2])
}

fn direction(m: &Matrix44, p: Arr) -> Vec3 {
    let r = m.transform_direction(p[0], p[1], p[2]);
    Vec3::from_xyz(r[0], r[1], r[2])
}

/// `Vec3.normalize(length)`: ZeroDivisionError on the null vector.
fn normalize(p: Vec3, length: f64) -> Result<Vec3, Fail> {
    if p.magnitude() == 0.0 {
        return Err(ZERO_DIVISION);
    }
    Ok(p.normalize(length))
}

fn direction_normalized(m: &Matrix44, p: Arr) -> Result<Arr, Fail> {
    Ok(a(normalize(direction(m, p), 1.0)?))
}

/// `math.isclose(a, b)` with the default tolerances.
fn isclose(x: f64, y: f64) -> bool {
    x == y || (x - y).abs() <= 1e-9 * x.abs().max(y.abs())
}

pub fn plane_z_axis(ctx: &Context) -> Result<Arr, Fail> {
    let z = normalize(v(ctx.plane_x_axis).cross(v(ctx.plane_y_axis)), 1.0)?;
    Ok(a(if ctx.plane_normal_reversed != 0 { z.neg() } else { z }))
}

pub fn transform_context(ctx: &mut Context, wcs: &WcsTransform) -> Result<(), Fail> {
    let m = &wcs.m;
    let scale = wcs.uniform_scale;
    ctx.scale *= scale;
    ctx.base_point = point(m, ctx.base_point);
    ctx.char_height *= scale;
    ctx.arrow_head_size *= scale;
    ctx.landing_gap_size *= scale;
    ctx.plane_origin = point(m, ctx.plane_origin);
    ctx.plane_x_axis = direction_normalized(m, ctx.plane_x_axis)?;
    ctx.plane_y_axis = direction_normalized(m, ctx.plane_y_axis)?;
    ctx.plane_normal_reversed = 0;
    let z_axis = v(direction_normalized(m, Z_AXIS)?);
    if z_axis.isclose(v(plane_z_axis(ctx)?).neg(), 1e-9, 1e-12) {
        ctx.plane_normal_reversed = 1;
    }
    for leader in &mut ctx.leaders {
        transform_leader(leader, wcs)?;
    }
    if let Some(mtext) = ctx.mtext.as_mut() {
        transform_mtext(mtext, wcs)?;
    }
    if let Some(block) = ctx.block.as_mut() {
        transform_block(block, wcs)?;
    }
    Ok(())
}

pub fn set_scale(ctx: &mut Context, value: f64) -> Result<(), Fail> {
    // The oracle catches ZeroDivisionError and returns without changes.
    if ctx.scale == 0.0 {
        return Ok(());
    }
    let factor = value / ctx.scale;
    ctx.scale = value;
    ctx.char_height *= factor;
    ctx.arrow_head_size *= factor;
    ctx.landing_gap_size *= factor;
    Ok(())
}

pub fn transform_leader(leader: &mut LeaderData, wcs: &WcsTransform) -> Result<(), Fail> {
    let m = &wcs.m;
    leader.last_leader_point = point(m, leader.last_leader_point);
    let dog_leg = match normalize(v(leader.dogleg_vector), leader.dogleg_length) {
        Ok(p) => direction(m, a(p)),
        Err(_) => direction(m, [leader.dogleg_length, 0.0, 0.0]),
    };
    leader.dogleg_vector = a(normalize(dog_leg, 1.0)?);
    leader.dogleg_length = dog_leg.magnitude();
    leader.breaks = leader.breaks.iter().map(|b| point(m, *b)).collect();
    for line in &mut leader.lines {
        transform_leader_line(line, wcs);
    }
    Ok(())
}

pub fn transform_leader_line(line: &mut LeaderLine, wcs: &WcsTransform) {
    let m = &wcs.m;
    line.vertices = line.vertices.iter().map(|p| point(m, *p)).collect();
    for value in &mut line.breaks {
        if let Break::Vertex(p) = value {
            *p = point(m, *p);
        }
    }
}

pub fn transform_mtext(mtext: &mut MTextData, wcs: &WcsTransform) -> Result<(), Fail> {
    let m = &wcs.m;
    let ocs = OcsTransform::from_extrusion(v(mtext.extrusion), m).map_err(|e| e.name())?;
    mtext.extrusion = a(ocs.new_extrusion());
    mtext.insert = point(m, mtext.insert);
    mtext.text_direction = direction_normalized(m, mtext.text_direction)?;
    mtext.rotation = ocs.transform_angle(mtext.rotation);
    let scale = wcs.uniform_scale;
    if isclose(scale, 1.0) || scale.abs() <= 1e-12 {
        return Ok(());
    }
    scale_mtext_sizes(mtext, scale);
    Ok(())
}

fn scale_mtext_sizes(mtext: &mut MTextData, factor: f64) {
    mtext.width *= factor;
    mtext.defined_height *= factor;
    mtext.column_width *= factor;
    mtext.column_gutter_width *= factor;
    mtext.column_sizes = mtext.column_sizes.iter().map(|s| s * factor).collect();
    mtext.default_content = scale_mtext_inline_commands(&mtext.default_content, factor);
}

pub fn mtext_apply_conversion_factor(mtext: &mut MTextData, factor: f64) {
    if isclose(factor, 1.0) || factor.abs() <= 1e-12 {
        return;
    }
    scale_mtext_sizes(mtext, factor);
}

pub fn block_apply_conversion_factor(block: &mut BlockData, factor: f64) {
    block.scale = a(v(block.scale).mul(factor));
}

fn transpose(values: [f64; 16]) -> [f64; 16] {
    let mut out = [0.0; 16];
    for r in 0..4 {
        for c in 0..4 {
            out[c * 4 + r] = values[r * 4 + c];
        }
    }
    out
}

/// `BlockData.matrix44` getter (stored transposed).
pub fn block_matrix44(block: &BlockData) -> Matrix44 {
    let m = if block.matrix.len() == 16 {
        Matrix44::from_slice(&block.matrix).expect("16 values")
    } else {
        Matrix44::identity()
    };
    Matrix44::from_slice(&transpose(m.as_array())).expect("16 values")
}

/// `BlockData.matrix44` setter.
pub fn set_block_matrix44(block: &mut BlockData, m: &Matrix44) {
    block.matrix = transpose(m.as_array()).to_vec();
}

pub fn transform_block(block: &mut BlockData, wcs: &WcsTransform) -> Result<(), Fail> {
    let m = &wcs.m;
    let ocs = OcsTransform::from_extrusion(v(block.extrusion), m).map_err(|e| e.name())?;
    block.extrusion = a(ocs.new_extrusion());
    block.insert = point(m, block.insert);
    let sx = block.scale[0] * wcs.uniform_scale;
    let sy = block.scale[1] * wcs.uniform_scale;
    let sz = ocs.transform_thickness(block.scale[2]);
    block.scale = [sx, sy, sz];
    block.rotation = Some(ocs.transform_angle(block.rotation.unwrap_or(0.0)));
    let product = block_matrix44(block).mul(*m);
    set_block_matrix44(block, &product);
    Ok(())
}
