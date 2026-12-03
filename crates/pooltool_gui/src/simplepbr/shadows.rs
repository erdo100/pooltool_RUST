//! The shadow maps of simplepbr (`enable_shadows`, `shadow_bias`, `shadow.vert`,
//! `shadow.frag`, `shadow_caster_contrib` of `simplepbr.frag`).
//!
//! In Panda3D every light with `setShadowCaster(True, w, h)` owns a depth
//! buffer (`w x h`, here 512 x 512) that is rendered from the light's lens, with
//! the whole scene below `render`, each frame. simplepbr's `"simplepbr update"`
//! task gives the caster camera its own state (the `shadow.vert/frag` shader, no
//! color writes, no culling override) and switches point lights' casting off
//! (they are not supported); `simplepbr.frag` then compares the reference depth
//! of a fragment, minus `global_shadow_bias`, with the map through a
//! `sampler2DShadow` (the hardware's 2 x 2 percentage-closer filter).
//!
//! Here every caster spotlight gets a [`ShadowCamera`]: a Bevy camera, a child of
//! the light node, with the light's lens, rendering into an `Rgba16Float` image.
//! The material shader (`pbr.wesl`) is specialised for these cameras (they ask
//! for `ShadowFilteringMethod::Hardware2x2`, which only the specialisation reads;
//! the scene camera has the default, Gaussian) and
//! writes the distance in front of the light, split over two half floats
//! (`r + g`); the main pass reads it back with `textureLoad`, turns it into the
//! depth Panda's lens would have written and filters it itself. The map is
//! cleared to the far distance (depth 1), as Panda's is. Fragments beyond the
//! far plane are kept (Panda clips them); they never change a comparison, because
//! the reference depth is clamped to 1.
//!
//! The setting is read once, as in Python (`simplepbr.init(enable_shadows=...)`
//! in `Interface.__init__`): changing `graphics.shadows` while the program runs
//! changes nothing until the next start. [`ShadowSettings`] is the Rust side of
//! that call; [`crate::animate::init_simplepbr`] fills it.
//!
//! # Bias and range
//!
//! `shadow_bias = 0.005` is subtracted from the reference *depth*, which is not
//! linear: for the lenses of `environment.py` (near 0.01, far 1 or 2) it is
//! several metres long at the distance of the floor, and the far plane of the
//! under-bar spotlights (1 m) stops short of the floor. In the screens of the
//! oracle no occluder is in range, which is why `3D-10`/`3D-11` show no shadow;
//! `examples/p04_shadow_demo.rs` uses a lens with near 1 and shows the maps at work.
//!
//! # What the oracle does with `graphics.shadows = true`
//!
//! The images of the oracle (`3D-10` to `3D-15`: the stored cameras, shadows on)
//! differ from those with shadows off (`3D-1` to `3D-6`) in ways the maps do not
//! explain, measured with `oracle/gen_screenshots.py` and probe scenes (the
//! shader's factor forced to 1 slot by slot, a minimal Panda scene):
//!
//! * In five of six cameras the four point lights stop lighting the table, balls
//!   and cue (cloth 2.4 to 4 levels darker); the room is unchanged. In the overhead
//!   camera (`3D-11`) it is the other way round: the table is unchanged and the
//!   room and floor lose the point lights (edges 25 % darker).
//! * The pools of the spotlights on the floor under the bar are black although
//!   their maps are empty.
//! * A minimal Panda scene gives the same black for a point light that is set on
//!   an ancestor of the model (`scene.setLight`) and full light when it is set on
//!   the model itself; spotlights and the directional light are lit.
//!
//! Panda does not bind a map to the `sampler2DShadow` of a light that has none, and
//! the sampler keeps what the previous draw left, so the result depends on the
//! draw order, which depends on what the camera sees. The rule applied here
//! ([`crate::panda::light::light_rig`]) is the one of the common case: point lights
//! of a mesh whose lights hold no caster give 0, the rest is lit. It matches `3D-10`
//! (mean difference 0.67 instead of 3.2 without it) and the other cameras but not
//! `3D-11` (4.1 instead of 2.6), and it does not reproduce the black pools. Those
//! residuals are in the look-parity report.

use bevy::camera::{ClearColorConfig, RenderTarget};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::image::Image;
use bevy::light::ShadowFilteringMethod;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;

use crate::panda::gltf_to_panda;
use crate::panda::light::{LightKind, PandaLight};

/// The number of shadow maps the material can bind: the six spotlights of
/// `environment.py`. Panda binds one per caster as well (and runs out of texture
/// units soon after); casters beyond this are not rendered.
pub const MAX_SHADOW_MAPS: usize = 6;

