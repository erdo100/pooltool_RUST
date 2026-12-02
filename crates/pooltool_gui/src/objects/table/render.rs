//! Port of pooltool/objects/table/render.py
//!
//! `TableRender` draws a table: the node `table` under `render/scene`, with the table
//! model (a real table, or the "null" plane scaled to the playing surface for the
//! tables without a model), the cushion edges and pockets as lines for the null
//! model, and the four collision planes cue avoidance tests the stick against.
//! `bounding_box()` measures the model for the off-table animation and the shadows.
//!
//! # Differences from the original
//!
//! * **Carom tables (deviation D1).** `BILLIARD` tables are drawn with the carom model
//!   of [`crate::carom`] instead of the null plane, as `port/settings.md` D.4 says: when
//!   [`uses_carom_model`] holds, `table` is the carom model's root like the root of a
//!   real table, no cushion lines are drawn, and `bounding_box()` measures the model
//!   without its lamp. With `graphics.table` off a billiard table is the null plane.
//! * **Settings.** Python reads the global `settings` at every call; the methods take
//!   the settings they read (`graphics.table`, `graphics.physical_based_rendering`,
//!   `graphics.debug`, `graphics.table_style`, `graphics.cloth`,
//!   `gameplay.cue_collision`).
//! * **3D lines.** `LineSegs` of the cushion edges and pockets are [`LineSegs3d`]: a
//!   `LineList` mesh with an unlit material. Bevy draws lines one pixel wide; Panda3D's
//!   `setThickness(3)` is not reproduced (open question of the handoff).
//! * **`set_shader_auto(True)`** has no counterpart: nothing in the port uses a
//!   shader generator, and `render.set_shader_off()` is a setting of the material.
//! * **Collision solids** are recorded as [`CollisionSolids`] on the hidden
//!   `CollisionNode` (G10 owns `panda::collide`).

use std::path::PathBuf;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use pooltool::compat::IndexMap;
use pooltool::config::Settings;
use pooltool::error::Error;
use pooltool::objects::table::datatypes::{Table, TableModelDescr, TableType};

use super::super::datatypes::{
    CollisionSolid, Render, RenderBase, RenderError, attach_collision_node,
};
use crate::carom::{CaromTable, load_carom_table, uses_carom_model};
use crate::globals::Global;
use crate::panda::NodePath;
use crate::panda::loader::load_model;
use crate::table_box::TableBox;

/// A 3D `LineSegs`: poly-lines made of `move_to` / `draw_to`, turned into a node
/// by [`LineSegs3d::create`], which empties the drawer like Panda's `create()`.
#[derive(Debug, Clone)]
pub struct LineSegs3d {
    color: [f32; 4],
    thickness: f32,
    strips: Vec<Vec<[f32; 3]>>,
}

impl Default for LineSegs3d {
    fn default() -> Self {
        Self::new()
    }
}

impl LineSegs3d {
    /// `LineSegs()`: white, one pixel.
    pub fn new() -> Self {
        Self {
            color: [1.0; 4],
            thickness: 1.0,
            strips: Vec::new(),
        }
    }

    /// `setThickness(thickness)`: recorded; Bevy draws one pixel (see the module docs).
    pub fn set_thickness(&mut self, thickness: f32) {
        self.thickness = thickness;
    }

    /// `thickness`.
    pub fn thickness(&self) -> f32 {
        self.thickness
    }

    /// `setColor(r, g, b)`.
    pub fn set_color(&mut self, r: f32, g: f32, b: f32) {
        self.color = [r, g, b, 1.0];
    }

    /// `moveTo(x, y, z)`: starts a new line.
    pub fn move_to(&mut self, x: f64, y: f64, z: f64) {
        self.strips.push(vec![[x as f32, y as f32, z as f32]]);
    }

    /// `drawTo(x, y, z)`: extends the current line.
    pub fn draw_to(&mut self, x: f64, y: f64, z: f64) {
        let p = [x as f32, y as f32, z as f32];
        match self.strips.last_mut() {
            Some(strip) => strip.push(p),
            None => self.strips.push(vec![p]),
        }
    }

