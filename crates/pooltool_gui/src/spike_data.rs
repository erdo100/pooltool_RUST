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
    SpikeBall { id: "1", pos: [0.49531977329149046, 1.485910280600168, 0.028575], quat: [0.260615694202073, -0.5645357370265964, -0.2172549363856907, 0.7524487717921126] },
    SpikeBall { id: "3", pos: [0.46669436618988547, 1.535442830683678, 0.028575], quat: [0.12700749576779524, 0.4221211830044382, -0.2980852315282651, 0.8466569539208119] },
    SpikeBall { id: "6", pos: [0.5239021939247331, 1.535444126810331, 0.028575], quat: [-0.4003950198816824, 0.037610148647328506, 0.8769131021236841, 0.26323509662750116] },
    SpikeBall { id: "2", pos: [0.5525077960573773, 1.5849853923031845, 0.028575], quat: [0.8097784481362819, 0.21668082233027286, -0.5319715613656093, -0.11964340377349472] },
    SpikeBall { id: "9", pos: [0.49530320172050757, 1.5849836338002101, 0.028575], quat: [-0.11906076937627261, -0.7795219079313782, 0.14805241375396586, 0.5968673311818786] },
    SpikeBall { id: "7", pos: [0.4380967752368989, 1.5849991534487924, 0.028575], quat: [-0.4168926925109807, 0.8060821043215528, -0.1279797397435476, 0.40006663224849925] },
    SpikeBall { id: "5", pos: [0.4666974738540367, 1.6345196246516873, 0.028575], quat: [-0.4460923445510842, -0.0913904617259002, 0.18184941184872655, 0.8715389807970243] },
    SpikeBall { id: "4", pos: [0.523897759224817, 1.6345196940390834, 0.028575], quat: [-0.712115236886881, 0.33389441845591034, -0.06273108704889635, 0.6143868630066845] },
    SpikeBall { id: "8", pos: [0.49530896251862383, 1.6840905681711307, 0.028575], quat: [0.7579727087831032, 0.11456681716452952, -0.44214015210250185, 0.4656864857858461] },
    SpikeBall { id: "cue", pos: [0.8420099649197473, 0.4556760207803402, 0.028575], quat: [0.0265726558223128, 0.3707758917064757, 0.39728791537109953, 0.8390360209144199] },
];

/// Net transform of the cue stick model (`cue_stick_model`), with the stick 0.15 m drawn back.
pub const CUE_POS: [f32; 3] = [0.842009961605072, 0.27863427996635437, 0.05389643460512161];
pub const CUE_QUAT: [f32; 4] = [-0.030843559890369292, -0.030843564547617316, -0.7064337189824642, 0.7064338256509882];

/// `pooltool/ani/camera/states/*.json` plus one wide view of the room: `(name, cam_hpr, cam_pos, fixation_hpr, fixation_pos)`.
pub struct SpikeCameraState {
    pub name: &'static str,
    pub cam_hpr: [f32; 3],
    pub cam_pos: [f32; 3],
    pub fixation_hpr: [f32; 3],
    pub fixation_pos: [f32; 3],
}

pub const CAMERA_STATES: &[SpikeCameraState] = &[
    SpikeCameraState { name: "offcenter", cam_hpr: [90.0, 0.0, 0.0], cam_pos: [2.3037445545196533, 0.0, 0.0], fixation_hpr: [236.4763946533203, 0.0, -33.249542236328125], fixation_pos: [0.38408195972442627, 0.445207804441452, 0.028574999421834946] },
    SpikeCameraState { name: "overhead", cam_hpr: [90.0, 0.0, 0.0], cam_pos: [2.7021524906158447, 0.0, 0.0], fixation_hpr: [360.0, 0.0, -90.0], fixation_pos: [0.4953, 0.9906, 0.028575] },
    SpikeCameraState { name: "rack", cam_hpr: [90.0, 0.0, 0.0], cam_pos: [0.6356099247932434, 0.0, 0.0], fixation_hpr: [449.1177062988281, 0.0, -8.975286483764648], fixation_pos: [0.49657145142555237, 1.5977919101715088, 0.028574999421834946] },
    SpikeCameraState { name: "side_pocket", cam_hpr: [90.0, 0.0, 0.0], cam_pos: [0.8877744674682617, 0.0, 0.0], fixation_hpr: [539.9400634765625, 0.0, -90.0], fixation_pos: [-0.06284356117248535, 0.9896487593650818, 0.028574999421834946] },
    SpikeCameraState { name: "corner_pocket", cam_hpr: [90.0, 0.0, 0.0], cam_pos: [0.8877744674682617, 0.0, 0.0], fixation_hpr: [225.21421813964844, 0.0, -90.0], fixation_pos: [-0.014271017163991928, -0.015246783383190632, 0.028574999421834946] },
    SpikeCameraState { name: "bar_floor", cam_hpr: [90.0, 0.0, 0.0], cam_pos: [2.2, 0.0, 0.0], fixation_hpr: [270.0, 0.0, -40.0], fixation_pos: [-3.0, 1.8, 0.0] },
    SpikeCameraState { name: "cue_spot", cam_hpr: [90.0, 0.0, 0.0], cam_pos: [2.5, 0.0, 0.0], fixation_hpr: [180.0, 0.0, -45.0], fixation_pos: [0.5, -3.8, 0.0] },
    SpikeCameraState { name: "room_wide", cam_hpr: [90.0, 0.0, 0.0], cam_pos: [4.0, 0.0, 0.0], fixation_hpr: [200.0, 0.0, -12.0], fixation_pos: [0.4953, 0.9906, 0.5] },
];
