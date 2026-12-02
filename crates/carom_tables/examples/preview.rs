//! A small software renderer that draws one of the generated `.glb` files to a PNG.
//!
//! It exists to look at the tables without a game engine: perspective camera, z-buffer, a key
//! light and a fill light, a hemisphere "environment" for ambient light and reflections,
//! Blinn-Phong highlights from roughness and metalness, a clear coat lobe, emissive colors, base
//! color textures and factors. It draws no shadows (only a soft dark patch on the floor).
//!
//! Usage:
//! `cargo run -p carom_tables --release --example preview -- <file.glb> <out.png>
//!  [--view corner|side|end|top|close|low|lamp|detail] [--cloth blue|green|grey]
//!  [--size 1280x720] [--lamp]`

use std::path::PathBuf;

use carom_tables::read::{Glb, parse_glb};
use carom_tables::style::{CLOTHS, srgb};
use carom_tables::textures::CLOTH_HEADROOM;

type V = [f32; 3];

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V, k: f32) -> V {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: V) -> V {
    let l = dot(a, a).sqrt().max(1e-12);
    mul(a, 1.0 / l)
}
fn lerp3(a: V, b: V, t: f32) -> V {
    add(mul(a, 1.0 - t), mul(b, t))
}

struct Material {
    factor: [f32; 4],
    texture: Option<usize>,
    metallic: f32,
    roughness: f32,
    emissive: V,
    coat: f32,
    coat_roughness: f32,
}

struct Texture {
    w: usize,
    h: usize,
    /// Linear RGB.
    data: Vec<V>,
}

impl Texture {
    fn sample(&self, uv: [f32; 2]) -> V {
        let x = uv[0] * self.w as f32 - 0.5;
        let y = uv[1] * self.h as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |xi: i64, yi: i64| {
            self.data[(yi.rem_euclid(self.h as i64) as usize) * self.w
                + xi.rem_euclid(self.w as i64) as usize]
        };
        let (xi, yi) = (x0 as i64, y0 as i64);
        let top = lerp3(at(xi, yi), at(xi + 1, yi), fx);
        let bottom = lerp3(at(xi, yi + 1), at(xi + 1, yi + 1), fx);
        lerp3(top, bottom, fy)
    }
}

#[derive(Clone, Copy)]
struct Vertex {
    view: V,
    world: V,
    normal: V,
    uv: [f32; 2],
}

fn mix(a: Vertex, b: Vertex, t: f32) -> Vertex {
    Vertex {
        view: lerp3(a.view, b.view, t),
        world: lerp3(a.world, b.world, t),
        normal: lerp3(a.normal, b.normal, t),
        uv: [
            a.uv[0] + (b.uv[0] - a.uv[0]) * t,
            a.uv[1] + (b.uv[1] - a.uv[1]) * t,
        ],
    }
}

fn clip_near(tri: [Vertex; 3]) -> Vec<[Vertex; 3]> {
    const NEAR: f32 = 0.05;
    let inside = |v: &Vertex| -v.view[2] > NEAR;
    let mut poly: Vec<Vertex> = Vec::new();
    for i in 0..3 {
        let a = tri[i];
        let b = tri[(i + 1) % 3];
        let (ia, ib) = (inside(&a), inside(&b));
        if ia {
            poly.push(a);
        }
        if ia != ib {
            let t = (-NEAR - a.view[2]) / (b.view[2] - a.view[2]);
            poly.push(mix(a, b, t));
        }
    }
    let mut out = Vec::new();
    for i in 1..poly.len().saturating_sub(1) {
        out.push([poly[0], poly[i], poly[i + 1]]);
    }
    out
}

struct Scene {
    materials: Vec<Material>,
    textures: Vec<Texture>,
    /// Per node name, the primitives (world positions in glTF axes), normals, uvs, indices, material.
    draws: Vec<Draw>,
}

