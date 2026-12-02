//! Port of pooltool/objects/table/components.py
//!
//! Work package C08 (see `port/packages.md`).
//!
//! Houses all components that make up a table (pockets, cushions, etc).
//!
//! Differences that follow from Rust, none of which change a number:
//!
//! * Python makes the geometry arrays read-only (`flags.writeable = False`)
//!   and the classes frozen. Here the geometry is `[f64; 3]` owned by the
//!   segment, so there is no shared array to protect (Q-O13: upstream also
//!   flips the flag on the *caller's* array, a side effect that does not
//!   exist here). `copy()` of a segment is `clone()`; the upstream tests that
//!   check `copy is self` and the read-only flag test Python object identity
//!   and are not ported.
//! * `cached_property` values (`height`, `lx`, `ly`, `l0`, `unit_axis`, `a`,
//!   `b`) are methods computing the value on every call.
//! * `lx` and `ly` are `int`s upstream when the segment is vertical
//!   (`1` and `0`); they are `f64` here. The numbers are the same.
//! * `dummy()` objects are built from integer arrays upstream; here they hold
//!   floats (CONTRACT.md D10).

use crate::compat::{IndexMap, IndexSet};
use crate::error::{Error, Result};
use crate::ptmath;
use crate::ptmath::compat::blas;
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value};
use crate::utils::dataclasses::{AsTuple, DcField, are_dataclasses_equal};

/// Python's `repr()` of a `str`, as `KeyError` shows it.
fn py_str_repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::new();
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// An Enum for the direction of a cushion.
///
/// Important for constructing cushions if simulation performance speed is
/// required.
///
/// For most table geometries, the playing surface only exists on one side of
/// the cushion, so collisions only need to be checked for one direction. This
/// direction can be specified with this class's attributes.
///
/// Attributes:
/// - `SIDE1`: Use side 1.
/// - `SIDE2`: Use side 2.
/// - `BOTH`: Use sides 1 and 2.
///
/// Not an enum upstream (plain `int`s), so the values are `i64` constants
/// (CONTRACT.md 2.3). If `BOTH` is used, both collision checks are performed,
/// which makes collision checks twice as slow.
pub struct CushionDirection;

impl CushionDirection {
    /// Use side 1.
    pub const SIDE1: i64 = 0;
    /// Use side 2.
    pub const SIDE2: i64 = 1;
    /// Use sides 1 and 2.
    pub const BOTH: i64 = 2;
}

/// A linear cushion segment defined by a skinny cylinder between points `p1`
/// and `p2`.
///
/// Attributes:
/// - `id`: The ID of the cushion segment.
/// - `p1`: The 3D coordinate where the cushion segment starts. `p1` and `p2`
///   must share the same height (`p1[2] == p2[2]`).
/// - `p2`: The 3D coordinate where the cushion segment ends.
/// - `nose_radius`: The radius of the cylinder defined between points `p1`
///   and `p2`. This is referred to as the cushion nose radius.
/// - `direction`: The cushion direction (default [`CushionDirection::BOTH`]).
///
/// Build it with [`LinearCushionSegment::new`], which checks the equal-height
/// rule that `__attrs_post_init__` asserts upstream.
#[derive(Debug, Clone)]
pub struct LinearCushionSegment {
    /// The ID of the cushion segment.
    pub id: String,
    /// The 3D coordinate where the cushion segment starts.
    pub p1: [f64; 3],
    /// The 3D coordinate where the cushion segment ends.
    pub p2: [f64; 3],
    /// The radius of the cushion nose cylinder.
    pub nose_radius: f64,
    /// The cushion direction ([`CushionDirection`]).
    pub direction: i64,
}

