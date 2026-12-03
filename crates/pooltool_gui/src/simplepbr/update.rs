//! The per-frame part of simplepbr (`"simplepbr update"`, sort 49 in Panda's
//! frame) and of Panda's state composition: which material every mesh is drawn
//! with.
//!
//! In Panda3D a mesh is drawn with the render state that composes the attributes
//! of all nodes from `render` down to it: the glTF material (a `Material`, textures,
//! culling, transparency), the `ColorScaleAttrib`, the `LightAttrib`, the
//! `TransparencyAttrib`, depth write and test, two-sided. simplepbr's shader reads
//! the result. Here every mesh of a loaded model ([`PandaGeom`]) gets one
//! [`SimplePbrMaterial`] built from its glTF material and the composed
//! attributes ([`NodeState`]); meshes with the same state share it.
//! [`update_materials`] runs after the Panda frame (the tasks have changed the
//! attributes by then) and before Bevy extracts the scene.
//!
//! Composition rules, as in Panda: color scales multiply, lights compose
//! ([`compose_lights`]), the other attributes take the value of the nearest node
//! that sets one. `set_two_sided(True)` removes culling; a node cannot restore
//! culling for a doubled-sided glTF material (the geom's own state wins in
//! Panda). A node that has no [`PandaRoot`] above it is not part of the scene
//! graph and is not drawn.

use std::collections::HashMap;

use bevy::asset::AssetId;
use bevy::prelude::*;

use super::lights::LightRig;
use super::material::SimplePbrMaterial;
use super::shadows::{ShadowMaps, ShadowSettings};
use crate::panda::light::{LightAttrib, compose_lights, light_rig};
use crate::panda::loader::{PandaGeom, TexturePreparation, prepare_textures};
use crate::panda::nodepath::{NodeAttribs, Transparency};
use crate::panda::{NodePath, PandaRoot};

/// Settings of the pipeline (`simplepbr.init(...)` and `render.set_shader_off()`).
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct SimplePbrSettings {
    /// `graphics.shader = false`: `render.set_shader_off()`.
    pub shader_off: bool,
    /// `graphics.max_lights`: `MAX_LIGHTS` of the shader.
    pub max_lights: usize,
}

impl Default for SimplePbrSettings {
    fn default() -> Self {
        Self {
            shader_off: false,
            max_lights: super::MAX_LIGHTS,
        }
    }
}

/// The render attributes of a node after composition with everything above it.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeState {
    /// Product of the color scales, times the flat color `set_color` gave.
    pub color_scale: Vec4,
    pub transparent: bool,
    pub depth_write: bool,
    pub depth_test: bool,
    pub two_sided: bool,
    /// The light nodes that are on.
    pub lights: Vec<Entity>,
}

impl Default for NodeState {
    fn default() -> Self {
        Self {
            color_scale: Vec4::ONE,
            transparent: false,
            depth_write: true,
            depth_test: true,
            two_sided: false,
            lights: Vec::new(),
        }
    }
}

impl NodeState {
    /// Composes the attributes of one node onto the state above it.
    fn compose(&mut self, attribs: Option<&NodeAttribs>, lights: Option<&LightAttrib>) {
        let light_off = attribs.is_some_and(|a| a.light_off);
        compose_lights(&mut self.lights, light_off, lights);
        let Some(a) = attribs else {
            return;
        };
        self.color_scale *= a.color_scale;
        if let Some(color) = a.color {
            self.color_scale *= color;
        }
        if a.transparency == Transparency::Alpha {
            self.transparent = true;
        }
        if let Some(flag) = a.depth_write {
            self.depth_write = flag;
        }
        if let Some(flag) = a.depth_test {
            self.depth_test = flag;
        }
        if a.two_sided == Some(true) {
            self.two_sided = true;
        }
    }
}

/// The composed state of a node, or `None` when it is not below a root of the
/// scene graph (`render`).
pub fn node_state(world: &World, node: NodePath) -> Option<NodeState> {
    let mut memo = HashMap::new();
    state_of(world, &mut memo, node.entity()?)
}

