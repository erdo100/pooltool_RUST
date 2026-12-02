//! The procedural carom table.
//!
//! Port of `Private/Table/PtCaromTableBuilder.cpp` of pooltool_unreal. Everything is in
//! centimetres in the builder frame of [`crate::mesh`]: x along the table (pooltool's y), y
//! across (pooltool's x), the cloth at `z = 0`, the floor at `z = -100 * height`.
//!
//! Exact from the geometry: the playing surface (`0..100 l` by `0..100 w`), the cushion
//! profile swept around it with mitred corners, the rail top height, the table height, the
//! diamonds' positions along the rails and the lamp height. Everything else comes from the
//! style.

use std::f64::consts::SQRT_2;
use std::ops::{Index, IndexMut};

use crate::geometry::TableGeometry;
use crate::mesh::*;
use crate::style::*;

/// Thickness of the apron's wall (cm); its inside is closed by the underside.
const APRON_WALL: f64 = 3.0;
/// Height of the floor plates, levellers and pads (cm).
const FOOT_HEIGHT: f64 = 2.0;

/// All parts of one table.
#[derive(Clone, Debug)]
pub struct TableMesh {
    pub parts: Vec<Section>,
}

impl Default for TableMesh {
    fn default() -> Self {
        TableMesh {
            parts: vec![Section::default(); PART_COUNT],
        }
    }
}

impl Index<Part> for TableMesh {
    type Output = Section;
    fn index(&self, part: Part) -> &Section {
        &self.parts[part.index()]
    }
}

impl IndexMut<Part> for TableMesh {
    fn index_mut(&mut self, part: Part) -> &mut Section {
        &mut self.parts[part.index()]
    }
}

impl TableMesh {
    pub fn num_triangles(&self) -> usize {
        self.parts.iter().map(Section::num_triangles).sum()
    }

    /// Bounds of the non-empty parts in `parts`.
    pub fn bounds_of(&self, parts: &[Part]) -> Option<Bounds> {
        parts
            .iter()
            .filter_map(|p| self[*p].bounds())
            .reduce(Bounds::add)
    }
}

/// The built table and where its main features are, for placing things and for tests.
#[derive(Clone, Debug)]
pub struct CaromBuild {
    pub mesh: TableMesh,
    /// Centre of every diamond's top, in order: long rails (both), then short rails.
    pub diamonds: Vec<V3>,
    /// Points where the base stands on the floor.
    pub floor_contacts: Vec<V3>,
    /// The cushion profile used, in cm (distance outwards, height).
    pub cushion_profile: Vec<V2>,
    pub rail_top_z: f64,
    pub apron_bottom_z: f64,
    pub floor_z: f64,
    /// Lowest point of the lamp (its light-emitting side).
    pub lamp_z: f64,
    /// Diamonds' distance outside the cushion line.
    pub diamond_offset: f64,
    /// Outer extent of the frame in plan (cm): `(min, max)`.
    pub outer: (V2, V2),
    /// Where the lamp's light should sit (the centre of its glowing side).
    pub lamp_center: V3,
}

/// The frame's numbers in centimetres.
struct Frame {
    center: V2,
    half: V2,
    cushion_width: f64,
    cushion_top: f64,
    rail_top: f64,
    /// The rail's outer edge (distance outside the cushion line).
    rail_edge: f64,
    /// The apron's outer face at its lower edge.
    apron_face: f64,
    apron_bottom: f64,
    underside_z: f64,
    floor_z: f64,
    outline: Outline,
}

impl Frame {
    fn apron_half(&self) -> V2 {
        self.half + v2(self.apron_face, self.apron_face)
    }
}

fn hard(d: f64, z: f64) -> ProfilePoint {
    ProfilePoint {
        p: v2(d, z),
        hard: true,
    }
}

fn smooth(d: f64, z: f64) -> ProfilePoint {
    ProfilePoint {
        p: v2(d, z),
        hard: false,
    }
}

/// Arc points from angle `a0` to `a1` (degrees, 0 outwards, 90 up) around `centre`; smooth
/// inside.
#[allow(clippy::too_many_arguments)]
fn add_arc(
    out: &mut Vec<ProfilePoint>,
    centre: V2,
    radius_d: f64,
    radius_z: f64,
    a0: f64,
    a1: f64,
    segments: usize,
    include_start: bool,
) {
    let first = if include_start { 0 } else { 1 };
    for step in first..=segments {
        let angle = lerp(a0, a1, step as f64 / segments as f64).to_radians();
        out.push(smooth(
            centre.x + radius_d * angle.cos(),
            centre.y + radius_z * angle.sin(),
        ));
    }
}