/// `Camera::order` of the shadow cameras: they render before the scene camera.
pub const SHADOW_CAMERA_ORDER: isize = -1000;

/// `simplepbr.init(enable_shadows=..., shadow_bias=...)`.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct ShadowSettings {
    /// `graphics.shadows`.
    pub enable_shadows: bool,
    /// `shadow_bias`: 0.005, subtracted from the reference depth.
    pub shadow_bias: f32,
}

impl Default for ShadowSettings {
    fn default() -> Self {
        Self {
            enable_shadows: false,
            shadow_bias: 0.005,
        }
    }
}

/// The camera that renders one light's shadow map.
#[derive(Component, Debug, Clone)]
pub struct ShadowCamera {
    /// The light node the camera belongs to.
    pub light: Entity,
}

/// On a caster light node: where its shadow map is.
#[derive(Component, Debug, Clone)]
pub struct ShadowMap {
    pub slot: usize,
    pub image: Handle<Image>,
    pub camera: Entity,
}

/// The shadow maps in slot order: what the materials bind.
#[derive(Resource, Debug, Clone, Default)]
pub struct ShadowMaps {
    pub images: Vec<Handle<Image>>,
    pub lights: Vec<Entity>,
}

impl ShadowMaps {
    /// The image of a slot, or `None` for an empty one.
    pub fn image(&self, slot: usize) -> Option<Handle<Image>> {
        self.images.get(slot).cloned()
    }
}

/// The shadow map image: `Rgba16Float`, cleared to depth 1 by its camera.
fn shadow_image(width: u32, height: u32) -> Image {
    Image::new_target_texture(width, height, TextureFormat::Rgba16Float, None)
}

/// Creates the shadow camera and map of every caster spotlight that has none,
/// and removes them all when shadows are off. Runs before the materials are
/// chosen (the materials bind the maps).
pub fn update_shadow_cameras(world: &mut World) {
    let settings = world
        .get_resource::<ShadowSettings>()
        .copied()
        .unwrap_or_default();
    if !settings.enable_shadows {
        remove_shadow_cameras(world);
        return;
    }
    let casters: Vec<(Entity, PandaLight)> = world
        .query::<(Entity, &PandaLight)>()
        .iter(world)
        .filter(|(_, l)| l.kind == LightKind::Spot && l.shadow_caster.is_some())
        .map(|(e, l)| (e, l.clone()))
        .collect();
    let mut maps = world.remove_resource::<ShadowMaps>().unwrap_or_default();
    // Lights that were removed leave their slot.
    let mut i = 0;
    while i < maps.lights.len() {
        if world.get_entity(maps.lights[i]).is_err() {
            maps.lights.remove(i);
            maps.images.remove(i);
        } else {
            i += 1;
        }
    }
    for (entity, light) in casters {
        if world.get::<ShadowMap>(entity).is_some() || maps.lights.len() >= MAX_SHADOW_MAPS {
            continue;
        }
        let (width, height) = light.shadow_caster.expect("filtered above");
        let image = world
            .resource_mut::<Assets<Image>>()
            .add(shadow_image(width, height));
        let slot = maps.lights.len();
        let tan_half = (
            (light.lens.fov[0].to_radians() / 2.0).tan(),
            (light.lens.fov[1].to_radians() / 2.0).tan(),
        );
        let camera = world
            .spawn((
                Name::new(format!("shadow_camera_{slot}")),
                ShadowCamera { light: entity },
                Camera3d::default(),
                Camera {
                    order: SHADOW_CAMERA_ORDER + slot as isize,
                    // Depth 1 (`r + g` is the distance `far`): nothing in front of
                    // anything. A far plane beyond the half float range reads as
                    // infinity, which is depth 1 as well.
                    clear_color: ClearColorConfig::Custom(Color::linear_rgb(
                        light.lens.far.min(65504.0),
                        0.0,
                        0.0,
                    )),
                    ..default()
                },
                RenderTarget::Image(image.clone().into()),
                Projection::Perspective(PerspectiveProjection {
                    fov: 2.0 * tan_half.1.atan(),
                    aspect_ratio: tan_half.0 / tan_half.1,
                    near: light.lens.near,
                    far: light.lens.far,
                    ..default()
                }),
                bevy::camera::Hdr,
                Tonemapping::None,
                DebandDither::Disabled,
                Msaa::Off,
                // Read by `SimplePbrMaterial::specialize` only.
                ShadowFilteringMethod::Hardware2x2,
                Transform::from_rotation(gltf_to_panda()),
                Visibility::default(),
                ChildOf(entity),
            ))
            .id();
        world.entity_mut(entity).insert(ShadowMap {
            slot,
            image: image.clone(),
            camera,
        });
        maps.images.push(image);
        maps.lights.push(entity);
    }
    world.insert_resource(maps);
}

