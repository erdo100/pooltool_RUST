//! Tests of the carom table generator, ported from the tests of the sibling project
//! pooltool_unreal (`PtTableTests.cpp`: `Styles`, `CaromBuild`, `CushionProfile`) and extended
//! to the written `.glb` files.

use std::path::PathBuf;

use carom_tables::builder::CaromBuild;
use carom_tables::geometry::TableGeometry;
use carom_tables::glb::{gltf_direction, gltf_position};
use carom_tables::mesh::{CM, Section, V3, v2, v3};
use carom_tables::read::parse_glb;
use carom_tables::style::{
    CLOTHS, DEFAULT_CLOTH, DEFAULT_STYLE, PART_COUNT, Part, Style, cloth_color, find_style, styles,
};
use carom_tables::textures::Sources;
use carom_tables::{build_style, generate_glb, model_relative_path};

/// The builder frame to glTF, in f64 (the file stores the same numbers as f32).
fn to_gltf(p: V3) -> V3 {
    v3(p.y / 100.0, p.z / 100.0, -p.x / 100.0)
}

/// Every triangle refers to existing vertices, every normal is a unit vector, arrays agree,
/// and each triangle is counter-clockwise seen from the side its normals point to (glTF's
/// winding, after the mapping of the builder frame).
fn check_section(what: &str, s: &Section) {
    let n = s.vertices.len();
    assert_eq!(s.normals.len(), n, "{what}: normals per vertex");
    assert_eq!(s.uvs.len(), n, "{what}: UVs per vertex");
    assert_eq!(s.triangles.len() % 3, 0, "{what}: whole triangles");
    assert!(
        s.triangles.iter().all(|i| (*i as usize) < n),
        "{what}: indices in range"
    );
    let not_unit = s
        .normals
        .iter()
        .filter(|v| (v.size() - 1.0).abs() > 1e-4)
        .count();
    assert_eq!(not_unit, 0, "{what}: unit normals");
    let mut backwards = 0;
    for t in s.triangles.chunks(3) {
        let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
        let (pa, pb, pc) = (
            to_gltf(s.vertices[a]),
            to_gltf(s.vertices[b]),
            to_gltf(s.vertices[c]),
        );
        let cross = (pb - pa).cross(pc - pa);
        let normal = to_gltf(s.normals[a] + s.normals[b] + s.normals[c]);
        if cross.dot(normal) < 0.0 {
            backwards += 1;
        }
    }
    assert_eq!(backwards, 0, "{what}: triangles facing their normals");
}

fn default_style() -> Style {
    find_style(DEFAULT_STYLE).unwrap()
}

#[test]
fn styles_and_cloths() {
    let all = styles();
    assert_eq!(all.len(), 4, "four presets");
    assert_eq!(all[0].id, "tournament", "the default is tournament");
    assert_eq!(DEFAULT_STYLE, "tournament");
    let expected = [
        ("tournament", "Tournament"),
        ("black_ash_fluted", "Black ash, fluted legs"),
        ("anthracite_curved", "Anthracite curved apron"),
        ("black_frame_v_legs", "Black frame, V legs"),
    ];
    for (id, name) in expected {
        let style = find_style(id).unwrap_or_else(|| panic!("style {id}"));
        assert_eq!(style.display_name, name);
        assert!(
            cloth_color(style.default_cloth).is_some(),
            "{id}: cloth known"
        );
        assert_eq!(style.model_name(), format!("carom_{id}"));
    }
    assert!(find_style("nothing").is_none(), "unknown style");
    assert_eq!(find_style("tournament").unwrap().default_cloth, "blue");
    assert_eq!(
        find_style("black_ash_fluted").unwrap().default_cloth,
        "grey"
    );
    assert_eq!(CLOTHS.len(), 3, "three cloths");
    assert_eq!(DEFAULT_CLOTH, "blue");
    assert!(cloth_color("green").is_some());
    assert!(cloth_color("purple").is_none());
    let blue = cloth_color("blue").unwrap();
    assert!(
        blue[2] > 2.0 * blue[0] && blue[2] > blue[1],
        "tournament blue is blue"
    );
}

