//! Port of pooltool/objects/datatypes.py (`Render`)
//!
//! `Render` is the base class of the renderers of the pool objects (cue, table,
//! balls): it keeps every Panda3D node of an object in the dict `nodes` and hides,
//! shows and removes them as a group. `NullObject`, the other class of the Python
//! module, is in the core crate (C07).
//!
//! | Python | Rust |
//! |---|---|
//! | `Render.nodes` (a `dict`, insertion order) | [`RenderBase::nodes`] (an [`IndexMap`]) |
//! | `Render.rendered` | [`RenderBase::rendered`] |
//! | `remove_node`, `remove_nodes`, `hide_node(s)`, `show_node(s)`, `get_node` | the same names on [`RenderBase`], provided by [`Render`] |
//! | the abstract methods `get_render_state` and `render` | [`Render::get_render_state`]; `render` has other arguments in every class (settings, a task context) and is an inherent method of each |
//!
//! A subclass holds a [`RenderBase`] and implements [`Render::base`] and
//! [`Render::base_mut`]; the group operations then come with the trait. A subclass
//! that overrides `remove_nodes` (as `BallRender` does, to stop its task first)
//! calls [`RenderBase::remove_nodes`] at the end, as the Python code calls
//! `super().remove_nodes()`.
//!
//! This module also holds the helpers the renderers share and that Panda3D knows
//! but the `panda` module does not (yet) offer:
//!
//! * [`quantize_color_scale`]: Panda3D stores a color scale quantized to steps of
//!   1/1024 (`ColorScaleAttrib`), so `setAlphaScale(x)` followed by `getColorScale()`
//!   does not return `x`. Measured on Panda3D 1.11 (`fixtures/g09/panda_quirks.json`):
//!   `floor(x * 1024 + 0.5) / 1024`. `NodePath::set_alpha_scale` stores the value
//!   unchanged, so the renderers call this helper at every place the Python code
//!   calls `setAlphaScale`.
//! * [`CollisionSolids`]: what a `CollisionNode` of an object holds. The collision
//!   solids of Panda3D are package G10's (`panda::collide`); until they exist the
//!   renderers record the solids they add as plain values, so that the node tree is
//!   the one Python builds and G10 can turn the values into its solids.

use bevy::prelude::*;
use pooltool::compat::IndexMap;
use pooltool::error::Error;

use crate::carom::CaromError;
use crate::panda::NodePath;
use crate::panda::loader::LoadError;

/// What can go wrong in a renderer: an exception of the core crate (a missing
/// ball model, a table without the cushion `"3"`), a model that does not load, or
/// a call the Python class does not implement.
#[derive(Debug)]
pub enum RenderError {
    /// An exception of the Python original (`KeyError`, `NotImplementedError`, ...).
    Core(Error),
    /// `loader.loadModel` failed.
    Load(LoadError),
    /// The carom table model (deviation D1) failed.
    Carom(CaromError),
    /// A resource of the runtime is missing (`Global`, the asset plugins).
    Setup(String),
}

