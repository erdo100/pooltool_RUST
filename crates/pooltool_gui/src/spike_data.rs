//! Scene facts for the rendering spike: the nine-ball rack of the look-parity
//! screens 3D-1 to 3D-8 (seed 7, `fixtures/gui/screens/index.json`). The net
//! orientation of a ball is `Quat(pos) * Quat(sphere)` of its
//! `initial_orientation` (`BallRender.set_orientation`).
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
        pos: [
            0.49531978368759155,
            1.4859102964401245,
            0.028574999421834946,
        ],
        quat: [
            -0.2606157064437866,
            0.5645356774330139,
            0.21725492179393768,
            -0.7524487972259521,
        ],
    },
    SpikeBall {
        id: "2",
        pos: [0.46669435501098633, 1.53544282913208, 0.028574999421834946],
        quat: [
            -0.12700754404067993,
            -0.42212119698524475,
            0.29808521270751953,
            -0.8466569781303406,
        ],
    },
    SpikeBall {
        id: "5",
        pos: [0.523902177810669, 1.5354441404342651, 0.028574999421834946],
        quat: [
            0.400395005941391,
            -0.03761013597249985,
            -0.8769131302833557,
            -0.26323506236076355,
        ],
    },
    SpikeBall {
        id: "7",
        pos: [0.5525078177452087, 1.584985375404358, 0.028574999421834946],
        quat: [
            0.8097784519195557,
            0.2166808545589447,
            -0.5319715142250061,
            -0.11964338272809982,
        ],
    },
    SpikeBall {
        id: "9",
        pos: [0.495303213596344, 1.5849835872650146, 0.028574999421834946],
        quat: [
            0.11906072497367859,
            0.7795218229293823,
            -0.14805243909358978,
            -0.5968675017356873,
        ],
    },
    SpikeBall {
        id: "4",
        pos: [0.4380967617034912, 1.5849992036819458, 0.028574999421834946],
        quat: [
            0.4168927073478699,
            -0.8060820698738098,
            0.1279798299074173,
            -0.40006664395332336,
        ],
    },
    SpikeBall {
        id: "3",
        pos: [
            0.46669748425483704,
            1.6345195770263672,
            0.028574999421834946,
        ],
        quat: [
            -0.4460923373699188,
            -0.09139043837785721,
            0.1818493753671646,
            0.8715389966964722,
        ],
    },
    SpikeBall {
        id: "6",
        pos: [0.5238977670669556, 1.6345196962356567, 0.028574999421834946],
        quat: [
            0.7121152281761169,
            -0.3338944613933563,
            0.06273109465837479,
            -0.6143868565559387,
        ],
    },
    SpikeBall {
        id: "8",
        pos: [0.4953089654445648, 1.6840906143188477, 0.028574999421834946],
        quat: [
            -0.7579726576805115,
            -0.11456689238548279,
            0.4421401917934418,
            -0.46568647027015686,
        ],
    },
    SpikeBall {
        id: "cue",
        pos: [0.842009961605072, 0.45567601919174194, 0.028574999421834946],
        quat: [
            -0.026572667062282562,
            -0.37077587842941284,
            -0.39728790521621704,
            -0.8390360474586487,
        ],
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