/// Mark the profile's interior points smooth where it turns by less than `max_turn_degrees`.
fn with_creases(points: &[V2], max_turn_degrees: f64) -> Vec<ProfilePoint> {
    let mut out = Vec::new();
    for index in 0..points.len() {
        let mut is_hard = true;
        if index > 0 && index + 1 < points.len() {
            let incoming = (points[index] - points[index - 1]).safe_normal();
            let outgoing = (points[index + 1] - points[index]).safe_normal();
            let turn = incoming.dot(outgoing).clamp(-1.0, 1.0).acos().to_degrees();
            is_hard = turn >= max_turn_degrees;
        }
        out.push(ProfilePoint {
            p: points[index],
            hard: is_hard,
        });
    }
    out
}

/// The apron's lower edge and inner wall, from the outer face at `(face, z)` down to `bottom`.
fn add_apron_foot(run: &mut Vec<ProfilePoint>, face: f64, bottom: f64) {
    let round = 0.6;
    run.push(smooth(face, bottom + round));
    add_arc(
        run,
        v2(face - round, bottom + round),
        round,
        round,
        0.0,
        -90.0,
        3,
        false,
    );
    run.last_mut().unwrap().hard = true;
    run.push(hard(face - APRON_WALL, bottom));
    run.push(hard(face - APRON_WALL, bottom + APRON_WALL));
}

fn add_plan_quad(out: &mut Section, min: V2, max: V2, z: f64, facing: V3) {
    let normal = facing.safe_normal();
    let a = out.add_vertex(v3(min.x, min.y, z), normal, min * (1.0 / CM));
    let b = out.add_vertex(v3(max.x, min.y, z), normal, v2(max.x, min.y) * (1.0 / CM));
    let c = out.add_vertex(v3(max.x, max.y, z), normal, max * (1.0 / CM));
    let d = out.add_vertex(v3(min.x, max.y, z), normal, v2(min.x, max.y) * (1.0 / CM));
    out.add_quad(a, b, c, d, normal);
}

// -- Frame ----------------------------------------------------------------------------

