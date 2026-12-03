//! No Python original (Panda3D collision solids)
//!
//! Package G10 re-creates the part of Panda3D's collision system that pooltool uses
//! (`pooltool/ani/collision.py`, `objects/*/render.py`): a [`CollisionTraverser`] with
//! colliders (a [`CollisionSegment`] on a hidden node, the cue stick), a
//! [`CollisionHandlerQueue`] that collects [`CollisionEntry`] records, and the tests of a
//! segment against a [`CollisionSolid::Plane`] and a [`CollisionSolid::Capsule`] (the
//! solids G09 puts on the table's and the balls' collision nodes).
//!
//! Everything here was measured against Panda3D 1.11 (`oracle/gen_g10.py`,
//! `fixtures/g10/collide.json`: trees of 2 to 9 nodes, random transforms with uniform
//! scales, 1 or 2 solids per node, masks, hidden nodes); the rules below are what the
//! measurements show, not what the Panda3D sources say.
//!
//! # Nodes
//!
//! A node is a *collider* when it carries [`CollisionSegments`] (`CollisionNode.addSolid(
//! CollisionSegment(...))`), and an *into* node when it carries
//! [`CollisionSolids`](crate::objects::datatypes::CollisionSolids). Masks are the optional
//! component [`CollideMasks`]; both default to Panda's `0xFFFFF`. A collider is tested
//! against an into node when `from_mask & into_mask != 0`. Whether a node is hidden does
//! not matter (the cue's own collision segment is hidden).
//!
//! # Traversal (`CollisionTraverser.traverse(root)`)
//!
//! Every handler is cleared first (`begin_group`), then the tree below `root` is walked
//! depth first in the order the children were attached. At an into node, each collider in
//! the order it was added is tested with each of its segments against each solid of the
//! node in the order they were added; every test that hits appends one entry. The queue
//! is **not** sorted ([`CollisionHandlerQueue::sort_entries`] does that).
//!
//! # Segment against plane
//!
//! The plane is a half space: the side the normal points to is outside. The plane stores
//! the normalized normal (`Plane(Vec3(2, 0, 0), Point3(1, 0, 0))` is `(1, 0, 0, -1)`). With
//! `da`, `db` the signed distances of the segment's end points (the segment is carried to the
//! space of the into node first):
//!
//! * no entry unless `min(da, db) < 0` (an end point exactly on the plane is not inside);
//! * the **surface point** exists when the line parameter `t = -da / (n . (b - a))` is in
//!   `[0, 1]` (so a segment that ends on the plane has one at `t = 1`); a segment that
//!   lies completely inside the half space has an entry without surface point;
//! * the **normal** is the plane normal; the **interior point** is the deeper end point
//!   (the one with the smaller distance), the midpoint when the segment is parallel to the
//!   plane (`n . (b - a) == 0`).
//!
//! # Segment against capsule
//!
//! The line is intersected with the capsule (cylinder section plus the two end spheres);
//! with `[t1, t2]` the interval of the infinite line inside it:
//!
//! * no entry when `t2 < 0` or `t1 > 1`;
//! * otherwise the entry is at `p = a + max(t1, 0) (b - a)`, so a segment that starts
//!   inside reports its own start point;
//! * `q` is the point of the capsule axis closest to `p`; the **normal** is
//!   `unit(p - q)` (zero when `p == q`), the **surface point** is `q + normal * radius`
//!   (for `p == q`, `q + (0, -1, 0) * radius`), the **interior point** is `p`.
//!
//! *Not reproduced:* Panda3D's results for a segment that is (numerically) parallel to the
//! capsule axis follow its single precision canonical matrix and differ from the geometry
//! (on the axis of a capsule, going down, it reports the lower end sphere and none of the
//! upper one; starting inside and going down it reports nothing). Such a segment gets the
//! geometrically right answer here; of the 786 cases of the fixture two are of this kind
//! (`tests/g10.rs` counts them).
//!
//! *Precision:* Panda3D runs the capsule test in single precision in a canonical frame;
//! its normals deviate from the exact ones by up to 5e-5 (relative to max(1, |value|)),
//! a segment that grazes the capsule by 1e-3. Planes and the points of a capsule hit agree
//! within the 1e-5 of `Tol::GuiF32`. The port computes the chain of transforms in `f64`
//! (Panda's own error on a deep chain is about 5e-6, an `f32` chain here would add as much).
//!
//! # Entries
//!
//! A [`CollisionEntry`] keeps its points and the normal in the space of the into node, as
//! Panda3D does; [`CollisionEntry::get_surface_point`] and friends carry them to another
//! node's space (a normal is carried as a vector, so it is **scaled** by the scale between
//! the two nodes and not normalized).
//!
//! # The loop
//!
//! `ShowBase` runs `collisionLoop` (sort 30) every frame and traverses `base.cTrav` when it
//! is set. [`set_ctrav`] stores the traverser in `Global` (`Global.base.cTrav = ...`) and
//! installs [`COLLISION_LOOP`] once.

