//! Port of pooltool/objects/table/layout.py
//!
//! Work package C08 (see `port/packages.md`).
//!
//! Functions that build table geometry from table parameters.
//!
//! The insertion order of the dictionaries matters: it decides the order in
//! which collisions are checked downstream (linear keys `3, 6, 15, 12, 18, 9,
//! 5, 4, 13, 14, 1, 2, 8, 7, 11, 10, 16, 17`; circular keys `1t, 2t, 4t, 5t,
//! 7t, 8t, 10t, 11t, 13t, 14t, 16t, 17t`; pockets `lb, lc, lt, rb, rc, rt`).
//!
//! `np.cos`, `np.sin`, `np.tan`, `np.arctan2`, `np.hypot` and `np.sqrt` on
//! scalars are the C library's functions, which Rust's `f64` methods call too
//! (CONTRACT.md 5.1, 5.7).

use std::f64::consts::PI;

use crate::compat::{IndexMap, python};
use crate::error::{Error, Result};
use crate::objects::table::components::{
    CircularCushionSegment, CushionDirection, CushionSegments, LinearCushionSegment, Pocket,
};
use crate::objects::table::specs::{BilliardTableSpecs, PocketTableSpecs, SnookerTableSpecs};

/// `_arr(*args)`: a float64 array of three numbers.
fn _arr(x: f64, y: f64, z: f64) -> [f64; 3] {
    [x, y, z]
}

/// The start azimuth and span of a jaw's nose circle between its two rail ends.
///
/// Exactly two linear segment endpoints lie on the nose circle, one from the
/// rail and one from the pocket facing. The physical nose is the shorter arc
/// between them, measured counterclockwise from its start.
///
/// Errors: `AssertionError` (`"{n} rail ends on the nose circle"`) unless
/// exactly two endpoints lie on the circle.
pub fn _jaw_arc(
    center: &[f64; 3],
    radius: f64,
    linear: &IndexMap<String, LinearCushionSegment>,
) -> Result<(f64, f64)> {
    let mut azimuths: Vec<f64> = Vec::new();
    for segment in linear.values() {
        for p in [&segment.p1, &segment.p2] {
            if ((p[0] - center[0]).hypot(p[1] - center[1]) - radius).abs() < 1e-9 {
                azimuths.push((p[1] - center[1]).atan2(p[0] - center[0]));
            }
        }
    }
    if azimuths.len() != 2 {
        return Err(Error::Assertion(format!(
            "{} rail ends on the nose circle",
            azimuths.len()
        )));
    }
    let (mut start, end) = (azimuths[0], azimuths[1]);
    // np.float64 `%` is Python's float modulo (the divisor is not zero).
    let mut span = python::float_mod(end - start, 2.0 * PI)?;
    if span > PI {
        (start, span) = (end, 2.0 * PI - span);
    }
    Ok((start, span))
}

/// The four cushions of a billiard table (`create_billiard_table_cushion_segments`).
pub fn create_billiard_table_cushion_segments(
    specs: &BilliardTableSpecs,
) -> Result<CushionSegments> {
    let h = specs.cushion_height;
    let mut linear = IndexMap::new();
    // long segments
    linear.insert(
        "3".to_string(),
        LinearCushionSegment::new(
            "3",
            _arr(0.0, 0.0, h),
            _arr(0.0, specs.l, h),
            specs.cushion_nose_radius,
            Some(CushionDirection::SIDE2),
        )?,
    );
    linear.insert(
        "12".to_string(),
        LinearCushionSegment::new(
            "12",
            _arr(specs.w, specs.l, h),
            _arr(specs.w, 0.0, h),
            specs.cushion_nose_radius,
            Some(CushionDirection::SIDE1),
        )?,
    );
    linear.insert(
        "9".to_string(),
        LinearCushionSegment::new(
            "9",
            _arr(0.0, specs.l, h),
            _arr(specs.w, specs.l, h),
            specs.cushion_nose_radius,
            Some(CushionDirection::SIDE1),
        )?,
    );
    linear.insert(
        "18".to_string(),
        LinearCushionSegment::new(
            "18",
            _arr(0.0, 0.0, h),
            _arr(specs.w, 0.0, h),
            specs.cushion_nose_radius,
            Some(CushionDirection::SIDE2),
        )?,
    );
    CushionSegments::new(linear, IndexMap::new())
}