fn build_frame(build: &mut CaromBuild, f: &Frame, style: &Style) {
    let d0 = f.cushion_width;
    let rt = f.rail_top;
    let dr = f.rail_edge;
    let edge = style.edge_radius * CM;
    let mesh = &mut build.mesh;

    // Rail top, from the cushion's back up the step to the rail top.
    let mut rail = vec![hard(d0, f.cushion_top), hard(d0, rt)];
    if style.insert_width > 0.0 {
        let insert = d0 + style.insert_width * CM;
        let insert_run = [hard(d0, f.cushion_top), hard(d0, rt), hard(insert, rt)];
        sweep_around_table(&mut mesh[Part::Insert], &f.outline, &insert_run);
        rail = vec![hard(insert, rt)];
    }

    match style.rail_edge {
        RailEdge::Rounded => {
            rail.push(smooth(dr - edge, rt));
            add_arc(
                &mut rail,
                v2(dr - edge, rt - edge),
                edge,
                edge,
                90.0,
                0.0,
                4,
                false,
            );
            sweep_around_table(&mut mesh[Part::Rail], &f.outline, &rail);
            let mut apron = vec![smooth(dr, rt - edge)];
            add_apron_foot(&mut apron, dr, f.apron_bottom);
            sweep_around_table(&mut mesh[Part::Apron], &f.outline, &apron);
        }
        RailEdge::Bullnose => {
            // The flat rail runs into a half round; below it the apron, set back, with a
            // thin metal line under the round.
            let start = dr - edge;
            let face = dr - style.apron_setback * CM;
            rail.push(hard(start, rt));
            sweep_around_table(&mut mesh[Part::Rail], &f.outline, &rail);
            let mut nose = vec![smooth(start, rt)];
            add_arc(
                &mut nose,
                v2(start, rt - edge),
                edge,
                edge,
                90.0,
                0.0,
                6,
                false,
            );
            let curl = dr - face;
            add_arc(
                &mut nose,
                v2(face, rt - edge),
                curl,
                curl,
                0.0,
                -90.0,
                4,
                false,
            );
            nose.last_mut().unwrap().hard = true;
            sweep_around_table(&mut mesh[Part::RailEdge], &f.outline, &nose);
            let mut top = rt - edge - curl;
            if style.trim_line {
                let line = 0.7;
                let trim = [
                    hard(face, top),
                    hard(face + 0.15, top),
                    hard(face + 0.15, top - line),
                    hard(face, top - line),
                ];
                sweep_around_table(&mut mesh[Part::Trim], &f.outline, &trim);
                top -= line;
            }
            let mut apron = vec![hard(face, top)];
            add_apron_foot(&mut apron, face, f.apron_bottom);
            sweep_around_table(&mut mesh[Part::Apron], &f.outline, &apron);
        }
        RailEdge::Pillow => {
            // One convex curve from the rail top round the outside down to the apron's
            // lower edge, bulging `edge` outside the rail's edge, fullest a third of the way
            // down.
            let start = dr - 1.5;
            rail.push(hard(start, rt));
            sweep_around_table(&mut mesh[Part::Rail], &f.outline, &rail);
            let height = rt - f.apron_bottom;
            let reach = dr + edge - start;
            let upper = 0.36 * height;
            let lower = height - upper;
            let mut pillow = Vec::new();
            add_arc(
                &mut pillow,
                v2(start, rt - upper),
                reach,
                upper,
                90.0,
                0.0,
                10,
                true,
            );
            add_arc(
                &mut pillow,
                v2(start, rt - upper),
                reach,
                lower,
                0.0,
                -90.0,
                12,
                false,
            );
            pillow.last_mut().unwrap().hard = true;
            pillow.push(hard(start - APRON_WALL, f.apron_bottom));
            pillow.push(hard(start - APRON_WALL, f.apron_bottom + APRON_WALL));
            sweep_around_table(&mut mesh[Part::RailEdge], &f.outline, &pillow);
            if style.side_line {
                // A thin satin line along the fullest part of each long side.
                let y0 = f.center.y - f.half.y - (dr + edge) - 0.05;
                let y1 = f.center.y + f.half.y + (dr + edge) + 0.05;
                let z = rt - upper;
                let half = v3(0.32 * f.half.x * 2.0 * 0.5, 0.12, 0.2);
                add_box(&mut mesh[Part::Trim], v3(f.center.x, y0, z), half, 0);
                add_box(&mut mesh[Part::Trim], v3(f.center.x, y1, z), half, 0);
            }
        }
    }

    // The frame's closed bottom, inside the apron wall.
    let bottom = [
        hard(f.apron_face - APRON_WALL, f.underside_z),
        hard(-f.half.y, f.underside_z),
    ];
    sweep_around_table(&mut mesh[Part::Underside], &f.outline, &bottom);

    if style.corner_posts {
        // Square posts at the corners, proud of the apron, from under the rail edge to just
        // below the apron.
        let size = style.corner_post_size * CM;
        let proud = style.corner_post_proud * CM;
        let top = rt - edge - 0.5;
        let bottom_z = f.apron_bottom - 1.0;
        let reach = f.half + v2(f.apron_face + proud, f.apron_face + proud);
        for corner in 0..4 {
            let sign = v2(
                if corner % 2 == 0 { -1.0 } else { 1.0 },
                if corner < 2 { -1.0 } else { 1.0 },
            );
            let centre = f.center + sign.cw(reach - v2(size, size) * 0.5);
            add_box(
                &mut mesh[Part::Corner],
                v3(centre.x, centre.y, 0.5 * (top + bottom_z)),
                v3(size * 0.5, size * 0.5, 0.5 * (top - bottom_z)),
                0,
            );
            // A socket bolt on the rail edge's corner, on the diagonal.
            let radius = f.outline.radius_at(dr);
            let arc_centre = f.center + sign.cw(f.half + v2(dr, dr) - v2(radius, radius));
            let diagonal = sign.safe_normal();
            let at = arc_centre + diagonal * (radius - 0.1);
            add_cylinder(
                &mut mesh[Part::Corner],
                v3(at.x, at.y, rt - edge),
                v3(diagonal.x, diagonal.y, 0.0),
                0.25,
                0.55,
                0.5,
                12,
            );
        }
    }
}

// -- Diamonds -------------------------------------------------------------------------

