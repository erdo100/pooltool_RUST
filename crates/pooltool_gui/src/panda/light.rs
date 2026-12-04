//! No Python original (Panda3D lights): `AmbientLight`, `PointLight`,
//! `Spotlight`, `DirectionalLight` and the light attribute inheritance of
//! `NodePath.setLight`.
//!
//! In Panda3D a light is a node of the scene graph (`render.attachNewNode(light)`)
//! and `setLight(light_np)` on any other node switches it on for that node and
//! its subtree; `setLightOff(light_np)` switches one off again, `setLightOff()`
//! switches everything off, `clearLight()` forgets what the node itself said. The
//! lights that reach a model are therefore the composition of the light
//! attributes on the path from the root to the model, which
//! [`effective_lights`] computes.
//!
//! The data is kept as Panda reports it (`color`, `attenuation`, the lens of a
//! spotlight, the shadow caster flags), so that the light table of
//! `fixtures/gui/layout/scene_*.json` can be compared field by field. The shader
//! port ([`crate::simplepbr`]) gets the lights as [`GpuLight`]s in Bevy's world
//! frame, see [`gpu_light`].
//!
//! Only what pooltool calls is ported: lights are not sorted by priority (all
//! have priority 0 and `max_lights` is never reached), and `exponent` is stored
//! but, as in simplepbr, ignored by the shader.

use bevy::prelude::*;

use super::{NodePath, to_bevy};
use crate::simplepbr::GpuLight;
use crate::simplepbr::lights::{SHADOW_DARK, SHADOW_MAP, shadow_matrix};
use crate::simplepbr::shadows::{ShadowDrawOrder, ShadowMap, ShadowSettings};

/// The four light classes of `panda3d.core`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightKind {
    Ambient,
    Point,
    Spot,
    Directional,
}

impl LightKind {
    /// The Panda3D class name, as the oracle dump writes it.
    pub fn type_name(self) -> &'static str {
        match self {
            LightKind::Ambient => "AmbientLight",
            LightKind::Point => "PointLight",
            LightKind::Spot => "Spotlight",
            LightKind::Directional => "DirectionalLight",
        }
    }
}

/// `PerspectiveLens` as far as lights use it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lens {
    /// `(horizontal, vertical)` field of view in degrees.
    pub fov: [f32; 2],
    pub near: f32,
    pub far: f32,
    pub focal_length: f32,
}

impl Lens {
    /// The lens of a freshly constructed `Spotlight` or `DirectionalLight`:
    /// 30 degrees, near 1, far 100000, focal length 1.
    pub fn perspective() -> Self {
        Self {
            fov: [30.0, 30.0],
            near: 1.0,
            far: 100000.0,
            focal_length: 1.0,
        }
    }

    /// The internal lens of a `PointLight`: 90 degrees (one cube face).
    pub fn cube_face() -> Self {
        Self {
            fov: [90.0, 90.0],
            near: 1.0,
            far: 100000.0,
            focal_length: 0.5,
        }
    }

    /// `lens.setFov(fov)` with one number: the lens' aspect ratio is 1, so both
    /// angles get it.
    pub fn set_fov(&mut self, fov: f32) {
        self.fov = [fov, fov];
    }

    /// `lens.setFov((h, v))`.
    pub fn set_fov_hv(&mut self, fov: [f32; 2]) {
        self.fov = fov;
    }

    /// `lens.setNear`.
    pub fn set_near(&mut self, near: f32) {
        self.near = near;
    }

    /// `lens.setFar`.
    pub fn set_far(&mut self, far: f32) {
        self.far = far;
    }

    /// `lens.setFocalLength`.
    pub fn set_focal_length(&mut self, focal_length: f32) {
        self.focal_length = focal_length;
    }
}

