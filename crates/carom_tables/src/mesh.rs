//! Mesh data and the parametric shapes the carom tables are built from.
//!
//! Port of `Private/Table/PtTableMesh.cpp` of the sibling project pooltool_unreal: a profile
//! swept around the playing surface (cushions, rail, apron), boxes, lofted columns, ruled
//! plates, cylinders and flat inlays. Everything here is in centimetres in the *builder
//! frame*: x along the table (pooltool's y), y across it (pooltool's x), z up, the cloth at
//! z = 0. UVs are in metres. The glTF writer converts to pooltool's axes (see `glb`).
//!
//! Winding follows the original (a left-handed engine): a triangle `A, B, C` is stored so
//! that `(B - A) x (C - A)` points *away* from the side that is meant to be seen. The
//! builder frame to pooltool's frame is a reflection, which turns that into the
//! counter-clockwise-from-outside winding that glTF wants, with no change of the indices.

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI};
use std::ops::{Add, AddAssign, Mul, Neg, Sub};

/// Centimetres per metre: the builder works in cm and the UVs are in metres.
pub const CM: f64 = 100.0;

/// Squared length below which Unreal's `GetSafeNormal` returns the zero vector.
const SMALL_NUMBER: f64 = 1e-8;
/// Unreal's `UE_KINDA_SMALL_NUMBER`.
const KINDA_SMALL_NUMBER: f64 = 1e-4;

/// A 2D vector.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V2 {
    pub x: f64,
    pub y: f64,
}

/// A 3D vector.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

pub const fn v2(x: f64, y: f64) -> V2 {
    V2 { x, y }
}

pub const fn v3(x: f64, y: f64, z: f64) -> V3 {
    V3 { x, y, z }
}

impl V2 {
    pub const ZERO: V2 = v2(0.0, 0.0);

    pub fn dot(self, o: V2) -> f64 {
        self.x * o.x + self.y * o.y
    }

    pub fn size(self) -> f64 {
        self.dot(self).sqrt()
    }

    pub fn size_squared(self) -> f64 {
        self.dot(self)
    }

    pub fn distance(self, o: V2) -> f64 {
        (self - o).size()
    }

    /// Unit vector, or zero when the vector is (nearly) zero.
    pub fn safe_normal(self) -> V2 {
        let s = self.size_squared();
        if s <= SMALL_NUMBER {
            V2::ZERO
        } else {
            self * (1.0 / s.sqrt())
        }
    }

    pub fn is_nearly_zero(self) -> bool {
        self.x.abs() <= KINDA_SMALL_NUMBER && self.y.abs() <= KINDA_SMALL_NUMBER
    }

    /// Component-wise product.
    pub fn cw(self, o: V2) -> V2 {
        v2(self.x * o.x, self.y * o.y)
    }

    pub fn equals(self, o: V2, tolerance: f64) -> bool {
        (self.x - o.x).abs() <= tolerance && (self.y - o.y).abs() <= tolerance
    }
}

impl V3 {
    pub const ZERO: V3 = v3(0.0, 0.0, 0.0);
    pub const X: V3 = v3(1.0, 0.0, 0.0);
    pub const Y: V3 = v3(0.0, 1.0, 0.0);
    pub const Z: V3 = v3(0.0, 0.0, 1.0);