#[test]
fn carom_build() {
    let g = TableGeometry::billiard_wip();
    let l = g.l * CM;
    let w = g.w * CM;
    let (x_min, x_max, y_min, y_max) = g.server_box();
    for style in styles() {
        let name = style.id;
        let build: CaromBuild = carom_tables::builder::build(&g, &style);
        for part in Part::ALL {
            check_section(&format!("{name} {}", part.name()), &build.mesh[part]);
        }
        for part in [
            Part::Cloth,
            Part::Rail,
            Part::Diamond,
            Part::Underside,
            Part::Leg,
            Part::Lamp,
            Part::LampLight,
        ] {
            assert!(!build.mesh[part].is_empty(), "{name} has {}", part.name());
        }
        assert!(
            !build.mesh[Part::Apron].is_empty() || !build.mesh[Part::RailEdge].is_empty(),
            "{name} has an apron"
        );

        // Heights from the geometry.
        assert!(
            (build.rail_top_z - g.rail_top * CM).abs() < 1e-9,
            "{name} rail top"
        );
        assert!((build.floor_z + g.height * CM).abs() < 1e-9, "{name} floor");
        let rail_max = build.mesh[Part::Rail].bounds().unwrap().max.z;
        assert!(
            (rail_max - build.rail_top_z).abs() < 1e-9,
            "{name} rail top surface"
        );
        assert!(
            (build.lamp_z - g.lights_height * CM).abs() < 1e-9,
            "{name} lamp at lights_height"
        );

        // The base stands on the floor and nothing goes through it.
        let base = build
            .mesh
            .bounds_of(&[Part::Leg, Part::LegTrim, Part::Foot, Part::Skirt])
            .unwrap();
        assert!(
            (base.min.z - build.floor_z).abs() < 1e-6,
            "{name} base reaches the floor"
        );
        let everything_low = build
            .mesh
            .parts
            .iter()
            .filter_map(|s| s.bounds())
            .map(|b| b.min.z)
            .fold(f64::MAX, f64::min);
        assert!(
            everything_low >= build.floor_z - 1e-6,
            "{name}: nothing below the floor"
        );
        assert!(
            build.floor_contacts.len() >= 4,
            "{name} stands on 4 or more points"
        );
        for c in &build.floor_contacts {
            assert!(
                (c.z - build.floor_z).abs() < 1e-9,
                "{name} contact on the floor"
            );
        }

        // The frame is close to the geometry's box (it bounces balls that leave the table);
        // the box is in pooltool's axes: x across, y along.
        let (omin, omax) = build.outer;
        assert!(
            (omin.x - y_min * CM).abs() < 6.0
                && (omax.x - y_max * CM).abs() < 6.0
                && (omin.y - x_min * CM).abs() < 6.0
                && (omax.y - x_max * CM).abs() < 6.0,
            "{name}: outer {omin:?} {omax:?} within 6 cm of the box"
        );

        // Diamonds: 7 on each long rail, 3 on each short rail, where the geometry says.
        assert_eq!(
            build.diamonds.len(),
            2 * (g.diamonds_long.len() + g.diamonds_short.len()),
            "{name} diamonds"
        );
        assert_eq!(g.diamonds_long.len(), 7);
        assert_eq!(g.diamonds_short.len(), 3);
        let mut misplaced = 0;
        for (i, y) in g.diamonds_long.iter().enumerate() {
            let left = build.diamonds[2 * i];
            let right = build.diamonds[2 * i + 1];
            misplaced += ((left.x - y * CM).abs() > 1e-9
                || (left.y + build.diamond_offset).abs() > 1e-9) as i32;
            misplaced += ((right.x - y * CM).abs() > 1e-9
                || (right.y - (w + build.diamond_offset)).abs() > 1e-9)
                as i32;
        }
        let first = 2 * g.diamonds_long.len();
        for (i, x) in g.diamonds_short.iter().enumerate() {
            let head = build.diamonds[first + 2 * i];
            let foot = build.diamonds[first + 2 * i + 1];
            misplaced += ((head.y - x * CM).abs() > 1e-9
                || (head.x + build.diamond_offset).abs() > 1e-9) as i32;
            misplaced += ((foot.y - x * CM).abs() > 1e-9
                || (foot.x - (l + build.diamond_offset)).abs() > 1e-9)
                as i32;
        }
        assert_eq!(misplaced, 0, "{name} diamonds where the geometry says");
        let cushion_width = g.cushion_width * CM;
        assert!(
            build.diamond_offset > cushion_width
                && build.diamond_offset < cushion_width + style.rail_width * CM,
            "{name} diamonds on the rail top (offset {:.2} cm)",
            build.diamond_offset
        );
        for d in &build.diamonds {
            assert!(
                d.z > build.rail_top_z,
                "{name}: a diamond stands on the rail top"
            );
        }

        // Nothing but the lamp is raised over the playing surface.
        for part in Part::ALL {
            if part.is_lamp() {
                continue;
            }
            let inside = build.mesh[part]
                .vertices
                .iter()
                .filter(|v| {
                    v.z > 1e-9 && v.x > 1e-9 && v.x < l - 1e-9 && v.y > 1e-9 && v.y < w - 1e-9
                })
                .count();
            assert_eq!(
                inside,
                0,
                "{name} {}: nothing raised over the playing surface",
                part.name()
            );
        }
    }
}