/// A light node's payload, the component of the entity that
/// [`attach_light`] creates.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct PandaLight {
    pub kind: LightKind,
    /// `setColor` (diffuse). The alpha is carried along but unused.
    pub color: Vec4,
    /// Specular color: `setColor` sets it as well, except for ambient lights,
    /// which keep white (measured on Panda3D, `scene_*.json`).
    pub specular_color: Vec4,
    pub priority: i32,
    /// `(constant, linear, quadratic)`; `(1, 0, 0)` by default.
    pub attenuation: Vec3,
    /// Spotlight exponent (Panda's default 50); not used by simplepbr.
    pub exponent: f32,
    pub lens: Lens,
    /// `setShadowCaster(True, w, h)`: the size of the shadow buffer.
    pub shadow_caster: Option<(u32, u32)>,
}

impl PandaLight {
    fn new(kind: LightKind) -> Self {
        let lens = match kind {
            LightKind::Point => Lens::cube_face(),
            _ => Lens::perspective(),
        };
        Self {
            kind,
            color: Vec4::ONE,
            specular_color: Vec4::ONE,
            priority: 0,
            attenuation: Vec3::new(1.0, 0.0, 0.0),
            exponent: match kind {
                LightKind::Spot => 50.0,
                _ => 0.0,
            },
            lens,
            shadow_caster: None,
        }
    }

    /// `AmbientLight(name)`.
    pub fn ambient() -> Self {
        Self::new(LightKind::Ambient)
    }

    /// `PointLight(name)`.
    pub fn point() -> Self {
        Self::new(LightKind::Point)
    }

    /// `Spotlight(name)`.
    pub fn spotlight() -> Self {
        Self::new(LightKind::Spot)
    }

    /// `DirectionalLight(name)`.
    pub fn directional() -> Self {
        Self::new(LightKind::Directional)
    }

    /// `light.setColor(color)`.
    pub fn set_color(&mut self, color: Vec4) {
        self.color = color;
        if self.kind != LightKind::Ambient {
            self.specular_color = color;
        }
    }

    /// `light.attenuation = (c, l, q)`.
    pub fn set_attenuation(&mut self, attenuation: Vec3) {
        self.attenuation = attenuation;
    }

    /// `light.setLens(lens)`.
    pub fn set_lens(&mut self, lens: Lens) {
        self.lens = lens;
    }

    /// `light.setShadowCaster(True, width, height)`.
    pub fn set_shadow_caster(&mut self, width: u32, height: u32) {
        self.shadow_caster = Some((width, height));
    }

    /// Cosine of the spot cutoff, as Panda3D hands it to the shader
    /// (`spotCosCutoff`): the cosine of half the lens' horizontal field of view.
    /// -1 for lights that are not spotlights.
    pub fn spot_cos_cutoff(&self) -> f32 {
        match self.kind {
            LightKind::Spot => (self.lens.fov[0].to_radians() / 2.0).cos(),
            _ => -1.0,
        }
    }
}

/// `render.attachNewNode(light)`: a node named `name` below `parent` that
/// carries `light`.
pub fn attach_light(
    parent: NodePath,
    world: &mut World,
    name: &str,
    light: PandaLight,
) -> NodePath {
    let node = parent.attach_new_node(world, name);
    world
        .entity_mut(node.entity().expect("a node was just created"))
        .insert(light);
    node
}

/// Panda's `LightAttrib` of one node.
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct LightAttrib {
    /// Light nodes switched on by `setLight`, in the order they were added.
    pub on: Vec<Entity>,
    /// Light nodes switched off by `setLightOff(light)`.
    pub off: Vec<Entity>,
    /// `setLightOff()`: everything that came from above is off.
    pub all_off: bool,
}

/// The lights `setLight` and friends on a node.
pub trait LightNodePath {
    /// `setLight(light)`.
    fn set_light(&self, world: &mut World, light: NodePath);
    /// `setLightOff(light)`: this one light is off for the subtree.
    fn set_light_off_for(&self, world: &mut World, light: NodePath);
    /// `setLightOff()`: no light reaches the subtree.
    fn set_light_off_all(&self, world: &mut World);
    /// `clearLight()`: forgets every `setLight` / `setLightOff` of this node.
    fn clear_light(&self, world: &mut World);
    /// `clearLight(light)`: forgets what this node said about one light.
    fn clear_light_for(&self, world: &mut World, light: NodePath);
    /// `hasLight(light)`: the node itself has the light switched on.
    fn has_light(&self, world: &World, light: NodePath) -> bool;
    /// The node's own light attribute (empty when it has none).
    fn get_light_attrib(&self, world: &World) -> LightAttrib;
}