impl RenderError {
    /// The Python class name of the exception this stands for.
    pub fn python_name(&self) -> &'static str {
        match self {
            RenderError::Core(e) => e.python_name(),
            RenderError::Load(_) | RenderError::Carom(_) | RenderError::Setup(_) => "RuntimeError",
        }
    }
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::Core(e) => write!(f, "{e}"),
            RenderError::Load(e) => write!(f, "{e}"),
            RenderError::Carom(e) => write!(f, "{e}"),
            RenderError::Setup(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for RenderError {}

impl From<Error> for RenderError {
    fn from(e: Error) -> Self {
        RenderError::Core(e)
    }
}

impl From<LoadError> for RenderError {
    fn from(e: LoadError) -> Self {
        RenderError::Load(e)
    }
}

impl From<CaromError> for RenderError {
    fn from(e: CaromError) -> Self {
        RenderError::Carom(e)
    }
}

/// `Render.nodes` and `Render.rendered`.
#[derive(Debug, Clone, Default)]
pub struct RenderBase {
    /// All nodes of the object by name, in the order they were added (a Python
    /// `dict`).
    pub nodes: IndexMap<String, NodePath>,
    /// `Render.rendered`: set by `render()`, cleared by `remove_nodes()`.
    pub rendered: bool,
}

impl RenderBase {
    /// `Render.__init__`: no nodes, not rendered.
    pub fn new() -> Self {
        Self::default()
    }

    /// `remove_node(name)`: removes the node and forgets it. A name that is not
    /// there is a `KeyError`.
    pub fn remove_node(&mut self, world: &mut World, name: &str) -> Result<(), Error> {
        let node = self
            .nodes
            .shift_remove(name)
            .ok_or_else(|| Error::Key(format!("'{name}'")))?;
        node.remove_node(world);
        Ok(())
    }

    /// `remove_nodes()`: removes every node (a node below another one is gone
    /// with it; removing it again does nothing) and clears the dict.
    pub fn remove_nodes(&mut self, world: &mut World) {
        for node in self.nodes.values() {
            node.remove_node(world);
        }
        self.nodes = IndexMap::new();
        self.rendered = false;
    }

    /// `hide_node(name)`.
    pub fn hide_node(&self, world: &mut World, name: &str) -> Result<(), Error> {
        self.get_node(name)?.hide(world);
        Ok(())
    }

    /// `hide_nodes(ignore)`: hides every node whose name is not in `ignore`.
    pub fn hide_nodes(&self, world: &mut World, ignore: &[&str]) {
        for (name, node) in &self.nodes {
            if ignore.contains(&name.as_str()) {
                continue;
            }
            node.hide(world);
        }
    }

    /// `show_node(name)`.
    pub fn show_node(&self, world: &mut World, name: &str) -> Result<(), Error> {
        self.get_node(name)?.show(world);
        Ok(())
    }

    /// `show_nodes(ignore)`: shows every node whose name is not in `ignore`.
    pub fn show_nodes(&self, world: &mut World, ignore: &[&str]) {
        for (name, node) in &self.nodes {
            if ignore.contains(&name.as_str()) {
                continue;
            }
            node.show(world);
        }
    }

    /// `get_node(name)`: a name that is not there is a `KeyError`.
    pub fn get_node(&self, name: &str) -> Result<NodePath, Error> {
        self.nodes
            .get(name)
            .copied()
            .ok_or_else(|| Error::Key(format!("'{name}'")))
    }
}

/// The class `Render` as a trait: the group operations come from [`RenderBase`].
pub trait Render {
    fn base(&self) -> &RenderBase;
    fn base_mut(&mut self) -> &mut RenderBase;

    /// The abstract `get_render_state`: a ball returns its position, a table
    /// raises `NotImplementedError`. (`CueRender`, G10, has a position and a
    /// direction and does not use this method.)
    fn get_render_state(&self, world: &World) -> Result<(f32, f32, f32), RenderError>;

    /// `rendered`.
    fn rendered(&self) -> bool {
        self.base().rendered
    }

    /// `nodes`.
    fn nodes(&self) -> &IndexMap<String, NodePath> {
        &self.base().nodes
    }

    /// `remove_node(name)`.
    fn remove_node(&mut self, world: &mut World, name: &str) -> Result<(), Error> {
        self.base_mut().remove_node(world, name)
    }

    /// `hide_node(name)`.
    fn hide_node(&self, world: &mut World, name: &str) -> Result<(), Error> {
        self.base().hide_node(world, name)
    }

    /// `hide_nodes(ignore)`.
    fn hide_nodes(&self, world: &mut World, ignore: &[&str]) {
        self.base().hide_nodes(world, ignore)
    }

    /// `show_node(name)`.
    fn show_node(&self, world: &mut World, name: &str) -> Result<(), Error> {
        self.base().show_node(world, name)
    }

    /// `show_nodes(ignore)`.
    fn show_nodes(&self, world: &mut World, ignore: &[&str]) {
        self.base().show_nodes(world, ignore)
    }

    /// `get_node(name)`.
    fn get_node(&self, name: &str) -> Result<NodePath, Error> {
        self.base().get_node(name)
    }
}

/// How Panda3D stores a color scale: in steps of 1/1024. `ColorScaleAttrib`
/// quantizes the scale it is made with, so a node set to 0.9048374 reads back as
/// 0.9052734 (927/1024). Rounds half up, like `floor(x * 1024 + 0.5) / 1024`.
pub fn quantize_color_scale(x: f64) -> f32 {
    ((x as f32) * 1024.0 + 0.5).floor() / 1024.0
}

/// One solid of a `CollisionNode`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CollisionSolid {
    /// `CollisionPlane(Plane(normal, point))`: the plane through `point` with the
    /// given normal (the side the normal points to is the inside).
    Plane { normal: Vec3, point: Vec3 },
    /// `CollisionCapsule(a, b, radius)`: the segment from `a` to `b` inflated by
    /// `radius`.
    Capsule { a: Vec3, b: Vec3, radius: f32 },
}

/// The solids of a `CollisionNode` (a node that is hidden by default, as Panda3D
/// draws no collision geometry unless it is told to).
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct CollisionSolids(pub Vec<CollisionSolid>);

/// `parent.attachNewNode(CollisionNode(name))` with the solids added. The node is
/// hidden, as Panda3D hides a `CollisionNode` until `show()` is called on it.
pub fn attach_collision_node(
    world: &mut World,
    parent: NodePath,
    name: &str,
    solids: Vec<CollisionSolid>,
) -> NodePath {
    let node = parent.attach_new_node(world, name);
    node.hide(world);
    if let Some(e) = node.entity() {
        world.entity_mut(e).insert(CollisionSolids(solids));
    }
    node
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantizing_follows_panda() {
        // Measured on Panda3D 1.11: `setAlphaScale(x)`, then `getColorScale()[3]`.
        assert_eq!(quantize_color_scale(1.0), 1.0);
        assert_eq!(quantize_color_scale(0.951229424500714), 0.951171875);
        assert_eq!(quantize_color_scale(0.9048374180359595), 0.9052734375);
        assert_eq!(quantize_color_scale(0.0004), 0.0);
        assert_eq!(quantize_color_scale(1.5), 1.5);
    }

    #[test]
    fn group_operations_follow_the_dict() {
        let mut world = World::new();
        let root = NodePath::new_root(&mut world, "render");
        let mut base = RenderBase::new();
        for name in ["a", "b", "c"] {
            let node = root.attach_new_node(&mut world, name);
            base.nodes.insert(name.to_string(), node);
        }
        base.hide_nodes(&mut world, &["b"]);
        assert!(base.get_node("a").unwrap().is_hidden(&world));
        assert!(!base.get_node("b").unwrap().is_hidden(&world));
        base.show_nodes(&mut world, &[]);
        assert!(!base.get_node("a").unwrap().is_hidden(&world));
        base.remove_node(&mut world, "a").unwrap();
        assert_eq!(base.get_node("a").unwrap_err().python_name(), "KeyError");
        assert_eq!(root.get_num_children(&world), 2);
        base.rendered = true;
        base.remove_nodes(&mut world);
        assert!(base.nodes.is_empty() && !base.rendered);
        assert_eq!(root.get_num_children(&world), 0);
    }
}