    pub fn dot(self, o: V3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: V3) -> V3 {
        v3(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    pub fn size(self) -> f64 {
        self.dot(self).sqrt()
    }

    pub fn size_squared(self) -> f64 {
        self.dot(self)
    }

    pub fn distance(self, o: V3) -> f64 {
        (self - o).size()
    }

    /// Unit vector, or zero when the vector is (nearly) zero.
    pub fn safe_normal(self) -> V3 {
        let s = self.size_squared();
        if s <= SMALL_NUMBER {
            V3::ZERO
        } else {
            self * (1.0 / s.sqrt())
        }
    }

    /// Unit vector, or `fallback` when the vector is (nearly) zero.
    pub fn safe_normal_or(self, fallback: V3) -> V3 {
        let s = self.size_squared();
        if s <= SMALL_NUMBER {
            fallback
        } else {
            self * (1.0 / s.sqrt())
        }
    }

    pub fn equals(self, o: V3, tolerance: f64) -> bool {
        (self.x - o.x).abs() <= tolerance
            && (self.y - o.y).abs() <= tolerance
            && (self.z - o.z).abs() <= tolerance
    }

    /// The x and y components as a 2D vector.
    pub fn xy(self) -> V2 {
        v2(self.x, self.y)
    }
}

macro_rules! vector_ops {
    ($t:ident, $($f:ident),+) => {
        impl Add for $t {
            type Output = $t;
            fn add(self, o: $t) -> $t {
                $t { $($f: self.$f + o.$f),+ }
            }
        }
        impl Sub for $t {
            type Output = $t;
            fn sub(self, o: $t) -> $t {
                $t { $($f: self.$f - o.$f),+ }
            }
        }
        impl Mul<f64> for $t {
            type Output = $t;
            fn mul(self, k: f64) -> $t {
                $t { $($f: self.$f * k),+ }
            }
        }
        impl Mul<$t> for f64 {
            type Output = $t;
            fn mul(self, v: $t) -> $t {
                v * self
            }
        }
        impl Neg for $t {
            type Output = $t;
            fn neg(self) -> $t {
                $t { $($f: -self.$f),+ }
            }
        }
        impl AddAssign for $t {
            fn add_assign(&mut self, o: $t) {
                $(self.$f += o.$f;)+
            }
        }
    };
}
vector_ops!(V2, x, y);
vector_ops!(V3, x, y, z);

/// Linear interpolation, `a + (b - a) t`.
pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Axis-aligned bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: V3,
    pub max: V3,
}

impl Bounds {
    pub fn union(self, o: Bounds) -> Bounds {
        Bounds {
            min: v3(
                self.min.x.min(o.min.x),
                self.min.y.min(o.min.y),
                self.min.z.min(o.min.z),
            ),
            max: v3(
                self.max.x.max(o.max.x),
                self.max.y.max(o.max.y),
                self.max.z.max(o.max.z),
            ),
        }
    }
}

/// One mesh section: triangles with per-vertex normals and UVs (UVs in metres).
#[derive(Clone, Debug, Default)]
pub struct Section {
    pub vertices: Vec<V3>,
    pub normals: Vec<V3>,
    pub uvs: Vec<V2>,
    pub triangles: Vec<u32>,
}

impl Section {
    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }

    pub fn num_triangles(&self) -> usize {
        self.triangles.len() / 3
    }

    pub fn add_vertex(&mut self, position: V3, normal: V3, uv: V2) -> usize {
        self.vertices.push(position);
        self.normals.push(normal.safe_normal_or(V3::Z));
        self.uvs.push(uv);
        self.vertices.len() - 1
    }

    /// A triangle seen from the side `facing` points to; degenerate triangles are dropped.
    pub fn add_triangle(&mut self, a: usize, b: usize, c: usize, facing: V3) {
        let cross =
            (self.vertices[b] - self.vertices[a]).cross(self.vertices[c] - self.vertices[a]);
        if cross.size_squared() < 1e-12 {
            return; // degenerate (a sharp corner of a sweep)
        }
        self.triangles.push(a as u32);
        if cross.dot(facing) > 0.0 {
            self.triangles.push(c as u32);
            self.triangles.push(b as u32);
        } else {
            self.triangles.push(b as u32);
            self.triangles.push(c as u32);
        }
    }

    /// A quad `a, b, c, d` (in order around it), seen from `facing`.
    pub fn add_quad(&mut self, a: usize, b: usize, c: usize, d: usize, facing: V3) {
        self.add_triangle(a, b, c, facing);
        self.add_triangle(a, c, d, facing);
    }

    /// Bounds of the vertices, `None` when empty.
    pub fn bounds(&self) -> Option<Bounds> {
        let first = *self.vertices.first()?;
        let mut b = Bounds {
            min: first,
            max: first,
        };
        for v in &self.vertices {
            b = b.union(Bounds { min: *v, max: *v });
        }
        Some(b)
    }
}

/// A point of a profile: (distance outwards, height) in cm, and whether its normal is split.
#[derive(Clone, Copy, Debug)]
pub struct ProfilePoint {
    pub p: V2,
    /// A crease: the two segments meeting here keep their own normals.
    pub hard: bool,
}

/// The rounded rectangles a profile is swept along: offsets of the playing surface
/// rectangle (centre, half size in cm). At outward distance `d` the corner radius is
/// `clamp(corner_radius + d - corner_at, 0, ...)`: the offset curves of one rounded corner,
/// sharp (mitred) for `d <= corner_at - corner_radius`, as the cushions must be.
#[derive(Clone, Copy, Debug)]
pub struct Outline {
    pub center: V2,
    pub half: V2,
    pub corner_at: f64,
    pub corner_radius: f64,
    pub corner_segments: usize,
}

