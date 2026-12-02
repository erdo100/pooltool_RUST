//! Port of pooltool/ai/pot/core.py
//!
//! Work package C10 (see `port/packages.md`).
//!
//! A simple aiming procedure
//!
//! The concept of this aiming procedure is to determine the cueing angle phi such
//! that the cue ball contacts the object ball on the aim line. Cut- and
//! spin-induced throw is ignored. Bank shots are not supported. Interfering balls
//! are not detected.
//!
//! For a diagram, see
//! <https://ekiefl.github.io/2020/12/20/pooltool-alg/#ball-cushion-collision-times>
//!
//! Arithmetic notes (CONTRACT 5.1, 5.2): `np.dot` and `np.linalg.norm` go through
//! [`blas::ddot`]; `np.linalg.det` of the 2x2 matrix through [`numpy::det2`]
//! (the reason for the `Close` tolerance of CONTRACT 5.6 on everything built on
//! [`angle_between_vectors`]); `math.degrees` is `x * (180 / pi)`. Python's
//! `Coordinate` (a 2-element `NDArray`) is `[f64; 2]`, the `Iterable[Ball]` of
//! the original is a slice of references.

use std::collections::BTreeSet;
use std::f64::consts::PI;
use std::sync::LazyLock;

use crate::compat::IndexMap;
use crate::compat::numpy;
use crate::constants::is_on_table;
use crate::error::{Error, Result};
use crate::objects::ball::datatypes::{Ball, BallState};
use crate::objects::table::components::{CircularCushionSegment, LinearCushionSegment, Pocket};
use crate::objects::table::datatypes::Table;
use crate::ptmath::compat::blas;
use crate::ptmath::error::ZeroDivisionError;
use crate::ptmath::{
    are_points_on_same_side, find_intersection_2d, norm2d, norm3d, unit_vector, unit_vector_slow,
};
use crate::system::datatypes::System;

/// `Coordinate = NDArray[np.float64]`: a 2D coordinate.
pub type Coordinate = [f64; 2];

/// `math.degrees(x)`: CPython computes `x * (180.0 / pi)`.
fn degrees(x: f64) -> f64 {
    x * (180.0 / PI)
}

/// Returns angles between [-180, 180] between two 2D vectors
///
/// `degrees(np.atan2(np.linalg.det([v1, v2]), np.dot(v1, v2)))`.
pub fn angle_between_vectors(v1: &[f64; 2], v2: &[f64; 2]) -> f64 {
    let angle = numpy::det2([*v1, *v2]).atan2(blas::ddot(v1, v2));
    degrees(angle)
}

/// Jaw IDs for a pocket
///
/// Left and right are defined relative to the shooter
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jaw {
    pub left_edge: String,
    pub left_rail: String,
    pub left_tip: String,
    pub right_edge: String,
    pub right_rail: String,
    pub right_tip: String,
    pub corner: bool,
}

impl Jaw {
    /// `Jaw(left_edge, left_rail, left_tip, right_edge, right_rail, right_tip, corner)`.
    pub fn new(
        left_edge: &str,
        left_rail: &str,
        left_tip: &str,
        right_edge: &str,
        right_rail: &str,
        right_tip: &str,
        corner: bool,
    ) -> Jaw {
        Jaw {
            left_edge: left_edge.to_owned(),
            left_rail: left_rail.to_owned(),
            left_tip: left_tip.to_owned(),
            right_edge: right_edge.to_owned(),
            right_rail: right_rail.to_owned(),
            right_tip: right_tip.to_owned(),
            corner,
        }
    }
}

/// `pocket_jaw_map`: pocket id to jaw ids, for the six pockets of the standard
/// pocket table (other pocket ids raise `KeyError` where it is used).
pub static POCKET_JAW_MAP: LazyLock<IndexMap<String, Jaw>> = LazyLock::new(|| {
    let mut m = IndexMap::new();
    for (id, jaw) in [
        ("lb", Jaw::new("1", "18", "1t", "2", "3", "2t", true)),
        ("lc", Jaw::new("4", "3", "4t", "5", "6", "5t", false)),
        ("lt", Jaw::new("7", "6", "7t", "8", "9", "8t", true)),
        ("rb", Jaw::new("16", "15", "16t", "17", "18", "17t", true)),
        ("rc", Jaw::new("13", "12", "13t", "14", "15", "14t", false)),
        ("rt", Jaw::new("10", "9", "10t", "11", "12", "11t", true)),
    ] {
        m.insert(id.to_owned(), jaw);
    }
    m
});

