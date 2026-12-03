//! No Python original (Panda3D `NodePath`).
//!
//! A [`NodePath`] is a handle to a Bevy entity with a `Transform`, a `Name` and a
//! parent, offering the methods pooltool calls on Panda's nodes. All game code
//! works in Panda's frame (Z up, Y forward, HPR angles, `f32` transforms); the
//! three roots (`render`, `render2d`, `aspect2d`) carry the one rotation to Bevy's
//! frame and are treated as identity here, so no number a caller sees is
//! rotated.
//!
//! Where Panda is exact and a plain Bevy `Transform` is not:
//!
//! * `set_hpr` keeps the angles as given and `get_hpr` returns them unchanged
//!   (heading 539.94 stays 539.94) until the orientation is set another way; then
//!   `get_hpr` decomposes it (component [`PandaXform`]).
//! * `get_pos(other)`, `get_hpr(other)`, `get_relative_point`, `wrt_reparent_to`
//!   compute net transforms from the parents' local `Transform`s on demand, in
//!   `f32`, so they never depend on Bevy's `GlobalTransform` propagation having
//!   run.
//! * Render attributes (color scale, transparency, bins, depth flags, light
//!   off, two-sided, texture) are stored in [`NodeAttribs`] with Panda's
//!   defaults; the packages that draw (G02, G03, G09) read them.

use bevy::mesh::{Mesh, Mesh3d, VertexAttributeValues};
use bevy::prelude::*;

use super::PandaRoot;
use super::hpr::{hpr_to_quat, mat3_to_hpr, quat_to_hpr};

/// The orientation angles as `set_hpr` stored them (see the module docs).
#[derive(Component, Debug, Clone, Copy, Default, PartialEq)]
pub struct PandaXform {
    pub hpr: Option<Vec3>,
}

/// `TransparencyAttrib` modes pooltool uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Transparency {
    /// `M_none` (Panda's default).
    #[default]
    None,
    /// `TransparencyAttrib.MAlpha`.
    Alpha,
}

/// The render attributes of a node, with Panda's defaults.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct NodeAttribs {
    /// `set_color_scale` / `set_alpha_scale`; default (1, 1, 1, 1).
    pub color_scale: Vec4,
    /// `set_color`; `None` means "not set" (the model's own colors).
    pub color: Option<Vec4>,
    pub transparency: Transparency,
    /// `set_bin(name, sort)`.
    pub bin: Option<(String, i32)>,
    pub depth_write: Option<bool>,
    pub depth_test: Option<bool>,
    /// `set_light_off()`: no light affects this subtree.
    pub light_off: bool,
    pub two_sided: Option<bool>,
    pub texture: Option<Handle<Image>>,
}

impl Default for NodeAttribs {
    fn default() -> Self {
        Self {
            color_scale: Vec4::ONE,
            color: None,
            transparency: Transparency::None,
            bin: None,
            depth_write: None,
            depth_test: None,
            light_off: false,
            two_sided: None,
            texture: None,
        }
    }
}

/// A Panda `NodePath`. The empty path ([`NodePath::empty`]) is what `find`
/// returns for no match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct NodePath(Option<Entity>);

impl NodePath {
    /// `NodePath()`: refers to nothing.
    pub const fn empty() -> Self {
        Self(None)
    }

    pub const fn from_entity(entity: Entity) -> Self {
        Self(Some(entity))
    }

    /// The entity behind the path.
    pub fn entity(&self) -> Option<Entity> {
        self.0
    }

    /// `isEmpty()`.
    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    /// A new root node (`render`, `render2d`): it carries the rotation from
    /// Panda's frame to Bevy's and has no parent.
    pub fn new_root(world: &mut World, name: &str) -> Self {
        let e = world
            .spawn((
                PandaRoot,
                Name::new(name.to_string()),
                Transform::from_rotation(super::panda_to_bevy()),
                Visibility::default(),
                PandaXform::default(),
                NodeAttribs::default(),
            ))
            .id();
        Self(Some(e))
    }