#[test]
fn cushion_profile() {
    let g = TableGeometry::billiard_wip();
    let l = g.l * CM;
    let w = g.w * CM;
    let build = build_style(&default_style());
    let cloth = &build.mesh[Part::Cloth];

    // Every point of the profile is in the mesh, exactly, at the four corners of its ring; the
    // straight sides run between them, so each side lies at the profile's distance.
    for point in &g.cushion_profile {
        let d = point[0] * CM;
        let z = point[1] * CM;
        for corner in [
            v3(-d, -d, z),
            v3(l + d, -d, z),
            v3(-d, w + d, z),
            v3(l + d, w + d, z),
        ] {
            assert!(
                cloth.vertices.iter().any(|v| v.equals(corner, 1e-9)),
                "profile point {point:?} at {corner:?}"
            );
        }
    }
    // The cushion is made of nothing else: every raised cloth vertex sits at a profile point's
    // distance outside the playing surface and at that point's height.
    let mut off_profile = 0;
    for v in &cloth.vertices {
        if v.z <= 1e-9 {
            continue;
        }
        let d = (-v.x).max(v.x - l).max(-v.y).max(v.y - w);
        let on_profile = g
            .cushion_profile
            .iter()
            .any(|p| (d - p[0] * CM).abs() < 1e-9 && (v.z - p[1] * CM).abs() < 1e-9);
        if !on_profile {
            off_profile += 1;
        }
    }
    assert_eq!(
        off_profile, 0,
        "cushion vertices only at the profile's points"
    );

    // Nothing of the cushions reaches over the playing surface, and its height is the geometry's.
    let mut inside = 0;
    let mut top = 0.0f64;
    for v in &cloth.vertices {
        if v.z > 1e-9 && v.x > 1e-9 && v.x < l - 1e-9 && v.y > 1e-9 && v.y < w - 1e-9 {
            inside += 1;
        }
        top = top.max(v.z);
    }
    assert_eq!(inside, 0, "no cushion vertex over the playing surface");
    let profile_top = g
        .cushion_profile
        .iter()
        .map(|p| p[1] * CM)
        .fold(0.0, f64::max);
    assert!((top - profile_top).abs() < 1e-9, "cushion height");
    // The nose (contact point of the balls) sits at cushion_height on the cushion line.
    assert!((g.cushion_profile[2][1] - g.cushion_height).abs() < 1e-12);

    // The cushions' corners are mitred: the face corners are exactly the playing surface's.
    for corner in [v2(0.0, 0.0), v2(l, 0.0), v2(0.0, w), v2(l, w)] {
        let found = cloth
            .vertices
            .iter()
            .any(|v| v.xy().equals(corner, 1e-9) && v.z > 1.0);
        assert!(found, "sharp cushion corner at {corner:?}");
    }
}

