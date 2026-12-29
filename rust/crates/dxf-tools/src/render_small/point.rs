//! Port of `ezdxf.render.point.virtual_entities` (geometry only).

use dxf_math::constructions::GeoError;
use dxf_math::ocs::Ocs;
use dxf_math::ucs::Ucs;
use dxf_math::Vec3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PointPrimitive {
    Line { start: Vec3, end: Vec3 },
    Circle { center: Vec3, radius: f64, extrusion: Option<Vec3> },
}

pub fn virtual_entities(
    location: Vec3,
    angle: f64,
    extrusion: Option<Vec3>,
    pdsize: f64,
    pdmode: i64,
) -> Result<Vec<PointPrimitive>, GeoError> {
    // Oracle quirk: `Point.ocs()` is a pass-through OCS, the extrusion attribute is
    // ignored for orientation and only its presence is observable.
    let ocs = Ocs::new(Vec3::from_xyz(0.0, 0.0, 1.0))?;
    let ucs = Ucs::new(location, Some(ocs.ux()), None, Some(ocs.uz()))?;
    let ucs = ucs.rotate_local_z((-angle).to_radians())?;
    let mut out = vec![];
    let radius = pdsize * 0.5;
    let has_circle = pdmode & 32 != 0;
    let has_square = pdmode & 64 != 0;
    let style = pdmode & 7;
    let v = |x: f64, y: f64| Vec3::from_xyz(x, y, 0.0);
    let neg = |p: Vec3| Vec3::from_xyz(-p.x, -p.y, -p.z);
    let mut sym = |out: &mut Vec<PointPrimitive>, o: Vec3| -> Result<(), GeoError> {
        out.push(PointPrimitive::Line { start: ucs.to_wcs(neg(o))?, end: ucs.to_wcs(o)? });
        Ok(())
    };
    match style {
        0 => sym(&mut out, v(0.0, 0.0))?,
        2 => {
            sym(&mut out, v(pdsize, 0.0))?;
            sym(&mut out, v(0.0, pdsize))?;
        }
        3 => {
            sym(&mut out, v(pdsize, pdsize))?;
            sym(&mut out, v(pdsize, -pdsize))?;
        }
        4 => out.push(PointPrimitive::Line { start: ucs.to_wcs(v(0.0, 0.0))?, end: ucs.to_wcs(v(0.0, radius))? }),
        _ => {}
    }
    if has_square {
        let (x1, x2, y1, y2) = (-radius, radius, -radius, radius);
        for (s, e) in [(v(x1, y1), v(x2, y1)), (v(x2, y1), v(x2, y2)), (v(x2, y2), v(x1, y2)), (v(x1, y2), v(x1, y1))] {
            out.push(PointPrimitive::Line { start: ucs.to_wcs(s)?, end: ucs.to_wcs(e)? });
        }
    }
    if has_circle {
        out.push(match extrusion {
            Some(_) => PointPrimitive::Circle { center: ocs.from_wcs(location), radius, extrusion: Some(ocs.uz()) },
            None => PointPrimitive::Circle { center: location, radius, extrusion: None },
        });
    }
    Ok(out)
}