fn key_error(key: &str) -> Error {
    Error::Key(format!("'{key}'"))
}

/// `pocket_jaw_map[pocket.id]`
fn jaw_of(pocket: &Pocket) -> Result<&'static Jaw> {
    POCKET_JAW_MAP
        .get(&pocket.id)
        .ok_or_else(|| key_error(&pocket.id))
}

/// `table.cushion_segments.linear[id]`
fn linear<'a>(table: &'a Table, id: &str) -> Result<&'a LinearCushionSegment> {
    table
        .cushion_segments
        .linear
        .get(id)
        .ok_or_else(|| key_error(id))
}

/// `table.cushion_segments.circular[id]`
fn circular<'a>(table: &'a Table, id: &str) -> Result<&'a CircularCushionSegment> {
    table
        .cushion_segments
        .circular
        .get(id)
        .ok_or_else(|| key_error(id))
}

/// `find_intersection_2D(l1x=a.lx, l1y=a.ly, l10=a.l0, l2x=b.lx, ...)`
fn intersection(a: &LinearCushionSegment, b: &LinearCushionSegment) -> Result<(f64, f64)> {
    Ok(find_intersection_2d(
        a.lx(),
        a.ly(),
        a.l0(),
        b.lx(),
        b.ly(),
        b.l0(),
    )?)
}

/// `ball.xyz[:2]`
fn xy(v: &[f64; 3]) -> Coordinate {
    [v[0], v[1]]
}

/// `ptmath.point_on_line_closest_to_point` on 2D arrays (the numba function is
/// called with `ball.xyz[:2]` here; `ptmath::point_on_line_closest_to_point` only
/// takes 3D vectors, and a zero z-padding would change the sign of a zero).
/// numba's scalar division raises `ZeroDivisionError` for `p1 == p2`.
fn point_on_line_closest_to_point_2d(
    p1: &Coordinate,
    p2: &Coordinate,
    p0: &Coordinate,
) -> std::result::Result<Coordinate, ZeroDivisionError> {
    let diff = [p2[0] - p1[0], p2[1] - p1[1]];
    let p1_minus_p0 = [p1[0] - p0[0], p1[1] - p0[1]];
    let numerator = -blas::ddot(&p1_minus_p0, &diff);
    let denominator = blas::ddot(&diff, &diff);
    if denominator == 0.0 {
        return Err(ZeroDivisionError);
    }
    let t = numerator / denominator;
    Ok([p1[0] + diff[0] * t, p1[1] + diff[1] * t])
}

/// The potting point for a side pocket: the midpoint between the jaws.
///
/// Quirk Q-P5: `MBJ` starts as `np.empty(2)` upstream (uninitialised memory); it
/// is only read if no endpoint pair has a distance below infinity (NaN
/// coordinates), where this port returns `[0, 0]`.
pub fn potting_point_side(_: &Ball, table: &Table, pocket: &Pocket) -> Result<Coordinate> {
    let jaw = jaw_of(pocket)?;
    let lrail = linear(table, &jaw.left_rail)?;
    let rrail = linear(table, &jaw.right_rail)?;

    // Unfortunately, we don't know which two endpoints of each cushion segment define the
    // jaws of the pocket, so we calculate distances between the two left points against
    // the two right points. The minimum distance are the pocket jaws, and for these two
    // points we calculate the "midpoint between jaws" (MBJ). That's our potting point.

    let mut min_dist = f64::INFINITY;
    let mut MBJ = [0.0; 2];
    for (pl, pr) in [
        (&lrail.p1, &rrail.p1),
        (&lrail.p1, &rrail.p2),
        (&lrail.p2, &rrail.p1),
        (&lrail.p2, &rrail.p2),
    ] {
        let diff: [f64; 3] = std::array::from_fn(|i| pl[i] - pr[i]);
        let dist = norm3d(&diff);
        if dist < min_dist {
            min_dist = dist;
            // `(pl + (pr - pl) / 2)[:2]`
            MBJ = std::array::from_fn(|i| pl[i] + (pr[i] - pl[i]) / 2.0);
        }
    }

    Ok(MBJ)
}