impl LightNodePath for NodePath {
    fn set_light(&self, world: &mut World, light: NodePath) {
        let (Some(node), Some(light)) = (self.entity(), light.entity()) else {
            return;
        };
        let mut entity = world.entity_mut(node);
        let mut attrib = entity.take::<LightAttrib>().unwrap_or_default();
        attrib.off.retain(|e| *e != light);
        if !attrib.on.contains(&light) {
            attrib.on.push(light);
        }
        entity.insert(attrib);
    }

    fn set_light_off_for(&self, world: &mut World, light: NodePath) {
        let (Some(node), Some(light)) = (self.entity(), light.entity()) else {
            return;
        };
        let mut entity = world.entity_mut(node);
        let mut attrib = entity.take::<LightAttrib>().unwrap_or_default();
        attrib.on.retain(|e| *e != light);
        if !attrib.off.contains(&light) {
            attrib.off.push(light);
        }
        entity.insert(attrib);
    }

    fn set_light_off_all(&self, world: &mut World) {
        let Some(node) = self.entity() else {
            return;
        };
        world.entity_mut(node).insert(LightAttrib {
            on: Vec::new(),
            off: Vec::new(),
            all_off: true,
        });
    }

    fn clear_light(&self, world: &mut World) {
        if let Some(node) = self.entity() {
            world.entity_mut(node).remove::<LightAttrib>();
        }
    }

    fn clear_light_for(&self, world: &mut World, light: NodePath) {
        let (Some(node), Some(light)) = (self.entity(), light.entity()) else {
            return;
        };
        if let Some(mut attrib) = world.entity_mut(node).get_mut::<LightAttrib>() {
            attrib.on.retain(|e| *e != light);
            attrib.off.retain(|e| *e != light);
        }
    }

    fn has_light(&self, world: &World, light: NodePath) -> bool {
        let (Some(node), Some(light)) = (self.entity(), light.entity()) else {
            return false;
        };
        world
            .get::<LightAttrib>(node)
            .is_some_and(|a| a.on.contains(&light))
    }

    fn get_light_attrib(&self, world: &World) -> LightAttrib {
        self.entity()
            .and_then(|e| world.get::<LightAttrib>(e))
            .cloned()
            .unwrap_or_default()
    }
}

/// The lights that reach one node.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EffectiveLights {
    /// The light nodes that are on, in the order they were switched on
    /// (ambient lights included).
    pub on: Vec<Entity>,
}

/// Composes one node's light attribute onto the lights that reach it from above
/// (Panda's state composition for `LightAttrib`): `setLightOff()` (also
/// `NodePath.set_light_off()` of the runtime, `light_off`) clears what came from
/// above, `setLightOff(light)` removes one light, `setLight(light)` adds one.
pub fn compose_lights(on: &mut Vec<Entity>, light_off: bool, attrib: Option<&LightAttrib>) {
    if light_off {
        on.clear();
    }
    let Some(attrib) = attrib else {
        return;
    };
    if attrib.all_off {
        on.clear();
    }
    on.retain(|l| !attrib.off.contains(l));
    for l in &attrib.on {
        if !on.contains(l) {
            on.push(*l);
        }
    }
}

/// The lights that reach `node`: [`compose_lights`] along the path from the
/// root down to it. Light nodes that were removed are dropped.
pub fn effective_lights(world: &World, node: NodePath) -> EffectiveLights {
    let mut chain = Vec::new();
    let mut current = node.entity();
    while let Some(e) = current {
        chain.push(e);
        current = world.get::<ChildOf>(e).map(ChildOf::parent);
    }
    let mut on: Vec<Entity> = Vec::new();
    for e in chain.into_iter().rev() {
        let light_off = world
            .get::<super::nodepath::NodeAttribs>(e)
            .is_some_and(|a| a.light_off);
        compose_lights(&mut on, light_off, world.get::<LightAttrib>(e));
    }
    on.retain(|l| world.get::<PandaLight>(*l).is_some());
    EffectiveLights { on }
}