fn build_diamonds(build: &mut CaromBuild, f: &Frame, g: &TableGeometry, style: &Style) {
    // Where along the rails comes from the geometry; how far out from the style, unless the
    // geometry's offset lies on the flat rail top.
    let d0 = f.cushion_width;
    let size = style.diamond_size * CM;
    let flat_end = match style.rail_edge {
        RailEdge::Rounded | RailEdge::Bullnose => f.rail_edge - style.edge_radius * CM,
        RailEdge::Pillow => f.rail_edge - 1.5,
    };
    let mut offset = 0.5 * (d0 + flat_end);
    if style.insert_width > 0.0 {
        offset = d0 + 0.5 * style.insert_width * CM;
    } else {
        let server = g.diamond_offset * CM;
        if server >= d0 + size && server <= flat_end - size {
            offset = server;
        }
    }
    build.diamond_offset = offset;

    let polygon: Vec<V2> = if style.diamond_shape == DiamondShape::Rhombus {
        let width = 0.42 * size;
        vec![
            v2(0.5 * size, 0.0),
            v2(0.0, 0.5 * width),
            v2(-0.5 * size, 0.0),
            v2(0.0, -0.5 * width),
        ]
    } else {
        Vec::new()
    };
    let height = 0.05;
    let place = |build: &mut CaromBuild, at: V2, yaw: f64| {
        let centre = v3(at.x, at.y, f.rail_top);
        if !polygon.is_empty() {
            add_inlay(
                &mut build.mesh[Part::Diamond],
                centre,
                yaw,
                &polygon,
                height,
            );
        } else {
            add_disc(
                &mut build.mesh[Part::Diamond],
                centre,
                0.5 * size,
                height,
                20,
            );
        }
        build.diamonds.push(centre + v3(0.0, 0.0, height));
    };
    let l = 2.0 * f.half.x;
    let w = 2.0 * f.half.y;
    // Long rails: pooltool y along the builder's x, at pooltool x = -offset and w + offset.
    for y in &g.diamonds_long {
        place(build, v2(y * CM, -offset), 0.0);
        place(build, v2(y * CM, w + offset), 0.0);
    }
    for x in &g.diamonds_short {
        place(build, v2(-offset, x * CM), 90.0);
        place(build, v2(l + offset, x * CM), 90.0);
    }
}

// -- Bases ----------------------------------------------------------------------------

fn leg_positions(f: &Frame, inset: f64, count: usize) -> Vec<V2> {
    let reach = f.apron_half() - v2(inset, inset);
    let mut positions = vec![
        f.center + v2(-reach.x, -reach.y),
        f.center + v2(reach.x, -reach.y),
        f.center + v2(-reach.x, reach.y),
        f.center + v2(reach.x, reach.y),
    ];
    if count >= 6 {
        positions.push(f.center + v2(0.0, -reach.y));
        positions.push(f.center + v2(0.0, reach.y));
    }
    positions
}

fn build_tapered_legs(build: &mut CaromBuild, f: &Frame, style: &Style) {
    let half = 0.5 * style.leg_size * CM;
    let foot = 0.72 * half;
    for at in leg_positions(f, style.leg_inset * CM, style.leg_count) {
        let rings = [
            v3(f.floor_z + FOOT_HEIGHT, foot, foot),
            v3(f.apron_bottom - 9.0, 0.93 * half, 0.93 * half),
            v3(f.apron_bottom - 8.0, half, half),
            v3(f.underside_z, half, half),
        ];
        add_loft(&mut build.mesh[Part::Leg], at, &rings);
        add_cylinder(
            &mut build.mesh[Part::Foot],
            v3(at.x, at.y, f.floor_z),
            V3::Z,
            FOOT_HEIGHT,
            0.8 * foot,
            0.75 * foot,
            24,
        );
        build.floor_contacts.push(v3(at.x, at.y, f.floor_z));
    }
}

/// Half width and fin reach of a fluted leg at height fraction `t` (0 floor, 1 top).
fn hourglass(t: f64, bottom: f64, waist: f64, top: f64) -> f64 {
    const WAIST_AT: f64 = 0.55;
    if t < WAIST_AT {
        lerp(waist, bottom, ((WAIST_AT - t) / WAIST_AT).powi(2))
    } else {
        lerp(waist, top, ((t - WAIST_AT) / (1.0 - WAIST_AT)).powi(2))
    }
}

