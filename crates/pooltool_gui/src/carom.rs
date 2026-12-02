//! No Python original (deviation D1, `port/settings.md` D.4): the carom table
//! model for the billiard games.
//!
//! pooltool draws `BILLIARD_WIP` and `SUMTOTHREE_WIP` with its empty `null`
//! model. The port draws the procedural table of `crates/carom_tables` instead:
//! one `.glb` per style (`assets/models/table/carom_<id>/carom_<id>.glb`), in
//! pooltool's table frame (playing surface `x` in `0..w`, `y` in `0..l`, cloth at
//! `z = 0`, metres; the loader turns the glTF y-up into z-up). The core types do
//! not change: `Table.model_descr` stays `null`, and `TableRender` (G09) asks
//! this module for the model when [`uses_carom_model`] says so.
//!
//! What this module does for `TableRender`:
//!
//! * [`uses_carom_model`]: the decision (`BILLIARD` table and `graphics.table`);
//! * [`model_file`]: the file of a style, the layout `TableModelDescr.get_path`
//!   looks for;
//! * [`load_carom_table`]: `loader.loadModel` of the file plus the cloth: the
//!   model has one file per style and the `cloth` material is recolored by its
//!   `baseColorFactor` ([`cloth_factor`]), so no cloth needs its own file;
//! * [`CaromTable`]: the node tree handle with the table's outer extent
//!   ([`CaromTable::table_box`], what `TableRender.bounding_box` measures:
//!   everything but the lamp), the measured playing surface
//!   ([`CaromTable::playing_surface`]) and the lamp switch
//!   ([`CaromTable::set_lamp_visible`], [`lamp_visible`]).
//!
//! # The lamp
//!
//! The model has a node `lamp` (a lamp body, a light strip and its hangers, the
//! hangers reach 1.6 m above the lamp) at `lights_height` (1.99 m). It is part
//! of the picture from the player's views but stands in front of the camera when
//! the camera is above it: a view from above `lights_height` hides it
//! ([`lamp_visible`]). The lamp is left out of the table's extent, as the
//! generator's `carom_table_box` extras do.
//!
//! # Metallic parts under pooltool's lighting
//!
//! The metallic factors (rail trim 1.0, diamonds 0.6, corner caps 0.6, brass
//! panel 1.0, bronze 0.75) were tuned for an environment map in Unreal. Panda's
//! `simplepbr` has no environment map here (pooltool's own `simplepbr.init` runs
//! without one), so a metal reflects only the six spot lights and the ambient
//! term; see the handoff of G18 for the screens and the numbers.

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;

use bevy::asset::AssetId;
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use carom_tables::glb::cloth_base_color_factor;
use carom_tables::style::cloth_color;
use pooltool::config::{Cloth, TableStyle};
use pooltool::objects::table::specs::TableType;

use crate::panda::NodePath;
use crate::panda::loader::{LoadError, PandaGeom, load_model_relative};
use crate::table_box::TableBox;

/// The node of the cloth (bed and cushions) in every carom model.
pub const CLOTH_NODE: &str = "cloth";

/// The node of the lamp (`carom_lamp_node` of the scene extras).
pub const LAMP_NODE: &str = "lamp";

/// Tolerance of a vertex height against the bed (`z = 0`), in metres, when the
/// cushion vertices are told from the bed's.
const BED_EPSILON: f32 = 1e-4;

/// What can go wrong in [`load_carom_table`].
#[derive(Debug)]
pub enum CaromError {
    /// The model file did not load.
    Load(LoadError),
    /// The model has no node of this name (a file that is not a carom table).
    MissingNode(&'static str),
    /// The model's cloth node has no mesh with a material.
    NoClothGeometry,
    /// A cloth the generator does not know (cannot happen for [`Cloth`]).
    UnknownCloth(&'static str),
    /// A resource of the runtime is missing.
    Setup(&'static str),
}

impl fmt::Display for CaromError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CaromError::Load(e) => write!(f, "carom table model: {e}"),
            CaromError::MissingNode(name) => {
                write!(f, "carom table model has no node named {name:?}")
            }
            CaromError::NoClothGeometry => write!(f, "carom table model: the cloth has no mesh"),
            CaromError::UnknownCloth(id) => write!(f, "unknown carom cloth {id:?}"),
            CaromError::Setup(what) => write!(f, "carom table: {what}"),
        }
    }
}

impl std::error::Error for CaromError {}

impl From<LoadError> for CaromError {
    fn from(e: LoadError) -> Self {
        CaromError::Load(e)
    }
}