    fn e(&self) -> Entity {
        self.0.expect("operation on an empty NodePath")
    }

    // -- hierarchy ---------------------------------------------------------

    /// `attach_new_node(name)`.
    pub fn attach_new_node(&self, world: &mut World, name: &str) -> NodePath {
        let child = world
            .spawn((
                Name::new(name.to_string()),
                Transform::IDENTITY,
                Visibility::default(),
                PandaXform::default(),
                NodeAttribs::default(),
                ChildOf(self.e()),
            ))
            .id();
        Self(Some(child))
    }

    /// `reparent_to(parent)`: keeps the local transform.
    pub fn reparent_to(&self, world: &mut World, parent: NodePath) {
        world.entity_mut(self.e()).insert(ChildOf(parent.e()));
    }

    /// `wrt_reparent_to(parent)`: keeps the world transform.
    pub fn wrt_reparent_to(&self, world: &mut World, parent: NodePath) {
        let local = parent.net_mat(world).inverse() * self.net_mat(world);
        let (scale, rotation, translation) = local.to_scale_rotation_translation();
        self.reparent_to(world, parent);
        if let Some(mut t) = self.transform_mut(world) {
            *t = Transform {
                translation,
                rotation,
                scale,
            };
        }
        if let Some(mut x) = world.get_mut::<PandaXform>(self.e()) {
            x.hpr = None;
        }
    }

    /// `detach_node()`: takes the node out of the tree (it stays alive).
    pub fn detach_node(&self, world: &mut World) {
        world.entity_mut(self.e()).remove::<ChildOf>();
    }

    /// `remove_node()`: removes the node and its subtree.
    pub fn remove_node(&self, world: &mut World) {
        if let Some(e) = self.0
            && let Ok(entity) = world.get_entity_mut(e)
        {
            entity.despawn();
        }
    }

    /// `get_parent()` (empty for a root).
    pub fn get_parent(&self, world: &World) -> NodePath {
        match self.0.and_then(|e| world.get::<ChildOf>(e)) {
            Some(parent) => Self(Some(parent.parent())),
            None => Self(None),
        }
    }

    /// `get_children()` in attachment order.
    pub fn get_children(&self, world: &World) -> Vec<NodePath> {
        self.0
            .and_then(|e| world.get::<Children>(e))
            .map(|c| c.iter().map(|e| Self(Some(e))).collect())
            .unwrap_or_default()
    }

    /// `get_num_children()`.
    pub fn get_num_children(&self, world: &World) -> usize {
        self.get_children(world).len()
    }

    /// `get_name()` (empty string for an empty path).
    pub fn get_name(&self, world: &World) -> String {
        self.0
            .and_then(|e| world.get::<Name>(e))
            .map(|n| n.as_str().to_string())
            .unwrap_or_default()
    }

    /// `set_name(name)`.
    pub fn set_name(&self, world: &mut World, name: &str) {
        world
            .entity_mut(self.e())
            .insert(Name::new(name.to_string()));
    }

    /// `find(path)`: the first node that matches, in the order of Panda's
    /// `find_all_matches` (see [`find_all`]), or the empty path. `path` is a `/` separated list of names, each
    /// matched against the children of the previous node; `*` and `?` are
    /// wildcards inside a name and `**` stands for any number of levels, so
    /// `find("scene")` finds a child and `find("**/table")` a descendant.
    pub fn find(&self, world: &World, path: &str) -> NodePath {
        let Some(root) = self.0 else {
            return Self(None);
        };
        let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        match find_in(world, root, &segments) {
            Some(e) => Self(Some(e)),
            None => Self(None),
        }
    }

    // -- transforms --------------------------------------------------------

    /// The local transform as the caller sees it: a root is the identity (its
    /// stored rotation is the one to Bevy's frame).
    fn local_transform(world: &World, e: Entity) -> Transform {
        if world.get::<PandaRoot>(e).is_some() {
            return Transform::IDENTITY;
        }
        world
            .get::<Transform>(e)
            .copied()
            .unwrap_or(Transform::IDENTITY)
    }

