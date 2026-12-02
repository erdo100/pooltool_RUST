//! Port of `pooltool/ani/environment.py`: the room, the floor and the lights.
//!
//! The class is ported function by function on the Panda runtime: the lights
//! are nodes of the scene graph ([`crate::panda::light`]), switched on for the
//! models they illuminate with `set_light`, and the models come from the Panda
//! loader ([`crate::panda::loader`]). What reaches the shader is composed per
//! mesh by [`crate::simplepbr::update_materials`].
//!
//! The light table (positions, colors, which nodes each light illuminates) is
//! documented in `port/gui.md` section 10 and tested against
//! `fixtures/gui/layout/scene_*.json` in `tests/g03.rs`.
//!
//! Quirks ported as they are (`Q-GS5` and friends):
//!
//! * the strengths of the lights are fixed at construction, from `shader` and
//!   `lights` of the settings at that time;
//! * `shadow` is hard-coded to `True`, so the six spotlights are shadow
//!   casters (512 x 512) even though simplepbr gets `enable_shadows` from
//!   `graphics.shadows` (default off); the flag is stored on the light and
//!   nothing reads it while shadows are off;
//! * `init` does not check that the `*_pbr.glb` files exist;
//! * `unload_lights` calls `render.clearLight()` before it looks at
//!   `lights_loaded`; `dlights` only exists after `load_lights`.

use bevy::prelude::*;

use crate::constants::model_dir;
use crate::globals::Global;
use crate::panda::NodePath;
use crate::panda::light::{Lens, LightNodePath, PandaLight, attach_light};
use crate::panda::loader::{LoadError, load_model};
use crate::settings::GraphicsConfig;

/// The parts of a `Table` the environment reads: `w`, `l`, `height` and
/// `lights_height`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TableDims {
    pub w: f64,
    pub l: f64,
    pub height: f64,
    pub lights_height: f64,
}

/// `fov` of `get_slight`: a number (`lens.setFov(60)`) or a pair
/// (`lens.setFov((30, 30))`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fov {
    Angle(f32),
    Pair([f32; 2]),
}

/// The arguments of `Environment.get_slight`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlightArgs {
    pub light_id: i32,
    pub pos: [f64; 3],
    pub hpr: [f32; 3],
    pub strength: Option<f64>,
    pub color: Option<[f64; 4]>,
    pub fov: Fov,
    pub shadows: bool,
    pub near: f32,
    pub far: f32,
    pub frustum: bool,
}

impl SlightArgs {
    /// The defaults of `get_slight`: `fov=60`, `shadows=False`, `near=0.01`,
    /// `far=10`, `frustum=False`.
    pub fn new(light_id: i32, pos: [f64; 3], hpr: [f32; 3]) -> Self {
        Self {
            light_id,
            pos,
            hpr,
            strength: None,
            color: None,
            fov: Fov::Angle(60.0),
            shadows: false,
            near: 0.01,
            far: 10.0,
            frustum: false,
        }
    }
}

/// `Environment`.
#[derive(Debug, Clone, Resource)]
pub struct Environment {
    pub room: NodePath,
    pub floor: NodePath,
    pub room_loaded: bool,
    pub floor_loaded: bool,
    pub lights_loaded: bool,
    /// `self.shadow = True`.
    pub shadow: bool,
    /// `self.slights`: key and light node, in creation order.
    pub slights: Vec<(String, NodePath)>,
    /// `self.plights`.
    pub plights: Vec<(i32, NodePath)>,
    /// `self.dlights` (only exists after `load_lights`).
    pub dlights: Vec<(i32, NodePath)>,
    /// `self.alnp`.
    pub alnp: NodePath,
    pub slight_str: f64,
    pub slight_color: [f64; 4],
    pub plight_str: f64,
    pub plight_color: [f64; 4],
    pub dlight_str: f64,
    pub dlight_color: [f64; 4],
    /// `self.offset` (`set_table_offset`).
    pub offset: [f64; 3],
    pub table_w: f64,
    pub table_l: f64,
    pub lights_height: f64,
}

