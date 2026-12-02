//! Port of pooltool/ani/camera/__init__.py
//!
//! Exports `Camera`, `CameraState` and `camera_states`; the global `cam` is the
//! [`Camera`] slot of `Global`. Below them the rig of the rendering spike
//! ([`spawn_rig`]), which G11 retires.
//!
//! The spike rig: //! The Python camera is two nodes: a *fixation* node (the point the camera
//! looks at and rotates about) and the *camera* node, a child of the fixation at
//! `(distance, 0, 0)` with `lookAt` pointing back at it. A `CameraState` is the
//! position and HPR of both. The same two entities exist here, in Panda3D's
//! frame under the table; Bevy's camera sits one level below, turned from
//! Panda's "look along +y, up is +z" to Bevy's "look along -z, up is +y".

pub mod _camera;
pub mod states;

pub use _camera::{Camera, CameraState, Vec3D, msaa, projection};
pub use states::{camera_states, load_camera_states};

use bevy::camera::RenderTarget;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::prelude::*;

use crate::constants::BACKGROUND_COLOR;
use crate::panda::{gltf_to_panda, hpr_to_quat};
use crate::simplepbr::SimplePbrTonemap;

/// The spike's `CameraState`: single precision vectors for [`spawn_rig`]. The
/// real `CameraState` is [`_camera::CameraState`]; G11 retires this type with
/// the spike scene.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpikeRigState {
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
pub fn state_transforms(state: &SpikeRigState) -> (Transform, Transform) {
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

/// Spawns the rig below `parent` (the table node) and the render settings of
/// pooltool's pipeline on the camera: a float framebuffer, 4x MSAA, the
/// simplepbr tonemapper instead of Bevy's, and `setBackgroundColor(0.04, ...)`.
pub fn spawn_rig(
    commands: &mut Commands,
    parent: Entity,
    state: &SpikeRigState,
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
        bevy::prelude::Camera {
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
