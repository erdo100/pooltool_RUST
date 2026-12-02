//! Port of `pooltool/ani/environment.py`: the room, the floor and the lights.
//!
//! In Panda3D the lights are scene graph nodes and `setLight` switches them on
//! for a subtree. Here the two subtrees that matter (the room and floor, and
//! the table with everything on it) each get a [`LightRig`], which the model
//! loader copies into the materials of that subtree.

use bevy::prelude::*;

use crate::panda::{hpr_to_quat, to_bevy};
use crate::simplepbr::{GpuLight, LightRig, MAX_LIGHTS};

/// Which `setLight` set a model hangs under.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LightSet {
    /// `room` and `floor`: ambient, the four point lights, the six spotlights.
    Room,
    /// `table` and everything parented to it (balls, shadows, cue): ambient,
    /// the four point lights and the directional light.
    Table,
}

/// The two rigs, as a resource the model loader reads.
#[derive(Resource, Debug, Clone)]
pub struct EnvironmentLights {
    pub room: LightRig,
    pub table: LightRig,
}

impl EnvironmentLights {
    pub fn rig(&self, set: LightSet) -> &LightRig {
        match set {
            LightSet::Room => &self.room,
            LightSet::Table => &self.table,
        }
    }
}

/// Dimensions of the table the environment is built around (`Table.w`, `.l`,
/// `.height`).
#[derive(Debug, Clone, Copy)]
pub struct TableDims {
    pub w: f32,
    pub l: f32,
    pub height: f32,
}

/// `Environment`: strengths and colors of the lights, and the offset that
/// places the room and its lights around the table.
#[derive(Debug, Clone, Resource)]
pub struct Environment {
    pub slight_str: f32,
    pub slight_color: [f32; 3],
    pub plight_str: f32,
    pub plight_color: [f32; 3],
    pub dlight_str: f32,
    pub dlight_color: [f32; 3],
    /// `AmbientLight` strength (`a_str`).
    pub ambient_str: f32,
    /// `Environment.offset`: `(w / 2, l / 2, -height)`.
    pub offset: Vec3,
}

impl Environment {
    /// `Environment.__init__` and `set_table_offset` with the default settings
    /// (`shader` on, `lights` on).
    pub fn new(table: TableDims, lights: bool, shader: bool) -> Self {
        Self {
            slight_str: 4.0,
            slight_color: [0.8, 0.8, 0.6],
            plight_str: 4.0,
            plight_color: [0.8, 0.8, 0.6],
            dlight_str: if lights && !shader { 1.0 } else { 3.0 },
            dlight_color: [0.8, 0.8, 0.7],
            ambient_str: 0.1,
            offset: Vec3::new(table.w / 2.0, table.l / 2.0, -table.height),
        }
    }

    fn color(strength: f32, color: [f32; 3]) -> Vec3 {
        Vec3::new(color[0], color[1], color[2]) * strength
    }

    /// `Environment.get_slight`. `pos` is relative to the room, in Panda3D's
    /// frame; the light is returned in Bevy's world frame.
    fn spot(&self, pos: Vec3, hpr: [f32; 3], strength: Option<f32>, fov: f32) -> GpuLight {
        let color = Self::color(strength.unwrap_or(self.slight_str), self.slight_color);
        let forward = hpr_to_quat(hpr[0], hpr[1], hpr[2]) * Vec3::Y;
        GpuLight::spot(
            to_bevy(self.offset + pos),
            to_bevy(forward),
            color,
            // `slight.attenuation = (1, 0, 1)`
            Vec3::new(1.0, 0.0, 1.0),
            // The cutoff Panda3D hands the shader is the cosine of half the
            // lens' field of view.
            (fov.to_radians() / 2.0).cos(),
        )
    }

    /// `Environment.get_plight`.
    fn point(&self, pos: Vec3) -> GpuLight {
        GpuLight::point(
            to_bevy(self.offset + pos),
            Self::color(self.plight_str, self.plight_color),
            Vec3::new(1.0, 0.0, 1.0),
        )
    }

    /// `Environment.get_dlight`.
    fn directional(&self, hpr: [f32; 3]) -> GpuLight {
        let forward = hpr_to_quat(hpr[0], hpr[1], hpr[2]) * Vec3::Y;
        GpuLight::directional(
            to_bevy(forward),
            Self::color(self.dlight_str, self.dlight_color),
        )
    }

