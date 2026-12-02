//! Port of pooltool/ani/camera/_camera.py
//!
//! `Camera` and `CameraState`. The Python camera is two nodes: the Panda3D
//! `base.camera` node (here the node [`Camera::init`] creates under `render`,
//! with the lens as its child) and, after [`Camera::fixate`], a *fixation* node
//! that the camera node is re-parented to. Every number goes through `NodePath`,
//! so the `f32` drift of Panda's transforms is part of the behavior (tolerance
//! class `GuiF32`).
//!
//! Python's module singleton `cam = Camera()` is a slot of
//! [`Global`](crate::globals::Global) (`global.register(Camera::new())`, read
//! with `global.get::<Camera>()`; CONTRACT 2.11). The mouse stays in
//! `Global.mouse`; the `*_via_mouse` methods take the context for it.
//!
//! Quirks ported on purpose:
//!
//! * [`Camera::zoom`] moves the node and only then fails with `AttributeError`
//!   when the camera was never fixated (`_scale_fixation_object` reads
//!   `fixation_object`).
//! * [`Camera::load_state`] of a state without fixation on a fixated camera
//!   moves the node, then fails with `TypeError` (`setPos(None)`).
//! * [`Camera::rotate`] does not clamp theta; only [`Camera::rotate_via_mouse`]
//!   clamps it to [0, 90].
//! * `rotate_fine_sensitivity_y` is 0, so fine control never changes theta.

use std::path::Path;

use bevy::camera::{PerspectiveProjection, Projection};
use bevy::prelude::*;
use pooltool::compat::IndexMap;
use pooltool::compat::python::float_mod;
use pooltool::error::{Error, Result};
use pooltool::objects::table::datatypes::Table;
use pooltool::ptmath::compat::random;
use pooltool::ptmath::wiggle;
use pooltool::serialize::serializers::SerializeFormat;
use pooltool::serialize::{Fields, MapBuilder, Structure, Value, conversion, f64_of};

use crate::constants::{
    BACKGROUND_COLOR, CAMERA_FAR, CAMERA_NEAR, CAMERA_VFOV_DEGREES, MOVE_SENSITIVITY, MSAA_SAMPLES,
    ROTATE_FINE_SENSITIVITY_X, ROTATE_FINE_SENSITIVITY_Y, ROTATE_SENSITIVITY_X,
    ROTATE_SENSITIVITY_Y, ZOOM_SENSITIVITY,
};
use crate::globals::require_showbase;
use crate::panda::nodepath::Transparency;
use crate::panda::{Ctx, NodePath, gltf_to_panda};
use crate::simplepbr::SimplePbrTonemap;
use crate::utils::multiply_cw;

/// `Vec3D = tuple[float, float, float]`.
pub type Vec3D = [f64; 3];

/// The lens of `Camera.init` and `animate.Interface`: Panda3D's default 30
/// degree vertical field of view with `setNear(0.02)`.
pub fn projection() -> Projection {
    Projection::Perspective(PerspectiveProjection {
        fov: CAMERA_VFOV_DEGREES.to_radians(),
        near: CAMERA_NEAR,
        far: CAMERA_FAR,
        ..default()
    })
}

/// The multisampling of pooltool's pipeline (`simplepbr` `msaa_samples=4`).
pub fn msaa() -> Msaa {
    match MSAA_SAMPLES {
        0 | 1 => Msaa::Off,
        2 => Msaa::Sample2,
        8 => Msaa::Sample8,
        _ => Msaa::Sample4,
    }
}

fn to_vec3d(v: Vec3) -> Vec3D {
    [f64::from(v.x), f64::from(v.y), f64::from(v.z)]
}

fn to_vec3(v: Vec3D) -> Vec3 {
    Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32)
}

fn vec3d_value(v: &Vec3D) -> Value {
    Value::List(v.iter().map(|x| Value::Float(*x)).collect())
}

/// cattrs structures `tuple[float, float, float]` from a list of three numbers.
fn vec3d_of(v: &Value) -> Result<Vec3D> {
    let list = v
        .as_list()
        .ok_or_else(|| Error::Type(format!("'{}' object is not iterable", v.type_name())))?;
    if list.len() != 3 {
        return Err(Error::Value(format!(
            "Not enough values to unpack: expected 3, got {}",
            list.len()
        )));
    }
    Ok([f64_of(&list[0])?, f64_of(&list[1])?, f64_of(&list[2])?])
}