impl Outline {
    pub fn radius_at(&self, distance: f64) -> f64 {
        let half_x = (self.half.x + distance).max(0.0);
        let half_y = (self.half.y + distance).max(0.0);
        (self.corner_radius + distance - self.corner_at).clamp(0.0, 0.0f64.max(half_x.min(half_y)))
    }
}

/// One ring of the outline at distance d: positions, outward normals, length along it (cm).
struct Ring {
    positions: Vec<V2>,
    outwards: Vec<V2>,
    lengths: Vec<f64>,
}

fn make_ring(outline: &Outline, distance: f64) -> Ring {
    let segments = outline.corner_segments.max(1);
    let half_x = (outline.half.x + distance).max(0.0);
    let half_y = (outline.half.y + distance).max(0.0);
    let radius = outline.radius_at(distance);
    const SIGNS: [V2; 4] = [v2(1.0, 1.0), v2(-1.0, 1.0), v2(-1.0, -1.0), v2(1.0, -1.0)];
    let mut positions = Vec::new();
    let mut outwards = Vec::new();
    for (corner, sign) in SIGNS.iter().enumerate() {
        let centre = outline.center + v2(sign.x * (half_x - radius), sign.y * (half_y - radius));
        for step in 0..=segments {
            let angle = FRAC_PI_2 * (corner as f64 + step as f64 / segments as f64);
            let outward = v2(angle.cos(), angle.sin());
            positions.push(centre + outward * radius);
            outwards.push(outward);
        }
    }
    // Close the loop with a copy of the first point (a UV seam).
    positions.push(positions[0]);
    outwards.push(outwards[0]);
    let mut lengths = Vec::with_capacity(positions.len());
    let mut length = 0.0;
    for index in 0..positions.len() {
        if index > 0 {
            length += positions[index].distance(positions[index - 1]);
        }
        lengths.push(length);
    }
    Ring {
        positions,
        outwards,
        lengths,
    }
}

fn perpendicular(d: V2) -> V2 {
    v2(-d.y, d.x)
}

fn to_v3(plan: V2, z: f64) -> V3 {
    v3(plan.x, plan.y, z)
}

/// Sweep a profile around the table. The profile is a polyline of (distance outwards,
/// height); its visible side is to the left when walking along it with distance to the
/// right and height up (so a cushion face listed upwards from the cloth faces the playing
/// surface). U runs along the outline, V along the profile, both in metres.
pub fn sweep_around_table(out: &mut Section, outline: &Outline, profile: &[ProfilePoint]) {
    let num_points = profile.len();
    if num_points < 2 {
        return;
    }
    // Normals of the segments (the left side of the walking direction), then per point.
    let mut segment_normals: Vec<V2> = Vec::new();
    let mut profile_length = vec![0.0];
    for index in 0..num_points - 1 {
        let step = profile[index + 1].p - profile[index].p;
        segment_normals.push(perpendicular(step.safe_normal()));
        profile_length.push(profile_length[index] + step.size());
    }
    let closed = profile[0].p.equals(profile[num_points - 1].p, 1e-9);

    let mut rings: HashMap<u64, Ring> = HashMap::new();

    for segment in 0..num_points - 1 {
        let normal = segment_normals[segment];
        if normal.is_nearly_zero() {
            continue;
        }
        // The normal at each end: the segment's own at a crease, else the average.
        let mut end_normals = [V2::ZERO; 2];
        for (end, end_normal) in end_normals.iter_mut().enumerate() {
            let point_index = segment + end;
            let neighbour: i64 = if end == 0 {
                segment as i64 - 1
            } else {
                segment as i64 + 1
            };
            let mut other = neighbour;
            if closed && other < 0 {
                other = num_points as i64 - 2;
            } else if closed && other >= num_points as i64 - 1 {
                other = 0;
            }
            let smooth =
                !profile[point_index].hard && other >= 0 && other < segment_normals.len() as i64;
            *end_normal = if smooth {
                (normal + segment_normals[other as usize]).safe_normal()
            } else {
                normal
            };
            if end_normal.is_nearly_zero() {
                *end_normal = normal;
            }
        }

        let mut first_index = [0usize; 2];
        let mut count = 0;
        for end in 0..2 {
            let point = profile[segment + end].p;
            let ring = rings
                .entry(point.x.to_bits())
                .or_insert_with(|| make_ring(outline, point.x));
            count = ring.positions.len();
            first_index[end] = out.vertices.len();
            let v = profile_length[segment + end] / CM;
            for index in 0..count {
                let normal3 = to_v3(ring.outwards[index], 0.0) * end_normals[end].x
                    + V3::Z * end_normals[end].y;
                out.add_vertex(
                    to_v3(ring.positions[index], point.y),
                    normal3,
                    v2(ring.lengths[index] / CM, v),
                );
            }
        }
        for index in 0..count.saturating_sub(1) {
            let a = first_index[0] + index;
            let b = first_index[0] + index + 1;
            let c = first_index[1] + index + 1;
            let d = first_index[1] + index;
            let facing = out.normals[a] + out.normals[b] + out.normals[c] + out.normals[d];
            out.add_quad(a, b, c, d, facing);
        }
    }
}

