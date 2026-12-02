//! Writing a built table as a glTF 2.0 binary file.
//!
//! The file follows pooltool's table models (`pooltool/models/table/<name>/<name>.glb`): glTF's
//! y-up axes, which Panda3D's loader turns into pooltool's z-up axes as `(x, y, z) ->
//! (x, -z, y)`. In pooltool's frame the playing surface is `x` in `0..w`, `y` in `0..l`, the
//! cloth at `z = 0`, in metres. The builder frame of [`crate::mesh`] (x along the table, y
//! across, centimetres) maps to glTF as `(x, y, z) -> (y / 100, z / 100, -x / 100)`.
//!
//! One node and one mesh primitive per non-empty part, named after the part (see
//! [`Part::name`]); the node `lamp` holds the two lamp parts, so a viewer can hide the lamp by
//! hiding one node. Each part has its own material of the same name. The `cloth` material is
//! recolored by changing its `baseColorFactor`; its `extras` list the factors of every cloth
//! ([`crate::style::CLOTHS`]).

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::builder::CaromBuild;
use crate::mesh::{Section, V3};
use crate::style::*;
use crate::textures::{self, CLOTH_HEADROOM, Sources};

/// Map a point of the builder frame (cm) to glTF (m).
pub fn gltf_position(p: V3) -> [f32; 3] {
    [
        (p.y / 100.0) as f32,
        (p.z / 100.0) as f32,
        (-p.x / 100.0) as f32,
    ]
}

/// Map a direction of the builder frame to glTF.
pub fn gltf_direction(n: V3) -> [f32; 3] {
    [n.y as f32, n.z as f32, -n.x as f32]
}

/// Binary buffer and the JSON arrays that point into it.
#[derive(Default)]
struct Gltf {
    bin: Vec<u8>,
    buffer_views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Gltf {
    fn align(&mut self) {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
    }

    fn add_view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        self.align();
        let offset = self.bin.len();
        self.bin.extend_from_slice(bytes);
        let mut view = json!({"buffer": 0, "byteOffset": offset, "byteLength": bytes.len()});
        if let Some(target) = target {
            view["target"] = json!(target);
        }
        self.buffer_views.push(view);
        self.buffer_views.len() - 1
    }

    fn add_floats(&mut self, data: &[f32], components: usize, with_bounds: bool) -> usize {
        let bytes: Vec<u8> = data.iter().flat_map(|f| f.to_le_bytes()).collect();
        let view = self.add_view(&bytes, Some(34962));
        let count = data.len() / components;
        let mut accessor = json!({
            "bufferView": view,
            "componentType": 5126,
            "count": count,
            "type": if components == 3 { "VEC3" } else { "VEC2" },
        });
        if with_bounds {
            let mut min = [f32::MAX; 3];
            let mut max = [f32::MIN; 3];
            for v in data.chunks(3) {
                for c in 0..3 {
                    min[c] = min[c].min(v[c]);
                    max[c] = max[c].max(v[c]);
                }
            }
            accessor["min"] = json!(min);
            accessor["max"] = json!(max);
        }
        self.accessors.push(accessor);
        self.accessors.len() - 1
    }

    fn add_indices(&mut self, indices: &[u32], vertex_count: usize) -> usize {
        let (bytes, component_type): (Vec<u8>, u32) = if vertex_count <= u16::MAX as usize {
            (
                indices
                    .iter()
                    .flat_map(|i| (*i as u16).to_le_bytes())
                    .collect(),
                5123,
            )
        } else {
            (indices.iter().flat_map(|i| i.to_le_bytes()).collect(), 5125)
        };
        let view = self.add_view(&bytes, Some(34963));
        self.accessors.push(json!({
            "bufferView": view,
            "componentType": component_type,
            "count": indices.len(),
            "type": "SCALAR",
        }));
        self.accessors.len() - 1
    }
}

/// The scale applied to a part's UVs (metres) to get texture coordinates.
fn uv_scale(look: &SurfaceLook) -> f64 {
    match look.kind {
        SurfaceKind::Wood | SurfaceKind::Cloth => look.texture_scale as f64,
        _ => 1.0,
    }
}

fn wood_key(look: &SurfaceLook) -> String {
    format!(
        "{:?}/{:?}/{}/{}",
        look.color, look.grain_color, look.grain_pivot, look.grain_contrast
    )
}