fn add_fluted_column(
    out: &mut Section,
    at: V2,
    z0: f64,
    z1: f64,
    size: f64,
    half_shape: V3,
    reach_shape: V3,
) {
    const RINGS: usize = 18;
    let mut core = Vec::new();
    let mut zs = Vec::new();
    let mut halves = Vec::new();
    let mut reaches = Vec::new();
    for index in 0..RINGS {
        let t = index as f64 / (RINGS - 1) as f64;
        let z = lerp(z0, z1, t);
        let half = size * hourglass(t, half_shape.x, half_shape.y, half_shape.z);
        zs.push(z);
        halves.push(half);
        reaches.push(size * hourglass(t, reach_shape.x, reach_shape.y, reach_shape.z));
        core.push(v3(z, half, half));
    }
    add_loft(out, at, &core);

    let thickness = 1.1;
    let origin = v3(at.x, at.y, 0.0);
    let fin =
        |out: &mut Section, direction: V2, lateral: f64, inner_scale: f64, reach_scale: f64| {
            let u = v3(direction.x, direction.y, 0.0);
            let side = v3(-direction.y, direction.x, 0.0);
            let mut inner = Vec::new();
            let mut outer = Vec::new();
            for index in 0..RINGS {
                inner.push(v2(halves[index] * inner_scale - 0.6, zs[index]));
                outer.push(v2(
                    halves[index] * inner_scale + reaches[index] * reach_scale,
                    zs[index],
                ));
            }
            add_ruled_plate(
                out,
                origin + side * lateral,
                u,
                V3::Z,
                side,
                &inner,
                &outer,
                thickness,
            );
        };
    let spread = 0.6 * size * half_shape.y;
    const FACES: [V2; 4] = [v2(1.0, 0.0), v2(0.0, 1.0), v2(-1.0, 0.0), v2(0.0, -1.0)];
    for face in FACES {
        fin(out, face, -spread, 1.0, 0.75);
        fin(out, face, 0.0, 1.0, 1.0);
        fin(out, face, spread, 1.0, 0.75);
    }
    const DIAGONALS: [V2; 4] = [v2(1.0, 1.0), v2(-1.0, 1.0), v2(-1.0, -1.0), v2(1.0, -1.0)];
    for diagonal in DIAGONALS {
        fin(out, diagonal.safe_normal(), 0.0, SQRT_2, 0.85);
    }
}