fn remove_shadow_cameras(world: &mut World) {
    let cameras: Vec<Entity> = world
        .query_filtered::<Entity, With<ShadowCamera>>()
        .iter(world)
        .collect();
    let lights: Vec<Entity> = world
        .query_filtered::<Entity, With<ShadowMap>>()
        .iter(world)
        .collect();
    for camera in cameras {
        if let Ok(entity) = world.get_entity_mut(camera) {
            entity.despawn();
        }
    }
    for light in lights {
        if let Ok(mut entity) = world.get_entity_mut(light) {
            entity.remove::<ShadowMap>();
        }
    }
    if let Some(mut maps) = world.get_resource_mut::<ShadowMaps>() {
        maps.images.clear();
        maps.lights.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panda::NodePath;
    use crate::panda::light::{Lens, attach_light};

    fn world(enable: bool) -> (World, NodePath) {
        let mut world = World::new();
        world.init_resource::<Assets<Image>>();
        world.insert_resource(ShadowSettings {
            enable_shadows: enable,
            ..default()
        });
        let render = NodePath::new_root(&mut world, "render");
        (world, render)
    }

    fn spot(world: &mut World, render: NodePath, name: &str, caster: bool) -> NodePath {
        let mut light = PandaLight::spotlight();
        let mut lens = Lens::perspective();
        lens.set_fov(60.0);
        lens.set_near(0.01);
        lens.set_far(1.0);
        light.set_lens(lens);
        if caster {
            light.set_shadow_caster(512, 512);
        }
        attach_light(render, world, name, light)
    }

    fn cameras(world: &mut World) -> usize {
        world.query::<&ShadowCamera>().iter(world).count()
    }

    #[test]
    fn off_by_default() {
        assert!(!ShadowSettings::default().enable_shadows);
        assert_eq!(ShadowSettings::default().shadow_bias, 0.005);
        let (mut w, render) = world(false);
        spot(&mut w, render, "a", true);
        update_shadow_cameras(&mut w);
        assert_eq!(cameras(&mut w), 0);
    }

    #[test]
    fn one_camera_and_map_per_caster() {
        let (mut w, render) = world(true);
        let a = spot(&mut w, render, "a", true);
        let b = spot(&mut w, render, "b", true);
        spot(&mut w, render, "not a caster", false);
        update_shadow_cameras(&mut w);
        update_shadow_cameras(&mut w);
        assert_eq!(cameras(&mut w), 2);
        let maps = w.resource::<ShadowMaps>();
        assert_eq!(maps.images.len(), 2);
        let slot = |n: NodePath| w.get::<ShadowMap>(n.entity().unwrap()).unwrap().slot;
        assert_eq!((slot(a), slot(b)), (0, 1));
        // The camera is a child of its light and looks along the lens axis.
        let camera = w.get::<ShadowMap>(a.entity().unwrap()).unwrap().camera;
        assert_eq!(
            w.get::<ChildOf>(camera).unwrap().parent(),
            a.entity().unwrap()
        );
        let image = w
            .resource::<Assets<Image>>()
            .get(&w.resource::<ShadowMaps>().images[0])
            .unwrap();
        assert_eq!(image.width(), 512);
        assert_eq!(image.texture_descriptor.format, TextureFormat::Rgba16Float);
    }

    #[test]
    fn at_most_six_maps() {
        let (mut w, render) = world(true);
        for i in 0..8 {
            spot(&mut w, render, &format!("s{i}"), true);
        }
        update_shadow_cameras(&mut w);
        assert_eq!(cameras(&mut w), MAX_SHADOW_MAPS);
    }

    #[test]
    fn switching_the_setting_off_removes_everything() {
        let (mut w, render) = world(true);
        let a = spot(&mut w, render, "a", true);
        update_shadow_cameras(&mut w);
        assert_eq!(cameras(&mut w), 1);
        w.resource_mut::<ShadowSettings>().enable_shadows = false;
        update_shadow_cameras(&mut w);
        assert_eq!(cameras(&mut w), 0);
        assert!(w.get::<ShadowMap>(a.entity().unwrap()).is_none());
        assert!(w.resource::<ShadowMaps>().images.is_empty());
    }
}