struct Draw {
    name: String,
    positions: Vec<V>,
    normals: Vec<V>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
    material: usize,
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn load_scene(glb: &Glb, cloth: Option<&str>, show_lamp: bool) -> Scene {
    let doc = &glb.doc;
    let mut textures = Vec::new();
    for tex in doc["textures"].as_array().cloned().unwrap_or_default() {
        let image = tex["source"].as_u64().unwrap() as usize;
        let img = image::load_from_memory(glb.image_bytes(image))
            .unwrap()
            .to_rgb8();
        let data = img
            .pixels()
            .map(|p| {
                [
                    srgb_to_linear(p.0[0] as f32 / 255.0),
                    srgb_to_linear(p.0[1] as f32 / 255.0),
                    srgb_to_linear(p.0[2] as f32 / 255.0),
                ]
            })
            .collect();
        textures.push(Texture {
            w: img.width() as usize,
            h: img.height() as usize,
            data,
        });
    }
    let mut materials = Vec::new();
    for m in doc["materials"].as_array().unwrap() {
        let pbr = &m["pbrMetallicRoughness"];
        let mut factor = [1.0f32; 4];
        if let Some(f) = pbr["baseColorFactor"].as_array() {
            for (i, v) in f.iter().enumerate() {
                factor[i] = v.as_f64().unwrap() as f32;
            }
        }
        if let (Some(name), Some(extras)) = (cloth, m["extras"].get("carom_cloth_factors")) {
            if let Some(f) = extras[name].as_array() {
                for (i, v) in f.iter().enumerate() {
                    factor[i] = v.as_f64().unwrap() as f32;
                }
            }
        }
        let strength = m["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"]
            .as_f64()
            .unwrap_or(1.0) as f32;
        let emissive = m["emissiveFactor"]
            .as_array()
            .map(|e| {
                [
                    e[0].as_f64().unwrap() as f32 * strength,
                    e[1].as_f64().unwrap() as f32 * strength,
                    e[2].as_f64().unwrap() as f32 * strength,
                ]
            })
            .unwrap_or([0.0; 3]);
        let coat = &m["extensions"]["KHR_materials_clearcoat"];
        materials.push(Material {
            factor,
            texture: pbr["baseColorTexture"]["index"]
                .as_u64()
                .map(|i| i as usize),
            metallic: pbr["metallicFactor"].as_f64().unwrap_or(1.0) as f32,
            roughness: pbr["roughnessFactor"].as_f64().unwrap_or(1.0) as f32,
            emissive,
            coat: coat["clearcoatFactor"].as_f64().unwrap_or(0.0) as f32,
            coat_roughness: coat["clearcoatRoughnessFactor"].as_f64().unwrap_or(0.0) as f32,
        });
    }
    let mut draws = Vec::new();
    let nodes = doc["nodes"].as_array().unwrap();
    let visit = |index: usize, draws: &mut Vec<Draw>| {
        let node = &nodes[index];
        let name = node["name"].as_str().unwrap_or("").to_string();
        if let Some(mesh) = node["mesh"].as_u64() {
            let p = glb.primitive(mesh as usize);
            draws.push(Draw {
                name,
                positions: p.positions,
                normals: p.normals,
                uvs: p.uvs,
                indices: p.indices,
                material: p.material,
            });
        }
    };
    for n in doc["scenes"][0]["nodes"].as_array().unwrap() {
        let index = n.as_u64().unwrap() as usize;
        if let Some(children) = nodes[index]["children"].as_array() {
            if show_lamp {
                for c in children {
                    visit(c.as_u64().unwrap() as usize, &mut draws);
                }
            }
        } else {
            visit(index, &mut draws);
        }
    }
    Scene {
        materials,
        textures,
        draws,
    }
}

struct Camera {
    eye: V,
    right: V,
    up: V,
    forward: V,
    tan_half: f32,
    aspect: f32,
}

impl Camera {
    fn look_at(eye: V, target: V, aspect: f32, fov_degrees: f32) -> Camera {
        let forward = norm(sub(target, eye));
        let mut up_hint = [0.0, 1.0, 0.0];
        if forward[1].abs() > 0.999 {
            up_hint = [0.0, 0.0, -1.0];
        }
        let right = norm(cross(forward, up_hint));
        let up = cross(right, forward);
        Camera {
            eye,
            right,
            up,
            forward,
            tan_half: (fov_degrees.to_radians() / 2.0).tan(),
            aspect,
        }
    }