/// The 18 linear and 12 circular cushion segments of a pocket table
/// (`create_pocket_table_cushion_segments`); `specs` is a
/// [`PocketTableSpecs`] or [`SnookerTableSpecs`] (see
/// [`PocketGeometry`]).
///
/// <https://ekiefl.github.io/2020/12/20/pooltool-alg/#ball-cushion-collision-times>
/// for the diagram.
pub fn create_pocket_table_cushion_segments(
    specs: impl Into<PocketGeometry>,
) -> Result<CushionSegments> {
    let specs: PocketGeometry = specs.into();
    // The pooltool code reads these fields of either specs class.
    let PocketGeometry {
        l,
        w,
        cushion_width,
        cushion_height,
        cushion_nose_radius,
        corner_pocket_width,
        corner_pocket_angle,
        corner_jaw_radius,
        side_pocket_width,
        side_pocket_angle,
        side_jaw_radius,
        ..
    } = specs;

    let cw = cushion_width;
    let ca = (corner_pocket_angle + 45.0) * PI / 180.0;
    let sa = side_pocket_angle * PI / 180.0;
    let pw = corner_pocket_width;
    let sw = side_pocket_width;
    let h = cushion_height;
    let rc = corner_jaw_radius;
    let rs = side_jaw_radius;
    let dc = corner_jaw_radius / ((PI / 2.0 + ca) / 2.0).tan();
    let ds = side_jaw_radius / ((PI / 2.0 + sa) / 2.0).tan();
    // `np.cos(np.pi / 4)` appears in every corner formula; it is a pure
    // function of a constant, so computing it once gives the same bits.
    let c45 = (PI / 4.0).cos();
    let nose = cushion_nose_radius;
    let (s1, s2) = (CushionDirection::SIDE1, CushionDirection::SIDE2);

    // Formulas in the order of the upstream dictionary.
    let rows: [(&str, [f64; 3], [f64; 3], i64); 18] = [
        // long segments
        (
            "3",
            _arr(0.0, pw * c45 + dc, h),
            _arr(0.0, (l - sw) / 2.0 - ds, h),
            s2,
        ),
        (
            "6",
            _arr(0.0, (l + sw) / 2.0 + ds, h),
            _arr(0.0, -pw * c45 + l - dc, h),
            s2,
        ),
        (
            "15",
            _arr(w, pw * c45 + dc, h),
            _arr(w, (l - sw) / 2.0 - ds, h),
            s1,
        ),
        (
            "12",
            _arr(w, (l + sw) / 2.0 + ds, h),
            _arr(w, -pw * c45 + l - dc, h),
            s1,
        ),
        (
            "18",
            _arr(pw * c45 + dc, 0.0, h),
            _arr(-pw * c45 + w - dc, 0.0, h),
            s2,
        ),
        (
            "9",
            _arr(pw * c45 + dc, l, h),
            _arr(-pw * c45 + w - dc, l, h),
            s1,
        ),
        // side jaw segments
        (
            "5",
            _arr(-cw, (l + sw) / 2.0 - cw * sa.sin(), h),
            _arr(-ds * sa.cos(), (l + sw) / 2.0 - ds * sa.sin(), h),
            s1,
        ),
        (
            "4",
            _arr(-cw, (l - sw) / 2.0 + cw * sa.sin(), h),
            _arr(-ds * sa.cos(), (l - sw) / 2.0 + ds * sa.sin(), h),
            s2,
        ),
        (
            "13",
            _arr(w + cw, (l + sw) / 2.0 - cw * sa.sin(), h),
            _arr(w + ds * sa.cos(), (l + sw) / 2.0 - ds * sa.sin(), h),
            s1,
        ),
        (
            "14",
            _arr(w + cw, (l - sw) / 2.0 + cw * sa.sin(), h),
            _arr(w + ds * sa.cos(), (l - sw) / 2.0 + ds * sa.sin(), h),
            s2,
        ),
        // corner jaw segments
        (
            "1",
            _arr(pw * c45 - cw * ca.tan(), -cw, h),
            _arr(pw * c45 - dc * ca.sin(), -dc * ca.cos(), h),
            s2,
        ),
        (
            "2",
            _arr(-cw, pw * c45 - cw * ca.tan(), h),
            _arr(-dc * ca.cos(), pw * c45 - dc * ca.sin(), h),
            s1,
        ),
        (
            "8",
            _arr(pw * c45 - cw * ca.tan(), cw + l, h),
            _arr(pw * c45 - dc * ca.sin(), l + dc * ca.cos(), h),
            s1,
        ),
        (
            "7",
            _arr(-cw, -pw * c45 + cw * ca.tan() + l, h),
            _arr(-dc * ca.cos(), -pw * c45 + l + dc * ca.sin(), h),
            s2,
        ),
        (
            "11",
            _arr(cw + w, -pw * c45 + cw * ca.tan() + l, h),
            _arr(w + dc * ca.cos(), -pw * c45 + l + dc * ca.sin(), h),
            s2,
        ),
        (
            "10",
            _arr(-pw * c45 + cw * ca.tan() + w, cw + l, h),
            _arr(-pw * c45 + w + dc * ca.sin(), l + dc * ca.cos(), h),
            s1,
        ),
        (
            "16",
            _arr(cw + w, pw * c45 - cw * ca.tan(), h),
            _arr(w + dc * ca.cos(), pw * c45 - dc * ca.sin(), h),
            s1,
        ),
        (
            "17",
            _arr(-pw * c45 + cw * ca.tan() + w, -cw, h),
            _arr(-pw * c45 + w + dc * ca.sin(), -dc * ca.cos(), h),
            s2,
        ),
    ];

    let mut linear: IndexMap<String, LinearCushionSegment> = IndexMap::new();
    for (id, p1, p2, direction) in rows {
        linear.insert(
            id.to_string(),
            LinearCushionSegment::new(id, p1, p2, nose, Some(direction))?,
        );
    }

    let jaw = |jaw_id: &str, center: [f64; 3], radius: f64| -> Result<CircularCushionSegment> {
        let (arc_start, arc_span) = _jaw_arc(&center, radius, &linear)?;
        Ok(CircularCushionSegment::new(
            jaw_id, center, radius, nose, arc_start, arc_span,
        ))
    };

    let mut circular: IndexMap<String, CircularCushionSegment> = IndexMap::new();
    for segment in [
        jaw("1t", _arr(pw * c45 + dc, -rc, h), rc)?,
        jaw("2t", _arr(-rc, pw * c45 + dc, h), rc)?,
        jaw("4t", _arr(-rs, l / 2.0 - sw / 2.0 - ds, h), rs)?,
        jaw("5t", _arr(-rs, l / 2.0 + sw / 2.0 + ds, h), rs)?,
        jaw("7t", _arr(-rc, l - (pw * c45 + dc), h), rc)?,
        jaw("8t", _arr(pw * c45 + dc, l + rc, h), rc)?,
        jaw("10t", _arr(w - pw * c45 - dc, l + rc, h), rc)?,
        jaw("11t", _arr(w + rc, l - (pw * c45 + dc), h), rc)?,
        jaw("13t", _arr(w + rs, l / 2.0 + sw / 2.0 + ds, h), rs)?,
        jaw("14t", _arr(w + rs, l / 2.0 - sw / 2.0 - ds, h), rs)?,
        jaw("16t", _arr(w + rc, pw * c45 + dc, h), rc)?,
        jaw("17t", _arr(w - pw * c45 - dc, -rc, h), rc)?,
    ] {
        circular.insert(segment.id.clone(), segment);
    }

    CushionSegments::new(linear, circular)
}