    fn local_mat(world: &World, e: Entity) -> Mat4 {
        Self::local_transform(world, e).to_matrix()
    }

    /// Mutable access to the local transform; `None` for a root, whose
    /// transform is not the caller's to change.
    fn transform_mut<'w>(&self, world: &'w mut World) -> Option<Mut<'w, Transform>> {
        let e = self.e();
        if world.get::<PandaRoot>(e).is_some() {
            return None;
        }
        world.get_mut::<Transform>(e)
    }

    /// The transform of the node relative to the top of its tree (`get_mat(render)`).
    pub fn net_mat(&self, world: &World) -> Mat4 {
        let mut chain = Vec::new();
        let mut cur = self.0;
        while let Some(e) = cur {
            chain.push(e);
            cur = world.get::<ChildOf>(e).map(|p| p.parent());
        }
        chain
            .iter()
            .rev()
            .fold(Mat4::IDENTITY, |acc, e| acc * Self::local_mat(world, *e))
    }

    /// `get_mat(other)`: the transform of this node relative to `other`.
    pub fn get_mat_of(&self, world: &World, other: NodePath) -> Mat4 {
        other.net_mat(world).inverse() * self.net_mat(world)
    }

    /// `get_mat()`: the local transform.
    pub fn get_mat(&self, world: &World) -> Mat4 {
        Self::local_mat(world, self.e())
    }

    /// `set_mat(mat)`.
    pub fn set_mat(&self, world: &mut World, mat: Mat4) {
        let (scale, rotation, translation) = mat.to_scale_rotation_translation();
        if let Some(mut t) = self.transform_mut(world) {
            *t = Transform {
                translation,
                rotation,
                scale,
            };
        }
        self.clear_hpr(world);
    }

    fn clear_hpr(&self, world: &mut World) {
        if let Some(mut x) = world.get_mut::<PandaXform>(self.e()) {
            x.hpr = None;
        }
    }

    /// `set_pos(x, y, z)`.
    pub fn set_pos(&self, world: &mut World, pos: Vec3) {
        if let Some(mut t) = self.transform_mut(world) {
            t.translation = pos;
        }
    }

    /// `get_pos()`.
    pub fn get_pos(&self, world: &World) -> Vec3 {
        Self::local_transform(world, self.e()).translation
    }

    /// `get_pos(other)`.
    pub fn get_pos_of(&self, world: &World, other: NodePath) -> Vec3 {
        self.get_mat_of(world, other).w_axis.truncate()
    }

    pub fn set_x(&self, world: &mut World, x: f32) {
        let mut p = self.get_pos(world);
        p.x = x;
        self.set_pos(world, p);
    }

    pub fn set_y(&self, world: &mut World, y: f32) {
        let mut p = self.get_pos(world);
        p.y = y;
        self.set_pos(world, p);
    }

    pub fn set_z(&self, world: &mut World, z: f32) {
        let mut p = self.get_pos(world);
        p.z = z;
        self.set_pos(world, p);
    }

    pub fn get_x(&self, world: &World) -> f32 {
        self.get_pos(world).x
    }

    pub fn get_y(&self, world: &World) -> f32 {
        self.get_pos(world).y
    }

    pub fn get_z(&self, world: &World) -> f32 {
        self.get_pos(world).z
    }

    /// `set_hpr(h, p, r)` (degrees).
    pub fn set_hpr(&self, world: &mut World, hpr: Vec3) {
        if let Some(mut t) = self.transform_mut(world) {
            t.rotation = hpr_to_quat(hpr.x, hpr.y, hpr.z);
        }
        if let Some(mut x) = world.get_mut::<PandaXform>(self.e()) {
            x.hpr = Some(hpr);
        }
    }

    /// `get_hpr()`.
    pub fn get_hpr(&self, world: &World) -> Vec3 {
        if let Some(PandaXform { hpr: Some(hpr) }) = world.get::<PandaXform>(self.e()) {
            return *hpr;
        }
        quat_to_hpr(Self::local_transform(world, self.e()).rotation)
    }

    /// `get_hpr(other)`.
    pub fn get_hpr_of(&self, world: &World, other: NodePath) -> Vec3 {
        let m = self.get_mat_of(world, other);
        let (_, rotation, _) = m.to_scale_rotation_translation();
        mat3_to_hpr(Mat3::from_quat(rotation))
    }

    pub fn set_h(&self, world: &mut World, h: f32) {
        let mut v = self.get_hpr(world);
        v.x = h;
        self.set_hpr(world, v);
    }

    pub fn set_p(&self, world: &mut World, p: f32) {
        let mut v = self.get_hpr(world);
        v.y = p;
        self.set_hpr(world, v);
    }

    pub fn set_r(&self, world: &mut World, r: f32) {
        let mut v = self.get_hpr(world);
        v.z = r;
        self.set_hpr(world, v);
    }

    pub fn get_h(&self, world: &World) -> f32 {
        self.get_hpr(world).x
    }

    pub fn get_p(&self, world: &World) -> f32 {
        self.get_hpr(world).y
    }

    pub fn get_r(&self, world: &World) -> f32 {
        self.get_hpr(world).z
    }

    /// `set_pos_hpr(pos, hpr)`.
    pub fn set_pos_hpr(&self, world: &mut World, pos: Vec3, hpr: Vec3) {
        self.set_pos(world, pos);
        self.set_hpr(world, hpr);
    }

    /// `set_quat(quat)`.
    pub fn set_quat(&self, world: &mut World, quat: Quat) {
        if let Some(mut t) = self.transform_mut(world) {
            t.rotation = quat;
        }
        self.clear_hpr(world);
    }

    /// `get_quat()`.
    pub fn get_quat(&self, world: &World) -> Quat {
        Self::local_transform(world, self.e()).rotation
    }

    /// `set_scale(sx, sy, sz)`.
    pub fn set_scale(&self, world: &mut World, scale: Vec3) {
        if let Some(mut t) = self.transform_mut(world) {
            t.scale = scale;
        }
    }

    /// `set_scale(s)`.
    pub fn set_scale_all(&self, world: &mut World, scale: f32) {
        self.set_scale(world, Vec3::splat(scale));
    }

    /// `get_scale()`.
    pub fn get_scale(&self, world: &World) -> Vec3 {
        Self::local_transform(world, self.e()).scale
    }

    /// `get_scale(other)`.
    pub fn get_scale_of(&self, world: &World, other: NodePath) -> Vec3 {
        let (scale, _, _) = self
            .get_mat_of(world, other)
            .to_scale_rotation_translation();
        scale
    }

    /// `look_at(point)`: turns the node so that +Y points at `point`, given in
    /// the node's parent frame, keeping the up direction as close to +Z as
    /// possible (roll 0).
    pub fn look_at(&self, world: &mut World, point: Vec3) {
        let pos = self.get_pos(world);
        let forward = point - pos;
        if forward.length_squared() == 0.0 {
            return;
        }
        let forward = forward.normalize();
        let mut right = forward.cross(Vec3::Z);
        if right.length_squared() < 1e-12 {
            // Looking straight up or down: Panda keeps +Y as the "right" reference.
            right = Vec3::X;
        }
        let right = right.normalize();
        let up = right.cross(forward);
        let rotation = Quat::from_mat3(&Mat3::from_cols(right, forward, up));
        self.set_quat(world, rotation);
    }

    /// `look_at(other)`: faces the origin of another node.
    pub fn look_at_node(&self, world: &mut World, other: NodePath) {
        let parent = self.get_parent(world);
        let point = other.get_pos_of(world, parent);
        self.look_at(world, point);
    }

    /// `get_relative_point(other, point)`: a point given in `other`'s frame, in this node's frame.
    pub fn get_relative_point(&self, world: &World, other: NodePath, point: Vec3) -> Vec3 {
        self.get_mat_of(world, other)
            .inverse()
            .transform_point3(point)
    }

    /// `get_relative_vector(other, vector)`.
    pub fn get_relative_vector(&self, world: &World, other: NodePath, vector: Vec3) -> Vec3 {
        self.get_mat_of(world, other)
            .inverse()
            .transform_vector3(vector)
    }

    // -- visibility --------------------------------------------------------

    /// `hide()`: hides the node and its whole subtree (Panda's `NodePath::hide`).
    ///
    /// Bevy's visibility propagation walks into the children of a node only when the
    /// `InheritedVisibility` of that node changes, so a subtree that was reparented or
    /// built in the same frame can keep a stale `true` under a hidden node (observed
    /// with the cue: the `cue_stick` node `Hidden`, the cylinder of its model drawn).
    /// The subtree is brought up to date here, in the order Bevy computes it.
    pub fn hide(&self, world: &mut World) {
        world.entity_mut(self.e()).insert(Visibility::Hidden);
        refresh_inherited_visibility(world, self.e());
    }

    /// `show()`: the node follows its parent again; the subtree is brought up to date as
    /// in [`NodePath::hide`] (a `hide` and a `show` between two frames must not leave
    /// the subtree hidden).
    pub fn show(&self, world: &mut World) {
        world.entity_mut(self.e()).insert(Visibility::Inherited);
        refresh_inherited_visibility(world, self.e());
    }

    /// `is_hidden()`: the node or any ancestor is hidden.
    pub fn is_hidden(&self, world: &World) -> bool {
        let mut cur = self.0;
        while let Some(e) = cur {
            if matches!(world.get::<Visibility>(e), Some(Visibility::Hidden)) {
                return true;
            }
            cur = world.get::<ChildOf>(e).map(|p| p.parent());
        }
        false
    }

    // -- bounds ------------------------------------------------------------

    /// `get_tight_bounds()`: the box (min, max) around every mesh vertex of the
    /// subtree in this node's own frame, or `None` for a subtree without meshes.
    pub fn get_tight_bounds(&self, world: &World) -> Option<(Vec3, Vec3)> {
        let meshes = world.get_resource::<Assets<Mesh>>()?;
        let inverse = self.net_mat(world).inverse();
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        let mut stack = vec![self.0?];
        while let Some(e) = stack.pop() {
            if let Some(handle) = world.get::<Mesh3d>(e)
                && let Some(mesh) = meshes.get(&handle.0)
                && let Some(VertexAttributeValues::Float32x3(positions)) =
                    mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            {
                let m = inverse * NodePath(Some(e)).net_mat(world);
                for p in positions {
                    let q = m.transform_point3(Vec3::from(*p));
                    min = min.min(q);
                    max = max.max(q);
                }
            }
            if let Some(children) = world.get::<Children>(e) {
                stack.extend(children.iter());
            }
        }
        (min.x <= max.x).then_some((min, max))
    }

    // -- render attributes -------------------------------------------------

    fn attribs<'w>(&self, world: &'w mut World) -> Mut<'w, NodeAttribs> {
        let e = self.e();
        if world.get::<NodeAttribs>(e).is_none() {
            world.entity_mut(e).insert(NodeAttribs::default());
        }
        world.get_mut::<NodeAttribs>(e).expect("just inserted")
    }

    /// `set_color_scale(r, g, b, a)`.
    pub fn set_color_scale(&self, world: &mut World, scale: Vec4) {
        self.attribs(world).color_scale = scale;
    }

    /// `set_alpha_scale(a)`: only the alpha of the color scale.
    pub fn set_alpha_scale(&self, world: &mut World, alpha: f32) {
        self.attribs(world).color_scale.w = alpha;
    }

    /// `get_color_scale()`.
    pub fn get_color_scale(&self, world: &World) -> Vec4 {
        world
            .get::<NodeAttribs>(self.e())
            .map(|a| a.color_scale)
            .unwrap_or(Vec4::ONE)
    }

    /// `set_color(r, g, b, a)`.
    pub fn set_color(&self, world: &mut World, color: Vec4) {
        self.attribs(world).color = Some(color);
    }

    /// `set_transparency(TransparencyAttrib.MAlpha)` and friends.
    pub fn set_transparency(&self, world: &mut World, transparency: Transparency) {
        self.attribs(world).transparency = transparency;
    }

    /// `set_bin(name, sort)`.
    pub fn set_bin(&self, world: &mut World, name: &str, sort: i32) {
        self.attribs(world).bin = Some((name.to_string(), sort));
    }

    /// `set_depth_write(flag)`.
    pub fn set_depth_write(&self, world: &mut World, flag: bool) {
        self.attribs(world).depth_write = Some(flag);
    }

    /// `set_depth_test(flag)`.
    pub fn set_depth_test(&self, world: &mut World, flag: bool) {
        self.attribs(world).depth_test = Some(flag);
    }

    /// `set_light_off()`.
    pub fn set_light_off(&self, world: &mut World) {
        self.attribs(world).light_off = true;
    }

    /// `set_two_sided(flag)`.
    pub fn set_two_sided(&self, world: &mut World, flag: bool) {
        self.attribs(world).two_sided = Some(flag);
    }

    /// `set_texture(texture)`.
    pub fn set_texture(&self, world: &mut World, texture: Handle<Image>) {
        self.attribs(world).texture = Some(texture);
    }
}