impl Environment {
    /// `Environment.__init__`: reads `settings.graphics.shader` and `.lights` once.
    pub fn new(graphics: &GraphicsConfig) -> Self {
        let shader = graphics.shader;
        let lights = graphics.lights;
        Self {
            room: NodePath::empty(),
            floor: NodePath::empty(),
            room_loaded: false,
            floor_loaded: false,
            lights_loaded: false,
            shadow: true,
            slights: Vec::new(),
            plights: Vec::new(),
            dlights: Vec::new(),
            alnp: NodePath::empty(),
            slight_str: 4.0,
            slight_color: [0.8, 0.8, 0.6, 1.0],
            plight_str: 4.0,
            plight_color: [0.8, 0.8, 0.6, 1.0],
            dlight_str: if lights && !shader { 1.0 } else { 3.0 },
            dlight_color: [0.8, 0.8, 0.7, 1.0],
            offset: [0.0; 3],
            table_w: 0.0,
            table_l: 0.0,
            lights_height: 0.0,
        }
    }

    /// `Environment.init(table)`: the room, the floor and the lights the
    /// settings ask for, around `table`. `render/scene` must exist.
    pub fn init(
        &mut self,
        world: &mut World,
        table: TableDims,
        graphics: &GraphicsConfig,
    ) -> Result<(), LoadError> {
        let (room_path, floor_path) = if graphics.physical_based_rendering {
            (
                model_dir().join("room/room_pbr.glb"),
                model_dir().join("room/floor_pbr.glb"),
            )
        } else {
            (
                model_dir().join("room/room.glb"),
                model_dir().join("room/floor.glb"),
            )
        };

        self.set_table_offset(table);

        if graphics.room {
            self.load_room(world, &room_path)?;
        }
        if graphics.floor {
            self.load_floor(world, &floor_path)?;
        }
        if graphics.lights {
            self.load_lights(world);
        }
        Ok(())
    }

    fn render(world: &World) -> NodePath {
        world.resource::<Global>().render
    }

    fn scene(world: &World) -> NodePath {
        Self::render(world).find(world, "scene")
    }

    fn position(&self, pos: [f64; 3]) -> Vec3 {
        Vec3::new(
            (self.offset[0] + pos[0]) as f32,
            (self.offset[1] + pos[1]) as f32,
            (self.offset[2] + pos[2]) as f32,
        )
    }

    fn light_color(strength: f64, color: [f64; 4]) -> Vec4 {
        Vec4::new(
            (strength * color[0]) as f32,
            (strength * color[1]) as f32,
            (strength * color[2]) as f32,
            1.0,
        )
    }

    /// `Environment.get_slight`: a spotlight at `offset + pos`, switched on for
    /// `illuminates` (empty paths are skipped).
    pub fn get_slight(
        &self,
        world: &mut World,
        args: SlightArgs,
        illuminates: &[NodePath],
    ) -> NodePath {
        let strength = args.strength.unwrap_or(self.slight_str);
        let color = args.color.unwrap_or(self.slight_color);

        let mut slight = PandaLight::spotlight();
        slight.set_color(Self::light_color(strength, color));
        slight.set_attenuation(Vec3::new(1.0, 0.0, 1.0));

        let mut lens = Lens::perspective();
        match args.fov {
            Fov::Angle(fov) => lens.set_fov(fov),
            Fov::Pair(fov) => lens.set_fov_hv(fov),
        }
        lens.set_near(args.near);
        lens.set_far(args.far);
        lens.set_focal_length(0.01);
        slight.set_lens(lens);

        if args.shadows {
            slight.set_shadow_caster(512, 512);
            // `frustum`: `slight.showFrustum()` draws the light's frustum; it is a
            // debugging aid that pooltool never switches on.
        }

        let render = Self::render(world);
        let slnp = attach_light(render, world, &format!("slight_{}", args.light_id), slight);
        slnp.set_pos(world, self.position(args.pos));
        slnp.set_hpr(world, Vec3::from(args.hpr));

        for illuminated in illuminates {
            if !illuminated.is_empty() {
                illuminated.set_light(world, slnp);
            }
        }
        slnp
    }