#[test]
fn pooltool_frame_and_geometry() {
    // pooltool's own carom "model" is the null model: a flat box `x in 0..1`, `z in -1..0`
    // (glTF axes, so pooltool y in 0..1), scaled to the table by (w, l). The carom tables use
    // the same frame: the playing surface at x in 0..w, glTF z in -l..0, the cloth at height 0.
    let null_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/models/table/null/null.glb");
    let null = parse_glb(&std::fs::read(&null_path).expect("null.glb")).unwrap();
    let node = &null.doc["nodes"][0];
    let t = &node["translation"];
    let acc = &null.doc["accessors"][0];
    let (tx, tz) = (t[0].as_f64().unwrap(), t[2].as_f64().unwrap());
    let (min, max) = (&acc["min"], &acc["max"]);
    let (x0, x1) = (tx + min[0].as_f64().unwrap(), tx + max[0].as_f64().unwrap());
    let (z0, z1) = (tz + min[2].as_f64().unwrap(), tz + max[2].as_f64().unwrap());
    assert!(
        (x0 - 0.0).abs() < 1e-6 && (x1 - 1.0).abs() < 1e-6,
        "null model x in 0..1"
    );
    assert!(
        (z0 + 1.0).abs() < 1e-6 && (z1 - 0.0).abs() < 1e-6,
        "null model z in -1..0"
    );

    let g = TableGeometry::billiard_wip();
    let build = build_style(&default_style());
    // The face of the cushion at the nose line is on the playing surface's edge.
    let h = (g.cushion_height - g.cushion_nose_radius) * CM;
    let face: Vec<V3> = build.mesh[Part::Cloth]
        .vertices
        .iter()
        .filter(|v| (v.z - h).abs() < 1e-9)
        .map(|v| to_gltf(*v))
        .collect();
    assert!(!face.is_empty());
    let fx0 = face.iter().map(|p| p.x).fold(f64::MAX, f64::min);
    let fx1 = face.iter().map(|p| p.x).fold(f64::MIN, f64::max);
    let fz0 = face.iter().map(|p| p.z).fold(f64::MAX, f64::min);
    let fz1 = face.iter().map(|p| p.z).fold(f64::MIN, f64::max);
    assert!(
        (fx0 - 0.0).abs() < 1e-9 && (fx1 - g.w).abs() < 1e-9,
        "playing surface x in 0..w"
    );
    assert!(
        (fz0 + g.l).abs() < 1e-9 && (fz1 - 0.0).abs() < 1e-9,
        "playing surface z in -l..0"
    );

    // The numbers of the BILLIARD_WIP specs of pooltool.
    assert_eq!(g.l, 2.84);
    assert_eq!(g.w, 1.42);
    assert_eq!(g.cushion_width, 2.0 * 2.54 / 100.0);
    assert_eq!(g.cushion_height, 0.037);
    assert_eq!(g.height, 0.708);
    assert_eq!(g.lights_height, 1.99);

    // The mapping functions agree with the f64 test mapping.
    let p = v3(12.5, -3.25, 7.0);
    let m = gltf_position(p);
    let r = to_gltf(p);
    assert!(
        (m[0] as f64 - r.x).abs() < 1e-6
            && (m[1] as f64 - r.y).abs() < 1e-6
            && (m[2] as f64 - r.z).abs() < 1e-6
    );
    let d = gltf_direction(v3(1.0, 0.0, 0.0));
    assert_eq!(d, [0.0, 0.0, -1.0]);
}