/// The potting point for a corner pocket.
///
/// Errors: `AssertionError` when an angle or the offset angle leaves its range
/// (also for NaN).
pub fn potting_point_corner(ball: &Ball, table: &Table, pocket: &Pocket) -> Result<Coordinate> {
    // Treatment varies if ball is considered "in the jaws of the pocket"
    if let Some(potting_point) = potting_point_jaw_treatment(ball, table, pocket)? {
        return Ok(potting_point);
    }

    let jaw = jaw_of(pocket)?;
    let lrail = linear(table, &jaw.left_rail)?;
    let rrail = linear(table, &jaw.right_rail)?;

    // adjacent cushion intersection
    let ACI = intersection(lrail, rrail)?;
    let ACI = [ACI.0, ACI.1];

    let xyz = ball.xyz();
    let ball_to_ACI = [ACI[0] - xyz[0], ACI[1] - xyz[1]];

    let axis = |rail: &LinearCushionSegment| -> Coordinate {
        let diff: [f64; 3] = std::array::from_fn(|i| rail.p2[i] - rail.p1[i]);
        let u = unit_vector(&diff, false);
        [u[0], u[1]]
    };
    let mut lrail_unit = axis(lrail);
    let mut rrail_unit = axis(rrail);

    // Point the cushion unit vectors towards the pocket
    if blas::ddot(&ball_to_ACI, &lrail_unit) < 0.0 {
        lrail_unit = lrail_unit.map(|x| x * -1.0);
    }
    if blas::ddot(&ball_to_ACI, &rrail_unit) < 0.0 {
        rrail_unit = rrail_unit.map(|x| x * -1.0);
    }

    let theta_lrail = angle_between_vectors(&ball_to_ACI, &lrail_unit).abs();
    let theta_rrail = angle_between_vectors(&ball_to_ACI, &rrail_unit).abs();

    // `assert theta <= 90.0` (False for NaN)
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    if !(theta_lrail <= 90.0) {
        return Err(Error::Assertion(String::new()));
    }
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    if !(theta_rrail <= 90.0) {
        return Err(Error::Assertion(String::new()));
    }

    // The rail with smallest theta is the rail ball is closest towards
    // Offset will be in opposite direction of other rail
    let (theta, offset_dir) = if theta_lrail < theta_rrail {
        (45.0 - theta_lrail, rrail_unit.map(|x| -x))
    } else {
        (45.0 - theta_rrail, lrail_unit.map(|x| -x))
    };

    // `assert 45.0 >= theta >= 0.0`
    #[allow(clippy::manual_range_contains)]
    if !(45.0 >= theta && theta >= 0.0) {
        return Err(Error::Assertion(String::new()));
    }

    // Apply a linear interpolation, such that
    // theta = 0 -> 0
    // theta = 45 -> R
    let offset_mag = (PI / 90.0 * theta).sin() * ball.params.R;
    Ok([
        ACI[0] + offset_dir[0] * offset_mag,
        ACI[1] + offset_dir[1] * offset_mag,
    ])
}

/// Determines if ball is in jaws of pocket, decides what to do if should
///
/// Returns `None` if the ball is not considered in the jaws of the pocket.
pub fn potting_point_jaw_treatment(
    ball: &Ball,
    table: &Table,
    pocket: &Pocket,
) -> Result<Option<Coordinate>> {
    let jaw = jaw_of(pocket)?;
    let lrail = linear(table, &jaw.left_rail)?;
    let ledge = linear(table, &jaw.left_edge)?;
    let rrail = linear(table, &jaw.right_rail)?;
    let redge = linear(table, &jaw.right_edge)?;

    // Find intersection of edge and rail for left and right
    let lpoint = intersection(lrail, ledge)?;
    let rpoint = intersection(rrail, redge)?;

    // Consider the line between lpoint and rpoint. Is the center of object ball on the
    // same side of this line as the pocket center? If so, it's considered in the jaws
    let in_jaws = are_points_on_same_side(
        &[lpoint.0, lpoint.1],
        &[rpoint.0, rpoint.1],
        &ball.xyz(),
        &pocket.center,
    );

    Ok(if in_jaws {
        Some(xy(&pocket.center))
    } else {
        None
    })
}

/// The 2D coordinates that should be aimed at for the ball to be sunk
pub fn get_potting_point(ball: &Ball, table: &Table, pocket: &Pocket) -> Result<Coordinate> {
    if jaw_of(pocket)?.corner {
        potting_point_corner(ball, table, pocket)
    } else {
        potting_point_side(ball, table, pocket)
    }
}