    /// `create()` as `parent.attachNewNode(drawer.create())`: a node named `lines`
    /// that draws everything drawn since the last `create()`.
    pub fn create(&mut self, world: &mut World, parent: NodePath) -> NodePath {
        let strips = std::mem::take(&mut self.strips);
        let mut positions: Vec<[f32; 3]> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        for strip in &strips {
            let first = positions.len() as u32;
            positions.extend_from_slice(strip);
            for k in 1..strip.len() as u32 {
                indices.push(first + k - 1);
                indices.push(first + k);
            }
        }
        let mut mesh = Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::default());
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
        mesh.insert_indices(bevy::mesh::Indices::U32(indices));
        let node = parent.attach_new_node(world, "lines");
        let mesh = world.resource_mut::<Assets<Mesh>>().add(mesh);
        let color = Color::srgba(self.color[0], self.color[1], self.color[2], self.color[3]);
        let material = world
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color: color,
                unlit: true,
                ..default()
            });
        if let Some(e) = node.entity() {
            world
                .entity_mut(e)
                .insert((Mesh3d(mesh), MeshMaterial3d(material)));
        }
        node
    }
}

/// `TableRender`.
#[derive(Debug, Clone)]
pub struct TableRender {
    base: RenderBase,
    table: Table,
    /// `collision_nodes`: the collision planes by name (`cushion_ccapsule_<id>`).
    pub collision_nodes: IndexMap<String, NodePath>,
    /// The carom model when the table is drawn with it (deviation D1).
    carom: Option<CaromTable>,
}

impl TableRender {
    /// `TableRender(table)`.
    pub fn new(table: &Table) -> Self {
        Self {
            base: RenderBase::new(),
            table: table.copy(),
            collision_nodes: IndexMap::new(),
            carom: None,
        }
    }

    /// The table this render draws.
    pub fn table(&self) -> &Table {
        &self.table
    }

    /// `_uses_null_model`: whether the table is drawn as a bare playing surface
    /// instead of a real model.
    pub fn uses_null_model(&self, settings: &Settings) -> bool {
        match &self.table.model_descr {
            None => true,
            Some(descr) => *descr == TableModelDescr::null() || !settings.graphics.table,
        }
    }

    /// Whether the carom model is drawn (deviation D1).
    pub fn uses_carom(&self, settings: &Settings) -> bool {
        uses_carom_model(self.table.table_type, settings.graphics.table)
    }

    /// `_model_path()`.
    pub fn model_path(&self, settings: &Settings) -> Result<PathBuf, RenderError> {
        let pbr = settings.graphics.physical_based_rendering;
        if self.uses_null_model(settings) {
            return Ok(TableModelDescr::null().get_path(pbr)?);
        }
        let descr = self
            .table
            .model_descr
            .as_ref()
            .expect("a table without a model uses the null model");
        Ok(descr.get_path(pbr)?)
    }

    fn scene(world: &World) -> Result<NodePath, RenderError> {
        let render = world
            .get_resource::<Global>()
            .ok_or_else(|| RenderError::Setup("no Global: the runtime is missing".into()))?
            .render;
        let scene = render.find(world, "scene");
        if scene.is_empty() {
            return Err(RenderError::Setup(
                "render/scene does not exist: attach it first".into(),
            ));
        }
        Ok(scene)
    }

    /// `_load_model()`: the table model, scaled to the table's dimensions when it
    /// is the null plane.
    fn load_model(&self, world: &mut World, settings: &Settings) -> Result<NodePath, RenderError> {
        let model = load_model(world, &self.model_path(settings)?)?;
        if self.uses_null_model(settings) {
            let (w, l) = (self.table.w()?, self.table.l()?);
            model.set_scale(world, Vec3::new(w as f32, l as f32, 1.0));
        }
        Ok(model)
    }

    /// `init_table()`.
    pub fn init_table(
        &mut self,
        world: &mut World,
        settings: &Settings,
    ) -> Result<(), RenderError> {
        let scene = Self::scene(world)?;
        let node = if self.uses_carom(settings) {
            // Deviation D1: the root of the carom model is the table, like a real table.
            let carom = load_carom_table(
                world,
                settings.graphics.table_style,
                settings.graphics.cloth,
            )?;
            carom.model.reparent_to(world, scene);
            carom.model.set_name(world, "table");
            self.carom = Some(carom);
            carom.model
        } else {
            let model = self.load_model(world, settings)?;
            if self.uses_null_model(settings) {
                // Rectangular playing surface (not a real table)
                let node = scene.attach_new_node(world, "table");
                model.reparent_to(world, node);
                node
            } else {
                // Real table
                model.reparent_to(world, scene);
                model.set_name(world, "table");
                model
            }
        };

        self.base.nodes.insert("table".into(), node);
        self.collision_nodes = IndexMap::new();
        Ok(())
    }