/// One light node as the simplepbr shader reads it: in Bevy's world frame, with
/// the direction of a spotlight or directional light along the node's `+y`.
/// `None` for ambient lights, which only add to `p3d_LightModel.ambient`.
///
/// A caster spotlight that has a shadow map ([`ShadowMap`], present while
/// `enable_shadows` is on) carries the slot of the map and its
/// `shadowViewMatrix`.
pub fn gpu_light(world: &World, light: NodePath) -> Option<GpuLight> {
    let panda = world.get::<PandaLight>(light.entity()?)?;
    let net = light.net_mat(world);
    let (_, rotation, position) = net.to_scale_rotation_translation();
    let forward = rotation * Vec3::Y;
    let color = panda.color.truncate();
    match panda.kind {
        LightKind::Ambient => None,
        LightKind::Point => Some(GpuLight::point(to_bevy(position), color, panda.attenuation)),
        LightKind::Spot => {
            let mut gpu = GpuLight::spot(
                to_bevy(position),
                to_bevy(forward),
                color,
                panda.attenuation,
                panda.spot_cos_cutoff(),
            );
            let slot = world.get::<ShadowMap>(light.entity()?).map(|m| m.slot);
            if let (Some(slot), Some(settings)) = (slot, world.get_resource::<ShadowSettings>())
                && settings.enable_shadows
            {
                let tan_half = Vec2::new(
                    (panda.lens.fov[0].to_radians() / 2.0).tan(),
                    (panda.lens.fov[1].to_radians() / 2.0).tan(),
                );
                gpu.shadow = Vec4::new(SHADOW_MAP, slot as f32, settings.shadow_bias, 0.0);
                gpu.shadow_lens = Vec4::new(panda.lens.near, panda.lens.far, 0.0, 0.0);
                gpu.shadow_matrix = shadow_matrix(
                    to_bevy(position),
                    to_bevy(rotation * Vec3::X),
                    to_bevy(rotation * Vec3::Z),
                    to_bevy(forward),
                    tan_half,
                    panda.lens.near,
                    panda.lens.far,
                );
            }
            Some(gpu)
        }
        LightKind::Directional => Some(GpuLight::directional(to_bevy(forward), color)),
    }
}

/// `p3d_LightModel.ambient`: the sum of the ambient lights' colors.
pub fn ambient_sum(world: &World, lights: &EffectiveLights) -> Vec3 {
    lights
        .on
        .iter()
        .filter_map(|e| world.get::<PandaLight>(*e))
        .filter(|l| l.kind == LightKind::Ambient)
        .map(|l| l.color.truncate())
        .sum()
}

/// `p3d_LightModel.ambient` as Panda3D binds it for a shader: the sum of the
/// ambient lights' colors ([`ambient_sum`]), or white when no light at all is
/// on. "There are no lights at all. This means, to follow the fixed-function
/// model, we pretend there is an all-white ambient light"
/// (`make_light_ambient`, `panda/src/display/shaderInputBinding_impls.cxx` of the
/// `shaderpipeline` build the oracle runs; `SMO_light_ambient` in
/// `graphicsStateGuardian.cxx` on master).
///
/// That is what `graphics.lights = false` looks like: `Environment` creates no
/// lights, and simplepbr draws every object with `diffuse + specular` at full
/// ambient, unlit and flat. With a zero ambient the scene was black.
pub fn light_model_ambient(world: &World, lights: &EffectiveLights) -> Vec3 {
    if any_light_on(world, lights) {
        ambient_sum(world, lights)
    } else {
        Vec3::ONE
    }
}

/// At least one light node of `lights` (ambient lights included) still exists.
pub fn any_light_on(world: &World, lights: &EffectiveLights) -> bool {
    lights
        .on
        .iter()
        .any(|e| world.get::<PandaLight>(*e).is_some())
}