/// Face normals of a box, in the order of the `skip_faces` bits: +X, -X, +Y, -Y, +Z, -Z.
const BOX_AXES: [V3; 6] = [
    v3(1.0, 0.0, 0.0),
    v3(-1.0, 0.0, 0.0),
    v3(0.0, 1.0, 0.0),
    v3(0.0, -1.0, 0.0),
    v3(0.0, 0.0, 1.0),
    v3(0.0, 0.0, -1.0),
];

const QUAD_CORNERS: [V2; 4] = [v2(-1.0, -1.0), v2(1.0, -1.0), v2(1.0, 1.0), v2(-1.0, 1.0)];

/// An axis-aligned box; `skip_faces` has a bit per face (0 +X, 1 -X, 2 +Y, 3 -Y, 4 +Z, 5 -Z).
pub fn add_box(out: &mut Section, center: V3, half_size: V3, skip_faces: u8) {
    for (face, n) in BOX_AXES.iter().enumerate() {
        if skip_faces & (1 << face) != 0 {
            continue;
        }
        let n = *n;
        let u = if n.z.abs() > 0.5 { V3::X } else { V3::Z };
        let v = n.cross(u);
        let half_n = half_size.dot(n).abs();
        let half_u = half_size.dot(u).abs();
        let half_v = half_size.dot(v).abs();
        let mut index = [0usize; 4];
        for (corner, c) in QUAD_CORNERS.iter().enumerate() {
            let local = n * half_n + u * (c.x * half_u) + v * (c.y * half_v);
            let uv = v2((c.x * half_u + half_u) / CM, (c.y * half_v + half_v) / CM);
            index[corner] = out.add_vertex(center + local, n, uv);
        }
        out.add_quad(index[0], index[1], index[2], index[3], n);
    }
}

/// A column whose horizontal cross-section is a rectangle of half size `(y, z)` at height `x`:
/// a list of `(z, half x, half y)` rings from bottom to top, centred on `axis` (x, y), capped.
/// (The ring is a vector whose components mean height, half size along x and half size along
/// y, as in the original.)
pub fn add_loft(out: &mut Section, axis: V2, rings: &[V3]) {
    let num_rings = rings.len();
    if num_rings < 2 {
        return;
    }
    // Four sides: +X, +Y, -X, -Y; each smooth along the height, creased at the vertical edges.
    const SIDE_NORMALS: [V2; 4] = [v2(1.0, 0.0), v2(0.0, 1.0), v2(-1.0, 0.0), v2(0.0, -1.0)];
    for n in SIDE_NORMALS {
        let t = v2(-n.y, n.x);
        let half_along = |ring: V3, d: V2| d.x.abs() * ring.y + d.y.abs() * ring.z;
        // The side's slope per segment, then the normal per ring.
        let mut segment_normals: Vec<V3> = Vec::new();
        for index in 0..num_rings - 1 {
            let out0 = half_along(rings[index], n);
            let out1 = half_along(rings[index + 1], n);
            let rise = rings[index + 1].x - rings[index].x;
            let slope = v3(n.x, n.y, 0.0) * (out1 - out0) + V3::Z * rise;
            let across = v3(t.x, t.y, 0.0);
            let mut normal = slope.cross(across).safe_normal();
            if normal.dot(v3(n.x, n.y, 0.0)) < 0.0 {
                normal = -normal;
            }
            segment_normals.push(normal);
        }
        let mut left = Vec::new();
        let mut right = Vec::new();
        let mut v = 0.0;
        for index in 0..num_rings {
            let ring = rings[index];
            let normal = if index == 0 {
                segment_normals[0]
            } else if index == num_rings - 1 {
                segment_normals[segment_normals.len() - 1]
            } else {
                segment_normals[index - 1] + segment_normals[index]
            };
            let out0 = half_along(ring, n);
            let across = half_along(ring, t);
            if index > 0 {
                v += v3(out0, 0.0, ring.x).distance(v3(
                    half_along(rings[index - 1], n),
                    0.0,
                    rings[index - 1].x,
                )) / CM;
            }
            // U runs up the column, so a wood grain runs along it.
            let mid = axis + n * out0;
            left.push(out.add_vertex(to_v3(mid - t * across, ring.x), normal, v2(v, 0.0)));
            right.push(out.add_vertex(
                to_v3(mid + t * across, ring.x),
                normal,
                v2(v, 2.0 * across / CM),
            ));
        }
        for index in 0..num_rings - 1 {
            out.add_quad(
                left[index],
                right[index],
                right[index + 1],
                left[index + 1],
                v3(n.x, n.y, 0.0),
            );
        }
    }
    // Caps.
    for end in 0..2 {
        let ring = if end == 0 {
            rings[0]
        } else {
            rings[num_rings - 1]
        };
        let normal = if end == 0 { -V3::Z } else { V3::Z };
        let mut index = [0usize; 4];
        for (corner, c) in QUAD_CORNERS.iter().enumerate() {
            let plan = axis + v2(c.x * ring.y, c.y * ring.z);
            index[corner] = out.add_vertex(to_v3(plan, ring.x), normal, plan * (1.0 / CM));
        }
        out.add_quad(index[0], index[1], index[2], index[3], normal);
    }
}

