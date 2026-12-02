//! Replacement for `panda3d-gltf`: loading `.glb` models into the scene and
//! turning their materials into simplepbr materials.
//!
//! Bevy's glTF loader produces `StandardMaterial`s. When a model's scene is
//! ready, every one of them is replaced by a [`SimplePbrMaterial`] that carries
//! the same factors and textures (what panda3d-gltf hands simplepbr) and the
//! light rig of the subtree the model hangs under.

use std::collections::{HashMap, HashSet};

use bevy::image::{ImageFilterMode, ImageSampler};
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use crate::assets::scene_path;
use crate::environment::{EnvironmentLights, LightSet};
use crate::mipmaps::generate_mipmaps;
use crate::panda::gltf_to_panda;
use crate::simplepbr::SimplePbrMaterial;

/// A glTF model that is part of the scene.
#[derive(Component, Debug, Clone)]
pub struct PandaModel {
    pub light_set: LightSet,
    /// `setColorScale` / `setAlphaScale` of the model's node.
    pub color_scale: LinearRgba,
    /// `tex.set_minfilter(SamplerState.FT_linear)`: plain bilinear minification,
    /// no mipmaps (what `BallRender.init_sphere` does for ball textures).
    pub linear_min_filter: bool,
}

/// Present on a model until its scene has been spawned and its materials replaced.
#[derive(Component, Debug)]
pub struct ModelLoading;

#[derive(Resource, Default)]
struct MaterialCache {
    prepared_images: HashSet<AssetId<Image>>,
    map: HashMap<(AssetId<StandardMaterial>, LightSet, [u32; 4]), Handle<SimplePbrMaterial>>,
}

pub struct GltfScenePlugin;

impl Plugin for GltfScenePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MaterialCache>()
            .add_observer(replace_materials);
    }
}

/// What `loader.loadModel(path)` and the node calls after it say about a model.
#[derive(Debug, Clone)]
pub struct ModelSpec<'a> {
    pub name: &'a str,
    /// Path below the model folder, e.g. `room/room.glb`.
    pub path: &'a str,
    /// The node's transform in Panda3D's frame; the y-up to z-up rotation of
    /// the glTF importer is added by [`spawn_model`].
    pub transform: Transform,
    pub light_set: LightSet,
    pub color_scale: LinearRgba,
    pub linear_min_filter: bool,
}

/// `loader.loadModel(path)` plus `reparentTo`: spawns a model below `parent`.
pub fn spawn_model(
    commands: &mut Commands,
    asset_server: &AssetServer,
    parent: Entity,
    spec: ModelSpec,
) -> Entity {
    let transform = Transform {
        rotation: spec.transform.rotation * gltf_to_panda(),
        ..spec.transform
    };
    let entity = commands
        .spawn((
            Name::new(spec.name.to_owned()),
            PandaModel {
                light_set: spec.light_set,
                color_scale: spec.color_scale,
                linear_min_filter: spec.linear_min_filter,
            },
            ModelLoading,
            WorldAssetRoot(asset_server.load(scene_path(spec.path))),
            transform,
        ))
        .id();
    commands.entity(parent).add_child(entity);
    entity
}

#[allow(clippy::too_many_arguments)]
fn replace_materials(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    models: Query<&PandaModel>,
    children: Query<&Children>,
    standard: Query<&MeshMaterial3d<StandardMaterial>>,
    standard_assets: Res<Assets<StandardMaterial>>,
    lights: Res<EnvironmentLights>,
    mut cache: ResMut<MaterialCache>,
    mut assets: ResMut<Assets<SimplePbrMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let root = ready.entity;
    let Ok(model) = models.get(root) else {
        return;
    };
    let rig = lights.rig(model.light_set);
    for entity in children.iter_descendants(root) {
        let Ok(handle) = standard.get(entity) else {
            continue;
        };
        let Some(source) = standard_assets.get(handle.id()) else {
            continue;
        };
        for texture in [
            &source.base_color_texture,
            &source.metallic_roughness_texture,
            &source.emissive_texture,
        ]
        .into_iter()
        .flatten()
        {
            if !cache.prepared_images.insert(texture.id()) {
                continue;
            }
            let Some(mut image) = images.get_mut(texture.id()) else {
                continue;
            };
            if model.linear_min_filter {
                if let ImageSampler::Descriptor(descriptor) = &mut image.sampler {
                    descriptor.min_filter = ImageFilterMode::Linear;
                    descriptor.mipmap_filter = ImageFilterMode::Nearest;
                }
            } else {
                generate_mipmaps(&mut image);
            }
        }
        let key = (
            handle.id(),
            model.light_set,
            model.color_scale.to_f32_array().map(f32::to_bits),
        );
        let replacement = cache
            .map
            .entry(key)
            .or_insert_with(|| {
                assets.add(SimplePbrMaterial {
                    base_color: source.base_color.to_linear(),
                    emission: source.emissive,
                    roughness: source.perceptual_roughness,
                    metallic: source.metallic,
                    color_scale: model.color_scale,
                    alpha_mode: source.alpha_mode,
                    double_sided: source.double_sided,
                    rig: rig.clone(),
                    base_color_texture: source.base_color_texture.clone(),
                    metal_roughness_texture: source.metallic_roughness_texture.clone(),
                    emission_texture: source.emissive_texture.clone(),
                })
            })
            .clone();
        commands
            .entity(entity)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert(MeshMaterial3d(replacement));
    }
    commands.entity(root).remove::<ModelLoading>();
}