impl LinearCushionSegment {
    /// `LinearCushionSegment(id, p1, p2, nose_radius, direction=BOTH)`;
    /// `direction: None` is the default [`CushionDirection::BOTH`].
    ///
    /// Errors: `AssertionError` unless `p1[2] == p2[2]` (always the case for
    /// finite heights that match; a NaN height fails).
    pub fn new(
        id: impl Into<String>,
        p1: [f64; 3],
        p2: [f64; 3],
        nose_radius: f64,
        direction: Option<i64>,
    ) -> Result<LinearCushionSegment> {
        // Segment must have constant height
        if p1[2] != p2[2] {
            return Err(Error::Assertion(String::new()));
        }
        Ok(LinearCushionSegment {
            id: id.into(),
            p1,
            p2,
            nose_radius,
            direction: direction.unwrap_or(CushionDirection::BOTH),
        })
    }

    /// The height of the cushion (`p1[2]`).
    pub fn height(&self) -> f64 {
        self.p1[2]
    }

    /// The x-coefficient (`l_x`) of the cushion's 2D general form line
    /// equation.
    ///
    /// The cushion's general form line equation in the XY plane (i.e.
    /// dismissing the z-component) is `l_x x + l_y y + l_0 = 0` where
    ///
    /// - `l_x = -(p2y - p1y) / (p2x - p1x)`
    /// - `l_y = 1`
    /// - `l_0 = (p2y - p1y) / (p2x - p1x) * p1x - p1y`
    ///
    /// (for a vertical cushion `l_x = 1`, `l_y = 0`, `l_0 = -p1x`; the exact
    /// zero test `p2x - p1x == 0` is quirk Q-O14).
    pub fn lx(&self) -> f64 {
        let (p1x, p1y) = (self.p1[0], self.p1[1]);
        let (p2x, p2y) = (self.p2[0], self.p2[1]);
        if (p2x - p1x) == 0.0 {
            1.0
        } else {
            -(p2y - p1y) / (p2x - p1x)
        }
    }

    /// The y-coefficient (`l_y`) of the cushion's 2D general form line
    /// equation. See [`LinearCushionSegment::lx`].
    pub fn ly(&self) -> f64 {
        if (self.p2[0] - self.p1[0]) == 0.0 {
            0.0
        } else {
            1.0
        }
    }

    /// The constant term (`l_0`) of the cushion's 2D general form line
    /// equation. See [`LinearCushionSegment::lx`].
    pub fn l0(&self) -> f64 {
        let (p1x, p1y) = (self.p1[0], self.p1[1]);
        let (p2x, p2y) = (self.p2[0], self.p2[1]);
        if (p2x - p1x) == 0.0 {
            -p1x
        } else {
            (p2y - p1y) / (p2x - p1x) * p1x - p1y
        }
    }

    /// The unit vector `(p2 - p1) / ||p2 - p1||`.
    pub fn unit_axis(&self) -> [f64; 3] {
        let axis: [f64; 3] = std::array::from_fn(|i| self.p2[i] - self.p1[i]);
        let norm = ptmath::norm3d(&axis);
        axis.map(|x| x / norm)
    }

    /// Calculates the normal vector for a ball contacting the cushion.
    ///
    /// The normal is directed from the cushion's line toward `xyz`, so for a
    /// ball on the playing surface it points away from the cushion and into
    /// the table. Which side `xyz` lies on is determined by the sign of the
    /// general form line equation (see [`LinearCushionSegment::lx`]) evaluated
    /// at `xyz`.
    ///
    /// Returns the line's normal vector, with the z-component zeroed prior to
    /// normalization.
    pub fn get_normal_xy(&self, xyz: &[f64; 3]) -> [f64; 3] {
        let (x, y) = (xyz[0], xyz[1]);
        let normal = ptmath::unit_vector(&[self.lx(), self.ly(), 0.0], false);
        if self.lx() * x + self.ly() * y + self.l0() >= 0.0 {
            normal
        } else {
            normal.map(|v| -v)
        }
    }