    /// `bounding_box()`: the table model's outer extent, with the floor at the
    /// table's height below. The model is loaded and measured, then removed again
    /// (Python measures a copy that is never attached).
    pub fn bounding_box(
        &self,
        world: &mut World,
        settings: &Settings,
    ) -> Result<TableBox, RenderError> {
        let (w, l, height) = (self.table.w()?, self.table.l()?, self.table.height);
        if self.uses_carom(settings) {
            let carom = load_carom_table(
                world,
                settings.graphics.table_style,
                settings.graphics.cloth,
            )?;
            let table_box = carom.table_box(world, w, l, height);
            carom.model.remove_node(world);
            return table_box
                .ok_or_else(|| RenderError::Setup("the carom table model has no geometry".into()));
        }
        let model = self.load_model(world, settings)?;
        let bounds = tight_bounds_in_parent(world, model);
        model.remove_node(world);
        let (low, high) =
            bounds.ok_or_else(|| RenderError::Setup("the table model has no geometry".into()))?;
        Ok(TableBox {
            w,
            l,
            x_min: f64::from(low.x),
            x_max: f64::from(high.x),
            y_min: f64::from(low.y),
            y_max: f64::from(high.y),
            top: f64::from(high.z),
            floor: -height,
        })
    }

    /// `init_bounding_box()`: draws the edges of the table's bounding box, for
    /// debugging. The box is what an off-table ball is animated against (see
    /// `off_table`), so this shows where its rail landings and floor bounces come from.
    pub fn init_bounding_box(
        &mut self,
        world: &mut World,
        settings: &Settings,
    ) -> Result<(), RenderError> {
        let b = self.bounding_box(world, settings)?;
        let mut drawer = LineSegs3d::new();
        drawer.set_thickness(2.0);
        drawer.set_color(1.0, 0.5, 0.0);

        let xs = [b.x_min, b.x_max];
        let ys = [b.y_min, b.y_max];
        let zs = [b.floor, b.top];
        for z in zs {
            drawer.move_to(xs[0], ys[0], z);
            drawer.draw_to(xs[1], ys[0], z);
            drawer.draw_to(xs[1], ys[1], z);
            drawer.draw_to(xs[0], ys[1], z);
            drawer.draw_to(xs[0], ys[0], z);
        }
        for x in xs {
            for y in ys {
                drawer.move_to(x, y, zs[0]);
                drawer.draw_to(x, y, zs[1]);
            }
        }

        let table = self.get_node("table")?;
        let node = drawer.create(world, table);
        node.set_light_off(world);
        node.set_depth_test(world, false);
        node.set_bin(world, "fixed", 0);
        self.base.nodes.insert("bounding_box".into(), node);
        Ok(())
    }

    /// `init_collisions()`: four planes, each with its normal facing into the table
    /// (for the cushion ids see
    /// <https://ekiefl.github.io/2020/12/20/pooltool-alg/#ball-cushion-collision-times>).
    /// Returns the last collision node, or `None` when cue collision is off.
    pub fn init_collisions(
        &mut self,
        world: &mut World,
        settings: &Settings,
    ) -> Result<Option<NodePath>, RenderError> {
        if !settings.gameplay.cue_collision {
            return Ok(None);
        }

        if !matches!(
            self.table.table_type,
            TableType::BILLIARD | TableType::POCKET | TableType::SNOOKER
        ) {
            return Err(Error::NotImplemented(String::new()).into());
        }

        let (cx, cy) = self.table.center()?;
        let table_center = [cx, cy, 0.0];
        let table_node = self.get_node("table")?;
        let mut last = None;
        for cushion_id in ["3", "9", "12", "18"] {
            let cushion = self
                .table
                .cushion_segments
                .linear
                .get(cushion_id)
                .ok_or_else(|| Error::Key(format!("'{cushion_id}'")))?;

            let [x1, y1, z1] = cushion.p1;
            let [n1, n2, n3] = cushion.get_normal_xy(&table_center);

            let collision_node = attach_collision_node(
                world,
                table_node,
                &format!("cushion_cplane_{cushion_id}"),
                vec![CollisionSolid::Plane {
                    normal: Vec3::new(n1 as f32, n2 as f32, n3 as f32),
                    point: Vec3::new(x1 as f32, y1 as f32, z1 as f32),
                }],
            );

            self.collision_nodes
                .insert(format!("cushion_ccapsule_{cushion_id}"), collision_node);

            if settings.graphics.debug {
                collision_node.show(world);
            }
            last = Some(collision_node);
        }
        Ok(last)
    }