use std::sync::{Arc, Mutex};

use bevy::math::{DMat4, DVec3};
use bevy::prelude::*;
use pooltool::error::Error;

use crate::globals::Global;
use crate::objects::datatypes::{CollisionSolid, CollisionSolids};
use crate::panda::task::{SORT_COLLISION_LOOP, TaskOptions, TaskStatus};
use crate::panda::{Ctx, NodePath, PandaRoot};
use crate::tasks;

/// The collide mask of a new `CollisionNode`, both for `from` and `into`
/// (`CollisionNode.getDefaultCollideMask()`, measured: `0xfffff`).
pub const DEFAULT_COLLIDE_MASK: u32 = 0xF_FFFF;

/// The transform of `node` relative to `other` (`node.get_mat(other)`), in double
/// precision. Panda3D computes in single precision; going through `f64` here keeps the
/// error of a chain of transforms (a table, a ball, a stick, each with its own rotation)
/// at the level of Panda's own, which a chain of `f32` matrices and an inverse would double.
fn relative_mat(world: &World, node: NodePath, other: NodePath) -> DMat4 {
    fn net(world: &World, node: NodePath) -> DMat4 {
        let mut chain = Vec::new();
        let mut cur = node.entity();
        while let Some(e) = cur {
            chain.push(e);
            cur = world.get::<ChildOf>(e).map(|p| p.parent());
        }
        chain.iter().rev().fold(DMat4::IDENTITY, |acc, e| {
            if world.get::<PandaRoot>(*e).is_some() {
                return acc;
            }
            let t = world.get::<Transform>(*e).copied().unwrap_or_default();
            acc * DMat4::from_scale_rotation_translation(
                t.scale.as_dvec3(),
                t.rotation.as_dquat(),
                t.translation.as_dvec3(),
            )
        })
    }
    net(world, other).inverse() * net(world, node)
}

fn point_between(world: &World, from: NodePath, to: NodePath, p: Vec3) -> Vec3 {
    relative_mat(world, from, to)
        .transform_point3(p.as_dvec3())
        .as_vec3()
}

fn vector_between(world: &World, from: NodePath, to: NodePath, v: Vec3) -> Vec3 {
    relative_mat(world, from, to)
        .transform_vector3(v.as_dvec3())
        .as_vec3()
}

/// The name of `ShowBase`'s per frame task.
pub const COLLISION_LOOP: &str = "collisionLoop";

/// `CollisionSegment(a, b)`: the cue stick is one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CollisionSegment {
    a: Vec3,
    b: Vec3,
}

impl CollisionSegment {
    /// `CollisionSegment(ax, ay, az, bx, by, bz)`. Panda3D asserts `a != b`
    /// (`collisionSegment.I`), which Python sees as an `AssertionError`.
    pub fn new(a: Vec3, b: Vec3) -> Result<Self, Error> {
        if a == b {
            return Err(Error::Assertion("_a != _b".into()));
        }
        Ok(Self { a, b })
    }

    /// `getPointA()`.
    pub fn get_point_a(&self) -> Vec3 {
        self.a
    }

    /// `getPointB()`.
    pub fn get_point_b(&self) -> Vec3 {
        self.b
    }
}

/// The segments of a `CollisionNode` that is used as a collider.
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct CollisionSegments(pub Vec<CollisionSegment>);

/// `CollisionNode.setFromCollideMask` and `setIntoCollideMask`. A node without this
/// component has [`DEFAULT_COLLIDE_MASK`] for both.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct CollideMasks {
    pub from: u32,
    pub into: u32,
}