/// `CameraState` (frozen): position and HPR of the camera node and of the
/// fixation. The fixation fields are `None` for a camera that never fixated.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraState {
    pub cam_hpr: Vec3D,
    pub cam_pos: Vec3D,
    pub fixation_hpr: Option<Vec3D>,
    pub fixation_pos: Option<Vec3D>,
}

impl Structure for CameraState {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .raw("cam_hpr", vec3d_value(&self.cam_hpr))
            .raw("cam_pos", vec3d_value(&self.cam_pos))
            .raw(
                "fixation_hpr",
                self.fixation_hpr.as_ref().map_or(Value::Null, vec3d_value),
            )
            .raw(
                "fixation_pos",
                self.fixation_pos.as_ref().map_or(Value::Null, vec3d_value),
            )
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("CameraState", v, fmt)?;
        let wrap = |name: &str, e: Error| {
            Error::Structure(format!(
                "While structuring CameraState (1 sub-exception): Structuring class CameraState @ attribute {name}: {}: {}",
                e.python_name(),
                e.message()
            ))
        };
        let req = |name: &str| -> Result<Vec3D> {
            match f.raw(name) {
                None => Err(wrap(name, Error::Key(format!("'{name}'")))),
                Some(v) => vec3d_of(v).map_err(|e| wrap(name, e)),
            }
        };
        let opt = |name: &str| -> Result<Option<Vec3D>> {
            match f.raw(name) {
                None => Err(wrap(name, Error::Key(format!("'{name}'")))),
                Some(Value::Null) => Ok(None),
                Some(v) => vec3d_of(v).map(Some).map_err(|e| wrap(name, e)),
            }
        };
        Ok(CameraState {
            cam_hpr: req("cam_hpr")?,
            cam_pos: req("cam_pos")?,
            fixation_hpr: opt("fixation_hpr")?,
            fixation_pos: opt("fixation_pos")?,
        })
    }
}

impl CameraState {
    /// `to_json(path)`: `conversion.unstructure_to(self, path, fmt="json")`.
    pub fn to_json(&self, path: impl AsRef<Path>) -> Result<()> {
        conversion().unstructure_to(self, path, Some("json"))
    }

    /// `from_json(path)`: `conversion.structure_from(path, cls, fmt="json")`.
    pub fn from_json(path: impl AsRef<Path>) -> Result<CameraState> {
        conversion().structure_from(path, Some("json"))
    }

    /// `from_camera(camera)`: the node values are `f32`, widened to Python
    /// floats; the fixation fields are `None` unless the camera fixated.
    pub fn from_camera(camera: &Camera, world: &World) -> CameraState {
        CameraState {
            cam_hpr: to_vec3d(camera.node.get_hpr(world)),
            cam_pos: to_vec3d(camera.node.get_pos(world)),
            fixation_hpr: camera
                .fixated
                .then(|| to_vec3d(camera.fixation.get_hpr(world))),
            fixation_pos: camera
                .fixated
                .then(|| to_vec3d(camera.fixation.get_pos(world))),
        }
    }

    /// `random(table)`: a random camera state, within reason. Draws from the
    /// global legacy numpy generator (`np.random.rand()`) in Python's order.
    pub fn random(table: &Table) -> Result<CameraState> {
        fn rand(m: f64, big_m: f64) -> f64 {
            (big_m - m) * random::rand() + m
        }

        let w = table.w()?;
        let l = table.l()?;

        // The camera fixates on a point (fix_x, fix_y) that is within 1/4 the
        // table's width from the table's center
        let fix_rad = w / 4.0;
        let r = rand(0.0, fix_rad);
        let ang = rand(0.0, 2.0 * std::f64::consts::PI);
        let fix_x = r * ang.cos() + w / 2.0;
        let fix_y = r * ang.sin() + l / 2.0;

        // Rotate the camera about the fixation point such that it faces the
        // center, with some added variation (`np.rad2deg` multiplies by 180/pi).
        let deg = wiggle(
            ((l / 2.0 - fix_y).atan2(w / 2.0 - fix_x)) * (180.0 / std::f64::consts::PI) + 180.0,
            20.0,
        );

        // Keyword arguments are evaluated in order.
        let cam_hpr = [90.0, 0.0, rand(-10.0, 10.0)];
        let cam_pos = [rand(1.5, 3.0), 0.0, 0.0];
        let fixation_hpr = [deg, 0.0, rand(-45.0, -10.0)];
        Ok(CameraState {
            cam_hpr,
            cam_pos,
            fixation_hpr: Some(fixation_hpr),
            fixation_pos: Some([fix_x, fix_y, 0.0]),
        })
    }
}