    /// Calculates the 3D normal vector for a point contacting the cushion.
    ///
    /// This method computes the normal by finding the component of the vector
    /// from `p1` to the contact point that is perpendicular to the cushion's
    /// [`unit_axis`](LinearCushionSegment::unit_axis). Returns the 3D normal
    /// vector pointing outward from the cushion surface.
    pub fn get_normal_3d(&self, xyz: &[f64; 3]) -> [f64; 3] {
        let r: [f64; 3] = std::array::from_fn(|i| xyz[i] - self.p1[i]);
        let axis = self.unit_axis();
        let dot = blas::ddot(&r, &axis);
        let v: [f64; 3] = std::array::from_fn(|i| r[i] - dot * axis[i]);
        ptmath::unit_vector(&v, false)
    }

    /// Create a copy.
    pub fn copy(&self) -> LinearCushionSegment {
        self.clone()
    }

    /// `LinearCushionSegment.dummy()`.
    pub fn dummy() -> LinearCushionSegment {
        LinearCushionSegment {
            id: "dummy".to_string(),
            p1: [0.0, 0.0, 1.0],
            p2: [1.0, 1.0, 1.0],
            nose_radius: 0.005,
            direction: CushionDirection::BOTH,
        }
    }
}

impl AsTuple for LinearCushionSegment {
    fn astuple(&self) -> Vec<DcField> {
        vec![
            DcField::Str(self.id.clone()),
            DcField::array1(&self.p1),
            DcField::array1(&self.p2),
            DcField::Float(self.nose_radius),
            DcField::Int(self.direction),
        ]
    }
}

impl PartialEq for LinearCushionSegment {
    /// `are_dataclasses_equal(self, other)`.
    fn eq(&self, other: &Self) -> bool {
        are_dataclasses_equal(self, other)
    }
}

impl Structure for LinearCushionSegment {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("id", &self.id)
            .field("p1", &self.p1)
            .field("p2", &self.p2)
            .field("nose_radius", &self.nose_radius)
            .field("direction", &self.direction)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("LinearCushionSegment", v, fmt)?;
        LinearCushionSegment::new(
            f.req::<String>("id")?,
            f.req("p1")?,
            f.req("p2")?,
            f.req("nose_radius")?,
            Some(f.opt("direction", || CushionDirection::BOTH)?),
        )
        .map_err(|e| f.validation_error(e))
    }
}

/// A circular cushion segment defined by a circle center and radius.
///
/// Attributes:
/// - `id`: The ID of the cushion segment.
/// - `center`: A length-3 array specifying the circular cushion's center.
///   `center[0]`, `center[1]` and `center[2]` are the x-, y- and z-coordinates
///   of the cushion's center. The circle is assumed to be parallel to the XY
///   plane, which makes `center[2]` the height of the cushion.
/// - `radius`: The radius of the nose circle, the horizontal circle the
///   cushion nose runs along.
/// - `nose_radius`: The radius of the cushion nose, the tube wrapped around
///   the nose circle. A ball of radius `R` touches it when its center is
///   `R + nose_radius` from the nose circle.
/// - `arc_start`: The azimuth, in radians counterclockwise from the +x axis
///   about `center`, at which the physical part of the nose circle begins.
/// - `arc_span`: The counterclockwise angular extent, in radians, of the
///   physical part of the nose circle. A pocket jaw spans the arc between the
///   points where its two neighboring linear segments meet the nose circle,
///   and the rest of the ring lies inside the rail. `2 * pi` makes the whole
///   ring cushion.
#[derive(Debug, Clone)]
pub struct CircularCushionSegment {
    /// The ID of the cushion segment.
    pub id: String,
    /// The circle's center.
    pub center: [f64; 3],
    /// The radius of the nose circle.
    pub radius: f64,
    /// The radius of the cushion nose.
    pub nose_radius: f64,
    /// Start azimuth of the physical arc.
    pub arc_start: f64,
    /// Counterclockwise extent of the physical arc.
    pub arc_span: f64,
}