#[test]
fn written_files() {
    let sources = Sources::load();
    for style in styles() {
        let name = style.id;
        let bytes = generate_glb(&style, &sources);
        assert!(
            bytes.len() < 8_000_000,
            "{name}: {} bytes is under 8 MB",
            bytes.len()
        );
        let glb = parse_glb(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        let build = build_style(&style);

        let materials = glb.doc["materials"].as_array().unwrap();
        let nodes = glb.doc["nodes"].as_array().unwrap();
        let mut present = 0;
        for part in Part::ALL {
            let section = &build.mesh[part];
            let material = materials.iter().position(|m| m["name"] == part.name());
            let mesh = glb.mesh_of_node(part.name());
            if section.is_empty() {
                assert!(
                    material.is_none() && mesh.is_none(),
                    "{name}: empty {} is absent",
                    part.name()
                );
                continue;
            }
            present += 1;
            let mesh = mesh.unwrap_or_else(|| panic!("{name}: node {}", part.name()));
            let prim = glb.primitive(mesh);
            assert_eq!(materials[prim.material]["name"], part.name());
            assert_eq!(prim.positions.len(), section.vertices.len());
            assert_eq!(prim.indices.len(), section.triangles.len());
            assert!(
                prim.indices
                    .iter()
                    .all(|i| (*i as usize) < prim.positions.len())
            );
            // Positions in pooltool's metres, glTF axes.
            for (p, v) in prim.positions.iter().zip(&section.vertices) {
                let m = gltf_position(*v);
                assert_eq!(*p, m);
            }
            // Unit normals, facing triangles (counter-clockwise from outside).
            for n in &prim.normals {
                let s = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                assert!((s - 1.0).abs() < 1e-4);
            }
            let mut backwards = 0;
            for t in prim.indices.chunks(3) {
                let at = |i: u32| prim.positions[i as usize].map(|c| c as f64);
                let (a, b, c) = (at(t[0]), at(t[1]), at(t[2]));
                let cross = v3(b[0] - a[0], b[1] - a[1], b[2] - a[2]).cross(v3(
                    c[0] - a[0],
                    c[1] - a[1],
                    c[2] - a[2],
                ));
                let n = |i: u32| prim.normals[i as usize].map(|c| c as f64);
                let (na, nb, nc) = (n(t[0]), n(t[1]), n(t[2]));
                let normal = v3(
                    na[0] + nb[0] + nc[0],
                    na[1] + nb[1] + nc[1],
                    na[2] + nb[2] + nc[2],
                );
                if cross.dot(normal) < -1e-12 * cross.size() * normal.size() {
                    backwards += 1;
                }
            }
            assert_eq!(
                backwards,
                0,
                "{name} {}: written triangles face their normals",
                part.name()
            );
        }
        assert_eq!(materials.len(), present, "{name}: one material per part");
        assert_eq!(glb.doc["meshes"].as_array().unwrap().len(), present);

        // The lamp is one node holding both lamp parts, so a viewer can hide it.
        let lamp = nodes
            .iter()
            .find(|n| n["name"] == "lamp")
            .expect("lamp node");
        assert_eq!(lamp["children"].as_array().unwrap().len(), 2);
        assert!(
            glb.mesh_of_node("lamp_body").is_some() && glb.mesh_of_node("lamp_light").is_some()
        );
        let scene_nodes = glb.doc["scenes"][0]["nodes"].as_array().unwrap();
        assert!(
            scene_nodes
                .iter()
                .any(|n| nodes[n.as_u64().unwrap() as usize]["name"] == "lamp")
        );
        assert!(
            !scene_nodes
                .iter()
                .any(|n| nodes[n.as_u64().unwrap() as usize]["name"] == "lamp_body"),
            "{name}: lamp parts hang below the lamp node only"
        );
        assert_eq!(glb.doc["scenes"][0]["extras"]["carom_style"], style.id);

        // The table box in the scene extras is the extent of everything but the lamp (what
        // pooltool's `TableRender.bounding_box` would measure with the lamp node hidden), in
        // pooltool's axes, and close to the box the server assumes.
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for (m, node) in nodes.iter().enumerate() {
            let name = node["name"].as_str().unwrap();
            let Some(mesh) = glb.mesh_of_node(name) else {
                continue;
            };
            let _ = m;
            if name.starts_with("lamp") {
                continue;
            }
            for p in glb.primitive(mesh).positions {
                for c in 0..3 {
                    lo[c] = lo[c].min(p[c]);
                    hi[c] = hi[c].max(p[c]);
                }
            }
        }
        let tb = &glb.doc["scenes"][0]["extras"]["carom_table_box"];
        let get = |key: &str| tb[key].as_f64().unwrap();
        // glTF (x, y, z) = pooltool (x, z, -y).
        assert!(
            (get("x_min") - lo[0] as f64).abs() < 1e-5
                && (get("x_max") - hi[0] as f64).abs() < 1e-5
        );
        assert!(
            (get("y_min") + hi[2] as f64).abs() < 1e-5
                && (get("y_max") + lo[2] as f64).abs() < 1e-5
        );
        assert!((get("top") - hi[1] as f64).abs() < 1e-5 && (get("floor") + 0.708).abs() < 1e-9);
        let server = TableGeometry::billiard_wip().server_box();
        assert!((get("x_min") - server.0).abs() < 0.06 && (get("x_max") - server.1).abs() < 0.06);
        assert!((get("y_min") - server.2).abs() < 0.06 && (get("y_max") - server.3).abs() < 0.06);

        // The cloth is a separate material with a recolorable factor and a texture; the
        // factors of every cloth are in its extras.
        let cloth = materials.iter().find(|m| m["name"] == "cloth").unwrap();
        assert!(cloth["pbrMetallicRoughness"]["baseColorTexture"].is_object());
        assert_eq!(cloth["extras"]["carom_cloth"], style.default_cloth);
        for (cloth_name, _) in CLOTHS {
            let factor = cloth["extras"]["carom_cloth_factors"][cloth_name]
                .as_array()
                .unwrap();
            assert_eq!(factor.len(), 4, "{name}: factor of the {cloth_name} cloth");
        }
        let own = cloth["extras"]["carom_cloth_factors"][style.default_cloth].clone();
        assert_eq!(cloth["pbrMetallicRoughness"]["baseColorFactor"], own);

        // Every embedded image decodes, is square and a power of two.
        for (i, _) in glb.doc["images"].as_array().unwrap().iter().enumerate() {
            let img = image::load_from_memory(glb.image_bytes(i)).expect("image decodes");
            assert_eq!(img.width(), img.height());
            assert!(img.width().is_power_of_two());
        }

        // Accessor bounds are the data's bounds (glTF requires it for POSITION).
        for mesh in glb.doc["meshes"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, _)| i)
        {
            let prim = glb.primitive(mesh);
            let acc = glb.doc["meshes"][mesh]["primitives"][0]["attributes"]["POSITION"]
                .as_u64()
                .unwrap() as usize;
            let (min, max) = (
                &glb.doc["accessors"][acc]["min"],
                &glb.doc["accessors"][acc]["max"],
            );
            for c in 0..3 {
                let lo = prim.positions.iter().map(|p| p[c]).fold(f32::MAX, f32::min);
                let hi = prim.positions.iter().map(|p| p[c]).fold(f32::MIN, f32::max);
                assert_eq!(min[c].as_f64().unwrap() as f32, lo);
                assert_eq!(max[c].as_f64().unwrap() as f32, hi);
            }
        }

        // In pooltool's metres: the floor 0.708 below the cloth, the rail top at 0.045, the
        // lamp at 1.99.
        let g = TableGeometry::billiard_wip();
        let low = (0..glb.doc["meshes"].as_array().unwrap().len())
            .map(|m| {
                glb.primitive(m)
                    .positions
                    .iter()
                    .map(|p| p[1])
                    .fold(f32::MAX, f32::min)
            })
            .fold(f32::MAX, f32::min);
        assert!(
            (low as f64 + g.height).abs() < 1e-5,
            "{name}: lowest point is the floor"
        );
        let rail = glb.primitive(glb.mesh_of_node("rail").unwrap());
        let rail_top = rail.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!(
            (rail_top as f64 - g.rail_top).abs() < 1e-6,
            "{name}: rail top height"
        );
        let light = glb.primitive(glb.mesh_of_node("lamp_light").unwrap());
        let lamp_low = light
            .positions
            .iter()
            .map(|p| p[1])
            .fold(f32::MAX, f32::min);
        assert!(
            (lamp_low as f64 - g.lights_height).abs() < 0.01,
            "{name}: lamp height"
        );
    }
}

