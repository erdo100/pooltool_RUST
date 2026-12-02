//! Port of `pooltool/ani/camera/_camera.py`: the camera rig.
//!
//! The Python camera is two nodes: a *fixation* node (the point the camera
//! looks at and rotates about) and the *camera* node, a child of the fixation at
//! `(distance, 0, 0)` with `lookAt` pointing back at it. A `CameraState` is the
//! position and HPR of both. The same two entities exist here, in Panda3D's
//! frame under the table; Bevy's camera sits one level below, turned from
//! Panda's "look along +y, up is +z" to Bevy's "look along -z, up is +y".

pub mod _camera;
pub mod states;

use bevy::camera::{PerspectiveProjection, Projection, RenderTarget};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::prelude::*;

use crate::constants::{
    BACKGROUND_COLOR, CAMERA_FAR, CAMERA_NEAR, CAMERA_VFOV_DEGREES, MSAA_SAMPLES,
};
use crate::panda::{gltf_to_panda, hpr_to_quat};
use crate::simplepbr::SimplePbrTonemap;

/// `CameraState`: positions are meters, angles degrees, all in Panda3D's frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraState {
    pub cam_hpr: Vec3,
    pub cam_pos: Vec3,
    pub fixation_hpr: Vec3,
    pub fixation_pos: Vec3,
}

/// The `camera_fixation` node.
#[derive(Component, Debug, Default)]
pub struct CameraFixation;

/// The Panda3D `camera` node (child of the fixation).
#[derive(Component, Debug, Default)]
pub struct CameraNode;

/// The entities of a spawned rig.
#[derive(Debug, Clone, Copy)]
pub struct CameraRig {
    pub fixation: Entity,
    pub node: Entity,
    /// The entity that carries `Camera3d`.
    pub lens: Entity,
}

/// `Camera.load_state`: puts both nodes where the state says.
pub fn state_transforms(state: &CameraState) -> (Transform, Transform) {
    (
        Transform {
            translation: state.fixation_pos,
            rotation: hpr_to_quat(
                state.fixation_hpr.x,
                state.fixation_hpr.y,
                state.fixation_hpr.z,
            ),
            scale: Vec3::ONE,
        },
        Transform {
            translation: state.cam_pos,
            rotation: hpr_to_quat(state.cam_hpr.x, state.cam_hpr.y, state.cam_hpr.z),
            scale: Vec3::ONE,
        },
    )
}

/// The lens of `Camera.init` and `animate.Interface`: Panda3D's default
/// 30 degree vertical field of view with `setNear(0.02)`.
pub fn projection() -> Projection {
    Projection::Perspective(PerspectiveProjection {
        fov: CAMERA_VFOV_DEGREES.to_radians(),
        near: CAMERA_NEAR,
        far: CAMERA_FAR,
        ..default()
    })
}

/// Spawns the rig below `parent` (the table node) and the render settings of
/// pooltool's pipeline on the camera: a float framebuffer, 4x MSAA, the
/// simplepbr tonemapper instead of Bevy's, and `setBackgroundColor(0.04, ...)`.
pub fn spawn_rig(
    commands: &mut Commands,
    parent: Entity,
    state: &CameraState,
    target: Option<RenderTarget>,
) -> CameraRig {
    let (fixation_tf, node_tf) = state_transforms(state);
    let fixation = commands
        .spawn((
            CameraFixation,
            Name::new("camera_fixation"),
            fixation_tf,
            Visibility::default(),
        ))
        .id();
    let node = commands
        .spawn((
            CameraNode,
            Name::new("camera"),
            node_tf,
            Visibility::default(),
        ))
        .id();
    let mut lens = commands.spawn((
        Name::new("camera_lens"),
        Camera3d::default(),
        Camera {
            clear_color: ClearColorConfig::Custom(Color::linear_rgb(
                BACKGROUND_COLOR[0],
                BACKGROUND_COLOR[1],
                BACKGROUND_COLOR[2],
            )),
            ..default()
        },
        projection(),
        bevy::camera::Hdr,
        Tonemapping::None,
        DebandDither::Disabled,
        msaa(),
        SimplePbrTonemap::default(),
        Transform::from_rotation(gltf_to_panda()),
    ));
    if let Some(target) = target {
        lens.insert(target);
    }
    let lens = lens.id();
    commands.entity(parent).add_child(fixation);
    commands.entity(fixation).add_child(node);
    commands.entity(node).add_child(lens);
    CameraRig {
        fixation,
        node,
        lens,
    }
}

fn msaa() -> Msaa {
    match MSAA_SAMPLES {
        0 | 1 => Msaa::Off,
        2 => Msaa::Sample2,
        8 => Msaa::Sample8,
        _ => Msaa::Sample4,
    }
}