/// `fnmatch`-style match of a node name: `*` any run, `?` any character.
fn name_matches(pattern: &str, name: &str) -> bool {
    fn go(p: &[char], n: &[char]) -> bool {
        match p.first() {
            None => n.is_empty(),
            Some('*') => (0..=n.len()).any(|k| go(&p[1..], &n[k..])),
            Some('?') => !n.is_empty() && go(&p[1..], &n[1..]),
            Some(c) => n.first() == Some(c) && go(&p[1..], &n[1..]),
        }
    }
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    go(&p, &n)
}

/// Panda's `find_all_matches` order, measured on Panda3D (the first match is
/// what `find` returns): the matching children of one node come in *reverse*
/// attachment order, and `**` visits the nodes level by level (breadth first),
/// each level in attachment order.
fn find_all(world: &World, node: Entity, segments: &[&str]) -> Vec<Entity> {
    let Some((first, rest)) = segments.split_first() else {
        return vec![node];
    };
    let children_of = |e: Entity| -> Vec<Entity> {
        world
            .get::<Children>(e)
            .map(|c| c.iter().collect())
            .unwrap_or_default()
    };
    let mut found = Vec::new();
    if *first == "**" {
        let mut queue = std::collections::VecDeque::from([node]);
        while let Some(current) = queue.pop_front() {
            found.extend(find_all(world, current, rest));
            queue.extend(children_of(current));
        }
        return found;
    }
    for child in children_of(node).into_iter().rev() {
        let name = world
            .get::<Name>(child)
            .map(|n| n.as_str().to_string())
            .unwrap_or_default();
        if name_matches(first, &name) {
            found.extend(find_all(world, child, rest));
        }
    }
    found
}

