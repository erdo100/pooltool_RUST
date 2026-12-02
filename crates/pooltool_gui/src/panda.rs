//! Panda3D conventions that pooltool's scene code relies on.
//!
//! pooltool places everything in Panda3D's coordinate system: right handed, **z
//! up**, **y forward**, meters. Bevy is right handed with **y up** and the camera
//! looking down **-z**. The scene is built in Panda coordinates under one root
//! entity ([`spawn_root`]) whose rotation maps them into Bevy's frame, so every
//! number from the Python code (positions, HPR angles, quaternions) is used as
//! is.
//!
//! glTF files are y up. panda3d-gltf rotates them into z up on load; here the
//! rotation is [`gltf_to_panda`], applied to the model's root entity. (The two
//! rotations cancel: a glTF mesh below the root is drawn exactly as stored.)

use bevy::prelude::*;

/// Marks the entity that maps Panda3D's frame into Bevy's. The Python
/// `render` node is this entity.
#[derive(Component, Debug, Default)]
pub struct PandaRoot;

/// The rotation that takes Panda3D coordinates `(x, y, z)` to Bevy's `(x, z, -y)`.
pub fn panda_to_bevy() -> Quat {
    Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)
}

/// The rotation panda3d-gltf applies to a glTF scene: y up to z up.
pub fn gltf_to_panda() -> Quat {
    Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)
}

/// A point in Panda3D's frame, seen in Bevy's world frame.
pub fn to_bevy(p: Vec3) -> Vec3 {
    panda_to_bevy() * p
}

/// `NodePath.setHpr(h, p, r)` in degrees: heading about +z, pitch about +x and
/// roll about +y, applied roll first, then pitch, then heading.
pub fn hpr_to_quat(h: f32, p: f32, r: f32) -> Quat {
    Quat::from_rotation_z(h.to_radians())
        * Quat::from_rotation_x(p.to_radians())
        * Quat::from_rotation_y(r.to_radians())
}

/// Spawns the root every Panda3D-framed entity hangs under.
pub fn spawn_root(commands: &mut Commands) -> Entity {
    commands
        .spawn((
            PandaRoot,
            Name::new("render"),
            Transform::from_rotation(panda_to_bevy()),
            Visibility::default(),
        ))
        .id()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_cancel_for_gltf() {
        let q = panda_to_bevy() * gltf_to_panda();
        assert!(q.angle_between(Quat::IDENTITY) < 1e-6);
    }

    #[test]
    fn panda_axes_map_to_bevy_axes() {
        assert!(to_bevy(Vec3::X).abs_diff_eq(Vec3::X, 1e-6));
        assert!(to_bevy(Vec3::Y).abs_diff_eq(Vec3::NEG_Z, 1e-6));
        assert!(to_bevy(Vec3::Z).abs_diff_eq(Vec3::Y, 1e-6));
    }

    #[test]
    fn hpr_matches_panda3d() {
        // Values taken from a Panda3D session: heading 90 turns +y into -x,
        // pitch 90 turns +y into +z, roll 90 turns +z into +x.
        let q = hpr_to_quat(90.0, 0.0, 0.0);
        assert!((q * Vec3::Y).abs_diff_eq(Vec3::NEG_X, 1e-6));
        let q = hpr_to_quat(0.0, 90.0, 0.0);
        assert!((q * Vec3::Y).abs_diff_eq(Vec3::Z, 1e-6));
        let q = hpr_to_quat(0.0, 0.0, 90.0);
        assert!((q * Vec3::Z).abs_diff_eq(Vec3::X, 1e-6));
    }
}