/// The signed cut angle in degrees (first two coordinates of each argument).
pub fn calc_cut_angle(cueball: &[f64], ghost_ball: &[f64], potting_point: &[f64]) -> f64 {
    let aim_vector = [ghost_ball[0] - cueball[0], ghost_ball[1] - cueball[1]];
    let pocket_vector = [
        potting_point[0] - ghost_ball[0],
        potting_point[1] - ghost_ball[1],
    ];
    angle_between_vectors(&aim_vector, &pocket_vector)
}

/// Returns IDs of balls that occlude the straight line ball path from p1 to p2
///
/// Assumes the ball taking the ball path has radius R
///
/// Quirk Q-P1: the on-table test looks at `ball` (the mover), not at the other
/// ball, so a mover that is off the table yields no occluders at all.
/// Errors: `ZeroDivisionError` when `aim_spot` equals the ball's position (numba).
pub fn ball_ids_occluding_ballpath(
    ball: &Ball,
    aim_spot: &Coordinate,
    balls: &[&Ball],
) -> Result<BTreeSet<String>> {
    let p1 = xy(&ball.xyz());
    let p2 = *aim_spot;

    let mut occluding_ball_ids = BTreeSet::new();
    for _ball in balls {
        if ball.id == _ball.id {
            continue;
        }

        if !is_on_table(ball.state.s) {
            continue;
        }

        let p0 = xy(&_ball.xyz());

        let closest = point_on_line_closest_to_point_2d(&p1, &p2, &p0)?;
        let p2_minus_p1 = [p2[0] - p1[0], p2[1] - p1[1]];
        let p1_minus_closest = [p1[0] - closest[0], p1[1] - closest[1]];
        // numpy division of float64 scalars: no ZeroDivisionError
        let s_score =
            -blas::ddot(&p1_minus_closest, &p2_minus_p1) / blas::ddot(&p2_minus_p1, &p2_minus_p1);
        if s_score < 0.0 || s_score > 1.0 {
            continue;
        }

        let distance = norm2d(&[closest[0] - p0[0], closest[1] - p0[1]]);
        if distance < 2.0 * _ball.params.R {
            occluding_ball_ids.insert(_ball.id.clone());
        }
    }

    Ok(occluding_ball_ids)
}

/// Is the cue's path to the object ball occluded?
pub fn is_object_ball_occluded(
    cue: &Ball,
    ball: &Ball,
    table: &Table,
    pocket: &Pocket,
    balls: &[&Ball],
) -> Result<bool> {
    let aim_spot = calc_shadow_ball_center(ball, table, pocket)?;

    let mut occluding_ids = ball_ids_occluding_ballpath(cue, &aim_spot, balls)?;
    occluding_ids.remove(&cue.id);
    occluding_ids.remove(&ball.id);

    Ok(!occluding_ids.is_empty())
}

/// Is the object ball's path to the potting point occluded?
pub fn is_pocket_occluded(
    ball: &Ball,
    table: &Table,
    pocket: &Pocket,
    balls: &[&Ball],
) -> Result<bool> {
    let aim_spot = get_potting_point(ball, table, pocket)?;

    let mut occluding_ids = ball_ids_occluding_ballpath(ball, &aim_spot, balls)?;
    occluding_ids.remove(&ball.id);

    Ok(!occluding_ids.is_empty())
}

/// Is there room on the table for the cue ball at the shadow ball center?
pub fn is_room_for_cue_ball(
    ball: &Ball,
    table: &Table,
    pocket: &Pocket,
    balls: &[&Ball],
) -> Result<bool> {
    let R = ball.params.R;
    let shadow_ball_coords = calc_shadow_ball_center(ball, table, pocket)?;

    if shadow_ball_coords[0] < R
        || shadow_ball_coords[0] > table.w()? - R
        || shadow_ball_coords[1] < R
        || shadow_ball_coords[1] > table.l()? - R
    {
        return Ok(false);
    }

    for _ball in balls {
        if ball.id == _ball.id {
            continue;
        }

        let other = xy(&_ball.xyz());
        let diff = [
            other[0] - shadow_ball_coords[0],
            other[1] - shadow_ball_coords[1],
        ];
        if norm2d(&diff) < 2.0 * _ball.params.R {
            return Ok(false);
        }
    }

    Ok(true)
}