impl CircularCushionSegment {
    /// `CircularCushionSegment(id, center, radius, nose_radius, arc_start, arc_span)`.
    /// The length-3 check of `__attrs_post_init__` is the type of `center`.
    pub fn new(
        id: impl Into<String>,
        center: [f64; 3],
        radius: f64,
        nose_radius: f64,
        arc_start: f64,
        arc_span: f64,
    ) -> CircularCushionSegment {
        CircularCushionSegment {
            id: id.into(),
            center,
            radius,
            nose_radius,
            arc_start,
            arc_span,
        }
    }

    /// The height of the cushion (`center[2]`).
    pub fn height(&self) -> f64 {
        self.center[2]
    }

    /// The x-coordinate of the cushion's center.
    pub fn a(&self) -> f64 {
        self.center[0]
    }

    /// The y-coordinate of the cushion's center.
    pub fn b(&self) -> f64 {
        self.center[1]
    }

    /// Calculates the normal vector for a ball contacting the cushion.
    ///
    /// Assumes that the ball is in fact in contact with the cushion. Returns
    /// the normal vector, with the z-component zeroed prior to normalization
    /// (NaN components for a ball on the axis, as numba's array division
    /// does not raise).
    pub fn get_normal_xy(&self, xyz: &[f64; 3]) -> [f64; 3] {
        let mut normal: [f64; 3] = std::array::from_fn(|i| xyz[i] - self.center[i]);
        normal[2] = 0.0; // remove z-component
        ptmath::unit_vector(&normal, false)
    }

    /// The point on the nose circle closest to `xyz`.
    ///
    /// A point on the axis is equidistant from the whole circle; the nose
    /// point in the +x direction is returned.
    pub fn nearest_nose_point(&self, xyz: &[f64; 3]) -> [f64; 3] {
        let radial = [xyz[0] - self.center[0], xyz[1] - self.center[1], 0.0];
        let norm = ptmath::norm3d(&radial);
        let direction = if norm > 0.0 {
            radial.map(|x| x / norm)
        } else {
            [1.0, 0.0, 0.0]
        };
        std::array::from_fn(|i| self.center[i] + self.radius * direction[i])
    }

    /// Calculates the 3D normal vector for a point contacting the cushion.
    ///
    /// The cushion nose is a tube around the nose circle, so the normal points
    /// from the nearest nose point toward `xyz`. For a ball resting on the
    /// table this tilts downward, like the nose cylinder of a linear segment.
    /// A point on the axis gets a vertical normal, since every nose point is
    /// equally near.
    pub fn get_normal_3d(&self, xyz: &[f64; 3]) -> [f64; 3] {
        if xyz[0] == self.center[0] && xyz[1] == self.center[1] {
            return [
                0.0,
                0.0,
                if xyz[2] >= self.center[2] { 1.0 } else { -1.0 },
            ];
        }
        let nose = self.nearest_nose_point(xyz);
        let v: [f64; 3] = std::array::from_fn(|i| xyz[i] - nose[i]);
        ptmath::unit_vector(&v, false)
    }

    /// Create a copy.
    pub fn copy(&self) -> CircularCushionSegment {
        self.clone()
    }

    /// `CircularCushionSegment.dummy()`.
    pub fn dummy() -> CircularCushionSegment {
        CircularCushionSegment {
            id: "dummy".to_string(),
            center: [0.0, 0.0, 0.0],
            radius: 10.0,
            nose_radius: 0.005,
            arc_start: 0.0,
            arc_span: 2.0 * std::f64::consts::PI,
        }
    }
}

impl AsTuple for CircularCushionSegment {
    fn astuple(&self) -> Vec<DcField> {
        vec![
            DcField::Str(self.id.clone()),
            DcField::array1(&self.center),
            DcField::Float(self.radius),
            DcField::Float(self.nose_radius),
            DcField::Float(self.arc_start),
            DcField::Float(self.arc_span),
        ]
    }
}

impl PartialEq for CircularCushionSegment {
    /// `are_dataclasses_equal(self, other)`.
    fn eq(&self, other: &Self) -> bool {
        are_dataclasses_equal(self, other)
    }
}