    fn to_view(&self, p: V) -> V {
        let d = sub(p, self.eye);
        [dot(d, self.right), dot(d, self.up), -dot(d, self.forward)]
    }
}

struct Light {
    to_light: V,
    color: V,
}

fn hemisphere(n: V) -> V {
    let t = n[1] * 0.5 + 0.5;
    lerp3([0.10, 0.09, 0.09], [0.55, 0.58, 0.65], t)
}

fn shade(
    material: &Material,
    textures: &[Texture],
    uv: [f32; 2],
    world: V,
    normal: V,
    eye: V,
    lights: &[Light],
    two_sided_fix: bool,
) -> V {
    let mut base = [material.factor[0], material.factor[1], material.factor[2]];
    if let Some(t) = material.texture {
        let s = textures[t].sample(uv);
        base = [base[0] * s[0], base[1] * s[1], base[2] * s[2]];
    }
    let v = norm(sub(eye, world));
    let mut n = norm(normal);
    if two_sided_fix && dot(n, v) < 0.0 {
        n = mul(n, -1.0);
    }
    let metal = material.metallic;
    let diffuse_color = mul(base, 1.0 - metal);
    let f0 = lerp3([0.04; 3], base, metal);
    let rough = material.roughness.clamp(0.05, 1.0);
    let shininess = (2.0 / (rough * rough * rough * rough) - 2.0).clamp(4.0, 4000.0);
    let mut color = [0.0; 3];
    // Ambient and fake reflections of the hemisphere.
    let ambient = hemisphere(n);
    for c in 0..3 {
        color[c] += diffuse_color[c] * ambient[c];
    }
    let r = sub(mul(n, 2.0 * dot(n, v)), v);
    let env = hemisphere(r);
    let fresnel = (1.0 - dot(n, v).max(0.0)).powi(5);
    for c in 0..3 {
        let spec_f = f0[c] + (1.0 - f0[c]) * fresnel;
        color[c] += env[c] * spec_f * (1.0 - rough * 0.75);
    }
    for light in lights {
        let ndl = dot(n, light.to_light).max(0.0);
        if ndl <= 0.0 {
            continue;
        }
        let h = norm(add(light.to_light, v));
        let ndh = dot(n, h).max(0.0);
        let spec = ndh.powf(shininess) * (shininess + 8.0) / (8.0 * std::f32::consts::PI);
        let coat_shininess =
            (2.0 / (material.coat_roughness.clamp(0.04, 1.0).powi(4)) - 2.0).clamp(4.0, 8000.0);
        let coat_spec = ndh.powf(coat_shininess) * (coat_shininess + 8.0)
            / (8.0 * std::f32::consts::PI)
            * material.coat
            * 0.04;
        for c in 0..3 {
            color[c] += (diffuse_color[c] / std::f32::consts::PI * 3.0 + f0[c] * spec + coat_spec)
                * ndl
                * light.color[c];
        }
    }
    for c in 0..3 {
        color[c] += material.emissive[c];
    }
    color
}

fn tonemap(c: V, exposure: f32) -> [u8; 3] {
    let mut out = [0u8; 3];
    for i in 0..3 {
        let x = c[i] * exposure;
        let mapped = x / (1.0 + x);
        let g = if mapped <= 0.003_130_8 {
            mapped * 12.92
        } else {
            1.055 * mapped.powf(1.0 / 2.4) - 0.055
        };
        out[i] = (g.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    }
    out
}

struct Target {
    w: usize,
    h: usize,
    color: Vec<V>,
    depth: Vec<f32>,
}

#[allow(clippy::too_many_arguments)]
fn draw_triangle(
    target: &mut Target,
    cam: &Camera,
    tri: [Vertex; 3],
    material: &Material,
    textures: &[Texture],
    lights: &[Light],
    cull: bool,
) {
    // Backface culling in world space: counter-clockwise from outside is the front.
    let face = cross(
        sub(tri[1].world, tri[0].world),
        sub(tri[2].world, tri[0].world),
    );
    if cull && dot(face, sub(cam.eye, tri[0].world)) <= 0.0 {
        return;
    }
    for clipped in clip_near(tri) {
        let mut sx = [0.0f32; 3];
        let mut sy = [0.0f32; 3];
        let mut inv = [0.0f32; 3];
        for i in 0..3 {
            let p = clipped[i].view;
            let depth = -p[2];
            inv[i] = 1.0 / depth;
            let ndc_x = p[0] / depth / (cam.tan_half * cam.aspect);
            let ndc_y = p[1] / depth / cam.tan_half;
            sx[i] = (ndc_x * 0.5 + 0.5) * target.w as f32;
            sy[i] = (1.0 - (ndc_y * 0.5 + 0.5)) * target.h as f32;
        }
        let area = (sx[1] - sx[0]) * (sy[2] - sy[0]) - (sx[2] - sx[0]) * (sy[1] - sy[0]);
        if area.abs() < 1e-9 {
            continue;
        }
        let min_x = sx.iter().cloned().fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let max_x = (sx.iter().cloned().fold(f32::MIN, f32::max).ceil() as i64)
            .min(target.w as i64 - 1)
            .max(0) as usize;
        let min_y = sy.iter().cloned().fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let max_y = (sy.iter().cloned().fold(f32::MIN, f32::max).ceil() as i64)
            .min(target.h as i64 - 1)
            .max(0) as usize;
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let w0 = ((sx[1] - px) * (sy[2] - py) - (sx[2] - px) * (sy[1] - py)) / area;
                let w1 = ((sx[2] - px) * (sy[0] - py) - (sx[0] - px) * (sy[2] - py)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let one_over_depth = w0 * inv[0] + w1 * inv[1] + w2 * inv[2];
                let depth = 1.0 / one_over_depth;
                let index = y * target.w + x;
                if depth >= target.depth[index] {
                    continue;
                }
                target.depth[index] = depth;
                let pw = [
                    w0 * inv[0] * depth,
                    w1 * inv[1] * depth,
                    w2 * inv[2] * depth,
                ];
                let interp3 = |f: &dyn Fn(&Vertex) -> V| -> V {
                    let mut r = [0.0; 3];
                    for (k, w) in pw.iter().enumerate() {
                        let a = f(&clipped[k]);
                        for c in 0..3 {
                            r[c] += a[c] * w;
                        }
                    }
                    r
                };
                let world = interp3(&|v| v.world);
                let normal = interp3(&|v| v.normal);
                let uv = [
                    clipped[0].uv[0] * pw[0] + clipped[1].uv[0] * pw[1] + clipped[2].uv[0] * pw[2],
                    clipped[0].uv[1] * pw[0] + clipped[1].uv[1] * pw[1] + clipped[2].uv[1] * pw[2],
                ];
                target.color[index] = shade(
                    material, textures, uv, world, normal, cam.eye, lights, false,
                );
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!(
            "usage: preview <file.glb> <out.png> [--view V] [--cloth C] [--size WxH] [--lamp]"
        );
        std::process::exit(2);
    }
    let glb_path = PathBuf::from(&args[0]);
    let out_path = PathBuf::from(&args[1]);
    let mut view = "corner".to_string();
    let mut cloth: Option<String> = None;
    let mut size = (1280usize, 720usize);
    let mut lamp = false;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--view" => {
                view = args[i + 1].clone();
                i += 1;
            }
            "--cloth" => {
                cloth = Some(args[i + 1].clone());
                i += 1;
            }
            "--size" => {
                let (w, h) = args[i + 1].split_once('x').expect("WxH");
                size = (w.parse().unwrap(), h.parse().unwrap());
                i += 1;
            }
            "--lamp" => lamp = true,
            other => panic!("unknown argument {other}"),
        }
        i += 1;
    }
    let _ = (CLOTHS, srgb, CLOTH_HEADROOM);
    let glb = parse_glb(&std::fs::read(&glb_path).expect("read glb")).expect("parse glb");
    let show_lamp = lamp || view == "lamp";
    let scene = load_scene(&glb, cloth.as_deref(), show_lamp);