    /// `Global.render.find("scene").find("table")`.
    fn scene_table(&self, world: &World) -> Result<NodePath, RenderError> {
        let table = Self::scene(world)?.find(world, "table");
        if table.is_empty() {
            return Err(RenderError::Setup(
                "render/scene/table does not exist".into(),
            ));
        }
        Ok(table)
    }

    /// `init_cushion_line(cushion_id)`.
    pub fn init_cushion_line(
        &mut self,
        world: &mut World,
        drawer: &mut LineSegs3d,
        cushion_id: &str,
    ) -> Result<(), RenderError> {
        let cushion = self
            .table
            .cushion_segments
            .linear
            .get(cushion_id)
            .ok_or_else(|| Error::Key(format!("'{cushion_id}'")))?;

        drawer.move_to(cushion.p1[0], cushion.p1[1], cushion.p1[2]);
        drawer.draw_to(cushion.p2[0], cushion.p2[1], cushion.p2[2]);
        let table = self.scene_table(world)?;
        let node = drawer.create(world, table);
        self.base
            .nodes
            .insert(format!("cushion_{cushion_id}"), node);
        Ok(())
    }

    /// `init_cushion_circle(cushion_id)`.
    pub fn init_cushion_circle(
        &mut self,
        world: &mut World,
        drawer: &mut LineSegs3d,
        cushion_id: &str,
    ) -> Result<(), RenderError> {
        let cushion = self
            .table
            .cushion_segments
            .circular
            .get(cushion_id)
            .ok_or_else(|| Error::Key(format!("'{cushion_id}'")))?;

        let radius = cushion.radius;
        let [center_x, center_y, center_z] = cushion.center;
        let height = center_z;

        draw_arc(
            drawer,
            (center_x, center_y, height),
            radius,
            cushion.arc_start,
            cushion.arc_span,
            30,
        );
        let table = self.scene_table(world)?;
        let node = drawer.create(world, table);
        self.base
            .nodes
            .insert(format!("cushion_{cushion_id}"), node);
        Ok(())
    }

    /// `init_cushion_edges()`.
    pub fn init_cushion_edges(
        &mut self,
        world: &mut World,
        drawer: &mut LineSegs3d,
    ) -> Result<(), RenderError> {
        let linear: Vec<String> = self.table.cushion_segments.linear.keys().cloned().collect();
        for cushion_id in linear {
            self.init_cushion_line(world, drawer, &cushion_id)?;
        }
        let circular: Vec<String> = self
            .table
            .cushion_segments
            .circular
            .keys()
            .cloned()
            .collect();
        for cushion_id in circular {
            self.init_cushion_circle(world, drawer, &cushion_id)?;
        }
        Ok(())
    }

    /// `init_pocket(pocket_id)`.
    pub fn init_pocket(
        &mut self,
        world: &mut World,
        drawer: &mut LineSegs3d,
        pocket_id: &str,
    ) -> Result<(), RenderError> {
        let pocket = self
            .table
            .pockets
            .get(pocket_id)
            .ok_or_else(|| Error::Key(format!("'{pocket_id}'")))?;
        draw_circle(
            drawer,
            (pocket.center[0], pocket.center[1], pocket.center[2]),
            pocket.radius,
            100,
        );
        let table = self.scene_table(world)?;
        let node = drawer.create(world, table);
        self.base.nodes.insert(format!("pocket_{pocket_id}"), node);
        Ok(())
    }

    /// `init_pockets()`.
    pub fn init_pockets(
        &mut self,
        world: &mut World,
        drawer: &mut LineSegs3d,
    ) -> Result<(), RenderError> {
        let ids: Vec<String> = self.table.pockets.keys().cloned().collect();
        for pocket_id in ids {
            self.init_pocket(world, drawer, &pocket_id)?;
        }
        Ok(())
    }

    /// `render()`: the table, and for the null model its cushion edges and pockets,
    /// the collision planes of cue avoidance and, in debug mode, the bounding box.
    pub fn render(&mut self, world: &mut World, settings: &Settings) -> Result<(), RenderError> {
        self.base.rendered = true;

        // draw table as rectangle
        self.init_table(world, settings)?;

        if self.uses_null_model(settings) && !self.uses_carom(settings) {
            // draw cushion_segments as edges
            let mut cushion_drawer = LineSegs3d::new();
            cushion_drawer.set_thickness(3.0);
            cushion_drawer.set_color(1.0, 1.0, 1.0);

            self.init_cushion_edges(world, &mut cushion_drawer)?;

            // draw pockets as unfilled circles
            let mut pocket_drawer = LineSegs3d::new();
            pocket_drawer.set_thickness(3.0);
            pocket_drawer.set_color(1.0, 1.0, 1.0);
            self.init_pockets(world, &mut pocket_drawer)?;
        }

        self.init_collisions(world, settings)?;

        if settings.graphics.debug {
            self.init_bounding_box(world, settings)?;
        }
        Ok(())
    }