impl Default for CollideMasks {
    fn default() -> Self {
        Self {
            from: DEFAULT_COLLIDE_MASK,
            into: DEFAULT_COLLIDE_MASK,
        }
    }
}

/// `parent.attachNewNode(CollisionNode(name))` with the segments added: a collider. The
/// node is hidden, as a `CollisionNode` is until `show()` is called on it.
pub fn attach_collision_segments(
    world: &mut World,
    parent: NodePath,
    name: &str,
    segments: Vec<CollisionSegment>,
) -> NodePath {
    let node = parent.attach_new_node(world, name);
    node.hide(world);
    if let Some(e) = node.entity() {
        world.entity_mut(e).insert(CollisionSegments(segments));
    }
    node
}

/// `node.node().setIntoCollideMask(mask)`.
pub fn set_into_collide_mask(world: &mut World, node: NodePath, mask: u32) {
    let mut masks = get_collide_masks(world, node);
    masks.into = mask;
    if let Some(e) = node.entity() {
        world.entity_mut(e).insert(masks);
    }
}

/// `node.node().setFromCollideMask(mask)`.
pub fn set_from_collide_mask(world: &mut World, node: NodePath, mask: u32) {
    let mut masks = get_collide_masks(world, node);
    masks.from = mask;
    if let Some(e) = node.entity() {
        world.entity_mut(e).insert(masks);
    }
}