impl Structure for CircularCushionSegment {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("id", &self.id)
            .field("center", &self.center)
            .field("radius", &self.radius)
            .field("nose_radius", &self.nose_radius)
            .field("arc_start", &self.arc_start)
            .field("arc_span", &self.arc_span)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("CircularCushionSegment", v, fmt)?;
        Ok(CircularCushionSegment {
            id: f.req("id")?,
            center: f.req("center")?,
            radius: f.req("radius")?,
            nose_radius: f.req("nose_radius")?,
            arc_start: f.req("arc_start")?,
            arc_span: f.req("arc_span")?,
        })
    }
}

/// A collection of cushion segments.
///
/// Cushion segments can be either linear (see [`LinearCushionSegment`]) or
/// circular (see [`CircularCushionSegment`]). This class stores both.
///
/// Attributes:
/// - `linear`: A dictionary of linear cushion segments. Keys must match the
///   value IDs, e.g. `{"2": LinearCushionSegment(id="2", ...)}`.
/// - `circular`: A dictionary of circular cushion segments. Keys must match
///   the value IDs, e.g. `{"2t": CircularCushionSegment(id="2t", ...)}`.
///
/// Equality is that of two Python dicts: same keys and equal values, in any
/// order. The fields are public like every attrs field; the validator that
/// upstream runs on construction and on `attr.validate` is
/// [`CushionSegments::new`] and [`CushionSegments::validate`].
#[derive(Debug, Clone, PartialEq)]
pub struct CushionSegments {
    /// The linear cushion segments, in insertion order.
    pub linear: IndexMap<String, LinearCushionSegment>,
    /// The circular cushion segments, in insertion order.
    pub circular: IndexMap<String, CircularCushionSegment>,
}

impl CushionSegments {
    /// `CushionSegments(linear=..., circular=...)`: runs the key validator.
    ///
    /// Errors: `AssertionError` (`Key '<key>' mismatch with ID '<id>'`) when a
    /// key is not the ID of its value.
    pub fn new(
        linear: IndexMap<String, LinearCushionSegment>,
        circular: IndexMap<String, CircularCushionSegment>,
    ) -> Result<CushionSegments> {
        let segments = CushionSegments { linear, circular };
        segments.validate()?;
        Ok(segments)
    }

    /// `_keys_match_value_ids` for `linear`, then for `circular` (the attrs
    /// validators run in field order).
    pub fn validate(&self) -> Result<()> {
        for (key, val) in &self.linear {
            if *key != val.id {
                return Err(Error::Assertion(format!(
                    "Key '{}' mismatch with ID '{}'",
                    key, val.id
                )));
            }
        }
        for (key, val) in &self.circular {
            if *key != val.id {
                return Err(Error::Assertion(format!(
                    "Key '{}' mismatch with ID '{}'",
                    key, val.id
                )));
            }
        }
        Ok(())
    }

    /// Create a copy.
    ///
    /// Delegates the copying of the segments to their `copy()` methods and
    /// builds equal but separate `linear` and `circular` dictionaries.
    pub fn copy(&self) -> CushionSegments {
        CushionSegments {
            linear: self
                .linear
                .iter()
                .map(|(k, v)| (k.clone(), v.copy()))
                .collect(),
            circular: self
                .circular
                .iter()
                .map(|(k, v)| (k.clone(), v.copy()))
                .collect(),
        }
    }
}

impl Structure for CushionSegments {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("linear", &self.linear)
            .field("circular", &self.circular)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("CushionSegments", v, fmt)?;
        CushionSegments::new(f.req("linear")?, f.req("circular")?)
            .map_err(|e| f.validation_error(e))
    }
}