/// Is the the closest jaw in the way of the potting point?
///
/// When shooting into the side pocket, there is often not enough pocket to aim at, in
/// particular when the object ball is close to the rail that the pocket is on. One way
/// of imagining the problem is that the closest jaw "gets in the way" of the object
/// ball shot path.
///
/// This function calculates whether or not the close jaw is in the way of the shot path
/// by determining the point on the shot path that is closest to the jaw tip center.
/// (The jaw tip is a small circular cushion segment, used to round out the
/// cushion tip). If the distance between this point and the jaw tip center is less than
/// the jaw tip radius plus the ball radius, then the object ball would hit the close
/// cushion, in which case this function returns True.
pub fn is_jaw_in_way(ball: &Ball, table: &Table, pocket: &Pocket) -> Result<bool> {
    if jaw_of(pocket)?.corner {
        // Only side pockets have this problem
        return Ok(false);
    }

    let jaw = jaw_of(pocket)?;
    let ljaw_tip = circular(table, &jaw.left_tip)?;
    let rjaw_tip = circular(table, &jaw.right_tip)?;

    // We consider the jaw tip closest to the ball
    let xyz = ball.xyz();
    let dist = |tip: &CircularCushionSegment| {
        let diff: [f64; 3] = std::array::from_fn(|i| tip.center[i] - xyz[i]);
        norm3d(&diff)
    };
    let jaw_tip = if dist(ljaw_tip) < dist(rjaw_tip) {
        ljaw_tip
    } else {
        rjaw_tip
    };

    let tip_center = xy(&jaw_tip.center);
    let closest_point_to_jaw = point_on_line_closest_to_point_2d(
        &xy(&xyz),
        &get_potting_point(ball, table, pocket)?,
        &tip_center,
    )?;
    Ok(norm2d(&[
        closest_point_to_jaw[0] - tip_center[0],
        closest_point_to_jaw[1] - tip_center[1],
    ]) < jaw_tip.radius + ball.params.R)
}

/// Return the IDs of pockets that are open to the ball
///
/// An open pocket means that the ball has an unobscured path to the pocket, and that
/// there is room to place a cue ball behind the object ball.
///
/// The Python `set` is a sorted `BTreeSet` here (CONTRACT 12.2 D7: hash order is
/// not reproducible).
///
/// See also: [`viable_pockets`]
pub fn open_pockets(ball: &Ball, table: &Table, balls: &[&Ball]) -> Result<BTreeSet<String>> {
    let mut open = BTreeSet::new();
    for pocket in table.pockets.values() {
        if !is_pocket_occluded(ball, table, pocket, balls)?
            && is_room_for_cue_ball(ball, table, pocket, balls)?
            && !is_jaw_in_way(ball, table, pocket)?
        {
            open.insert(pocket.id.clone());
        }
    }
    Ok(open)
}

/// Return the required precision for a pot
///
/// This is not an exact calculation. What is returned is the difference in phi values
/// required to aim the center of the object ball towards both jaw tips. So the returned
/// value is exactly the variance in phi, within which you will still pot the ball. But,
/// it _is_ still a proxy for how difficult the pot is.
pub fn required_precision(
    cue_state: &BallState,
    ball_state: &BallState,
    table: &Table,
    pocket: &Pocket,
) -> Result<f64> {
    let jaw = jaw_of(pocket)?;
    let lrail = linear(table, &jaw.left_rail)?;
    let ledge = linear(table, &jaw.left_edge)?;
    let rrail = linear(table, &jaw.right_rail)?;
    let redge = linear(table, &jaw.right_edge)?;

    let ltip = intersection(lrail, ledge)?;
    let rtip = intersection(rrail, redge)?;

    let phi_left = calc_cut_angle(
        &cue_state.rvw[0][..2],
        &ball_state.rvw[0][..2],
        &[ltip.0, ltip.1],
    )
    .abs();

    let phi_right = calc_cut_angle(
        &cue_state.rvw[0][..2],
        &ball_state.rvw[0][..2],
        &[rtip.0, rtip.1],
    )
    .abs();

    // FIXME this is tolerance
    Ok((phi_left - phi_right).abs())
}