/// `getFromCollideMask()` and `getIntoCollideMask()` of the node.
pub fn get_collide_masks(world: &World, node: NodePath) -> CollideMasks {
    node.entity()
        .and_then(|e| world.get::<CollideMasks>(e))
        .copied()
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Entries and the queue
// ---------------------------------------------------------------------------

/// `CollisionEntry`: one hit of a collider against an into node. The points and the
/// normal are in the space of the into node.
#[derive(Debug, Clone, PartialEq)]
pub struct CollisionEntry {
    from: NodePath,
    into: NodePath,
    /// The origin of the segment (`get_collision_origin`), in the space of the from node.
    from_origin: Vec3,
    surface_point: Option<Vec3>,
    surface_normal: Option<Vec3>,
    interior_point: Option<Vec3>,
}

impl CollisionEntry {
    /// `get_from_node_path()`.
    pub fn get_from_node_path(&self) -> NodePath {
        self.from
    }

    /// `get_into_node_path()`.
    pub fn get_into_node_path(&self) -> NodePath {
        self.into
    }

    /// `into_node.name`: the name of the node the collision solids are on.
    pub fn into_node_name(&self, world: &World) -> String {
        self.into.get_name(world)
    }

    /// `has_surface_point()`.
    pub fn has_surface_point(&self) -> bool {
        self.surface_point.is_some()
    }

    /// `has_surface_normal()`.
    pub fn has_surface_normal(&self) -> bool {
        self.surface_normal.is_some()
    }

    /// `has_interior_point()`.
    pub fn has_interior_point(&self) -> bool {
        self.interior_point.is_some()
    }

    /// `get_surface_point(space)`: `None` where Panda3D asserts (no surface point).
    pub fn get_surface_point(&self, world: &World, space: NodePath) -> Option<Vec3> {
        self.surface_point
            .map(|p| point_between(world, self.into, space, p))
    }

    /// `get_surface_normal(space)`: carried as a vector, so scaled by the scale between
    /// the two nodes (see the module docs).
    pub fn get_surface_normal(&self, world: &World, space: NodePath) -> Option<Vec3> {
        self.surface_normal
            .map(|n| vector_between(world, self.into, space, n))
    }

    /// `get_interior_point(space)`.
    pub fn get_interior_point(&self, world: &World, space: NodePath) -> Option<Vec3> {
        self.interior_point
            .map(|p| point_between(world, self.into, space, p))
    }

    /// The surface point in the into node's own space, as stored.
    pub fn surface_point_in_into(&self) -> Option<Vec3> {
        self.surface_point
    }

    /// The surface normal in the into node's own space, as stored.
    pub fn surface_normal_in_into(&self) -> Option<Vec3> {
        self.surface_normal
    }

    /// The interior point in the into node's own space, as stored.
    pub fn interior_point_in_into(&self) -> Option<Vec3> {
        self.interior_point
    }

    /// The key `sortEntries` uses: the distance from the segment's origin to the surface
    /// point, both in the space of the from node. Entries without a surface point come
    /// last (measured: the order of those among themselves is the queue order).
    fn sort_distance(&self, world: &World) -> f32 {
        match self.surface_point {
            Some(p) => {
                let in_from = point_between(world, self.into, self.from, p);
                (in_from - self.from_origin).length()
            }
            None => f32::INFINITY,
        }
    }
}

/// `CollisionHandlerQueue`. A clone is another handle to the same queue, as the Python
/// object is shared between the traverser and the code that reads `entries`.
#[derive(Debug, Clone, Default)]
pub struct CollisionHandlerQueue {
    entries: Arc<Mutex<Vec<CollisionEntry>>>,
}

impl CollisionHandlerQueue {
    /// `CollisionHandlerQueue()`.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<CollisionEntry>> {
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `entries`: a snapshot, in queue order.
    pub fn entries(&self) -> Vec<CollisionEntry> {
        self.lock().clone()
    }

    /// `getNumEntries()`.
    pub fn get_num_entries(&self) -> usize {
        self.lock().len()
    }

    /// `clearEntries()`.
    pub fn clear_entries(&self) {
        self.lock().clear();
    }

    /// `sortEntries()`: nearest to the origin of the segment first (stable).
    pub fn sort_entries(&self, world: &World) {
        let mut entries = self.lock();
        let mut keyed: Vec<(f32, CollisionEntry)> = entries
            .drain(..)
            .map(|e| (e.sort_distance(world), e))
            .collect();
        keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
        entries.extend(keyed.into_iter().map(|(_, e)| e));
    }

    fn add_entry(&self, entry: CollisionEntry) {
        self.lock().push(entry);
    }

    fn same_queue(&self, other: &CollisionHandlerQueue) -> bool {
        Arc::ptr_eq(&self.entries, &other.entries)
    }
}

// ---------------------------------------------------------------------------
// The traverser
// ---------------------------------------------------------------------------

/// `CollisionTraverser`.
#[derive(Debug, Clone, Default)]
pub struct CollisionTraverser {
    colliders: Vec<(NodePath, CollisionHandlerQueue)>,
}

impl CollisionTraverser {
    /// `CollisionTraverser()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// `addCollider(node, handler)`. Adding a node twice replaces its handler, as
    /// Panda3D does.
    pub fn add_collider(&mut self, node: NodePath, handler: &CollisionHandlerQueue) {
        match self.colliders.iter_mut().find(|(n, _)| *n == node) {
            Some(slot) => slot.1 = handler.clone(),
            None => self.colliders.push((node, handler.clone())),
        }
    }

    /// `removeCollider(node)`: whether it was there.
    pub fn remove_collider(&mut self, node: NodePath) -> bool {
        let before = self.colliders.len();
        self.colliders.retain(|(n, _)| *n != node);
        before != self.colliders.len()
    }

    /// `hasCollider(node)`.
    pub fn has_collider(&self, node: NodePath) -> bool {
        self.colliders.iter().any(|(n, _)| *n == node)
    }

    /// `getNumColliders()`.
    pub fn get_num_colliders(&self) -> usize {
        self.colliders.len()
    }

    /// `clearColliders()`.
    pub fn clear_colliders(&mut self) {
        self.colliders.clear();
    }

    /// `traverse(root)`; see the module docs for the order of the entries.
    pub fn traverse(&self, world: &World, root: NodePath) {
        // begin_group: every distinct handler is cleared once
        let mut cleared: Vec<&CollisionHandlerQueue> = Vec::new();
        for (_, handler) in &self.colliders {
            if !cleared.iter().any(|h| h.same_queue(handler)) {
                handler.clear_entries();
                cleared.push(handler);
            }
        }
        if self.colliders.is_empty() {
            return;
        }
        self.visit(world, root);
    }

    fn visit(&self, world: &World, node: NodePath) {
        if let Some(entity) = node.entity()
            && let Some(solids) = world.get::<CollisionSolids>(entity)
        {
            let into_mask = get_collide_masks(world, node).into;
            for (collider, handler) in &self.colliders {
                if *collider == node {
                    continue;
                }
                let Some(segments) = collider
                    .entity()
                    .and_then(|e| world.get::<CollisionSegments>(e))
                else {
                    continue;
                };
                if get_collide_masks(world, *collider).from & into_mask == 0 {
                    continue;
                }
                let wrt = relative_mat(world, *collider, node);
                for segment in &segments.0 {
                    let a = wrt.transform_point3(segment.a.as_dvec3()).as_vec3();
                    let b = wrt.transform_point3(segment.b.as_dvec3()).as_vec3();
                    for solid in &solids.0 {
                        let hit = match solid {
                            CollisionSolid::Plane { normal, point } => {
                                segment_against_plane(a, b, *normal, *point)
                            }
                            CollisionSolid::Capsule {
                                a: ca,
                                b: cb,
                                radius,
                            } => segment_against_capsule(a, b, *ca, *cb, *radius),
                        };
                        if let Some(hit) = hit {
                            handler.add_entry(CollisionEntry {
                                from: *collider,
                                into: node,
                                from_origin: segment.a,
                                surface_point: hit.surface_point,
                                surface_normal: Some(hit.surface_normal),
                                interior_point: Some(hit.interior_point),
                            });
                        }
                    }
                }
            }
        }
        for child in node.get_children(world) {
            self.visit(world, child);
        }
    }
}

// ---------------------------------------------------------------------------
// The tests of a segment against a solid
// ---------------------------------------------------------------------------

/// What a segment test found, in the space of the solid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SegmentHit {
    pub surface_point: Option<Vec3>,
    pub surface_normal: Vec3,
    pub interior_point: Vec3,
}