fn build_fluted_legs(build: &mut CaromBuild, f: &Frame, style: &Style) {
    let size = style.leg_size * CM;
    let half_shape = v3(0.52, 0.20, 0.36);
    let reach_shape = v3(0.40, 0.06, 0.12);
    let positions = leg_positions(f, style.leg_inset * CM, style.leg_count);
    for at in &positions {
        add_fluted_column(
            &mut build.mesh[Part::Leg],
            *at,
            f.floor_z + FOOT_HEIGHT,
            f.underside_z,
            size,
            half_shape,
            reach_shape,
        );
        let plate = size * (half_shape.x + reach_shape.x) + 2.5;
        add_box(
            &mut build.mesh[Part::Foot],
            v3(at.x, at.y, f.floor_z + 0.5 * FOOT_HEIGHT),
            v3(plate, plate, 0.5 * FOOT_HEIGHT),
            0,
        );
        build.floor_contacts.push(v3(at.x, at.y, f.floor_z));
    }

    // A smaller fin structure under the middle of each short side.
    let apron = f.apron_half();
    for sign in [-1.0, 1.0] {
        let at = f.center + v2(sign * (apron.x - 0.5 * size), 0.0);
        let bottom = f.apron_bottom - 0.45 * (f.apron_bottom - f.floor_z);
        add_fluted_column(
            &mut build.mesh[Part::LegTrim],
            at,
            bottom,
            f.underside_z,
            0.7 * size,
            v3(0.18, 0.22, 0.42),
            v3(0.02, 0.10, 0.22),
        );
    }

    if style.skirt {
        // Slats behind the long aprons between the legs; their lower ends draw an arch from
        // leg to leg, long at the legs and short in the middle.
        let pitch = 7.5;
        let slat_width = 3.4;
        let slat_depth = 1.6;
        let leg_reach = size * (half_shape.z + reach_shape.z) + 3.0;
        let longest = 0.5 * (f.apron_bottom - f.floor_z);
        let shortest = 4.0;
        let mut xs: Vec<f64> = Vec::new();
        for at in &positions {
            if !xs.contains(&at.x) {
                xs.push(at.x);
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        for sign in [-1.0, 1.0] {
            let y = f.center.y + sign * (apron.y - APRON_WALL - 0.5 * slat_depth - 0.2);
            for span in 0..xs.len() - 1 {
                let x0 = xs[span] + leg_reach;
                let x1 = xs[span + 1] - leg_reach;
                let count = (((x1 - x0) / pitch).floor() as i64).max(1) as usize;
                for index in 0..=count {
                    let x = lerp(x0, x1, index as f64 / count as f64);
                    let u = (2.0 * (x - x0) / (x1 - x0)) - 1.0;
                    let length = lerp(shortest, longest, u * u);
                    let top = f.underside_z;
                    let low = f.apron_bottom - length;
                    add_box(
                        &mut build.mesh[Part::Skirt],
                        v3(x, y, 0.5 * (top + low)),
                        v3(0.5 * slat_width, 0.5 * slat_depth, 0.5 * (top - low)),
                        0,
                    );
                }
            }
        }
    }

    if style.heater_panel {
        // A small brass control panel hanging under the front long apron near a corner.
        let apron2 = f.apron_half();
        let x = f.center.x - apron2.x + 42.0;
        let y = f.center.y - apron2.y + 1.2;
        let top = f.apron_bottom - 0.3;
        let centre = v3(x, y, top - 5.0);
        add_box(&mut build.mesh[Part::Panel], centre, v3(6.5, 0.8, 5.0), 0);
        add_box(
            &mut build.mesh[Part::PanelDisplay],
            centre + v3(0.0, -0.85, 1.2),
            v3(2.4, 0.1, 1.0),
            0,
        );
    }
}

fn build_pedestals(build: &mut CaromBuild, f: &Frame, style: &Style) {
    // Three trapezoid pedestals across the table: a flat black panel, wide at the top and
    // narrower at the floor with an arched lower edge, framed by slanted posts on round
    // feet; two straight stretchers between them along the table.
    let apron = f.apron_half();
    let depth = 9.0;
    let post_width = style.leg_size * CM;
    let top_half = apron.y - 13.0;
    let foot_rise = 5.0;
    let bottom_z = f.floor_z + foot_rise;
    let bottom_half = top_half - 0.42 * (f.underside_z - bottom_z);
    let arch = 7.0;
    let xs = [
        f.center.x - (apron.x - 36.0),
        f.center.x,
        f.center.x + (apron.x - 36.0),
    ];
    let u = V3::Y;
    let v = V3::Z;
    let normal = V3::X;
    for x in xs {
        let origin = v3(x, f.center.y, 0.0);
        const STEPS: usize = 16;
        let mut top = Vec::new();
        let mut low = Vec::new();
        for index in 0..=STEPS {
            let s = index as f64 / STEPS as f64 * 2.0 - 1.0;
            top.push(v2(s * (top_half - 2.0), f.underside_z));
            low.push(v2(
                s * (bottom_half - 2.0),
                bottom_z + 3.0 + arch * (1.0 - s * s),
            ));
        }
        add_ruled_plate(
            &mut build.mesh[Part::Leg],
            origin,
            u,
            v,
            normal,
            &top,
            &low,
            depth,
        );
        for side in [-1.0, 1.0] {
            // The post: a bar along the slanted edge, a little deeper than the panel.
            let foot = v2(side * bottom_half, bottom_z);
            let head = v2(side * top_half, f.underside_z);
            let axis = (head - foot).safe_normal();
            let mut across = v2(axis.y, -axis.x);
            if across.x * side < 0.0 {
                across = -across;
            }
            let outer = [
                foot + across * (0.35 * post_width),
                head + across * (0.35 * post_width),
            ];
            let inner = [
                foot - across * (0.65 * post_width),
                head - across * (0.65 * post_width),
            ];
            add_ruled_plate(
                &mut build.mesh[Part::LegTrim],
                origin,
                u,
                v,
                normal,
                &outer,
                &inner,
                depth + 4.0,
            );
            let foot_at = v3(
                x,
                f.center.y + foot.x - across.x * 0.15 * post_width,
                f.floor_z,
            );
            add_cylinder(
                &mut build.mesh[Part::Foot],
                foot_at,
                V3::Z,
                foot_rise,
                7.0,
                5.2,
                28,
            );
            build.floor_contacts.push(foot_at);
        }
        // A plate across the top.
        add_box(
            &mut build.mesh[Part::LegTrim],
            v3(x, f.center.y, f.underside_z - 1.0),
            v3(0.5 * depth + 4.0, top_half + 2.0, 1.0),
            0,
        );
    }
    // Stretchers at mid height, along the table.
    let z = lerp(bottom_z, f.underside_z, 0.42);
    let half_at_z = lerp(
        bottom_half,
        top_half,
        (z - bottom_z) / (f.underside_z - bottom_z),
    ) - 0.65 * post_width
        - 4.0;
    for side in [-1.0, 1.0] {
        let x0 = xs[0];
        let x1 = xs[2];
        add_box(
            &mut build.mesh[Part::LegTrim],
            v3(0.5 * (x0 + x1), f.center.y + side * half_at_z, z),
            v3(0.5 * (x1 - x0), 3.0, 4.5),
            0,
        );
    }
}

fn build_v_legs(build: &mut CaromBuild, f: &Frame, style: &Style) {
    // Under each long side two V shapes of flat bars: the point on the floor at a quarter
    // and three quarters of the length, one arm to the corner and one to the middle; cross
    // members join the two sides under the frame.
    let apron = f.apron_half();
    let width = style.leg_size * CM;
    let thickness = 5.0;
    let inset = style.leg_inset * CM;
    let point_z = f.floor_z + FOOT_HEIGHT + 0.5 * width;
    let top_z = f.underside_z;
    for side_y in [-1.0, 1.0] {
        let y = f.center.y + side_y * (apron.y - inset);
        for side_x in [-1.0, 1.0] {
            let point_x = f.center.x + side_x * 0.52 * apron.x;
            let corner_x = f.center.x + side_x * (apron.x - 16.0);
            let middle_x = f.center.x + side_x * 14.0;
            let origin = v3(0.0, y, 0.0);
            for top_x in [corner_x, middle_x] {
                let bottom = v2(point_x, point_z);
                let head = v2(top_x, top_z);
                let axis = (head - bottom).safe_normal();
                let across = v2(axis.y, -axis.x);
                // The bar's edges, cut level at the frame's underside.
                let cut = |offset: V2| {
                    let start = bottom + offset;
                    let t = (top_z - start.y) / axis.y;
                    [start, start + axis * t]
                };
                add_ruled_plate(
                    &mut build.mesh[Part::Leg],
                    origin,
                    V3::X,
                    V3::Z,
                    V3::Y,
                    &cut(across * (0.5 * width)),
                    &cut(-across * (0.5 * width)),
                    thickness,
                );
            }
            // The rounded point and its pad.
            add_cylinder(
                &mut build.mesh[Part::Leg],
                v3(point_x, y - 0.5 * thickness, point_z),
                V3::Y,
                thickness,
                0.5 * width,
                0.5 * width,
                20,
            );
            add_box(
                &mut build.mesh[Part::Foot],
                v3(point_x, y, f.floor_z + 0.5 * FOOT_HEIGHT),
                v3(8.0, 0.5 * thickness + 2.0, 0.5 * FOOT_HEIGHT),
                0,
            );
            build.floor_contacts.push(v3(point_x, y, f.floor_z));
        }
    }
    for side_x in [-1.0, 1.0] {
        let x = f.center.x + side_x * 0.52 * apron.x;
        add_box(
            &mut build.mesh[Part::LegTrim],
            v3(x, f.center.y, top_z - 3.0),
            v3(3.0, apron.y - inset, 3.0),
            0,
        );
    }
}

// -- Lamp -----------------------------------------------------------------------------

fn build_lamp(build: &mut CaromBuild, f: &Frame, style: &Style, lights_height: f64) {
    let z = lights_height;
    build.lamp_z = z;
    build.lamp_center = v3(f.center.x, f.center.y, z);
    let hangers: [V2; 4];
    if style.lamp == LampStyle::Frame {
        // A thin rectangular frame a little larger than the table, an LED strip under it.
        let outline = Outline {
            corner_at: 1e6, // square corners at every distance
            corner_radius: 0.0,
            ..f.outline
        };
        let apron = f.apron_half();
        let outer = apron.x - f.half.x + 8.0;
        let inner = outer - 6.0;
        let body = [
            hard(inner + 1.0, z),
            hard(inner, z + 0.6),
            hard(inner, z + 4.5),
            hard(outer, z + 4.5),
            hard(outer, z + 0.6),
            hard(outer - 1.0, z),
        ];
        sweep_around_table(&mut build.mesh[Part::Lamp], &outline, &body);
        let strip = [hard(outer - 1.0, z), hard(inner + 1.0, z)];
        sweep_around_table(&mut build.mesh[Part::LampLight], &outline, &strip);
        let reach = f.half + v2(outer - 3.0, outer - 3.0) - v2(30.0, 0.0);
        hangers = [
            f.center + v2(-reach.x, -reach.y),
            f.center + v2(reach.x, -reach.y),
            f.center + v2(-reach.x, reach.y),
            f.center + v2(reach.x, reach.y),
        ];
    } else {
        // A flat canopy over the playing surface with a glowing underside.
        let half = v2(0.47 * 2.0 * f.half.x, 0.48 * 2.0 * f.half.y);
        let height = 10.0;
        add_box(
            &mut build.mesh[Part::Lamp],
            v3(f.center.x, f.center.y, z + 0.5 * height),
            v3(half.x, half.y, 0.5 * height),
            1 << 5,
        );
        add_plan_quad(
            &mut build.mesh[Part::Lamp],
            f.center - half,
            f.center + half,
            z,
            -V3::Z,
        );
        let glow = half - v2(4.0, 4.0);
        add_plan_quad(
            &mut build.mesh[Part::LampLight],
            f.center - glow,
            f.center + glow,
            z - 0.3,
            -V3::Z,
        );
        let reach = half - v2(25.0, 15.0);
        hangers = [
            f.center + v2(-reach.x, -reach.y),
            f.center + v2(reach.x, -reach.y),
            f.center + v2(-reach.x, reach.y),
            f.center + v2(reach.x, reach.y),
        ];
    }
    for at in hangers {
        add_cylinder(
            &mut build.mesh[Part::Lamp],
            v3(at.x, at.y, z + 4.0),
            V3::Z,
            160.0,
            0.35,
            0.35,
            8,
        );
    }
}

/// Build the table.
pub fn build(g: &TableGeometry, style: &Style) -> CaromBuild {
    let l = g.l * CM;
    let w = g.w * CM;
    let center = v2(0.5 * l, 0.5 * w);
    let half = center;
    let cushion_profile: Vec<V2> = g
        .cushion_profile
        .iter()
        .map(|p| v2(p[0], p[1]) * CM)
        .collect();
    let mut cushion_width = 0.0f64;
    for p in &cushion_profile {
        cushion_width = cushion_width.max(p.x);
    }
    let mut cushion_top = 0.0f64;
    for p in &cushion_profile {
        if p.x >= cushion_width - 1e-6 {
            cushion_top = cushion_top.max(p.y);
        }
    }
    let rail_top = (g.rail_top * CM).max(cushion_top + 0.2);
    let rail_width = style.rail_width.max(0.03) * CM;
    let rail_edge = cushion_width + rail_width;
    let apron_face = match style.rail_edge {
        RailEdge::Rounded => rail_edge,
        RailEdge::Bullnose => rail_edge - style.apron_setback * CM,
        RailEdge::Pillow => rail_edge - 1.5,
    };
    let apron_bottom = rail_top - style.apron_height.max(0.05) * CM;
    let underside_z = apron_bottom + APRON_WALL;
    let floor_z = -g.height * CM;
    let f = Frame {
        center,
        half,
        cushion_width,
        cushion_top,
        rail_top,
        rail_edge,
        apron_face,
        apron_bottom,
        underside_z,
        floor_z,
        outline: Outline {
            center,
            half,
            corner_at: rail_edge,
            // The corners stay mitred up to the cushion's back.
            corner_radius: (style.corner_radius * CM).clamp(0.0, rail_width),
            corner_segments: 12,
        },
    };

    let mut build = CaromBuild {
        mesh: TableMesh::default(),
        diamonds: Vec::new(),
        floor_contacts: Vec::new(),
        cushion_profile: cushion_profile.clone(),
        rail_top_z: rail_top,
        apron_bottom_z: apron_bottom,
        floor_z,
        lamp_z: 0.0,
        diamond_offset: 0.0,
        outer: (V2::ZERO, V2::ZERO),
        lamp_center: V3::ZERO,
    };

    // Bed: the cloth over the slate, under the cushions to the rail.
    add_plan_quad(
        &mut build.mesh[Part::Cloth],
        v2(-cushion_width, -cushion_width),
        v2(l + cushion_width, w + cushion_width),
        0.0,
        V3::Z,
    );

    // Cushions: the geometry's profile, exactly, with mitred corners.
    let cushion_outline = Outline {
        corner_at: cushion_width,
        corner_radius: 0.0,
        ..f.outline
    };
    sweep_around_table(
        &mut build.mesh[Part::Cloth],
        &cushion_outline,
        &with_creases(&cushion_profile, 60.0),
    );

    build_frame(&mut build, &f, style);
    build_diamonds(&mut build, &f, g, style);
    match style.base {
        TableBase::TaperedLegs => build_tapered_legs(&mut build, &f, style),
        TableBase::FlutedLegs => build_fluted_legs(&mut build, &f, style),
        TableBase::Pedestals => build_pedestals(&mut build, &f, style),
        TableBase::VLegs => build_v_legs(&mut build, &f, style),
    }
    build_lamp(&mut build, &f, style, g.lights_height * CM);

    let frame = build
        .mesh
        .bounds_of(&[Part::Rail, Part::RailEdge, Part::Apron])
        .expect("the frame has parts");
    build.outer = (frame.min.xy(), frame.max.xy());
    build
}