/// Return viable pockets that the cue ball can sink the object ball into
///
/// A viable pocket is one that is:
///
/// 1. Open
/// 2. Max cut angle doesn't exceed max_cut. The theoretical max is 90
/// 3. A straight line can be drawn between where the cue ball is and
///    where the cue ball has to contact the object ball, without any
///    obscuring balls or cushions.
///
/// `max_cut` defaults to `80` upstream (`None`). Returns a list of
/// `(pocket_id, required_precision)`, ordered with lowest precision first.
///
/// See also: [`open_pockets`]
pub fn viable_pockets(
    cue: &Ball,
    ball: &Ball,
    table: &Table,
    balls: &[&Ball],
    max_cut: Option<f64>,
) -> Result<Vec<(String, f64)>> {
    let max_cut = max_cut.unwrap_or(80.0);

    let mut viable: Vec<(String, f64)> = Vec::new();
    for pocket in table.pockets.values() {
        // computed for every pocket, before the filters (it can raise)
        let cut_angle = calc_cut_angle(
            &cue.xyz()[..2],
            &ball.xyz()[..2],
            &get_potting_point(ball, table, pocket)?,
        )
        .abs();

        if !is_pocket_occluded(ball, table, pocket, balls)?
            && is_room_for_cue_ball(ball, table, pocket, balls)?
            && !is_jaw_in_way(ball, table, pocket)?
            && !is_object_ball_occluded(cue, ball, table, pocket, balls)?
            && cut_angle <= max_cut
        {
            viable.push((
                pocket.id.clone(),
                required_precision(&cue.state, &ball.state, table, pocket)?,
            ));
        }
    }

    Ok(sorted_by_precision(viable))
}

/// `sorted(viable, key=lambda x: x[1])`: a stable sort that compares keys with
/// `<` only (binary insertion, which is what CPython's timsort does for lists
/// this short; unlike `sort_by(partial_cmp)` it cannot panic on NaN keys).
fn sorted_by_precision(items: Vec<(String, f64)>) -> Vec<(String, f64)> {
    let mut sorted: Vec<(String, f64)> = Vec::with_capacity(items.len());
    for item in items {
        // first position whose key is greater than the new key
        let (mut lo, mut hi) = (0, sorted.len());
        while lo < hi {
            let mid = (lo + hi) / 2;
            if item.1 < sorted[mid].1 {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        sorted.insert(lo, item);
    }
    sorted
}

/// Return coordinates of shadow ball for potting into specific pocket
pub fn calc_shadow_ball_center(ball: &Ball, table: &Table, pocket: &Pocket) -> Result<Coordinate> {
    let potting_point = get_potting_point(ball, table, pocket)?;

    // Calculate the unit vector drawn from the object ball to the pocket
    let xyz = ball.xyz();
    let ball_to_pocket_vector = unit_vector_slow(
        &[potting_point[0] - xyz[0], potting_point[1] - xyz[1]],
        false,
    );

    // The shadow ball center is two ball radii away from the object ball center
    let magnitude = ball.params.R * 2.0;

    // In the direction opposite the ball to pocket vector
    Ok([
        xyz[0] - ball_to_pocket_vector[0] * magnitude,
        xyz[1] - ball_to_pocket_vector[1] * magnitude,
    ])
}

/// Return potting angle phi for potting into pocket
///
/// Degrees in (-180, 180] (quirk Q-A6: `aim::at_pos` returns [0, 360)).
pub fn calc_potting_angle(
    cueball: &Ball,
    ball: &Ball,
    table: &Table,
    pocket: &Pocket,
) -> Result<f64> {
    let p1 = xy(&cueball.xyz());
    let p2 = calc_shadow_ball_center(ball, table, pocket)?;

    let (x1, y1) = (p1[0], p1[1]);
    let (x2, y2) = (p2[0], p2[1]);
    let (x_diff, y_diff) = (x2 - x1, y2 - y1);

    Ok(degrees(y_diff.atan2(x_diff)))
}

/// Return best pocket to pot ball into
///
/// This function calculates the potting angle required, and the precision required, for
/// each pocket. The "best" pocket is the one where the pot requires the smallest cut
/// angle. (Quirk Q-P3: it is the one with the smallest required precision, the
/// first of [`viable_pockets`].)
///
/// Returns a copy of the pocket (`None` when no pocket is viable).
pub fn pick_easiest_pot(system: &System, ball: &Ball) -> Result<Option<Pocket>> {
    let cue_ball = system
        .balls
        .get(&system.cue.cue_ball_id)
        .ok_or_else(|| key_error(&system.cue.cue_ball_id))?;
    let balls: Vec<&Ball> = system.balls.values().collect();
    let pocket_options = viable_pockets(cue_ball, ball, &system.table, &balls, None)?;

    let Some((pocket_id, _)) = pocket_options.first() else {
        return Ok(None);
    };

    system
        .table
        .pockets
        .get(pocket_id)
        .map(|p| Some(p.clone()))
        .ok_or_else(|| key_error(pocket_id))
}