/// The six pockets of a pocket table (`create_pocket_table_pockets`); `specs`
/// is a [`PocketTableSpecs`] or [`SnookerTableSpecs`].
///
/// Quirk (Q-O11): `Pocket.depth` stays at its default 0.08 regardless of
/// `corner_pocket_depth`/`side_pocket_depth`; those only offset the center.
pub fn create_pocket_table_pockets(specs: impl Into<PocketGeometry>) -> IndexMap<String, Pocket> {
    let specs: PocketGeometry = specs.into();
    let l = specs.l;
    let w = specs.w;
    let cr = specs.corner_pocket_radius;
    let sr = specs.side_pocket_radius;
    let cd = specs.corner_pocket_depth;
    let sd = specs.side_pocket_depth;

    // When corner_pocket_depth is 0, the center of the pocket should be at the
    // cushion intersection. As corner_pocket_depth increases, the pocket center
    // moves diagonally outwards. The corner pocket radius does not affect the
    // initial position of the pocket center
    let c_d = cd / 2.0_f64.sqrt();

    // For side pockets, the center position is simply moved out by the
    // side_pocket_depth
    let s_d = sd;

    let mut pockets = IndexMap::new();
    for (id, center, radius) in [
        ("lb", _arr(-c_d, -c_d, 0.0), cr),
        ("lc", _arr(-s_d, l / 2.0, 0.0), sr),
        ("lt", _arr(-c_d, l + c_d, 0.0), cr),
        ("rb", _arr(w + c_d, -c_d, 0.0), cr),
        ("rc", _arr(w + s_d, l / 2.0, 0.0), sr),
        ("rt", _arr(w + c_d, l + c_d, 0.0), cr),
    ] {
        // `center[2]` is the literal 0, so the constructor's assertion cannot fail.
        let pocket = Pocket::new(id, center, radius, None, None).expect("center[2] == 0");
        pockets.insert(id.to_string(), pocket);
    }

    pockets
}

