//! No Python original (Panda3D `NodePath.copyTo`)
//!
//! `copy_to(parent, sort)`: a copy of a node and its subtree, for the 2D layer.
//! The copy has its own draw entities (the mesh and material assets are cloned),
//! so a later change of the original does not show in the copy. `OnscreenGeom`
//! and `OnscreenImage` of a `NodePath` use it.

use bevy::prelude::*;

use crate::panda::NodePath;
use crate::panda::gui2d::{ChildSort, Draw2d, DrawSet, LineColor};
use crate::panda::nodepath::{NodeAttribs, PandaXform};

/// `NodePath.copy_to(parent, sort)`.
pub fn copy_to(world: &mut World, src: NodePath, parent: NodePath, sort: i32) -> NodePath {
    let copy = copy_node(world, src);
    copy.reparent_to(world, parent);
    if sort != 0
        && let Some(e) = copy.entity()
    {
        world.entity_mut(e).insert(ChildSort(sort));
    }
    copy
}

fn copy_node(world: &mut World, src: NodePath) -> NodePath {
    let e = src.entity().expect("a node to copy");
    let name = world
        .get::<Name>(e)
        .map(|n| n.as_str().to_string())
        .unwrap_or_default();
    let transform = world.get::<Transform>(e).copied().unwrap_or_default();
    let xform = world.get::<PandaXform>(e).copied().unwrap_or_default();
    let attribs = world.get::<NodeAttribs>(e).cloned().unwrap_or_default();
    let visibility = world.get::<Visibility>(e).copied().unwrap_or_default();
    let sort = world.get::<ChildSort>(e).copied();
    let new = world
        .spawn((Name::new(name), transform, visibility, xform, attribs))
        .id();
    if let Some(s) = sort {
        world.entity_mut(new).insert(s);
    }
    // the draw entities of the node
    let draws: Vec<Entity> = world
        .get::<DrawSet>(e)
        .map(|s| s.entities.clone())
        .unwrap_or_default();
    let mut copies = Vec::new();
    for d in draws {
        let Some(draw) = world.get::<Draw2d>(d).cloned() else {
            continue;
        };
        let name = world
            .get::<Name>(d)
            .map(|n| n.as_str().to_string())
            .unwrap_or_default();
        let mesh = world
            .get::<Mesh3d>(d)
            .and_then(|m| world.resource::<Assets<Mesh>>().get(&m.0).cloned());
        let material = world
            .get::<MeshMaterial3d<StandardMaterial>>(d)
            .and_then(|m| {
                world
                    .resource::<Assets<StandardMaterial>>()
                    .get(&m.0)
                    .cloned()
            });
        let (Some(mesh), Some(material)) = (mesh, material) else {
            continue;
        };
        let mesh_handle = world.resource_mut::<Assets<Mesh>>().add(mesh);
        let material_handle = world
            .resource_mut::<Assets<StandardMaterial>>()
            .add(material);
        let line_color = world.get::<LineColor>(d).copied();
        let layers = world
            .get::<bevy::camera::visibility::RenderLayers>(d)
            .cloned();
        let copy = world
            .spawn((
                Name::new(name),
                Transform::IDENTITY,
                Visibility::Inherited,
                bevy::camera::visibility::NoFrustumCulling,
                draw,
                Mesh3d(mesh_handle),
                MeshMaterial3d(material_handle),
                ChildOf(new),
            ))
            .id();
        if let Some(l) = layers {
            world.entity_mut(copy).insert(l);
        }
        if let Some(c) = line_color {
            world.entity_mut(copy).insert(c);
        }
        copies.push(copy);
    }
    if !copies.is_empty() {
        world
            .entity_mut(new)
            .insert(DrawSet { entities: copies });
    }
    // children (other than draw entities)
    let children: Vec<Entity> = world
        .get::<Children>(e)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    for c in children {
        if world.get::<Draw2d>(c).is_some() {
            continue;
        }
        let child = copy_node(world, NodePath::from_entity(c));
        child.reparent_to(world, NodePath::from_entity(new));
    }
    NodePath::from_entity(new)
}