#[test]
fn output_is_deterministic_and_matches_the_committed_assets() {
    let sources = Sources::load();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    for style in styles() {
        let first = generate_glb(&style, &sources);
        let second = generate_glb(&style, &sources);
        assert_eq!(first, second, "{}: two runs give the same bytes", style.id);

        // The committed file is this generator's output: same structure and same geometry
        // (compared with a tolerance, because trigonometric functions differ in the last bit
        // between platforms, and the JPEG bytes with them).
        let committed =
            std::fs::read(root.join(model_relative_path(&style))).unwrap_or_else(|_| {
                panic!("{}: run build-carom-tables and commit the files", style.id)
            });
        let (a, b) = (parse_glb(&first).unwrap(), parse_glb(&committed).unwrap());
        let count = a.doc["meshes"].as_array().unwrap().len();
        assert_eq!(
            count,
            b.doc["meshes"].as_array().unwrap().len(),
            "{}: parts",
            style.id
        );
        assert_eq!(
            a.doc["materials"].as_array().unwrap().len(),
            b.doc["materials"].as_array().unwrap().len()
        );
        assert_eq!(a.doc["nodes"], b.doc["nodes"], "{}: node tree", style.id);
        for m in 0..count {
            let (pa, pb) = (a.primitive(m), b.primitive(m));
            assert_eq!(pa.indices, pb.indices, "{}: mesh {m} indices", style.id);
            assert_eq!(pa.positions.len(), pb.positions.len());
            for (x, y) in pa.positions.iter().zip(&pb.positions) {
                for c in 0..3 {
                    assert!(
                        (x[c] - y[c]).abs() < 1e-5,
                        "{}: mesh {m} positions",
                        style.id
                    );
                }
            }
        }
        let images =
            |g: &carom_tables::read::Glb| g.doc["images"].as_array().map(|i| i.len()).unwrap_or(0);
        assert_eq!(images(&a), images(&b), "{}: images", style.id);
    }
    assert_eq!(PART_COUNT, Part::ALL.len());
}