/// Python's `min(a, b)`: `b` only when `b < a`.
fn py_min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// Python's `max(a, b)`: `b` only when `b > a`.
fn py_max(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

/// `Camera`. The fields are public: Python code assigns them from outside
/// (`Interface.close_scene` sets `fixation`, `fixation_object` and `fixated`).
#[derive(Debug, Clone)]
pub struct Camera {
    /// `self.node` (`base.camera`).
    pub node: NodePath,
    /// `self.lens` (`base.camLens`): the entity that carries `Camera3d`.
    pub lens: NodePath,
    /// `self.states`, in insertion order.
    pub states: IndexMap<String, CameraState>,
    /// `self.last_state`.
    pub last_state: Option<String>,
    /// `self.fixated`.
    pub fixated: bool,
    /// `self.fixation` (empty until [`Camera::fixate`]).
    pub fixation: NodePath,
    /// `self.fixation_object` (empty until [`Camera::fixate`]).
    pub fixation_object: NodePath,
}

impl Default for Camera {
    fn default() -> Self {
        Self::new()
    }
}

impl Camera {
    /// `Camera()`: nothing exists until [`Camera::init`].
    pub fn new() -> Camera {
        Camera {
            node: NodePath::empty(),
            lens: NodePath::empty(),
            states: IndexMap::new(),
            last_state: None,
            fixated: false,
            fixation: NodePath::empty(),
            fixation_object: NodePath::empty(),
        }
    }

    /// `init()` (`@require_showbase`): creates the camera node under `render`
    /// (Panda's `base.camera`) with the lens below it, in Panda's frame turned
    /// to Bevy's "look along -z". The render settings of pooltool's pipeline
    /// (float framebuffer, 4x MSAA, simplepbr tonemapper, background color
    /// 0.04) are components of the lens entity; `lens.setNear(0.02)` is part of
    /// [`projection`].
    pub fn init(&mut self, ctx: &mut Ctx) -> Result<()> {
        require_showbase(ctx.world(), "init")?;
        let render = ctx.global().render;
        self.node = render.attach_new_node(ctx.world(), "camera");
        let node_entity = self.node.entity().expect("a new node has an entity");
        let lens_entity = ctx
            .world()
            .spawn((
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
                bevy::core_pipeline::tonemapping::Tonemapping::None,
                bevy::core_pipeline::tonemapping::DebandDither::Disabled,
                msaa(),
                SimplePbrTonemap::default(),
                Transform::from_rotation(gltf_to_panda()),
                Visibility::default(),
                ChildOf(node_entity),
            ))
            .id();
        self.lens = NodePath::from_entity(lens_entity);
        self.states = IndexMap::new();
        self.last_state = None;
        self.fixated = false;
        Ok(())
    }

    /// `phi`: the angle about the z-axis where +x-axis is phi=0 and +y-axis is
    /// phi=90. `(fixation.getH() + 180) % 360`.
    pub fn phi(&self, world: &World) -> f64 {
        float_mod(f64::from(self.fixation.get_h(world)) + 180.0, 360.0).expect("360 is not zero")
    }

    /// `theta`: the zenith angle, where theta=-90 is south pole and theta=90 is
    /// north pole. `-fixation.getR()`.
    pub fn theta(&self, world: &World) -> f64 {
        -f64::from(self.fixation.get_r(world))
    }

    /// `state`: `CameraState.from_camera(self)`.
    pub fn state(&self, world: &World) -> CameraState {
        CameraState::from_camera(self, world)
    }

    /// `zoom(s)`: scales the node's position by `1 - s`, then the fixation
    /// object. Fails with `AttributeError` after the move when the camera never
    /// fixated.
    pub fn zoom(&self, world: &mut World, s: f64) -> Result<()> {
        let pos = self.node.get_pos(world);
        self.node
            .set_pos(world, multiply_cw(to_vec3d(pos), 1.0 - s));
        self._scale_fixation_object(world)
    }

    /// `zoom_via_mouse()`: zooms by the mouse movement of the current frame.
    pub fn zoom_via_mouse(&self, ctx: &mut Ctx) -> Result<()> {
        let dy = ctx
            .global()
            .mouse
            .with_touch(|mouse| f64::from(mouse.get_dy()));
        self.zoom(ctx.world(), -dy * ZOOM_SENSITIVITY)
    }

    /// `rotate(phi=None, theta=None)`: rotate about the fixation point. Fails
    /// with `AttributeError` for a camera that never fixated when an angle is
    /// given (`self.fixation` does not exist).
    pub fn rotate(&self, world: &mut World, phi: Option<f64>, theta: Option<f64>) -> Result<()> {
        if let Some(phi) = phi {
            self.require_fixation()?;
            self.fixation.set_h(world, (phi + 180.0) as f32);
        }
        if let Some(theta) = theta {
            self.require_fixation()?;
            self.fixation.set_r(world, (-theta) as f32);
        }
        Ok(())
    }

    /// `rotate_via_mouse(fine_control=False, theta_only=False)`: rotate about
    /// the fixation by the mouse movement of the current frame.
    pub fn rotate_via_mouse(
        &self,
        ctx: &mut Ctx,
        fine_control: bool,
        theta_only: bool,
    ) -> Result<()> {
        let (fx, fy) = if fine_control {
            (ROTATE_FINE_SENSITIVITY_X, ROTATE_FINE_SENSITIVITY_Y)
        } else {
            (ROTATE_SENSITIVITY_X, ROTATE_SENSITIVITY_Y)
        };

        let (dx, dy) = ctx
            .global()
            .mouse
            .with_touch(|mouse| (f64::from(mouse.get_dx()), f64::from(mouse.get_dy())));
        let dphi = -fx * dx;
        let dtheta = -fy * dy;

        self.require_fixation()?;
        let world = ctx.world();
        let mut theta = self.theta(world) + dtheta;
        let phi = self.phi(world) + dphi;

        theta = py_min(theta, 90.0);
        theta = py_max(theta, 0.0);

        if theta_only {
            self.rotate(world, None, Some(theta))
        } else {
            self.rotate(world, Some(phi), Some(theta))
        }
    }

    /// `move_fixation(pos)`: move the point that the camera is fixated upon.
    pub fn move_fixation(&self, world: &mut World, pos: Vec3D) -> Result<()> {
        self.require_fixation()?;
        self.fixation.set_pos(world, to_vec3(pos));
        Ok(())
    }

    /// `move_fixation_via_mouse()`: move the fixation by the mouse movement of
    /// the current frame.
    pub fn move_fixation_via_mouse(&self, ctx: &mut Ctx) -> Result<()> {
        let (dxp, dyp) = ctx
            .global()
            .mouse
            .with_touch(|mouse| (f64::from(mouse.get_dx()), f64::from(mouse.get_dy())));

        self.require_fixation()?;
        let world = ctx.world();
        let h = f64::from(self.fixation.get_h(world)) * std::f64::consts::PI / 180.0
            + std::f64::consts::PI / 2.0;
        let dx = dxp * h.cos() - dyp * h.sin();
        let dy = dxp * h.sin() + dyp * h.cos();

        let x = f64::from(self.fixation.get_x(world)) + dx * MOVE_SENSITIVITY;
        self.fixation.set_x(world, x as f32);
        let y = f64::from(self.fixation.get_y(world)) + dy * MOVE_SENSITIVITY;
        self.fixation.set_y(world, y as f32);
        Ok(())
    }

    /// `fixate(pos, node)`: creates the fixation for the camera, a child of
    /// `node`. The camera always looks at the fixation. A small sphere (Panda's
    /// `smiley.egg`, here a UV sphere of radius 1; the flat color hides its
    /// face) shows what the camera is fixated on.
    pub fn fixate(&mut self, world: &mut World, pos: Vec3D, node: NodePath) {
        self.fixation = node.attach_new_node(world, "camera_fixation");
        self.fixation.set_h(world, -90.0);

        // create the fixation object. The smile faces away from the camera.
        self.fixation_object = self.fixation.attach_new_node(world, "smiley");
        spawn_smiley(world, self.fixation_object);
        self.fixation_object.set_scale_all(world, 0.0025);
        self.fixation_object
            .set_transparency(world, Transparency::Alpha);
        self.fixation_object.set_alpha_scale(world, 0.4);
        self.fixation_object.set_h(world, -90.0);
        self.fixation_object
            .set_color(world, Vec4::new(1.0, 0.0, 0.0, 1.0));

        // Move 'head' up so you're not staring at the butt of the cue
        self.fixation.set_r(world, -10.0);

        // (`fixation_object.reparentTo(fixation)` is the attach above.)
        self.fixation.set_pos(world, to_vec3(pos));
        self.node.reparent_to(world, self.fixation);
        self.node.set_pos(world, Vec3::new(2.0, 0.0, 0.0));
        self.node.look_at_node(world, self.fixation);
        self.fixated = true;
    }

    /// `store_state(name, overwrite=False)`: stores the current camera state in
    /// `states`.
    pub fn store_state(&mut self, world: &World, name: &str, overwrite: bool) -> Result<()> {
        if self.states.contains_key(name) && !overwrite {
            return Err(Error::PoolTool(format!(
                "Camera :: '{name}' is already a camera state"
            )));
        }

        let state = self.state(world);
        self.states.insert(name.to_string(), state);
        self.last_state = Some(name.to_string());
        Ok(())
    }

    /// `load_saved_state(name, ok_if_not_exists=False)`: loads a named camera
    /// state found in `states`.
    pub fn load_saved_state(
        &self,
        world: &mut World,
        name: &str,
        ok_if_not_exists: bool,
    ) -> Result<()> {
        match self.states.get(name) {
            None if ok_if_not_exists => Ok(()),
            None => Err(Error::PoolTool(format!(
                "Camera :: '{name}' is not a camera state"
            ))),
            Some(state) => self.load_state(world, state),
        }
    }

    /// `load_state(camera_state)`: the node first, then (if fixated) the
    /// fixation. A state without fixation values on a fixated camera fails with
    /// `TypeError` after the node has moved.
    pub fn load_state(&self, world: &mut World, camera_state: &CameraState) -> Result<()> {
        self.node.set_pos(world, to_vec3(camera_state.cam_pos));
        self.node.set_hpr(world, to_vec3(camera_state.cam_hpr));

        if self.fixated {
            let none_error = || {
                Error::Type(
                    "Arguments must match one of: setPos(const LVecBase3f &pos)".to_string(),
                )
            };
            let pos = camera_state.fixation_pos.ok_or_else(none_error)?;
            self.fixation.set_pos(world, to_vec3(pos));
            let hpr = camera_state.fixation_hpr.ok_or_else(none_error)?;
            self.fixation.set_hpr(world, to_vec3(hpr));
        }
        Ok(())
    }

    /// `_scale_fixation_object()`: scales the focus marker so that it is always
    /// a constant size, regardless of how zoomed in or out the camera is.
    pub fn _scale_fixation_object(&self, world: &mut World) -> Result<()> {
        if self.fixation_object.is_empty() {
            return Err(Error::Attribute(
                "'Camera' object has no attribute 'fixation_object'".to_string(),
            ));
        }
        // `dist` is the distance from the camera to the focus object.
        let dist = f64::from(self.node.get_x(world));
        let s = 0.0012 * py_min(dist, 1.5);
        self.fixation_object.set_scale_all(world, s as f32);
        Ok(())
    }

    fn require_fixation(&self) -> Result<()> {
        if self.fixation.is_empty() {
            return Err(Error::Attribute(
                "'Camera' object has no attribute 'fixation'".to_string(),
            ));
        }
        Ok(())
    }
}

/// `loader.loadModel("smiley.egg")`: a sphere of radius 1 (tight bounds +-1).
/// Without render assets in the world (headless tests) the node stays a plain
/// node.
fn spawn_smiley(world: &mut World, node: NodePath) {
    let Some(entity) = node.entity() else { return };
    let mesh = Sphere::new(1.0).mesh().uv(32, 18);
    let Some(mut meshes) = world.get_resource_mut::<Assets<Mesh>>() else {
        return;
    };
    let mesh = meshes.add(mesh);
    let material = world
        .get_resource_mut::<Assets<StandardMaterial>>()
        .map(|mut materials| {
            materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.0, 0.0, 0.4),
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                ..default()
            })
        });
    let mut e = world.entity_mut(entity);
    e.insert(Mesh3d(mesh));
    if let Some(material) = material {
        e.insert(MeshMaterial3d(material));
    }
}