/// Whether `TableRender` draws the carom model: the table is a billiard table
/// (`BILLIARD_WIP`, `SUMTOTHREE_WIP`) and `graphics.table` is on. With
/// `graphics.table = false` pooltool draws no table model at all, and neither
/// does the port.
pub fn uses_carom_model(table_type: TableType, graphics_table: bool) -> bool {
    graphics_table && table_type == TableType::BILLIARD
}

/// The model of a style, relative to the asset root, with forward slashes:
/// `models/table/carom_<id>/carom_<id>.glb` (what [`load_model_relative`]
/// takes).
pub fn model_asset_path(style: TableStyle) -> String {
    let name = format!("carom_{}", style.asset_id());
    format!("models/table/{name}/{name}.glb")
}

/// The file of a style on disk (`TableModelDescr.get_path` for the model name
/// `carom_<id>`: the plain file, carom models have no `_pbr` variant).
pub fn model_file(style: TableStyle) -> PathBuf {
    pooltool::assets::root().join(model_asset_path(style))
}

/// The `baseColorFactor` of the cloth material for a cloth, linear RGBA: what
/// the generator writes into the `carom_cloth_factors` extras of every file.
pub fn cloth_factor(cloth: Cloth) -> Result<LinearRgba, CaromError> {
    let color = cloth_color(cloth.id()).ok_or(CaromError::UnknownCloth(cloth.id()))?;
    let [r, g, b, a] = cloth_base_color_factor(color);
    Ok(LinearRgba::new(r, g, b, a))
}

/// Whether the lamp is drawn for a camera at this height: not when the camera
/// is above the lamp (`camera_height > lights_height`), where it would hang in
/// front of the lens.
pub fn lamp_visible(camera_height: f64, lights_height: f64) -> bool {
    camera_height <= lights_height
}

/// Recolored copies of the model's cloth material, one per (source material,
/// cloth): the glTF material belongs to the shared model cache and must not be
/// changed.
#[derive(Resource, Debug, Default)]
pub struct CaromClothMaterials {
    materials: HashMap<(AssetId<StandardMaterial>, &'static str), Handle<StandardMaterial>>,
}

impl CaromClothMaterials {
    pub fn len(&self) -> usize {
        self.materials.len()
    }

    pub fn is_empty(&self) -> bool {
        self.materials.is_empty()
    }
}

/// A loaded carom table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaromTable {
    /// The `ModelRoot` of the `.glb` (not attached to anything yet, like
    /// every `loadModel` result).
    pub model: NodePath,
    /// The `lamp` node below it.
    pub lamp: NodePath,
    /// The `cloth` node below it.
    pub cloth_node: NodePath,
    pub style: TableStyle,
    pub cloth: Cloth,
}

/// `loader.loadModel` of the style's file, with the chosen cloth.
pub fn load_carom_table(
    world: &mut World,
    style: TableStyle,
    cloth: Cloth,
) -> Result<CaromTable, CaromError> {
    let factor = cloth_factor(cloth)?;
    let model = load_model_relative(world, &model_asset_path(style))?;
    let lamp = model.find(world, &format!("**/{LAMP_NODE}"));
    if lamp.is_empty() {
        return Err(CaromError::MissingNode(LAMP_NODE));
    }
    let cloth_node = model.find(world, &format!("**/{CLOTH_NODE}"));
    if cloth_node.is_empty() {
        return Err(CaromError::MissingNode(CLOTH_NODE));
    }
    recolor_cloth(world, cloth_node, cloth, factor)?;
    Ok(CaromTable {
        model,
        lamp,
        cloth_node,
        style,
        cloth,
    })
}

/// Every entity of the subtree (the node included) with a mesh.
fn mesh_entities(world: &World, node: NodePath) -> Vec<Entity> {
    let mut out = Vec::new();
    let mut stack: Vec<Entity> = node.entity().into_iter().collect();
    while let Some(e) = stack.pop() {
        if world.get::<Mesh3d>(e).is_some() {
            out.push(e);
        }
        if let Some(children) = world.get::<Children>(e) {
            stack.extend(children.iter());
        }
    }
    out
}