/// The base color factor of the cloth material for a color (linear).
pub fn cloth_base_color_factor(color: Rgb) -> [f32; 4] {
    [
        (color[0] * CLOTH_HEADROOM).min(1.0),
        (color[1] * CLOTH_HEADROOM).min(1.0),
        (color[2] * CLOTH_HEADROOM).min(1.0),
        1.0,
    ]
}

/// Write the table as a `.glb`. The cloth is the style's default cloth; the factors of every
/// cloth are in the `extras` of the `cloth` material.
pub fn write_glb(build: &CaromBuild, style: &Style, sources: &Sources) -> Vec<u8> {
    let mut gltf = Gltf::default();
    let mut images: Vec<Value> = Vec::new();
    let mut textures: Vec<Value> = Vec::new();
    let mut texture_of: HashMap<String, usize> = HashMap::new();
    let mut materials: Vec<Value> = Vec::new();
    let mut meshes: Vec<Value> = Vec::new();
    let mut nodes: Vec<Value> = Vec::new();
    let mut scene_nodes: Vec<usize> = Vec::new();
    let mut lamp_children: Vec<usize> = Vec::new();
    let mut uses_clearcoat = false;
    let mut uses_emissive_strength = false;

    let mut add_texture = |gltf: &mut Gltf, key: String, bake: &dyn Fn() -> Vec<u8>| -> usize {
        if let Some(index) = texture_of.get(&key) {
            return *index;
        }
        let view = gltf.add_view(&bake(), None);
        images.push(json!({"bufferView": view, "mimeType": "image/jpeg", "name": key}));
        textures.push(json!({"sampler": 0, "source": images.len() - 1}));
        texture_of.insert(key, textures.len() - 1);
        textures.len() - 1
    };

    for part in Part::ALL {
        let section: &Section = &build.mesh[part];
        if section.is_empty() {
            continue;
        }
        let look = style.look(part);
        let scale = uv_scale(look);

        // Geometry.
        let positions: Vec<f32> = section
            .vertices
            .iter()
            .flat_map(|p| gltf_position(*p))
            .collect();
        let normals: Vec<f32> = section
            .normals
            .iter()
            .flat_map(|n| gltf_direction(*n))
            .collect();
        let uvs: Vec<f32> = section
            .uvs
            .iter()
            .flat_map(|uv| [(uv.x * scale) as f32, (uv.y * scale) as f32])
            .collect();
        let position = gltf.add_floats(&positions, 3, true);
        let normal = gltf.add_floats(&normals, 3, false);
        let uv = gltf.add_floats(&uvs, 2, false);
        let indices = gltf.add_indices(&section.triangles, section.vertices.len());

        // Material.
        let mut pbr = json!({
            "baseColorFactor": [look.color[0], look.color[1], look.color[2], 1.0],
            "metallicFactor": look.metallic,
            "roughnessFactor": look.roughness,
        });
        let mut material = json!({"name": part.name(), "doubleSided": false});
        let mut extensions = serde_json::Map::new();
        match look.kind {
            SurfaceKind::Cloth => {
                let tex = add_texture(&mut gltf, "cloth".to_string(), &|| {
                    textures::encode_jpeg(&textures::bake_cloth(sources))
                });
                pbr["baseColorTexture"] = json!({"index": tex, "texCoord": 0});
                pbr["baseColorFactor"] = json!(cloth_base_color_factor(look.color));
                let mut cloths = serde_json::Map::new();
                for (name, rgb) in CLOTHS {
                    let linear = srgb(rgb[0], rgb[1], rgb[2]);
                    cloths.insert(name.to_string(), json!(cloth_base_color_factor(linear)));
                }
                material["extras"] = json!({
                    "carom_cloth": style.default_cloth,
                    "carom_cloth_factors": cloths,
                });
            }
            SurfaceKind::Wood => {
                let tex = add_texture(&mut gltf, format!("wood/{}", wood_key(look)), &|| {
                    textures::encode_jpeg(&textures::bake_wood(look, sources))
                });
                pbr["baseColorTexture"] = json!({"index": tex, "texCoord": 0});
                pbr["baseColorFactor"] = json!([1.0, 1.0, 1.0, 1.0]);
            }
            SurfaceKind::Paint => {}
            SurfaceKind::Emissive => {
                let c = look.color;
                pbr["baseColorFactor"] = json!([c[0] * 0.2, c[1] * 0.2, c[2] * 0.2, 1.0]);
                material["emissiveFactor"] = json!([c[0].min(1.0), c[1].min(1.0), c[2].min(1.0)]);
                extensions.insert(
                    "KHR_materials_emissive_strength".to_string(),
                    json!({"emissiveStrength": look.emissive}),
                );
                uses_emissive_strength = true;
            }
        }
        if look.coat > 0.0 && matches!(look.kind, SurfaceKind::Wood | SurfaceKind::Paint) {
            extensions.insert(
                "KHR_materials_clearcoat".to_string(),
                json!({
                    "clearcoatFactor": look.coat,
                    "clearcoatRoughnessFactor": look.coat_roughness,
                }),
            );
            uses_clearcoat = true;
        }
        material["pbrMetallicRoughness"] = pbr;
        if !extensions.is_empty() {
            material["extensions"] = Value::Object(extensions);
        }
        materials.push(material);

        meshes.push(json!({
            "name": part.name(),
            "primitives": [{
                "attributes": {"POSITION": position, "NORMAL": normal, "TEXCOORD_0": uv},
                "indices": indices,
                "material": materials.len() - 1,
                "mode": 4,
            }],
        }));
        nodes.push(json!({"name": part.name(), "mesh": meshes.len() - 1}));
        let node = nodes.len() - 1;
        if part.is_lamp() {
            lamp_children.push(node);
        } else {
            scene_nodes.push(node);
        }
    }
    if !lamp_children.is_empty() {
        nodes.push(json!({"name": "lamp", "children": lamp_children}));
        scene_nodes.push(nodes.len() - 1);
    }

    let mut extensions_used = Vec::new();
    if uses_clearcoat {
        extensions_used.push("KHR_materials_clearcoat");
    }
    if uses_emissive_strength {
        extensions_used.push("KHR_materials_emissive_strength");
    }
    // The table's outer extent in pooltool's axes, as `TableBox` of pooltool measures it
    // from a model: everything but the lamp, which hangs high above the table.
    let non_lamp: Vec<Part> = Part::ALL.into_iter().filter(|p| !p.is_lamp()).collect();
    let bounds = build
        .mesh
        .bounds_of(&non_lamp)
        .expect("a table has non-lamp parts");
    let table_box = json!({
        "x_min": bounds.min.y / 100.0,
        "x_max": bounds.max.y / 100.0,
        "y_min": bounds.min.x / 100.0,
        "y_max": bounds.max.x / 100.0,
        "top": bounds.max.z / 100.0,
        "floor": build.floor_z / 100.0,
    });
    let total = gltf.bin.len();
    let mut doc = json!({
        "asset": {
            "version": "2.0",
            "generator": format!("carom_tables {}", env!("CARGO_PKG_VERSION")),
        },
        "scene": 0,
        "scenes": [{
            "name": style.model_name(),
            "nodes": scene_nodes,
            "extras": {
                "carom_style": style.id,
                "carom_display_name": style.display_name,
                "carom_lamp_node": "lamp",
                "carom_table_box": table_box,
            },
        }],
        "nodes": nodes,
        "meshes": meshes,
        "materials": materials,
        "accessors": gltf.accessors,
        "bufferViews": gltf.buffer_views,
        "buffers": [{"byteLength": total}],
    });
    if !images.is_empty() {
        doc["images"] = json!(images);
        doc["textures"] = json!(textures);
        doc["samplers"] =
            json!([{"magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497}]);
    }
    if !extensions_used.is_empty() {
        doc["extensionsUsed"] = json!(extensions_used);
    }
    assemble(&doc, &gltf.bin)
}

/// A `.glb` container: header, JSON chunk (padded with spaces), BIN chunk (padded with zeros).
fn assemble(doc: &Value, bin: &[u8]) -> Vec<u8> {
    let mut json_bytes = serde_json::to_vec(doc).expect("the glTF document serializes");
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }
    let mut bin = bin.to_vec();
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&0x4654_6C67u32.to_le_bytes()); // "glTF"
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes()); // "JSON"
    out.extend_from_slice(&json_bytes);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004E_4942u32.to_le_bytes()); // "BIN\0"
    out.extend_from_slice(&bin);
    out
}