/// A plate between two polylines `a` and `b` of the same length, both in the plane through
/// `origin` spanned by `u` and `v` (2D points `(u, v)`), thickened by `thickness` along
/// `normal` (centred on the plane). Closed: both faces, the ends and the two long edges.
#[allow(clippy::too_many_arguments)]
pub fn add_ruled_plate(
    out: &mut Section,
    origin: V3,
    u: V3,
    v: V3,
    normal: V3,
    a: &[V2],
    b: &[V2],
    thickness: f64,
) {
    let count = a.len().min(b.len());
    if count < 2 {
        return;
    }
    let half = normal.safe_normal() * (0.5 * thickness);
    let point = |p: V2| origin + u * p.x + v * p.y;

    // Both faces.
    for face in 0..2 {
        let offset = if face == 0 { half } else { -half };
        let face_normal = if face == 0 { normal } else { -normal };
        let mut row_a = Vec::new();
        let mut row_b = Vec::new();
        for index in 0..count {
            row_a.push(out.add_vertex(
                point(a[index]) + offset,
                face_normal,
                a[index] * (1.0 / CM),
            ));
            row_b.push(out.add_vertex(
                point(b[index]) + offset,
                face_normal,
                b[index] * (1.0 / CM),
            ));
        }
        for index in 0..count - 1 {
            out.add_quad(
                row_a[index],
                row_a[index + 1],
                row_b[index + 1],
                row_b[index],
                face_normal,
            );
        }
    }

    // Edges: along a (away from b), along b (away from a), and the two ends.
    let edge = |out: &mut Section, p0: V3, p1: V3, away_from: V3, length0: f64| -> f64 {
        let along = p1 - p0;
        let mut outward = normal.cross(along).safe_normal();
        if outward.dot(p0 - away_from) < 0.0 {
            outward = -outward;
        }
        let length1 = length0 + along.size() / CM;
        let i0 = out.add_vertex(p0 + half, outward, v2(length0, 0.0));
        let i1 = out.add_vertex(p1 + half, outward, v2(length1, 0.0));
        let i2 = out.add_vertex(p1 - half, outward, v2(length1, thickness / CM));
        let i3 = out.add_vertex(p0 - half, outward, v2(length0, thickness / CM));
        out.add_quad(i0, i1, i2, i3, outward);
        length1
    };
    let mut length = 0.0;
    for index in 0..count - 1 {
        length = edge(
            out,
            point(a[index]),
            point(a[index + 1]),
            point(b[index]),
            length,
        );
    }
    length = 0.0;
    for index in 0..count - 1 {
        length = edge(
            out,
            point(b[index]),
            point(b[index + 1]),
            point(a[index]),
            length,
        );
    }
    let _ = length;
    edge(out, point(a[0]), point(b[0]), point(a[1]), 0.0);
    edge(
        out,
        point(a[count - 1]),
        point(b[count - 1]),
        point(a[count - 2]),
        0.0,
    );
}