/// A circular pocket.
///
/// Attributes:
/// - `id`: The ID of the pocket.
/// - `center`: A length-3 array specifying the pocket's position.
///   `center[0]` is the x-coordinate, `center[1]` the y-coordinate and
///   `center[2]` must be 0.0.
/// - `radius`: The radius of the pocket.
/// - `depth`: How deep the pocket is.
/// - `contains`: Stores the ball IDs of pocketed balls (default empty).
///   Upstream this is a Python `set`; it is an [`IndexSet`] here, so
///   iteration, equality and files use insertion order (Q-O13, CONTRACT.md
///   D7).
///
/// Build it with [`Pocket::new`].
#[derive(Debug, Clone)]
pub struct Pocket {
    /// The ID of the pocket.
    pub id: String,
    /// The pocket's position (`center[2] == 0`).
    pub center: [f64; 3],
    /// The radius of the pocket.
    pub radius: f64,
    /// How deep the pocket is.
    pub depth: f64,
    /// The ball IDs of pocketed balls (mutable even though the class is frozen).
    pub contains: IndexSet<String>,
}

impl Pocket {
    /// `Pocket(id, center, radius, depth=0.08, contains=set())`; `None` is the
    /// default of an optional argument.
    ///
    /// Errors: `AssertionError` unless `center[2] == 0`.
    pub fn new(
        id: impl Into<String>,
        center: [f64; 3],
        radius: f64,
        depth: Option<f64>,
        contains: Option<IndexSet<String>>,
    ) -> Result<Pocket> {
        if center[2] != 0.0 {
            return Err(Error::Assertion(String::new()));
        }
        Ok(Pocket {
            id: id.into(),
            center,
            radius,
            depth: depth.unwrap_or(0.08),
            contains: contains.unwrap_or_default(),
        })
    }

    /// The x-coordinate of the pocket's center.
    pub fn a(&self) -> f64 {
        self.center[0]
    }

    /// The y-coordinate of the pocket's center.
    pub fn b(&self) -> f64 {
        self.center[1]
    }

    /// Add a ball ID to `contains`.
    pub fn add(&mut self, ball_id: &str) {
        self.contains.insert(ball_id.to_string());
    }

    /// Remove a ball ID from `contains`.
    ///
    /// Errors: `KeyError` if the ID is not in `contains`.
    pub fn remove(&mut self, ball_id: &str) -> Result<()> {
        if self.contains.shift_remove(ball_id) {
            Ok(())
        } else {
            Err(Error::Key(py_str_repr(ball_id)))
        }
    }

    /// Create a copy (an independent `contains`).
    pub fn copy(&self) -> Pocket {
        self.clone()
    }

    /// `Pocket.dummy()`.
    pub fn dummy() -> Pocket {
        Pocket {
            id: "dummy".to_string(),
            center: [0.0, 0.0, 0.0],
            radius: 10.0,
            depth: 0.08,
            contains: IndexSet::new(),
        }
    }
}

impl AsTuple for Pocket {
    fn astuple(&self) -> Vec<DcField> {
        vec![
            DcField::Str(self.id.clone()),
            DcField::array1(&self.center),
            DcField::Float(self.radius),
            DcField::Float(self.depth),
            // `attrs.astuple` turns a set into a list in iteration order, and
            // lists compare in order (Q-O13).
            DcField::List(self.contains.iter().cloned().map(DcField::Str).collect()),
        ]
    }
}

impl PartialEq for Pocket {
    /// `are_dataclasses_equal(self, other)`.
    fn eq(&self, other: &Self) -> bool {
        are_dataclasses_equal(self, other)
    }
}

impl Structure for Pocket {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        // A set unstructures to a list.
        let contains: Vec<String> = self.contains.iter().cloned().collect();
        MapBuilder::new(fmt)
            .field("id", &self.id)
            .field("center", &self.center)
            .field("radius", &self.radius)
            .field("depth", &self.depth)
            .field("contains", &contains)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("Pocket", v, fmt)?;
        let contains: Option<Vec<String>> = if f.has("contains") {
            Some(f.req("contains")?)
        } else {
            None
        };
        Pocket::new(
            f.req::<String>("id")?,
            f.req("center")?,
            f.req("radius")?,
            Some(f.opt("depth", || 0.08)?),
            contains.map(|c| c.into_iter().collect()),
        )
        .map_err(|e| f.validation_error(e))
    }
}