/// A segment (end points in the space of the plane) against `CollisionPlane(Plane(normal,
/// point))`: see the module docs. Single precision, like Panda3D's `LPlane`.
pub fn segment_against_plane(a: Vec3, b: Vec3, normal: Vec3, point: Vec3) -> Option<SegmentHit> {
    // Plane(normal, point): the normal is normalized, d = -n . p
    let n = normal.normalize();
    let d = -n.dot(point);
    let dist = |p: Vec3| n.x * p.x + n.y * p.y + n.z * p.z + d;

    let da = dist(a);
    let db = dist(b);
    if da.min(db) >= 0.0 {
        return None;
    }

    let direction = b - a;
    let denominator = n.dot(direction);
    let mut surface_point = None;
    if denominator != 0.0 {
        let t = -da / denominator;
        if (0.0..=1.0).contains(&t) {
            surface_point = Some(a + t * direction);
        }
    }
    let interior_point = if denominator == 0.0 {
        a + 0.5 * direction
    } else if da < db {
        a
    } else {
        b
    };
    Some(SegmentHit {
        surface_point,
        surface_normal: n,
        interior_point,
    })
}

/// The interval of the line `p0 + t v` inside the ball of radius `r` around `c`.
fn sphere_interval(c: DVec3, r: f64, p0: DVec3, v: DVec3) -> Option<(f64, f64)> {
    let w = p0 - c;
    let a = v.dot(v);
    if a == 0.0 {
        return None;
    }
    let b = 2.0 * w.dot(v);
    let cc = w.dot(w) - r * r;
    let disc = b * b - 4.0 * a * cc;
    if disc < 0.0 {
        return None;
    }
    let s = disc.sqrt();
    Some(((-b - s) / (2.0 * a), (-b + s) / (2.0 * a)))
}

/// The roots of `a t^2 + b t + c`, smaller first; `a` is not zero.
fn quadratic_interval(a: f64, b: f64, c: f64) -> Option<(f64, f64)> {
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return None;
    }
    let s = disc.sqrt();
    // the stable form: no cancellation when `a` is small
    let q = -0.5 * (b + if b < 0.0 { -s } else { s });
    let (r1, r2) = if q == 0.0 { (0.0, 0.0) } else { (q / a, c / q) };
    Some(if r1 <= r2 { (r1, r2) } else { (r2, r1) })
}