/// The `LightRig` (ambient term and shader lights) of a set of lights.
///
/// With `enable_shadows` on, `simplepbr.frag` looks up
/// `p3d_LightSource[i].shadowMap` for every light. The caster spotlights have
/// their maps, a directional light without caster gets the depth-1 dummy (lit).
/// A point light without caster gets a *cube* dummy, which the 2D shadow sampler
/// does not see: it reads what an earlier draw of the frame left on the unit, and
/// nothing means 0 (dark). That is [`SHADOW_DARK`]. Which of the two groups of
/// meshes finds its point lights dark depends on the draw order
/// ([`ShadowDrawOrder`]): the rigs without a caster (table, balls, cue) with
/// [`ShadowDrawOrder::CastersLast`], the rigs with casters (room, floor) with
/// [`ShadowDrawOrder::CastersFirst`]. Mechanism and measurements: see
/// [`crate::simplepbr::shadows`], "What the oracle does".
pub fn light_rig(world: &World, lights: &EffectiveLights) -> crate::simplepbr::LightRig {
    let mut gpu: Vec<GpuLight> = lights
        .on
        .iter()
        .filter_map(|e| gpu_light(world, NodePath::from_entity(*e)))
        .collect();
    let enabled = world
        .get_resource::<ShadowSettings>()
        .is_some_and(|s| s.enable_shadows);
    let casters_first = world
        .get_resource::<ShadowDrawOrder>()
        .is_some_and(|o| *o == ShadowDrawOrder::CastersFirst);
    let has_caster = gpu.iter().any(|l| l.shadow.x == SHADOW_MAP);
    if enabled && has_caster == casters_first {
        for light in &mut gpu {
            // A point light: positional, no spot cone.
            if light.position.w == 1.0 && light.attenuation.w < 0.0 {
                light.shadow.x = SHADOW_DARK;
            }
        }
    }
    crate::simplepbr::LightRig {
        ambient: light_model_ambient(world, lights),
        lights: gpu,
        lit: any_light_on(world, lights),
    }
}