    /// `Environment.get_plight`.
    pub fn get_plight(
        &self,
        world: &mut World,
        light_id: i32,
        pos: [f64; 3],
        illuminates: &[NodePath],
        strength: Option<f64>,
        color: Option<[f64; 4]>,
    ) -> NodePath {
        let strength = strength.unwrap_or(self.plight_str);
        let color = color.unwrap_or(self.plight_color);

        let mut plight = PandaLight::point();
        plight.set_color(Self::light_color(strength, color));
        plight.set_attenuation(Vec3::new(1.0, 0.0, 1.0));

        let render = Self::render(world);
        let plnp = attach_light(render, world, &format!("plight_{light_id}"), plight);
        plnp.set_pos(world, self.position(pos));

        for illuminated in illuminates {
            if !illuminated.is_empty() {
                illuminated.set_light(world, plnp);
            }
        }
        plnp
    }

    /// `Environment.get_dlight`.
    pub fn get_dlight(
        &self,
        world: &mut World,
        light_id: i32,
        hpr: [f32; 3],
        illuminates: &[NodePath],
        strength: Option<f64>,
        color: Option<[f64; 4]>,
        shadows: bool,
    ) -> NodePath {
        let strength = strength.unwrap_or(self.dlight_str);
        let color = color.unwrap_or(self.dlight_color);

        let mut dlight = PandaLight::directional();
        dlight.set_color(Self::light_color(strength, color));
        if shadows {
            dlight.set_shadow_caster(512, 512);
        }

        let render = Self::render(world);
        let dlnp = attach_light(render, world, &format!("dlight_{light_id}"), dlight);
        dlnp.set_hpr(world, Vec3::from(hpr));

        for illuminated in illuminates {
            if !illuminated.is_empty() {
                illuminated.set_light(world, dlnp);
            }
        }
        dlnp
    }

    /// `Environment.load_lights`.
    pub fn load_lights(&mut self, world: &mut World) {
        let a_str = 0.1_f32;
        let mut alight = PandaLight::ambient();
        alight.set_color(Vec4::new(a_str, a_str, a_str, 1.0));
        let render = Self::render(world);
        self.alnp = attach_light(render, world, "alight", alight);
        render.set_light(world, self.alnp);

        let illuminates = [self.room, self.floor];
        let shadow = self.shadow;
        let spot = |id: i32, pos: [f64; 3], hpr: [f32; 3]| SlightArgs {
            strength: Some(2.0),
            far: 1.0,
            shadows: shadow,
            ..SlightArgs::new(id, pos, hpr)
        };

        let cues = SlightArgs {
            fov: Fov::Pair([30.0, 30.0]),
            far: 2.0,
            shadows: shadow,
            ..SlightArgs::new(5, [0.068, -4.811 + 0.04, 2.2599 - 0.04], [0.0, -100.0, 0.0])
        };
        let specs = [
            // under bar #1
            (
                "under_bar_1_1",
                spot(0, [-4.0343, 0.83994, 0.97004], [-90.0, -95.0, 0.0]),
            ),
            (
                "under_bar_1_2",
                spot(1, [-4.0343, -1.78035, 0.97004], [-90.0, -95.0, 0.0]),
            ),
            (
                "under_bar_1_3",
                spot(2, [-4.0343, 3.18681, 0.97004], [-90.0, -95.0, 0.0]),
            ),
            // under bar #2
            (
                "under_bar_2_1",
                spot(3, [1.6281, -4.7401, 0.96149], [0.0, -95.0, 0.0]),
            ),
            (
                "under_bar_2_2",
                spot(4, [3.0487, -4.7401, 0.96149], [0.0, -95.0, 0.0]),
            ),
            ("cues", cues),
        ];
        self.slights = specs
            .into_iter()
            .map(|(key, args)| (key.to_owned(), self.get_slight(world, args, &illuminates)))
            .collect();

        let scene = Self::scene(world);
        let on_scene = [scene];
        let plight_specs = [
            // cocktail corner
            (8, 2, [4.0877 - 0.08, 3.5745, 2.2042]),
            // above bar #1
            (5, 0, [-4.1358 + 0.08, 1.9538, 2.2042]),
            (6, 1, [-4.1358 + 0.08, -1.281, 2.2042]),
            // above bar # 2
            (7, 3, [2.1875, -4.811 + 0.08, 2.1823]),
        ];
        self.plights = plight_specs
            .into_iter()
            .map(|(key, id, pos)| (key, self.get_plight(world, id, pos, &on_scene, None, None)))
            .collect();

        let table = scene.find(world, "table");
        self.dlights = vec![(
            // above bar #1
            0,
            self.get_dlight(world, 0, [0.0, -90.0, 0.0], &[table], None, None, false),
        )];

        self.lights_loaded = true;
    }