    // Table in glTF axes: x across (0..1.42), y up, z = -pooltool y (0 .. -2.84).
    let center = [0.71f32, 0.0, -1.42];
    // (target, yaw degrees around the table from the -z... short end, pitch, distance)
    let (target, yaw, pitch, dist, fov) = match view.as_str() {
        "corner" => ([0.71, -0.30, -1.42], 38.0f32, 24.0f32, 4.6f32, 30.0f32),
        "side" => ([0.71, -0.25, -1.42], 90.0, 9.0, 5.2, 30.0),
        "end" => ([0.71, -0.25, -1.42], 0.0, 22.0, 3.9, 30.0),
        "top" => ([0.71, 0.0, -1.42], 0.0, 89.9, 4.4, 30.0),
        "close" => ([0.05, -0.10, -0.12], 40.0, 28.0, 1.2, 35.0),
        "detail" => ([0.0, -0.20, -0.05], 25.0, 18.0, 1.9, 35.0),
        "low" => ([0.71, -0.40, -1.42], 28.0, 6.0, 5.0, 30.0),
        "lamp" => ([0.71, 0.9, -1.42], 38.0, 12.0, 6.0, 30.0),
        other => panic!("unknown view {other}"),
    };
    let yaw_r = yaw.to_radians();
    let pitch_r = pitch.to_radians();
    // yaw 0: camera beyond the far short end (z < -l... use +z side of the table: z > 0), looking -z
    let offset = [
        dist * pitch_r.cos() * yaw_r.sin(),
        dist * pitch_r.sin(),
        dist * pitch_r.cos() * yaw_r.cos(),
    ];
    let eye = add(target, offset);
    let (w, h) = (size.0 * 2, size.1 * 2);
    let cam = Camera::look_at(eye, target, w as f32 / h as f32, fov);
    let lights = [
        Light {
            to_light: norm([0.35, 1.0, 0.45]),
            color: [1.0, 0.96, 0.9],
        },
        Light {
            to_light: norm([-0.6, 0.5, -0.4]),
            color: [0.35, 0.4, 0.5],
        },
        Light {
            to_light: norm(sub(eye, target)),
            color: [0.25, 0.25, 0.26],
        },
    ];
    let mut target_buf = Target {
        w,
        h,
        color: vec![[0.02, 0.02, 0.022]; w * h],
        depth: vec![f32::MAX; w * h],
    };