/// A truncated cone or cylinder from `base` (radius `r0`) along `axis` to radius `r1`, capped.
pub fn add_cylinder(
    out: &mut Section,
    base: V3,
    axis: V3,
    height: f64,
    r0: f64,
    r1: f64,
    segments: usize,
) {
    let up = axis.safe_normal();
    let side = if up.z.abs() < 0.9 {
        up.cross(V3::Z)
    } else {
        up.cross(V3::X)
    }
    .safe_normal();
    let other = up.cross(side);
    let top = base + up * height;
    let slope = (r0 - r1) / height.max(1e-6);
    let mut bottom = Vec::new();
    let mut upper = Vec::new();
    for step in 0..=segments {
        let angle = 2.0 * PI * step as f64 / segments as f64;
        let radial = side * angle.cos() + other * angle.sin();
        let normal = (radial + up * slope).safe_normal();
        let u = angle * 0.5 * (r0 + r1) / CM;
        bottom.push(out.add_vertex(base + radial * r0, normal, v2(u, 0.0)));
        upper.push(out.add_vertex(top + radial * r1, normal, v2(u, height / CM)));
    }
    for step in 0..segments {
        let facing = out.normals[bottom[step]] + out.normals[bottom[step + 1]];
        out.add_quad(
            bottom[step],
            bottom[step + 1],
            upper[step + 1],
            upper[step],
            facing,
        );
    }
    for end in 0..2 {
        let centre = if end == 0 { base } else { top };
        let radius = if end == 0 { r0 } else { r1 };
        let normal = if end == 0 { -up } else { up };
        if radius <= 0.0 {
            continue;
        }
        let middle = out.add_vertex(centre, normal, v2(0.0, 0.0));
        let mut previous: Option<usize> = None;
        for step in 0..=segments {
            let angle = 2.0 * PI * step as f64 / segments as f64;
            let radial = side * angle.cos() + other * angle.sin();
            let current = out.add_vertex(
                centre + radial * radius,
                normal,
                v2(radial.x, radial.y) * (radius / CM),
            );
            if let Some(previous) = previous {
                out.add_triangle(middle, previous, current, normal);
            }
            previous = Some(current);
        }
    }
}

/// A flat convex polygon (2D, counter-clockwise in the XY plane) raised `height` above
/// `center.z`, at `center` turned by `yaw_degrees` about the vertical axis.
pub fn add_inlay(out: &mut Section, center: V3, yaw_degrees: f64, polygon: &[V2], height: f64) {
    let count = polygon.len();
    if count < 3 {
        return;
    }
    let yaw = yaw_degrees.to_radians();
    let (sin, cos) = yaw.sin_cos();
    let turn = |p: V3| v3(p.x * cos - p.y * sin, p.x * sin + p.y * cos, p.z);
    let place = |p: V2, z: f64| center + turn(v3(p.x, p.y, z));
    let middle = out.add_vertex(center + v3(0.0, 0.0, height), V3::Z, v2(0.5, 0.5));
    let ring: Vec<usize> = polygon
        .iter()
        .map(|p| out.add_vertex(place(*p, height), V3::Z, *p * (1.0 / CM)))
        .collect();
    for index in 0..count {
        out.add_triangle(middle, ring[index], ring[(index + 1) % count], V3::Z);
    }
    for index in 0..count {
        let p0 = polygon[index];
        let p1 = polygon[(index + 1) % count];
        let edge = p1 - p0;
        let outward = turn(v3(edge.y, -edge.x, 0.0)).safe_normal();
        let a = out.add_vertex(place(p0, 0.0), outward, v2(0.0, 0.0));
        let b = out.add_vertex(place(p1, 0.0), outward, v2(1.0, 0.0));
        let c = out.add_vertex(place(p1, height), outward, v2(1.0, 1.0));
        let d = out.add_vertex(place(p0, height), outward, v2(0.0, 1.0));
        out.add_quad(a, b, c, d, outward);
    }
}

/// A round inlay (disc).
pub fn add_disc(out: &mut Section, center: V3, radius: f64, height: f64, segments: usize) {
    let polygon: Vec<V2> = (0..segments)
        .map(|step| {
            let angle = 2.0 * PI * step as f64 / segments as f64;
            v2(angle.cos(), angle.sin()) * radius
        })
        .collect();
    add_inlay(out, center, 0.0, &polygon, height);
}