    /// `Environment.set_table_offset`.
    pub fn set_table_offset(&mut self, table: TableDims) {
        self.offset = [table.w / 2.0, table.l / 2.0, -table.height];
        self.table_w = table.w;
        self.table_l = table.l;
        self.lights_height = table.lights_height + table.height;
    }

    fn load_scenery(
        &self,
        world: &mut World,
        path: &std::path::Path,
        name: &str,
    ) -> Result<NodePath, LoadError> {
        let node = load_model(world, path)?;
        let scene = Self::scene(world);
        node.reparent_to(world, scene);
        node.set_pos(
            world,
            Vec3::new(
                self.offset[0] as f32,
                self.offset[1] as f32,
                self.offset[2] as f32,
            ),
        );
        node.set_name(world, name);
        Ok(node)
    }

    /// `Environment.load_room`.
    pub fn load_room(
        &mut self,
        world: &mut World,
        path: &std::path::Path,
    ) -> Result<NodePath, LoadError> {
        self.room = self.load_scenery(world, path, "room")?;
        self.room_loaded = true;
        Ok(self.room)
    }

    /// `Environment.load_floor`.
    pub fn load_floor(
        &mut self,
        world: &mut World,
        path: &std::path::Path,
    ) -> Result<NodePath, LoadError> {
        self.floor = self.load_scenery(world, path, "floor")?;
        self.floor_loaded = true;
        Ok(self.floor)
    }

    /// `Environment.unload_room`.
    pub fn unload_room(&mut self, world: &mut World) {
        if !self.room_loaded {
            return;
        }
        self.room.remove_node(world);
        self.room = NodePath::empty();
        self.room_loaded = false;
    }

    /// `Environment.unload_floor`.
    pub fn unload_floor(&mut self, world: &mut World) {
        if !self.floor_loaded {
            return;
        }
        self.floor.remove_node(world);
        self.floor = NodePath::empty();
        self.floor_loaded = false;
    }

    /// `Environment.unload_lights`.
    pub fn unload_lights(&mut self, world: &mut World) {
        Self::render(world).clear_light(world);

        if !self.lights_loaded {
            return;
        }

        self.alnp.remove_node(world);

        for (_, light) in self.slights.drain(..) {
            light.remove_node(world);
        }
        for (_, light) in self.plights.drain(..) {
            light.remove_node(world);
        }
        for (_, light) in self.dlights.drain(..) {
            light.remove_node(world);
        }

        self.lights_loaded = false;
    }

    /// `Environment.teardown`.
    pub fn teardown(&mut self, world: &mut World) {
        self.unload_room(world);
        self.unload_floor(world);
        self.unload_lights(world);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graphics(lights: bool, shader: bool) -> GraphicsConfig {
        GraphicsConfig {
            lights,
            shader,
            ..GraphicsConfig::default()
        }
    }

    #[test]
    fn directional_strength_follows_shader_and_lights() {
        assert_eq!(Environment::new(&graphics(true, true)).dlight_str, 3.0);
        assert_eq!(Environment::new(&graphics(true, false)).dlight_str, 1.0);
        assert_eq!(Environment::new(&graphics(false, false)).dlight_str, 3.0);
        assert_eq!(Environment::new(&graphics(false, true)).dlight_str, 3.0);
    }

    #[test]
    fn table_offset() {
        let mut env = Environment::new(&GraphicsConfig::default());
        env.set_table_offset(TableDims {
            w: 0.9906,
            l: 1.9812,
            height: 0.708,
            lights_height: 1.5,
        });
        assert_eq!(env.offset, [0.9906 / 2.0, 1.9812 / 2.0, -0.708]);
        assert_eq!(env.lights_height, 1.5 + 0.708);
    }
}