    // Floor: a large quad with a soft dark patch under the table, drawn as a few strips so
    // that the patch has a gradient (a flat-shaded quad has no per-pixel shading hook).
    let floor_y = -0.708f32;
    let floor_material = Material {
        factor: [0.07, 0.065, 0.06, 1.0],
        texture: None,
        metallic: 0.0,
        roughness: 0.9,
        emissive: [0.0; 3],
        coat: 0.0,
        coat_roughness: 0.15,
    };
    let steps = 160;
    let extent = 14.0f32;
    for ix in 0..steps {
        for iz in 0..steps {
            let x0 = center[0] - extent + 2.0 * extent * ix as f32 / steps as f32;
            let x1 = center[0] - extent + 2.0 * extent * (ix + 1) as f32 / steps as f32;
            let z0 = center[2] - extent + 2.0 * extent * iz as f32 / steps as f32;
            let z1 = center[2] - extent + 2.0 * extent * (iz + 1) as f32 / steps as f32;
            let mx = 0.5 * (x0 + x1);
            let mz = 0.5 * (z0 + z1);
            let dx = ((mx - center[0]).abs() - 0.9).max(0.0);
            let dz = ((mz - center[2]).abs() - 1.7).max(0.0);
            let shade_k =
                (0.25 + 0.75 * (1.0 - (-(dx * dx + dz * dz) / 0.8).exp())).clamp(0.0, 1.0);
            let material = Material {
                factor: [
                    floor_material.factor[0] * shade_k,
                    floor_material.factor[1] * shade_k,
                    floor_material.factor[2] * shade_k,
                    1.0,
                ],
                ..Material {
                    texture: None,
                    metallic: 0.0,
                    roughness: 0.9,
                    emissive: [0.0; 3],
                    coat: 0.0,
                    coat_roughness: 0.15,
                    factor: [0.0; 4],
                }
            };
            let corner = |x: f32, z: f32| {
                let p = [x, floor_y, z];
                Vertex {
                    view: cam.to_view(p),
                    world: p,
                    normal: [0.0, 1.0, 0.0],
                    uv: [0.0, 0.0],
                }
            };
            let (a, b, c, d) = (
                corner(x0, z0),
                corner(x0, z1),
                corner(x1, z1),
                corner(x1, z0),
            );
            draw_triangle(
                &mut target_buf,
                &cam,
                [a, b, c],
                &material,
                &scene.textures,
                &lights,
                false,
            );
            draw_triangle(
                &mut target_buf,
                &cam,
                [a, c, d],
                &material,
                &scene.textures,
                &lights,
                false,
            );
        }
    }

    for draw in &scene.draws {
        let material = &scene.materials[draw.material];
        for tri in draw.indices.chunks(3) {
            let mut vs = [Vertex {
                view: [0.0; 3],
                world: [0.0; 3],
                normal: [0.0; 3],
                uv: [0.0; 2],
            }; 3];
            for (k, vertex) in vs.iter_mut().enumerate() {
                let index = tri[k] as usize;
                *vertex = Vertex {
                    view: cam.to_view(draw.positions[index]),
                    world: draw.positions[index],
                    normal: draw.normals[index],
                    uv: draw.uvs[index],
                };
            }
            draw_triangle(
                &mut target_buf,
                &cam,
                vs,
                material,
                &scene.textures,
                &lights,
                true,
            );
        }
        let _ = &draw.name;
    }

    // Downsample 2x2 and write.
    let mut img = image::RgbImage::new(size.0 as u32, size.1 as u32);
    for y in 0..size.1 {
        for x in 0..size.0 {
            let mut sum = [0.0f32; 3];
            for dy in 0..2 {
                for dx in 0..2 {
                    let p = target_buf.color[(2 * y + dy) * w + 2 * x + dx];
                    // Average after tone mapping would be nicer; average in linear is fine.
                    for c in 0..3 {
                        sum[c] += p[c] * 0.25;
                    }
                }
            }
            img.put_pixel(x as u32, y as u32, image::Rgb(tonemap(sum, 1.15)));
        }
    }
    img.save(&out_path).expect("write png");
    println!("wrote {}", out_path.display());
}
