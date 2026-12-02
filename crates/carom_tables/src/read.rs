//! A small reader for the `.glb` files this crate writes (and the plain glTF subset they use).
//!
//! Used by the tests and by the preview renderer; it is not a general glTF loader.

use serde_json::Value;

/// A parsed `.glb`: the JSON document and the binary chunk.
pub struct Glb {
    pub doc: Value,
    pub bin: Vec<u8>,
}

/// One mesh primitive read back: pooltool's frame is *not* applied, the numbers are glTF's.
pub struct Primitive {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub material: usize,
}

/// Parse a `.glb` file.
pub fn parse_glb(data: &[u8]) -> Result<Glb, String> {
    if data.len() < 12 || &data[0..4] != b"glTF" {
        return Err("not a binary glTF file".to_string());
    }
    let version = u32::from_le_bytes(data[4..8].try_into().unwrap());
    if version != 2 {
        return Err(format!("glTF version {version}"));
    }
    let total = u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
    if total != data.len() {
        return Err(format!("header length {total}, file length {}", data.len()));
    }
    let mut doc = None;
    let mut bin = Vec::new();
    let mut offset = 12;
    while offset + 8 <= data.len() {
        let length = u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let kind = &data[offset + 4..offset + 8];
        let chunk = data
            .get(offset + 8..offset + 8 + length)
            .ok_or("chunk past the end")?;
        match kind {
            b"JSON" => doc = Some(serde_json::from_slice(chunk).map_err(|e| e.to_string())?),
            b"BIN\0" => bin = chunk.to_vec(),
            _ => {}
        }
        offset += 8 + length;
    }
    Ok(Glb {
        doc: doc.ok_or("no JSON chunk")?,
        bin,
    })
}

impl Glb {
    fn view_bytes(&self, view: usize) -> &[u8] {
        let v = &self.doc["bufferViews"][view];
        let offset = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        let length = v["byteLength"].as_u64().unwrap() as usize;
        &self.bin[offset..offset + length]
    }

    /// The bytes of an embedded image.
    pub fn image_bytes(&self, image: usize) -> &[u8] {
        let view = self.doc["images"][image]["bufferView"].as_u64().unwrap() as usize;
        self.view_bytes(view)
    }

    fn accessor_bytes(&self, accessor: usize) -> (&[u8], usize, u64) {
        let a = &self.doc["accessors"][accessor];
        let view = a["bufferView"].as_u64().unwrap() as usize;
        let count = a["count"].as_u64().unwrap() as usize;
        let component_type = a["componentType"].as_u64().unwrap();
        (self.view_bytes(view), count, component_type)
    }

    fn floats(&self, accessor: usize, width: usize) -> Vec<f32> {
        let (bytes, count, component_type) = self.accessor_bytes(accessor);
        assert_eq!(component_type, 5126);
        bytes[..count * width * 4]
            .chunks(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect()
    }

    fn indices(&self, accessor: usize) -> Vec<u32> {
        let (bytes, count, component_type) = self.accessor_bytes(accessor);
        match component_type {
            5123 => bytes[..count * 2]
                .chunks(2)
                .map(|b| u16::from_le_bytes(b.try_into().unwrap()) as u32)
                .collect(),
            5125 => bytes[..count * 4]
                .chunks(4)
                .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
                .collect(),
            other => panic!("index component type {other}"),
        }
    }

    /// The primitive of a mesh (the files hold exactly one per mesh).
    pub fn primitive(&self, mesh: usize) -> Primitive {
        let p = &self.doc["meshes"][mesh]["primitives"][0];
        let attr = |name: &str| p["attributes"][name].as_u64().unwrap() as usize;
        let to3 = |f: Vec<f32>| f.chunks(3).map(|c| [c[0], c[1], c[2]]).collect();
        let to2 = |f: Vec<f32>| f.chunks(2).map(|c| [c[0], c[1]]).collect();
        Primitive {
            positions: to3(self.floats(attr("POSITION"), 3)),
            normals: to3(self.floats(attr("NORMAL"), 3)),
            uvs: to2(self.floats(attr("TEXCOORD_0"), 2)),
            indices: self.indices(p["indices"].as_u64().unwrap() as usize),
            material: p["material"].as_u64().unwrap() as usize,
        }
    }

    /// Index of the mesh of the node with this name.
    pub fn mesh_of_node(&self, name: &str) -> Option<usize> {
        self.doc["nodes"]
            .as_array()?
            .iter()
            .find(|n| n["name"] == name)
            .and_then(|n| n["mesh"].as_u64())
            .map(|m| m as usize)
    }
}
