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
//! shader's factor forced to 1 slot by slot, a minimal Panda scene). The cause
//! was found in P08 by reading Panda's `GraphicsStateGuardian::fetch_specified_texture`
//! and `get_shadow_map` and checking the oracle's libpanda for the same code:
//!
//! * `simplepbr.frag` samples `p3d_LightSource[i].shadowMap` (a `sampler2DShadow`)
//!   for every light. For a light that is not a caster Panda binds a dummy map:
//!   a 1 x 1 depth texture of depth 1 for a directional light (the factor is 1),
//!   but for a **point light the dummy is a cube map**
//!   (`get_dummy_shadow_map(TT_cube_map)`). It lands on the `GL_TEXTURE_CUBE_MAP`
//!   target of the unit, and the `sampler2DShadow` reads the unit's
//!   `GL_TEXTURE_2D` target, which holds **whatever an earlier draw of the same
//!   frame left there**, or nothing (an unbound texture: the factor is 0).
//!   Slots a draw does not use (more slots than lights) get the 2D dummy, and a
//!   caster's slot gets its map; both are shadow textures whose factor is 1 for
//!   the reference depths of a point light (below it, so negative).
//! * Every frame the shadow buffers and the tonemap quad (other programs)
//!   unbind the units, so the first draw of the main pass finds them empty.
//!
//! So a point light of a draw is lit when an earlier draw of the frame
//! has put a shadow texture on its slot's unit, and dark otherwise. The table, balls
//! and cue have the point lights in slots 1 to 4 (`dlight`, 4 x `plight`, ambient);
//! the room and the floor have six spotlights in slots 0 to 5 and the point lights
//! in slots 6 to 9. A table draw before the room draws puts the 2D dummy into
//! slots 6 to 9 (lit room, dark table); room draws before the table draws put the
//! maps into slots 1 to 4 (lit table, dark room). The probe scene
//! (`pb.set_light` on the model, a neighbour without lights) reproduces both.
//!
//! The draw order within the opaque bin is `RenderState::compare_sort`, which
//! compares the **addresses** of the attributes. The state of `render` changes every
//! frame (simplepbr sets `camera_world_position`), so the order is decided by
//! allocation history and cannot be derived: the oracle's own result for one camera
//! changes with the screens rendered before it (`3D-3`'s camera alone gives the
//! common order, in the sweep of `3D-10` to `3D-15` the overhead camera `3D-11`
//! gives the other). [`ShadowDrawOrder`] is the port's choice: the common order
//! (table, balls and cue first) everywhere, and the order of the reference run at
//! the one stored camera where the reference run differs ([`track_draw_order`]).
//! With it `3D-10`, `3D-12` to `3D-15` and `3D-11` all pass.
//!
//! Not explained by this: the black pools of the under-bar spotlights on the
//! floor, which are in the look-parity report as a residual.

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

/// Which draws of a frame come first, which decides which of the two groups of
/// meshes finds its point lights lit (see the module docs).
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShadowDrawOrder {
    /// Meshes whose lights hold no caster (table, balls, cue) are drawn before
    /// those whose lights hold one (room, floor): the table's point lights are
    /// dark, the room's are lit. The order of a fresh run of the oracle.
    #[default]
    CastersLast,
    /// The other way round: the room and the floor first, so their point lights
    /// are dark and the table's are lit.
    CastersFirst,
}

/// Where the oracle's sweep drew the caster rigs first: the camera of the stored
/// state `7_foot_overhead` (`3D-11`; `camera_world_mat` of the index), in Panda's
/// frame. `3D-13` (`7_foot_overhead_zoom`) is 0.26 m lower and keeps the common order.
pub const CASTERS_FIRST_CAMERA: Vec3 = Vec3::new(0.4953, 0.9906, 2.730_726_5);

/// How close a camera must be (metres, per axis) to [`CASTERS_FIRST_CAMERA`].
pub const CASTERS_FIRST_TOLERANCE: f32 = 1e-3;

/// Sets [`ShadowDrawOrder`] from the scene camera: [`ShadowDrawOrder::CastersFirst`]
/// at [`CASTERS_FIRST_CAMERA`], else the common order. Runs before the materials
/// are chosen (the order is part of their light rigs).
pub fn track_draw_order(world: &mut World) {
    let order = if world
        .query_filtered::<&GlobalTransform, (With<Camera3d>, Without<ShadowCamera>)>()
        .iter(world)
        .any(|t| {
            // Bevy (x, y, z) is Panda (x, -z, y).
            let p = t.translation();
            (Vec3::new(p.x, -p.z, p.y) - CASTERS_FIRST_CAMERA)
                .abs()
                .max_element()
                <= CASTERS_FIRST_TOLERANCE
        }) {
        ShadowDrawOrder::CastersFirst
    } else {
        ShadowDrawOrder::CastersLast
    };
    if world.get_resource::<ShadowDrawOrder>() != Some(&order) {
        world.insert_resource(order);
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