fn state_of(
    world: &World,
    memo: &mut HashMap<Entity, Option<NodeState>>,
    entity: Entity,
) -> Option<NodeState> {
    if let Some(state) = memo.get(&entity) {
        return state.clone();
    }
    let mut state = match world.get::<ChildOf>(entity) {
        Some(parent) => state_of(world, memo, parent.parent()),
        None => world.get::<PandaRoot>(entity).map(|_| NodeState::default()),
    };
    if let Some(state) = state.as_mut() {
        state.compose(
            world.get::<NodeAttribs>(entity),
            world.get::<LightAttrib>(entity),
        );
    }
    memo.insert(entity, state.clone());
    state
}

/// What a [`SimplePbrMaterial`] is made of; meshes with equal keys share one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct MaterialKey {
    source: AssetId<StandardMaterial>,
    rig: usize,
    color_scale: [u32; 4],
    transparent: bool,
    depth_write: bool,
    depth_test: bool,
    two_sided: bool,
    shader_off: bool,
    /// `enable_shadows`: the material binds the shadow maps.
    shadows: bool,
}

/// The key a mesh was last given a material for.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct AppliedMaterial(MaterialKey);

/// Frames an unused material stays in the cache.
const KEEP_FRAMES: u64 = 600;

/// The shared materials and the light rigs they refer to.
#[derive(Resource, Default)]
pub struct MaterialCache {
    rigs: Vec<LightRig>,
    materials: HashMap<MaterialKey, (Handle<SimplePbrMaterial>, u64)>,
    frame: u64,
}

impl MaterialCache {
    /// Number of different materials in use or recently used.
    pub fn len(&self) -> usize {
        self.materials.len()
    }

    pub fn is_empty(&self) -> bool {
        self.materials.is_empty()
    }

    fn intern(&mut self, rig: LightRig) -> usize {
        if let Some(i) = self.rigs.iter().position(|r| *r == rig) {
            return i;
        }
        self.rigs.push(rig);
        self.rigs.len() - 1
    }
}

/// Chooses the material of every mesh of every loaded model (see the module
/// docs). Registered in `PostUpdate` by [`super::SimplePbrPlugin`]; tests that
/// work without the plugin call it directly.
pub fn update_materials(world: &mut World) {
    let geoms: Vec<(Entity, Handle<StandardMaterial>)> = world
        .query::<(Entity, &PandaGeom)>()
        .iter(world)
        .map(|(e, g)| (e, g.source.clone()))
        .collect();
    if geoms.is_empty() {
        return;
    }
    let settings = world
        .get_resource::<SimplePbrSettings>()
        .cloned()
        .unwrap_or_default();
    let shadows = world
        .get_resource::<ShadowSettings>()
        .is_some_and(|s| s.enable_shadows);
    let mut cache = world.remove_resource::<MaterialCache>().unwrap_or_default();
    cache.frame += 1;

    // Phase 1 (read only): the key of every mesh.
    let mut memo: HashMap<Entity, Option<NodeState>> = HashMap::new();
    let mut rig_ids: HashMap<Vec<Entity>, usize> = HashMap::new();
    let mut changes: Vec<(Entity, Handle<StandardMaterial>, MaterialKey)> = Vec::new();
    for (entity, source) in &geoms {
        let Some(state) = state_of(world, &mut memo, *entity) else {
            continue;
        };
        let rig = match rig_ids.get(&state.lights) {
            Some(rig) => *rig,
            None => {
                let mut rig = light_rig(
                    world,
                    &crate::panda::light::EffectiveLights {
                        on: state.lights.clone(),
                    },
                );
                rig.lights.truncate(settings.max_lights);
                let id = cache.intern(rig);
                rig_ids.insert(state.lights.clone(), id);
                id
            }
        };
        let key = MaterialKey {
            source: source.id(),
            rig,
            color_scale: state.color_scale.to_array().map(f32::to_bits),
            transparent: state.transparent,
            depth_write: state.depth_write,
            depth_test: state.depth_test,
            two_sided: state.two_sided,
            shader_off: settings.shader_off,
            shadows,
        };
        let applied = world.get::<AppliedMaterial>(*entity);
        if applied.is_some_and(|a| a.0 == key) {
            if let Some((_, used)) = cache.materials.get_mut(&key) {
                *used = cache.frame;
            }
            continue;
        }
        changes.push((*entity, source.clone(), key));
    }

    // Phase 2: the textures and the materials of the meshes that changed.
    for (entity, source, key) in changes {
        let handle = match cache.materials.get_mut(&key) {
            Some((handle, used)) => {
                *used = cache.frame;
                handle.clone()
            }
            None => {
                let Some(material) = build_material(world, &cache, &source, &key) else {
                    // The glTF material is not loaded yet; try again next frame.
                    continue;
                };
                let handle = world
                    .resource_mut::<Assets<SimplePbrMaterial>>()
                    .add(material);
                cache
                    .materials
                    .insert(key.clone(), (handle.clone(), cache.frame));
                handle
            }
        };
        world
            .entity_mut(entity)
            .insert((MeshMaterial3d(handle), AppliedMaterial(key)));
    }

    if cache.frame.is_multiple_of(KEEP_FRAMES) {
        let frame = cache.frame;
        cache
            .materials
            .retain(|_, (_, used)| frame - *used < KEEP_FRAMES);
    }
    world.insert_resource(cache);
}