/// The direction a light node points along (`+y` of the node), in Panda's frame:
/// what the oracle dumps as `direction` for a directional light.
pub fn light_direction(world: &World, light: NodePath) -> Vec3 {
    let (_, rotation, _) = light.net_mat(world).to_scale_rotation_translation();
    rotation * Vec3::Y
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simplepbr::lights::SHADOW_NONE;

    fn scene() -> (World, NodePath) {
        let mut world = World::new();
        let render = NodePath::new_root(&mut world, "render");
        (world, render)
    }

    #[test]
    fn defaults_follow_panda() {
        let spot = PandaLight::spotlight();
        assert_eq!(spot.attenuation, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(spot.exponent, 50.0);
        assert_eq!(spot.lens.fov, [30.0, 30.0]);
        let point = PandaLight::point();
        assert_eq!(point.lens.fov, [90.0, 90.0]);
        assert_eq!(point.spot_cos_cutoff(), -1.0);
    }

    #[test]
    fn set_color_sets_specular_except_for_ambient() {
        let mut spot = PandaLight::spotlight();
        spot.set_color(Vec4::new(1.6, 1.6, 1.2, 1.0));
        assert_eq!(spot.specular_color, spot.color);
        let mut ambient = PandaLight::ambient();
        ambient.set_color(Vec4::new(0.1, 0.1, 0.1, 1.0));
        assert_eq!(ambient.specular_color, Vec4::ONE);
    }

    #[test]
    fn set_light_reaches_the_subtree_only() {
        let (mut w, render) = scene();
        let a = attach_light(render, &mut w, "a", PandaLight::point());
        let scene = render.attach_new_node(&mut w, "scene");
        let other = render.attach_new_node(&mut w, "other");
        let table = scene.attach_new_node(&mut w, "table");
        scene.set_light(&mut w, a);
        assert_eq!(effective_lights(&w, table).on, vec![a.entity().unwrap()]);
        assert!(effective_lights(&w, other).on.is_empty());
        assert!(scene.has_light(&w, a));
        assert!(!table.has_light(&w, a));
    }

    #[test]
    fn light_off_and_clear() {
        let (mut w, render) = scene();
        let a = attach_light(render, &mut w, "a", PandaLight::point());
        let b = attach_light(render, &mut w, "b", PandaLight::point());
        render.set_light(&mut w, a);
        render.set_light(&mut w, b);
        let scene = render.attach_new_node(&mut w, "scene");
        let leaf = scene.attach_new_node(&mut w, "leaf");
        scene.set_light_off_for(&mut w, a);
        assert_eq!(effective_lights(&w, leaf).on, vec![b.entity().unwrap()]);
        // A light can be switched back on below.
        leaf.set_light(&mut w, a);
        assert_eq!(effective_lights(&w, leaf).on.len(), 2);
        // setLightOff() switches everything above off, and what the node
        // switches on after that stays.
        scene.set_light_off_all(&mut w);
        assert!(effective_lights(&w, scene).on.is_empty());
        assert_eq!(effective_lights(&w, leaf).on, vec![a.entity().unwrap()]);
        scene.clear_light(&mut w);
        assert_eq!(effective_lights(&w, scene).on.len(), 2);
        // The runtime's `set_light_off()` is the same as `setLightOff()`.
        scene.set_light_off(&mut w);
        assert!(effective_lights(&w, scene).on.is_empty());
    }

    #[test]
    fn removed_lights_drop_out() {
        let (mut w, render) = scene();
        let a = attach_light(render, &mut w, "a", PandaLight::point());
        render.set_light(&mut w, a);
        a.remove_node(&mut w);
        assert!(effective_lights(&w, render).on.is_empty());
    }

    #[test]
    fn gpu_light_is_in_bevys_frame() {
        let (mut w, render) = scene();
        let mut spot = PandaLight::spotlight();
        spot.set_color(Vec4::new(1.0, 2.0, 3.0, 1.0));
        spot.lens.set_fov(60.0);
        let node = attach_light(render, &mut w, "s", spot);
        node.set_pos(&mut w, Vec3::new(1.0, 2.0, 3.0));
        node.set_hpr(&mut w, Vec3::new(0.0, -90.0, 0.0));
        let g = gpu_light(&w, node).unwrap();
        // Panda (1, 2, 3) is Bevy (1, 3, -2); pitch -90 points the light down.
        assert!(
            g.position
                .truncate()
                .abs_diff_eq(Vec3::new(1.0, 3.0, -2.0), 1e-6)
        );
        assert!(
            g.spot_direction
                .truncate()
                .abs_diff_eq(Vec3::new(0.0, -1.0, 0.0), 1e-6)
        );
        assert!((g.attenuation.w - 30f32.to_radians().cos()).abs() < 1e-6);
    }

    fn rig_world(enable: bool) -> (World, NodePath) {
        let (mut w, render) = scene();
        w.insert_resource(ShadowSettings {
            enable_shadows: enable,
            ..Default::default()
        });
        (w, render)
    }

    fn rig_of(w: &World, lights: &[NodePath]) -> crate::simplepbr::LightRig {
        light_rig(
            w,
            &EffectiveLights {
                on: lights.iter().map(|l| l.entity().unwrap()).collect(),
            },
        )
    }

    #[test]
    fn shadow_terms_follow_the_setting_and_the_casters() {
        let (mut w, render) = rig_world(true);
        let point = attach_light(render, &mut w, "p", PandaLight::point());
        let dir = attach_light(render, &mut w, "d", PandaLight::directional());
        let mut caster = PandaLight::spotlight();
        caster.set_shadow_caster(512, 512);
        let spot = attach_light(render, &mut w, "s", caster);
        // Table, balls and cue: no caster in the set: the point light is dark, the
        // directional light is not.
        let rig = rig_of(&w, &[point, dir]);
        assert_eq!(rig.lights[0].shadow.x, SHADOW_DARK);
        assert_eq!(rig.lights[1].shadow.x, SHADOW_NONE);
        // A caster that has no map yet (its camera is made in `PostUpdate`) does
        // not count.
        let rig = rig_of(&w, &[spot, point]);
        assert_eq!(rig.lights[0].shadow.x, SHADOW_NONE);
        assert_eq!(rig.lights[1].shadow.x, SHADOW_DARK);
        // Room and floor: with a caster the point light is lit as without shadows,
        // and the caster is looked up in its slot.
        w.entity_mut(spot.entity().unwrap()).insert(ShadowMap {
            slot: 3,
            image: Handle::default(),
            camera: Entity::PLACEHOLDER,
        });
        let rig = rig_of(&w, &[spot, point]);
        assert_eq!(rig.lights[0].shadow.x, SHADOW_MAP);
        assert_eq!(rig.lights[0].shadow.y, 3.0);
        assert_eq!(rig.lights[0].shadow.z, 0.005);
        assert_eq!(
            rig.lights[0].shadow_lens.truncate().truncate(),
            Vec2::new(1.0, 100000.0)
        );
        assert_eq!(rig.lights[1].shadow.x, SHADOW_NONE);
    }

    #[test]
    fn casters_first_turns_the_dark_group_round() {
        let (mut w, render) = rig_world(true);
        w.insert_resource(ShadowDrawOrder::CastersFirst);
        let point = attach_light(render, &mut w, "p", PandaLight::point());
        let dir = attach_light(render, &mut w, "d", PandaLight::directional());
        let mut caster = PandaLight::spotlight();
        caster.set_shadow_caster(512, 512);
        let spot = attach_light(render, &mut w, "s", caster);
        w.entity_mut(spot.entity().unwrap()).insert(ShadowMap {
            slot: 0,
            image: Handle::default(),
            camera: Entity::PLACEHOLDER,
        });
        // Table, balls, cue: drawn after the room, so the point light is lit.
        let rig = rig_of(&w, &[point, dir]);
        assert_eq!(rig.lights[0].shadow.x, SHADOW_NONE);
        assert_eq!(rig.lights[1].shadow.x, SHADOW_NONE);
        // Room, floor: drawn first, so the point light is dark.
        let rig = rig_of(&w, &[spot, point]);
        assert_eq!(rig.lights[0].shadow.x, SHADOW_MAP);
        assert_eq!(rig.lights[1].shadow.x, SHADOW_DARK);
    }

    #[test]
    fn nothing_is_shadowed_with_the_setting_off() {
        let (mut w, render) = rig_world(false);
        let point = attach_light(render, &mut w, "p", PandaLight::point());
        assert_eq!(rig_of(&w, &[point]).lights[0].shadow, Vec4::ZERO);
        let mut caster = PandaLight::spotlight();
        caster.set_shadow_caster(512, 512);
        let spot = attach_light(render, &mut w, "s", caster);
        w.entity_mut(spot.entity().unwrap()).insert(ShadowMap {
            slot: 0,
            image: Handle::default(),
            camera: Entity::PLACEHOLDER,
        });
        let rig = rig_of(&w, &[spot]);
        assert_eq!(rig.lights[0].shadow, Vec4::ZERO);
    }

    #[test]
    fn no_light_at_all_is_a_white_ambient() {
        let (mut w, render) = rig_world(false);
        // `graphics.lights = false`: nothing is on, Panda binds a white ambient.
        assert_eq!(rig_of(&w, &[]).ambient, Vec3::ONE);
        assert!(!rig_of(&w, &[]).lit);
        // A light node that was removed does not count.
        let gone = NodePath::from_entity(w.spawn_empty().id());
        assert_eq!(rig_of(&w, &[gone]).ambient, Vec3::ONE);
        assert!(!rig_of(&w, &[gone]).lit);
        // A light that is not an ambient light: no ambient term.
        let point = attach_light(render, &mut w, "p", PandaLight::point());
        assert_eq!(rig_of(&w, &[point]).ambient, Vec3::ZERO);
        assert!(rig_of(&w, &[point]).lit);
        // With an ambient light on, its color is the ambient term.
        let mut ambient = PandaLight::ambient();
        ambient.set_color(Vec4::new(0.1, 0.2, 0.3, 1.0));
        let ambient = attach_light(render, &mut w, "a", ambient);
        let rig = rig_of(&w, &[ambient, point]);
        assert_eq!(rig.ambient, Vec3::new(0.1, 0.2, 0.3));
        assert_eq!(rig.lights.len(), 1);
        assert!(rig.lit);
        // An ambient light alone lights the node too (CONTRACT.md D18).
        assert!(rig_of(&w, &[ambient]).lit);
    }
}