/// Points every mesh of the cloth node at a copy of its glTF material whose
/// `baseColorFactor` is the cloth's.
fn recolor_cloth(
    world: &mut World,
    cloth_node: NodePath,
    cloth: Cloth,
    factor: LinearRgba,
) -> Result<(), CaromError> {
    let entities = mesh_entities(world, cloth_node);
    let mut recolored = 0;
    let mut cache = world
        .remove_resource::<CaromClothMaterials>()
        .unwrap_or_default();
    let result = (|| {
        for entity in entities {
            let Some(source) = world.get::<PandaGeom>(entity).map(|g| g.source.clone()) else {
                continue;
            };
            let key = (source.id(), cloth.id());
            let handle = match cache.materials.get(&key) {
                Some(handle) => handle.clone(),
                None => {
                    let mut materials = world
                        .get_resource_mut::<Assets<StandardMaterial>>()
                        .ok_or(CaromError::Setup("Assets<StandardMaterial> is missing"))?;
                    let Some(original) = materials.get(&source).cloned() else {
                        return Err(CaromError::Setup("the cloth material is not loaded"));
                    };
                    let handle = materials.add(StandardMaterial {
                        base_color: Color::LinearRgba(factor),
                        ..original
                    });
                    cache.materials.insert(key, handle.clone());
                    handle
                }
            };
            world
                .entity_mut(entity)
                .insert(PandaGeom { source: handle });
            recolored += 1;
        }
        Ok(())
    })();
    world.insert_resource(cache);
    result?;
    if recolored == 0 {
        return Err(CaromError::NoClothGeometry);
    }
    Ok(())
}

impl CaromTable {
    /// `lamp.show()` or `lamp.hide()`.
    pub fn set_lamp_visible(&self, world: &mut World, visible: bool) {
        if visible {
            self.lamp.show(world);
        } else {
            self.lamp.hide(world);
        }
    }

    /// The outer extent of the table in the model's frame, everything but the
    /// lamp: `getTightBounds()` of what `TableRender.bounding_box` measures
    /// (the lamp's hangers would put the top 1.6 m above the lamp).
    pub fn bounds(&self, world: &World) -> Option<(Vec3, Vec3)> {
        let meshes = world.get_resource::<Assets<Mesh>>()?;
        let lamp = self.lamp.entity();
        let inverse = self.model.net_mat(world).inverse();
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        let mut stack = vec![self.model.entity()?];
        while let Some(e) = stack.pop() {
            if Some(e) == lamp {
                continue;
            }
            if let Some(handle) = world.get::<Mesh3d>(e)
                && let Some(mesh) = meshes.get(&handle.0)
                && let Some(VertexAttributeValues::Float32x3(positions)) =
                    mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            {
                let m = inverse * NodePath::from_entity(e).net_mat(world);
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

    /// The `TableBox` of `TableRender.bounding_box()` for this model: the
    /// extent without the lamp, `top` the height of the rail top, `floor` the
    /// table height below the cloth.
    pub fn table_box(&self, world: &World, w: f64, l: f64, height: f64) -> Option<TableBox> {
        let (low, high) = self.bounds(world)?;
        Some(TableBox::new(
            w,
            l,
            f64::from(low.x),
            f64::from(high.x),
            f64::from(low.y),
            f64::from(high.y),
            f64::from(high.z),
            -height,
        ))
    }

    /// The playing surface as the cushions enclose it, measured from the cloth
    /// mesh: `(x_min, x_max, y_min, y_max)` of the cushion faces. The cushions
    /// are the cloth vertices above the bed; on each side the face is the
    /// vertex nearest to the middle of the table (the cushions reach outwards).
    /// Independent of the generator's numbers, so it checks that the model's
    /// playing surface is the table's `w` by `l`.
    pub fn playing_surface(&self, world: &World) -> Option<(f32, f32, f32, f32)> {
        let meshes = world.get_resource::<Assets<Mesh>>()?;
        let (low, high) = self.bounds(world)?;
        let mid = (low + high) / 2.0;
        let inverse = self.model.net_mat(world).inverse();
        let (mut x0, mut x1) = (f32::NEG_INFINITY, f32::INFINITY);
        let (mut y0, mut y1) = (f32::NEG_INFINITY, f32::INFINITY);
        for e in mesh_entities(world, self.cloth_node) {
            let Some(handle) = world.get::<Mesh3d>(e) else {
                continue;
            };
            let Some(mesh) = meshes.get(&handle.0) else {
                continue;
            };
            let Some(VertexAttributeValues::Float32x3(positions)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                continue;
            };
            let m = inverse * NodePath::from_entity(e).net_mat(world);
            for p in positions {
                let q = m.transform_point3(Vec3::from(*p));
                if q.z <= BED_EPSILON {
                    continue;
                }
                if q.x < mid.x {
                    x0 = x0.max(q.x);
                } else {
                    x1 = x1.min(q.x);
                }
                if q.y < mid.y {
                    y0 = y0.max(q.y);
                } else {
                    y1 = y1.min(q.y);
                }
            }
        }
        (x0.is_finite() && x1.is_finite() && y0.is_finite() && y1.is_finite())
            .then_some((x0, x1, y0, y1))
    }
}