/// The fields that [`create_pocket_table_cushion_segments`] and
/// [`create_pocket_table_pockets`] read; upstream annotates the argument
/// `PocketTableSpecs | SnookerTableSpecs` and the two classes have the same
/// attributes. Both specs types convert into it.
#[derive(Debug, Clone, Copy)]
pub struct PocketGeometry {
    /// `specs.l`.
    pub l: f64,
    /// `specs.w`.
    pub w: f64,
    /// `specs.cushion_width`.
    pub cushion_width: f64,
    /// `specs.cushion_height`.
    pub cushion_height: f64,
    /// `specs.cushion_nose_radius`.
    pub cushion_nose_radius: f64,
    /// `specs.corner_pocket_width`.
    pub corner_pocket_width: f64,
    /// `specs.corner_pocket_angle`.
    pub corner_pocket_angle: f64,
    /// `specs.corner_pocket_depth`.
    pub corner_pocket_depth: f64,
    /// `specs.corner_pocket_radius`.
    pub corner_pocket_radius: f64,
    /// `specs.corner_jaw_radius`.
    pub corner_jaw_radius: f64,
    /// `specs.side_pocket_width`.
    pub side_pocket_width: f64,
    /// `specs.side_pocket_angle`.
    pub side_pocket_angle: f64,
    /// `specs.side_pocket_depth`.
    pub side_pocket_depth: f64,
    /// `specs.side_pocket_radius`.
    pub side_pocket_radius: f64,
    /// `specs.side_jaw_radius`.
    pub side_jaw_radius: f64,
}

macro_rules! pocket_geometry_from {
    ($specs:ty) => {
        impl From<&$specs> for PocketGeometry {
            fn from(s: &$specs) -> PocketGeometry {
                PocketGeometry {
                    l: s.l,
                    w: s.w,
                    cushion_width: s.cushion_width,
                    cushion_height: s.cushion_height,
                    cushion_nose_radius: s.cushion_nose_radius,
                    corner_pocket_width: s.corner_pocket_width,
                    corner_pocket_angle: s.corner_pocket_angle,
                    corner_pocket_depth: s.corner_pocket_depth,
                    corner_pocket_radius: s.corner_pocket_radius,
                    corner_jaw_radius: s.corner_jaw_radius,
                    side_pocket_width: s.side_pocket_width,
                    side_pocket_angle: s.side_pocket_angle,
                    side_pocket_depth: s.side_pocket_depth,
                    side_pocket_radius: s.side_pocket_radius,
                    side_jaw_radius: s.side_jaw_radius,
                }
            }
        }
    };
}

pocket_geometry_from!(PocketTableSpecs);
pocket_geometry_from!(SnookerTableSpecs);