fn build_material(
    world: &mut World,
    cache: &MaterialCache,
    source: &Handle<StandardMaterial>,
    key: &MaterialKey,
) -> Option<SimplePbrMaterial> {
    let source = world
        .get_resource::<Assets<StandardMaterial>>()?
        .get(source)?
        .clone();
    if let Some(mut preparation) = world.remove_resource::<TexturePreparation>() {
        if let Some(mut images) = world.get_resource_mut::<Assets<Image>>() {
            prepare_textures(&mut preparation, &mut images, &source);
        }
        world.insert_resource(preparation);
    }
    let alpha_mode = if key.transparent && matches!(source.alpha_mode, AlphaMode::Opaque) {
        AlphaMode::Blend
    } else {
        source.alpha_mode
    };
    let [r, g, b, a] = key.color_scale.map(f32::from_bits);
    let (shadow_bias, maps) = if key.shadows {
        let bias = world
            .get_resource::<ShadowSettings>()
            .map_or(0.005, |s| s.shadow_bias);
        let maps = world.get_resource::<ShadowMaps>();
        (bias, std::array::from_fn(|i| maps.and_then(|m| m.image(i))))
    } else {
        (0.0, std::array::from_fn(|_| None))
    };
    let [
        shadow_map_0,
        shadow_map_1,
        shadow_map_2,
        shadow_map_3,
        shadow_map_4,
        shadow_map_5,
    ] = maps;
    Some(SimplePbrMaterial {
        base_color: source.base_color.to_linear(),
        emission: source.emissive,
        roughness: source.perceptual_roughness,
        metallic: source.metallic,
        color_scale: LinearRgba::new(r, g, b, a),
        alpha_mode,
        cull_mode: if key.two_sided {
            None
        } else {
            source.cull_mode
        },
        rig: cache.rigs[key.rig].clone(),
        shader_off: key.shader_off,
        depth_write: key.depth_write,
        depth_test: key.depth_test,
        base_color_texture: source.base_color_texture.clone(),
        metal_roughness_texture: source.metallic_roughness_texture.clone(),
        emission_texture: source.emissive_texture.clone(),
        shadows: key.shadows,
        shadow_bias,
        shadow_map_0,
        shadow_map_1,
        shadow_map_2,
        shadow_map_3,
        shadow_map_4,
        shadow_map_5,
    })
}