/// The interval of the line `p0 + t v` inside the capsule (the union of the cylinder
/// section and the two end spheres, which is connected).
fn capsule_interval(ca: DVec3, cb: DVec3, r: f64, p0: DVec3, v: DVec3) -> Option<(f64, f64)> {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    let mut add = |iv: Option<(f64, f64)>| {
        if let Some((l, h)) = iv {
            lo = lo.min(l);
            hi = hi.max(h);
        }
    };
    add(sphere_interval(ca, r, p0, v));
    add(sphere_interval(cb, r, p0, v));

    let axis = cb - ca;
    let length = axis.length();
    if length > 0.0 {
        let u = axis / length;
        let w = p0 - ca;
        let (wz, vz) = (w.dot(u), v.dot(u));
        let wp = w - wz * u;
        let vp = v - vz * u;
        let a = vp.dot(vp);
        let b = 2.0 * wp.dot(vp);
        let c = wp.dot(wp) - r * r;
        let radial = if a == 0.0 {
            // parallel to the axis: inside the radius everywhere or nowhere
            (c < 0.0).then_some((f64::NEG_INFINITY, f64::INFINITY))
        } else {
            quadratic_interval(a, b, c)
        };
        if let Some((rl, rh)) = radial {
            // the slab 0 <= wz + t vz <= length
            let slab = if vz == 0.0 {
                (0.0..=length)
                    .contains(&wz)
                    .then_some((f64::NEG_INFINITY, f64::INFINITY))
            } else {
                let (t0, t1) = ((0.0 - wz) / vz, (length - wz) / vz);
                Some(if t0 <= t1 { (t0, t1) } else { (t1, t0) })
            };
            if let Some((sl, sh)) = slab {
                let (l, h) = (rl.max(sl), rh.min(sh));
                if l <= h {
                    add(Some((l, h)));
                }
            }
        }
    }
    (lo <= hi).then_some((lo, hi))
}

/// A segment (end points in the space of the capsule) against `CollisionCapsule(a, b,
/// radius)`: see the module docs.
pub fn segment_against_capsule(
    a: Vec3,
    b: Vec3,
    cap_a: Vec3,
    cap_b: Vec3,
    radius: f32,
) -> Option<SegmentHit> {
    let to_d = |v: Vec3| DVec3::new(f64::from(v.x), f64::from(v.y), f64::from(v.z));
    let (ca, cb, r) = (to_d(cap_a), to_d(cap_b), f64::from(radius));
    let (p0, v) = (to_d(a), to_d(b - a));

    let (t1, t2) = capsule_interval(ca, cb, r, p0, v)?;
    if t2 < 0.0 || t1 > 1.0 {
        return None;
    }
    let t = t1.max(0.0);
    let p = p0 + t * v;

    // the closest point of the axis
    let axis = cb - ca;
    let len_sq = axis.dot(axis);
    let q = if len_sq == 0.0 {
        ca
    } else {
        ca + axis * ((p - ca).dot(axis) / len_sq).clamp(0.0, 1.0)
    };
    let offset = p - q;
    let norm = offset.length();
    let (normal, surface) = if norm > 0.0 {
        let n = offset / norm;
        (n, q + n * r)
    } else {
        (DVec3::ZERO, q + DVec3::new(0.0, -1.0, 0.0) * r)
    };
    let to_f = |v: DVec3| Vec3::new(v.x as f32, v.y as f32, v.z as f32);
    Some(SegmentHit {
        surface_point: Some(to_f(surface)),
        surface_normal: to_f(normal),
        interior_point: to_f(p),
    })
}

// ---------------------------------------------------------------------------
// base.cTrav and collisionLoop
// ---------------------------------------------------------------------------

/// The traverser `base.cTrav` points to (a `Global` slot): Python's `ShowBase` has the
/// attribute from the start, `None` until pooltool assigns one.
#[derive(Debug, Clone, Default)]
pub struct CTrav(pub CollisionTraverser);

/// `Global.base.cTrav = traverser`: stores it and makes sure `collisionLoop` runs.
pub fn set_ctrav(ctx: &mut Ctx, traverser: CollisionTraverser) {
    ctx.global().register(CTrav(traverser));
    install_collision_loop(ctx);
}

/// `Global.base.cTrav` (a copy: the colliders and the shared handlers).
pub fn ctrav(ctx: &mut Ctx) -> Option<CollisionTraverser> {
    ctx.global().get::<CTrav>().map(|c| c.0.clone())
}

