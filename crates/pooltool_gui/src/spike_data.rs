//! Scene facts for the rendering spike, printed from a Python pooltool nine-ball
//! `System` (see `oracle/` for how reference data is produced).
//!
//! Generated once by `gen_spike_data.py` from the Python scene graph; the spike
//! hardcodes them so it needs no core crate yet. Quaternions are `[x, y, z, w]`
//! in Panda3D's frame.

pub const TABLE_W: f32 = 0.9906;
pub const TABLE_L: f32 = 1.9812;
pub const TABLE_HEIGHT: f32 = 0.708;

/// One ball: id (model file stem), center, and the net orientation of its model.
pub struct SpikeBall {
    pub id: &'static str,
    pub pos: [f32; 3],
    pub quat: [f32; 4],
}

pub const BALLS: &[SpikeBall] = &[
    SpikeBall {
        id: "1",
        pos: [0.49531978, 1.4859103, 0.028575],
        quat: [0.2606157, -0.56453574, -0.21725494, 0.7524488],
    },
    SpikeBall {
        id: "3",
        pos: [0.46669436, 1.5354428, 0.028575],
        quat: [0.1270075, 0.4221212, -0.29808524, 0.846657],
    },
    SpikeBall {
        id: "6",
        pos: [0.5239022, 1.5354441, 0.028575],
        quat: [-0.400395, 0.037610147, 0.87691313, 0.2632351],
    },
    SpikeBall {
        id: "2",
        pos: [0.5525078, 1.5849854, 0.028575],
        quat: [0.80977845, 0.21668082, -0.5319716, -0.119643405],
    },
    SpikeBall {
        id: "9",
        pos: [0.4953032, 1.5849836, 0.028575],
        quat: [-0.11906077, -0.7795219, 0.14805241, 0.5968673],
    },
    SpikeBall {
        id: "7",
        pos: [0.43809676, 1.5849992, 0.028575],
        quat: [-0.4168927, 0.8060821, -0.12797974, 0.40006664],
    },
    SpikeBall {
        id: "5",
        pos: [0.46669748, 1.6345196, 0.028575],
        quat: [-0.44609234, -0.09139046, 0.1818494, 0.871539],
    },
    SpikeBall {
        id: "4",
        pos: [0.52389777, 1.6345197, 0.028575],
        quat: [-0.7121152, 0.33389443, -0.06273109, 0.61438686],
    },
    SpikeBall {
        id: "8",
        pos: [0.49530897, 1.6840906, 0.028575],
        quat: [0.7579727, 0.11456682, -0.44214016, 0.4656865],
    },
    SpikeBall {
        id: "cue",
        pos: [0.84200996, 0.45567602, 0.028575],
        quat: [0.026572656, 0.37077588, 0.3972879, 0.83903605],
    },
];

/// Net transform of the cue stick model (`cue_stick_model`), with the stick 0.15 m drawn back.
pub const CUE_POS: [f32; 3] = [0.84200996, 0.27863428, 0.053896435];
pub const CUE_QUAT: [f32; 4] = [-0.03084356, -0.030843565, -0.7064337, 0.70643383];

/// `pooltool/ani/camera/states/*.json` plus one wide view of the room: `(name, cam_hpr, cam_pos, fixation_hpr, fixation_pos)`.
pub struct SpikeCameraState {
    pub name: &'static str,
    pub cam_hpr: [f32; 3],
    pub cam_pos: [f32; 3],
    pub fixation_hpr: [f32; 3],
    pub fixation_pos: [f32; 3],
}

pub const CAMERA_STATES: &[SpikeCameraState] = &[
    SpikeCameraState {
        name: "offcenter",
        cam_hpr: [90.0, 0.0, 0.0],
        cam_pos: [2.3037446, 0.0, 0.0],
        fixation_hpr: [236.4764, 0.0, -33.249542],
        fixation_pos: [0.38408196, 0.4452078, 0.028575],
    },
    SpikeCameraState {
        name: "overhead",
        cam_hpr: [90.0, 0.0, 0.0],
        cam_pos: [2.7021525, 0.0, 0.0],
        fixation_hpr: [360.0, 0.0, -90.0],
        fixation_pos: [0.4953, 0.9906, 0.028575],
    },
    SpikeCameraState {
        name: "overhead_zoom",
        cam_hpr: [90.0, 0.0, 0.0],
        cam_pos: [2.440384, 0.0, 0.0],
        fixation_hpr: [360.08722, 0.0, -90.0],
        fixation_pos: [0.49711534, 0.9921055, 0.028575],
    },
    SpikeCameraState {
        name: "rack",
        cam_hpr: [90.0, 0.0, 0.0],
        cam_pos: [0.6356099, 0.0, 0.0],
        fixation_hpr: [449.1177, 0.0, -8.9752865],
        fixation_pos: [0.49657145, 1.5977919, 0.028575],
    },
    SpikeCameraState {
        name: "side_pocket",
        cam_hpr: [90.0, 0.0, 0.0],
        cam_pos: [0.88777447, 0.0, 0.0],
        fixation_hpr: [539.94006, 0.0, -90.0],
        fixation_pos: [-0.06284356, 0.98964876, 0.028575],
    },
    SpikeCameraState {
        name: "corner_pocket",
        cam_hpr: [90.0, 0.0, 0.0],
        cam_pos: [0.88777447, 0.0, 0.0],
        fixation_hpr: [225.21422, 0.0, -90.0],
        fixation_pos: [-0.014271017, -0.015246783, 0.028575],
    },
    SpikeCameraState {
        name: "bar_floor",
        cam_hpr: [90.0, 0.0, 0.0],
        cam_pos: [2.2, 0.0, 0.0],
        fixation_hpr: [270.0, 0.0, -40.0],
        fixation_pos: [-3.0, 1.8, 0.0],
    },
    SpikeCameraState {
        name: "cue_spot",
        cam_hpr: [90.0, 0.0, 0.0],
        cam_pos: [2.5, 0.0, 0.0],
        fixation_hpr: [180.0, 0.0, -45.0],
        fixation_pos: [0.5, -3.8, 0.0],
    },
    SpikeCameraState {
        name: "room_wide",
        cam_hpr: [90.0, 0.0, 0.0],
        cam_pos: [4.0, 0.0, 0.0],
        fixation_hpr: [200.0, 0.0, -12.0],
        fixation_pos: [0.4953, 0.9906, 0.5],
    },
];