    /// The spotlights of `Environment.load_lights` (`self.slights`).
    pub fn spotlights(&self) -> Vec<GpuLight> {
        vec![
            // under bar #1
            self.spot(
                Vec3::new(-4.0343, 0.83994, 0.97004),
                [-90.0, -95.0, 0.0],
                Some(2.0),
                60.0,
            ),
            self.spot(
                Vec3::new(-4.0343, -1.78035, 0.97004),
                [-90.0, -95.0, 0.0],
                Some(2.0),
                60.0,
            ),
            self.spot(
                Vec3::new(-4.0343, 3.18681, 0.97004),
                [-90.0, -95.0, 0.0],
                Some(2.0),
                60.0,
            ),
            // under bar #2
            self.spot(
                Vec3::new(1.6281, -4.7401, 0.96149),
                [0.0, -95.0, 0.0],
                Some(2.0),
                60.0,
            ),
            self.spot(
                Vec3::new(3.0487, -4.7401, 0.96149),
                [0.0, -95.0, 0.0],
                Some(2.0),
                60.0,
            ),
            // cues: `fov=(30, 30)`
            self.spot(
                Vec3::new(0.068, -4.811 + 0.04, 2.2599 - 0.04),
                [0.0, -100.0, 0.0],
                None,
                30.0,
            ),
        ]
    }

    /// The point lights of `Environment.load_lights` (`self.plights`).
    pub fn point_lights(&self) -> Vec<GpuLight> {
        vec![
            // cocktail corner
            self.point(Vec3::new(4.0877 - 0.08, 3.5745, 2.2042)),
            // above bar #1
            self.point(Vec3::new(-4.1358 + 0.08, 1.9538, 2.2042)),
            self.point(Vec3::new(-4.1358 + 0.08, -1.281, 2.2042)),
            // above bar #2
            self.point(Vec3::new(2.1875, -4.811 + 0.08, 2.1823)),
        ]
    }

    /// The directional light of `Environment.load_lights` (`self.dlights`).
    pub fn directional_lights(&self) -> Vec<GpuLight> {
        vec![self.directional([0.0, -90.0, 0.0])]
    }

    /// `p3d_LightModel.ambient`.
    pub fn ambient(&self) -> Vec3 {
        Vec3::splat(self.ambient_str)
    }

    /// The two rigs `load_lights` creates, truncated to `max_lights`.
    pub fn rigs(&self, max_lights: u32) -> EnvironmentLights {
        let max = (max_lights as usize).min(MAX_LIGHTS);
        let mut room = self.point_lights();
        room.extend(self.spotlights());
        room.truncate(max);
        let mut table = self.point_lights();
        table.extend(self.directional_lights());
        table.truncate(max);
        EnvironmentLights {
            room: LightRig {
                ambient: self.ambient(),
                lights: room,
            },
            table: LightRig {
                ambient: self.ambient(),
                lights: table,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> Environment {
        Environment::new(
            TableDims {
                w: 0.9906,
                l: 1.9812,
                height: 0.708,
            },
            true,
            true,
        )
    }

    #[test]
    fn rigs_have_the_light_counts_of_the_python_scene() {
        let rigs = env().rigs(13);
        // 4 point + 6 spot, and 4 point + 1 directional.
        assert_eq!(rigs.room.lights.len(), 10);
        assert_eq!(rigs.table.lights.len(), 5);
        assert!((rigs.room.ambient - Vec3::splat(0.1)).length() < 1e-6);
    }

    #[test]
    fn max_lights_truncates() {
        assert_eq!(env().rigs(3).room.lights.len(), 3);
    }

    #[test]
    fn spotlight_matches_panda_dump() {
        // Values printed by a Python session for `slight_0`:
        // world_pos (-3.539, 1.8305, 0.262), forward (-0.0872, 0, -0.9962).
        let light = env().spotlights()[0];
        let pos = crate::panda::panda_to_bevy().inverse() * light.position.truncate();
        assert!((pos - Vec3::new(-3.539, 1.83054, 0.26204)).length() < 1e-3);
        let dir = crate::panda::panda_to_bevy().inverse() * light.spot_direction.truncate();
        assert!((dir - Vec3::new(-0.0871558, 0.0, -0.9961947)).length() < 1e-5);
        assert!((light.attenuation.w - 30f32.to_radians().cos()).abs() < 1e-6);
    }
}