/// `Global.base.cTrav = None`.
pub fn clear_ctrav(ctx: &mut Ctx) {
    ctx.global().take::<CTrav>();
}

/// Adds the per frame task `collisionLoop` (sort 30) once: it traverses `render` with
/// `base.cTrav` while there is one.
pub fn install_collision_loop(ctx: &mut Ctx) {
    tasks::add_with(
        ctx,
        COLLISION_LOOP,
        TaskOptions::sorted(SORT_COLLISION_LOOP),
        |ctx, _task| {
            collision_loop(ctx.world());
            TaskStatus::Cont
        },
    );
}

/// One run of `ShowBase.__collisionLoop`: `if self.cTrav: self.cTrav.traverse(self.render)`.
pub fn collision_loop(world: &mut World) {
    let Some(global) = world.get_resource::<Global>() else {
        return;
    };
    let render = global.render;
    let Some(trav) = global.get::<CTrav>().map(|c| c.0.clone()) else {
        return;
    };
    trav.traverse(world, render);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plane_normalizes_its_normal_and_needs_an_inside_end() {
        let n = Vec3::new(2.0, 0.0, 0.0);
        let p = Vec3::new(1.0, 0.0, 0.0);
        // crossing
        let hit = segment_against_plane(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0), n, p).unwrap();
        assert_eq!(hit.surface_point, Some(Vec3::new(1.0, 0.0, 0.0)));
        assert_eq!(hit.surface_normal, Vec3::X);
        assert_eq!(hit.interior_point, Vec3::ZERO);
        // an end point on the plane is not inside
        assert!(segment_against_plane(p, Vec3::new(2.0, 0.0, 0.0), n, p).is_none());
        assert!(segment_against_plane(p, Vec3::new(1.0, 1.0, 0.0), n, p).is_none());
        // ending on the plane has a surface point at t = 1
        let end = segment_against_plane(Vec3::ZERO, p, n, p).unwrap();
        assert_eq!(end.surface_point, Some(p));
        // completely inside: no surface point, the deeper end is the interior point
        let inside = segment_against_plane(Vec3::ZERO, Vec3::new(-1.0, 2.0, 0.0), n, p).unwrap();
        assert_eq!(inside.surface_point, None);
        assert_eq!(inside.interior_point, Vec3::new(-1.0, 2.0, 0.0));
        // parallel and inside: the midpoint
        let parallel = segment_against_plane(Vec3::ZERO, Vec3::new(0.0, 2.0, 0.0), n, p).unwrap();
        assert_eq!(parallel.surface_point, None);
        assert_eq!(parallel.interior_point, Vec3::new(0.0, 1.0, 0.0));
    }

    #[test]
    fn capsule_reports_the_first_surface_point_or_the_start() {
        let (ca, cb) = (Vec3::new(1.2, 0.0, -0.5), Vec3::new(1.2, 0.0, 0.5));
        let hit =
            segment_against_capsule(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0), ca, cb, 0.1).unwrap();
        let sp = hit.surface_point.unwrap();
        assert!((sp - Vec3::new(1.1, 0.0, 0.0)).length() < 1e-6);
        assert!((hit.surface_normal - Vec3::NEG_X).length() < 1e-6);
        assert_eq!(hit.interior_point.y, 0.0);
        // starts inside, off the axis: pushed out radially from the axis, own start
        let inside = segment_against_capsule(
            Vec3::new(1.25, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
            ca,
            cb,
            0.1,
        )
        .unwrap();
        assert!((inside.surface_point.unwrap() - Vec3::new(1.3, 0.0, 0.0)).length() < 1e-6);
        assert_eq!(inside.surface_normal, Vec3::X);
        assert_eq!(inside.interior_point, Vec3::new(1.25, 0.0, 0.0));
        // misses
        assert!(
            segment_against_capsule(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), ca, cb, 0.1).is_none()
        );
        // a capsule of length zero is a sphere
        let sphere = segment_against_capsule(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0), ca, ca, 0.1);
        assert!(sphere.is_none());
    }

    #[test]
    fn a_segment_needs_two_different_end_points() {
        assert!(CollisionSegment::new(Vec3::ONE, Vec3::ONE).is_err());
        assert!(CollisionSegment::new(Vec3::ONE, Vec3::ZERO).is_ok());
    }
}