    /// `remove_nodes()`.
    pub fn remove_nodes(&mut self, world: &mut World) {
        self.carom = None;
        self.base.remove_nodes(world);
    }

    /// The carom model of a billiard table, when it is drawn (the lamp switch).
    pub fn carom(&self) -> Option<&CaromTable> {
        self.carom.as_ref()
    }

    /// `set_object_state_as_render_state()`: `NotImplementedError`.
    pub fn set_object_state_as_render_state(&self) -> Result<(), RenderError> {
        Err(Error::NotImplemented(
            "Can't call set_object_state_as_render_state for class 'TableRender'".into(),
        )
        .into())
    }

    /// `set_render_state_as_object_state()`: `NotImplementedError`.
    pub fn set_render_state_as_object_state(&self) -> Result<(), RenderError> {
        Err(Error::NotImplemented(
            "Can't call set_render_state_as_object_state for class 'TableRender'".into(),
        )
        .into())
    }
}

/// `getTightBounds()` as Panda3D returns it: the box around the geometry in the
/// frame of the node's parent, so the node's own transform (the scale of the null
/// plane) is included. [`NodePath::get_tight_bounds`] measures in the node's own
/// frame; the box of its corners through the node's matrix is the same box for
/// the translations and scales a model root gets.
fn tight_bounds_in_parent(world: &World, node: NodePath) -> Option<(Vec3, Vec3)> {
    let (min, max) = node.get_tight_bounds(world)?;
    let m = node.get_mat(world);
    let mut low = Vec3::splat(f32::INFINITY);
    let mut high = Vec3::splat(f32::NEG_INFINITY);
    for corner in 0..8 {
        let p = Vec3::new(
            if corner & 1 == 0 { min.x } else { max.x },
            if corner & 2 == 0 { min.y } else { max.y },
            if corner & 4 == 0 { min.z } else { max.z },
        );
        let q = m.transform_point3(p);
        low = low.min(q);
        high = high.max(q);
    }
    Some((low, high))
}

/// `draw_circle(drawer, center, radius, num_points)`.
pub fn draw_circle(
    drawer: &mut LineSegs3d,
    center: (f64, f64, f64),
    radius: f64,
    num_points: usize,
) {
    draw_arc(
        drawer,
        center,
        radius,
        0.0,
        2.0 * std::f64::consts::PI,
        num_points,
    )
}

/// `draw_arc(drawer, center, radius, start, span, num_points)`: line pieces over
/// `np.linspace(start, start + span, num_points)`.
pub fn draw_arc(
    drawer: &mut LineSegs3d,
    center: (f64, f64, f64),
    radius: f64,
    start: f64,
    span: f64,
    num_points: usize,
) {
    let (center_x, center_y, height) = center;

    // np.linspace(start, start + span, num_points)
    let stop = start + span;
    let step = (stop - start) / (num_points as f64 - 1.0);
    let thetas: Vec<f64> = (0..num_points)
        .map(|i| {
            if i == num_points - 1 {
                stop
            } else {
                i as f64 * step + start
            }
        })
        .collect();
    for i in 1..thetas.len() {
        let (curr_theta, prev_theta) = (thetas[i], thetas[i - 1]);

        let x_prev = center_x + radius * prev_theta.cos();
        let y_prev = center_y + radius * prev_theta.sin();
        drawer.move_to(x_prev, y_prev, height);

        let x_curr = center_x + radius * curr_theta.cos();
        let y_curr = center_y + radius * curr_theta.sin();
        drawer.draw_to(x_curr, y_curr, height);
    }
}

impl Render for TableRender {
    fn base(&self) -> &RenderBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut RenderBase {
        &mut self.base
    }

    /// `get_render_state()`: `NotImplementedError`, a table has no render state.
    fn get_render_state(&self, _world: &World) -> Result<(f32, f32, f32), RenderError> {
        Err(
            Error::NotImplemented("Can't call get_render_state for class 'TableRender'".into())
                .into(),
        )
    }
}