fn find_in(world: &World, node: Entity, segments: &[&str]) -> Option<Entity> {
    find_all(world, node, segments).into_iter().next()
}

/// Writes the `InheritedVisibility` of `root` and of everything below it the way
/// Bevy's `visibility_propagate_system` defines it: `Visible` is visible, `Hidden` is
/// hidden, `Inherited` follows the parent (a node without a parent is visible).
fn refresh_inherited_visibility(world: &mut World, root: Entity) {
    let parent_visible = world
        .get::<ChildOf>(root)
        .and_then(|p| world.get::<InheritedVisibility>(p.parent()))
        .is_none_or(|v| v.get());
    let mut stack = vec![(root, parent_visible)];
    while let Some((entity, parent_visible)) = stack.pop() {
        let Some(visibility) = world.get::<Visibility>(entity).copied() else {
            continue;
        };
        let visible = match visibility {
            Visibility::Visible => true,
            Visibility::Hidden => false,
            Visibility::Inherited => parent_visible,
        };
        if let Some(mut inherited) = world.get_mut::<InheritedVisibility>(entity)
            && inherited.get() != visible
        {
            *inherited = if visible {
                InheritedVisibility::VISIBLE
            } else {
                InheritedVisibility::HIDDEN
            };
        }
        if let Some(children) = world.get::<Children>(entity) {
            stack.extend(children.iter().map(|c| (c, visible)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world_with_root() -> (World, NodePath) {
        let mut world = World::new();
        let render = NodePath::new_root(&mut world, "render");
        (world, render)
    }

    #[test]
    fn heading_is_returned_as_set() {
        let (mut w, render) = world_with_root();
        let n = render.attach_new_node(&mut w, "n");
        n.set_hpr(&mut w, Vec3::new(539.94, 0.0, -90.0));
        assert_eq!(n.get_hpr(&w), Vec3::new(539.94, 0.0, -90.0));
        n.set_pos(&mut w, Vec3::new(1.0, 2.0, 3.0));
        n.set_scale_all(&mut w, 2.0);
        assert_eq!(n.get_hpr(&w), Vec3::new(539.94, 0.0, -90.0));
        let q = n.get_quat(&w);
        n.set_quat(&mut w, q);
        let h = n.get_hpr(&w);
        assert!(h.x.abs() <= 180.0, "{h:?}");
    }

    #[test]
    fn roots_are_identity_to_callers() {
        let (mut w, render) = world_with_root();
        let a = render.attach_new_node(&mut w, "a");
        a.set_pos(&mut w, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(a.get_pos_of(&w, render), Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(render.get_hpr(&w), Vec3::ZERO);
    }

    #[test]
    fn wrt_reparent_keeps_the_world_transform() {
        let (mut w, render) = world_with_root();
        let a = render.attach_new_node(&mut w, "a");
        a.set_pos(&mut w, Vec3::new(1.0, 0.0, 0.0));
        a.set_hpr(&mut w, Vec3::new(90.0, 0.0, 0.0));
        let b = render.attach_new_node(&mut w, "b");
        b.set_pos(&mut w, Vec3::new(0.0, 2.0, 0.0));
        let c = a.attach_new_node(&mut w, "c");
        c.set_pos(&mut w, Vec3::new(0.0, 1.0, 0.0));
        let before = c.get_pos_of(&w, render);
        c.wrt_reparent_to(&mut w, b);
        assert!(c.get_pos_of(&w, render).abs_diff_eq(before, 1e-6));
        assert_eq!(c.get_parent(&w), b);
    }

    #[test]
    fn find_follows_pandas_path_rules() {
        let (mut w, render) = world_with_root();
        let scene = render.attach_new_node(&mut w, "scene");
        let table = scene.attach_new_node(&mut w, "table");
        let deep = table.attach_new_node(&mut w, "deep");
        assert_eq!(render.find(&w, "scene"), scene);
        assert_eq!(render.find(&w, "scene/table"), table);
        assert!(render.find(&w, "table").is_empty());
        assert_eq!(render.find(&w, "**/table"), table);
        assert_eq!(render.find(&w, "**/deep"), deep);
        assert_eq!(render.find(&w, "scene/*"), table);
        assert!(render.find(&w, "nothing").is_empty());
    }

    #[test]
    fn hide_show_and_inheritance() {
        let (mut w, render) = world_with_root();
        let a = render.attach_new_node(&mut w, "a");
        let b = a.attach_new_node(&mut w, "b");
        assert!(!b.is_hidden(&w));
        a.hide(&mut w);
        assert!(b.is_hidden(&w));
        a.show(&mut w);
        assert!(!b.is_hidden(&w));
    }

    #[test]
    fn attributes_have_pandas_defaults() {
        let (mut w, render) = world_with_root();
        let a = render.attach_new_node(&mut w, "a");
        assert_eq!(a.get_color_scale(&w), Vec4::ONE);
        a.set_alpha_scale(&mut w, 0.25);
        assert_eq!(a.get_color_scale(&w), Vec4::new(1.0, 1.0, 1.0, 0.25));
    }

    #[test]
    fn tight_bounds_of_a_scaled_mesh() {
        let mut w = World::new();
        w.insert_resource(Assets::<Mesh>::default());
        let render = NodePath::new_root(&mut w, "render");
        let n = render.attach_new_node(&mut w, "model");
        let handle = w
            .resource_mut::<Assets<Mesh>>()
            .add(Mesh::from(Cuboid::new(2.0, 4.0, 6.0)));
        let child = n.attach_new_node(&mut w, "mesh");
        w.entity_mut(child.entity().unwrap()).insert(Mesh3d(handle));
        n.set_scale_all(&mut w, 0.5);
        let (min, max) = n.get_tight_bounds(&w).unwrap();
        assert!(
            min.abs_diff_eq(Vec3::new(-1.0, -2.0, -3.0), 1e-6),
            "{min:?}"
        );
        assert!(max.abs_diff_eq(Vec3::new(1.0, 2.0, 3.0), 1e-6), "{max:?}");
        // In the parent's frame the half scale shows.
        let (pmin, _) = render.get_tight_bounds(&w).unwrap();
        assert!(pmin.abs_diff_eq(Vec3::new(-0.5, -1.0, -1.5), 1e-6));
    }

    /// The cue: `cue_stick` hidden, the cylinder of its model kept a stale
    /// `InheritedVisibility(true)` (Bevy walks into the children only when the parent's
    /// value changes). `hide` brings the subtree up to date; `show` brings it back.
    #[test]
    fn hide_hides_the_whole_subtree_even_with_stale_inherited_visibility() {
        let (mut w, render) = world_with_root();
        let stick = render.attach_new_node(&mut w, "cue_stick");
        let model = stick.attach_new_node(&mut w, "cue_stick_model");
        let cylinder = model.attach_new_node(&mut w, "Cylinder");
        for n in [render, stick, model, cylinder] {
            *w.get_mut::<InheritedVisibility>(n.e()).unwrap() = InheritedVisibility::VISIBLE;
        }
        stick.hide(&mut w);
        for n in [stick, model, cylinder] {
            assert!(!w.get::<InheritedVisibility>(n.e()).unwrap().get());
        }
        assert!(w.get::<InheritedVisibility>(render.e()).unwrap().get());
        stick.show(&mut w);
        for n in [stick, model, cylinder] {
            assert!(w.get::<InheritedVisibility>(n.e()).unwrap().get());
        }
    }

    /// A node of the subtree that is hidden itself stays hidden after the parent is shown
    /// again, and `hide` followed by `show` in one frame does not leave anything hidden.
    #[test]
    fn show_follows_the_parent_and_keeps_hidden_children_hidden() {
        let (mut w, render) = world_with_root();
        let a = render.attach_new_node(&mut w, "a");
        let b = a.attach_new_node(&mut w, "b");
        let c = a.attach_new_node(&mut w, "c");
        for n in [render, a, b, c] {
            *w.get_mut::<InheritedVisibility>(n.e()).unwrap() = InheritedVisibility::VISIBLE;
        }
        b.hide(&mut w);
        a.hide(&mut w);
        a.show(&mut w);
        assert!(w.get::<InheritedVisibility>(a.e()).unwrap().get());
        assert!(w.get::<InheritedVisibility>(c.e()).unwrap().get());
        assert!(!w.get::<InheritedVisibility>(b.e()).unwrap().get());
    }
}
