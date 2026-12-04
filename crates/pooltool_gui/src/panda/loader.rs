//! No Python original (Panda3D `Loader`, `panda3d-gltf`): `loader.loadModel(path)`
//! for glTF files, on Bevy's glTF loader.
//!
//! What `loadModel` gives pooltool, and what is kept:
//!
//! * **Synchronous.** [`load_model`] returns a finished model, so that the
//!   caller can measure it right away (`getTightBounds`, as `BallRender` and
//!   `TableRender` do). It waits for Bevy's asynchronous loader and spawns the
//!   scene at once.
//! * **A `ModelRoot` node** with the identity transform, named after the file,
//!   not attached to anything until the caller says `reparentTo`. Below it are
//!   the top-level nodes of the glTF scene with their glTF names, so that
//!   `find("cushion_long")` finds the same nodes as in Panda.
//! * **Axis conversion.** glTF is y up, Panda3D is z up: the top-level nodes
//!   carry the rotation [`gltf_to_panda`], unless the file lists `BP_zup` in its
//!   `extensionsUsed` (`skip_axis_conversion`).
//! * **A model cache.** Loading the same file again shares the assets (meshes,
//!   materials, textures) with the first load, as Panda's model cache does;
//!   [`ModelCache`] keeps them alive for the whole session.
//! * **Textures.** Colour textures are sRGB (Bevy's glTF loader does that),
//!   mipmapped as Panda's `FT_linear_mipmap_linear` would be ([`generate_mipmaps`]),
//!   unless [`set_min_filter_linear`] was asked for (`tex.set_minfilter(FT_linear)`
//!   in `BallRender.init_sphere`).
//! * **Materials.** Every mesh of the model remembers its glTF material
//!   ([`PandaGeom`]); the shader materials that are drawn are made from it and
//!   from the render attributes of the node and its ancestors by
//!   [`crate::simplepbr::update_materials`]. `alphaMode: BLEND` becomes alpha
//!   blending and `doubleSided` switches culling off, both carried by the glTF
//!   material Bevy loads.
//! * **Texture coordinates.** A mesh without `TEXCOORD_0` gets (0, 0) at every
//!   vertex ([`add_missing_uvs`]), the value Panda3D gives the shader for a vertex
//!   input that the geometry lacks; without them simplepbr's shader cannot be
//!   built for the mesh and it is not drawn.
//!
//! The glTF extensions pooltool's models use (`KHR_materials_ior`,
//! `KHR_materials_specular`, clear coat, emissive strength) are ignored, as
//! panda3d-gltf ignores them (it keeps only the index of refraction, which no
//! shader reads).

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bevy::asset::LoadState;
use bevy::image::{Image, ImageFilterMode, ImageSampler, TextureFormatPixelInfo};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::world_serialization::{WorldAsset, WorldInstanceSpawner};

use super::nodepath::{NodeAttribs, PandaXform};
use super::{NodePath, gltf_to_panda};

/// How long [`load_model`] waits for the asset loader before it gives up.
const LOAD_TIMEOUT: Duration = Duration::from_secs(120);

/// Marks the `ModelRoot` node that [`load_model`] returns.
#[derive(Component, Debug, Default)]
pub struct PandaModel;

/// A mesh of a loaded model, with the glTF material it was loaded with. The
/// material that is drawn is chosen from it every frame by
/// [`crate::simplepbr::update_materials`].
#[derive(Component, Debug, Clone)]
pub struct PandaGeom {
    pub source: Handle<StandardMaterial>,
}

/// What can go wrong in [`load_model`].
#[derive(Debug)]
pub enum LoadError {
    /// The file is not below the asset root, where Bevy's asset server reads.
    OutsideAssetRoot { path: PathBuf, root: PathBuf },
    /// The asset server failed.
    Asset { path: PathBuf, message: String },
    /// The asset server did not finish in time.
    Timeout { path: PathBuf },
    /// The file has no default scene.
    NoScene { path: PathBuf },
    /// The runtime misses a plugin (`WorldSerializationPlugin`, `AssetPlugin`).
    Setup(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::OutsideAssetRoot { path, root } => write!(
                f,
                "model {} is not below the asset root {}",
                path.display(),
                root.display()
            ),
            LoadError::Asset { path, message } => {
                write!(f, "could not load model {}: {message}", path.display())
            }
            LoadError::Timeout { path } => {
                write!(f, "timed out loading model {}", path.display())
            }
            LoadError::NoScene { path } => {
                write!(f, "model {} has no scene", path.display())
            }
            LoadError::Setup(message) => write!(f, "loader setup: {message}"),
        }
    }
}

impl std::error::Error for LoadError {}

/// Panda's model cache: the scenes that were loaded, by asset path.
#[derive(Resource, Debug, Default)]
pub struct ModelCache {
    scenes: HashMap<String, Handle<WorldAsset>>,
    /// Loads that found their scene in the cache.
    pub hits: usize,
    /// Loads that had to read the file.
    pub misses: usize,
}

impl ModelCache {
    /// Number of different files loaded so far.
    pub fn len(&self) -> usize {
        self.scenes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.scenes.is_empty()
    }
}

/// Which texture images were already given their mip chain, and which were
/// asked to stay unmipmapped.
#[derive(Resource, Debug, Default)]
pub struct TexturePreparation {
    prepared: HashSet<AssetId<Image>>,
    linear_min: HashSet<AssetId<Image>>,
}

/// Registers the loader's resources. Needs the plugins of a rendering `App`
/// (`DefaultPlugins`, whose window and GPU are not used for loading) or at
/// least the asset, image, mesh, standard material and glTF plugins and
/// `WorldSerializationPlugin`.
pub struct LoaderPlugin;

impl Plugin for LoaderPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ModelCache>()
            .init_resource::<TexturePreparation>();
    }
}

/// `loader.loadModel(path)` for a model below the asset root
/// (`pooltool::assets::root()`): `path` is the file as Python writes it
/// (`model_dir / "room/room.glb"`).
pub fn load_model(world: &mut World, path: &Path) -> Result<NodePath, LoadError> {
    let root = pooltool::assets::root();
    let relative = path
        .strip_prefix(&root)
        .map_err(|_| LoadError::OutsideAssetRoot {
            path: path.to_path_buf(),
            root: root.clone(),
        })?;
    let asset_path = relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/");
    load_model_from(world, &asset_path, path)
}

/// [`load_model`] for a path relative to the asset root, written with forward
/// slashes (`models/room/room.glb`).
pub fn load_model_relative(world: &mut World, asset_path: &str) -> Result<NodePath, LoadError> {
    let file = pooltool::assets::root().join(asset_path);
    load_model_from(world, asset_path, &file)
}

fn load_model_from(
    world: &mut World,
    asset_path: &str,
    file: &Path,
) -> Result<NodePath, LoadError> {
    let handle = scene_handle(world, asset_path, file)?;
    let zup = lists_extension(file, "BP_zup");

    if !world.contains_resource::<WorldInstanceSpawner>() {
        return Err(LoadError::Setup("WorldInstanceSpawner is missing".into()));
    }
    let entities = world
        .resource_scope(|world, mut spawner: Mut<WorldInstanceSpawner>| {
            let id = spawner.spawn_sync(world, handle.id())?;
            Ok::<_, bevy::world_serialization::WorldInstanceSpawnError>(
                spawner.iter_instance_entities(id).collect::<Vec<_>>(),
            )
        })
        .map_err(|e| LoadError::Asset {
            path: file.to_path_buf(),
            message: e.to_string(),
        })?;

    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| asset_path.to_owned());
    let model = world
        .spawn((
            Name::new(name),
            Transform::IDENTITY,
            Visibility::default(),
            PandaXform::default(),
            NodeAttribs::default(),
            PandaModel,
        ))
        .id();

    let mut top_level: Vec<Entity> = entities
        .iter()
        .copied()
        .filter(|e| world.get::<ChildOf>(*e).is_none())
        .collect();
    // Bevy spawns the glTF scene as one `Scene` entity above its nodes; Panda has
    // the nodes directly below the model root.
    if let [scene] = top_level[..]
        && world.get::<Mesh3d>(scene).is_none()
        && world
            .get::<Transform>(scene)
            .is_none_or(|t| *t == Transform::IDENTITY)
    {
        let children: Vec<Entity> = world
            .get::<Children>(scene)
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        // The nodes move straight to the model root: inserting the new `ChildOf` replaces
        // the old one. Removing `ChildOf` first and adding it again would leave a
        // `RemovedComponents<ChildOf>` event, and Bevy's `visibility_propagate_system`
        // handles that event as "no parent" (an inherited node becomes visible, whatever
        // its new parent is), so everything below a node hidden in the same frame (the
        // cue's model under a hidden `cue_stick`) would be drawn.
        for child in &children {
            world.entity_mut(model).add_child(*child);
        }
        world.entity_mut(scene).despawn();
        top_level = children;
    }
    if top_level.is_empty() {
        world.entity_mut(model).despawn();
        return Err(LoadError::NoScene {
            path: file.to_path_buf(),
        });
    }
    for e in top_level {
        if !zup {
            let mut transform = world.get::<Transform>(e).copied().unwrap_or_default();
            let axis = gltf_to_panda();
            transform.translation = axis * transform.translation;
            transform.rotation = axis * transform.rotation;
            world.entity_mut(e).insert(transform);
        }
        world.entity_mut(model).add_child(e);
    }
    for e in entities {
        let source = world
            .get::<MeshMaterial3d<StandardMaterial>>(e)
            .map(|m| m.0.clone());
        if let Some(source) = source {
            world
                .entity_mut(e)
                .remove::<MeshMaterial3d<StandardMaterial>>()
                .insert(PandaGeom { source });
        }
        let mesh = world.get::<Mesh3d>(e).map(|m| m.0.clone());
        if let Some(mesh) = mesh {
            add_missing_uvs(world, &mesh);
        }
    }
    Ok(NodePath::from_entity(model))
}

/// Gives a mesh without texture coordinates the coordinates (0, 0) at every
/// vertex; returns whether it added them.
///
/// Panda3D hands a vertex input that the geometry does not have to the shader
/// with its default value, so simplepbr samples the textures of such a mesh at
/// (0, 0) and the mesh is drawn with its material colors. Bevy leaves `uv` out of
/// the fragment input of a mesh without `TEXCOORD_0`, and the shader of
/// [`crate::simplepbr`], which reads `in.uv`, could not be built for it: the mesh
/// was not drawn at all. The snooker cue is such a model: its tip, ferrule, ring
/// and handle have no texture and no texture coordinates, so only the textured
/// shaft was drawn (the shaft's front end looked as if the tip stuck in the cue
/// ball, its back end like a cut-off butt). A mesh shared through the model cache
/// is changed once.
pub fn add_missing_uvs(world: &mut World, mesh: &Handle<Mesh>) -> bool {
    let Some(mut meshes) = world.get_resource_mut::<Assets<Mesh>>() else {
        return false;
    };
    let Some(mut mesh) = meshes.get_mut(mesh) else {
        return false;
    };
    if !matches!(mesh.try_contains_attribute(Mesh::ATTRIBUTE_UV_0), Ok(false)) {
        return false;
    }
    let count = match mesh.try_attribute(Mesh::ATTRIBUTE_POSITION) {
        Ok(positions) => positions.len(),
        Err(_) => return false,
    };
    let uvs = vec![[0.0_f32, 0.0]; count];
    mesh.try_insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs).is_ok()
}

/// The cached scene handle of a file, loading it (and waiting for it) on the
/// first request.
fn scene_handle(
    world: &mut World,
    asset_path: &str,
    file: &Path,
) -> Result<Handle<WorldAsset>, LoadError> {
    if let Some(mut cache) = world.get_resource_mut::<ModelCache>()
        && let Some(handle) = cache.scenes.get(asset_path).cloned()
    {
        cache.hits += 1;
        return Ok(handle);
    }
    let server = world
        .get_resource::<AssetServer>()
        .ok_or_else(|| LoadError::Setup("AssetServer is missing".into()))?
        .clone();
    let handle: Handle<WorldAsset> = server.load(format!("{asset_path}#Scene0"));
    let started = Instant::now();
    loop {
        // Moves finished loads into the `Assets` collections; the app does the
        // same once per frame.
        bevy::asset::handle_internal_asset_events(world);
        if server.is_loaded_with_dependencies(handle.id()) {
            break;
        }
        if let LoadState::Failed(error) = server.load_state(handle.id()) {
            return Err(LoadError::Asset {
                path: file.to_path_buf(),
                message: error.to_string(),
            });
        }
        if started.elapsed() > LOAD_TIMEOUT {
            return Err(LoadError::Timeout {
                path: file.to_path_buf(),
            });
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    if let Some(mut cache) = world.get_resource_mut::<ModelCache>() {
        cache.misses += 1;
        cache.scenes.insert(asset_path.to_owned(), handle.clone());
    }
    Ok(handle)
}

/// Whether the glTF file lists `extension` in its `extensionsUsed` (panda3d-gltf
/// checks this for `BP_zup`). Works for `.glb` and `.gltf`; false when the file
/// cannot be read.
pub fn lists_extension(file: &Path, extension: &str) -> bool {
    let Ok(bytes) = std::fs::read(file) else {
        return false;
    };
    let json: &[u8] = if bytes.starts_with(b"glTF") && bytes.len() >= 20 {
        let length = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
        &bytes[20..(20 + length).min(bytes.len())]
    } else {
        &bytes
    };
    let Ok(text) = std::str::from_utf8(json) else {
        return false;
    };
    let Some(start) = text.find("\"extensionsUsed\"") else {
        return false;
    };
    let Some(open) = text[start..].find('[') else {
        return false;
    };
    let rest = &text[start + open..];
    let Some(close) = rest.find(']') else {
        return false;
    };
    rest[..close].contains(&format!("\"{extension}\""))
}

/// The colour texture of a model (the first one found below `node`), what
/// `sphere_node.find_texture(name)` returns for the one-texture ball models.
pub fn find_texture(world: &World, node: NodePath) -> Option<Handle<Image>> {
    let materials = world.get_resource::<Assets<StandardMaterial>>()?;
    let mut stack = vec![node.entity()?];
    while let Some(e) = stack.pop() {
        if let Some(geom) = world.get::<PandaGeom>(e)
            && let Some(texture) = materials
                .get(&geom.source)
                .and_then(|m| m.base_color_texture.clone())
        {
            return Some(texture);
        }
        if let Some(children) = world.get::<Children>(e) {
            stack.extend(children.iter());
        }
    }
    None
}

/// `tex.set_minfilter(SamplerState.FT_linear)` for the colour texture of a
/// model: plain bilinear minification, no mipmaps. Like Panda's texture this is
/// shared by every copy of the model.
pub fn set_min_filter_linear(world: &mut World, node: NodePath) {
    let Some(texture) = find_texture(world, node) else {
        return;
    };
    let id = texture.id();
    if let Some(mut preparation) = world.get_resource_mut::<TexturePreparation>() {
        preparation.linear_min.insert(id);
    }
    if let Some(mut images) = world.get_resource_mut::<Assets<Image>>()
        && let Some(mut image) = images.get_mut(id)
    {
        apply_linear_min(&mut image);
    }
}

fn apply_linear_min(image: &mut Image) {
    if let ImageSampler::Descriptor(descriptor) = &mut image.sampler {
        descriptor.min_filter = ImageFilterMode::Linear;
        descriptor.mipmap_filter = ImageFilterMode::Nearest;
        // A mip chain that was built before the request stays unused.
        descriptor.lod_max_clamp = 0.0;
    }
}

/// Gives the textures of `material` the filtering Panda3D gives them: a mip
/// chain, or plain linear minification where [`set_min_filter_linear`] asked for
/// it. Each image is handled once.
pub fn prepare_textures(
    preparation: &mut TexturePreparation,
    images: &mut Assets<Image>,
    material: &StandardMaterial,
) {
    for texture in [
        &material.base_color_texture,
        &material.metallic_roughness_texture,
        &material.emissive_texture,
    ]
    .into_iter()
    .flatten()
    {
        let id = texture.id();
        if !preparation.prepared.insert(id) {
            continue;
        }
        let Some(mut image) = images.get_mut(id) else {
            // Not loaded yet: try again next time.
            preparation.prepared.remove(&id);
            continue;
        };
        if preparation.linear_min.contains(&id) {
            apply_linear_min(&mut image);
        } else {
            generate_mipmaps(&mut image);
        }
    }
}

fn srgb_to_linear(v: u8) -> f32 {
    let c = v as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(l: f32) -> u8 {
    let c = if l <= 0.0031308 {
        l * 12.92
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    };
    (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Appends the mip levels to `image` (2D, 8 bits per channel, 4 channels), with
/// the 2x2 box filter Panda3D's mipmap generation uses; textures stored as sRGB
/// are averaged in linear light. Returns false and leaves the image alone for
/// anything else.
///
/// panda3d-gltf gives most textures a mipmapped minification filter and
/// Panda3D generates the mip chain when it uploads them. Bevy's glTF loader
/// keeps the sampler settings but does not generate mip levels.
pub fn generate_mipmaps(image: &mut Image) -> bool {
    let format = image.texture_descriptor.format;
    let srgb = match format {
        TextureFormat::Rgba8UnormSrgb => true,
        TextureFormat::Rgba8Unorm => false,
        _ => return false,
    };
    if image.texture_descriptor.mip_level_count > 1
        || image.texture_descriptor.size.depth_or_array_layers != 1
    {
        return false;
    }
    let Some(data) = image.data.as_mut() else {
        return false;
    };
    let (mut w, mut h) = (
        image.texture_descriptor.size.width as usize,
        image.texture_descriptor.size.height as usize,
    );
    if data.len() != w * h * format.pixel_size().unwrap_or(4) {
        return false;
    }
    let lut: Vec<f32> = (0..=255u8).map(srgb_to_linear).collect();
    let mut levels = 1;
    let mut start = 0;
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                let (x0, x1) = ((2 * x).min(w - 1), (2 * x + 1).min(w - 1));
                let (y0, y1) = ((2 * y).min(h - 1), (2 * y + 1).min(h - 1));
                for c in 0..4 {
                    let at = |xx: usize, yy: usize| data[start + (yy * w + xx) * 4 + c];
                    let px = [at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1)];
                    next[(y * nw + x) * 4 + c] = if srgb && c < 3 {
                        let l = px.iter().map(|&v| lut[v as usize]).sum::<f32>() / 4.0;
                        linear_to_srgb(l)
                    } else {
                        ((px.iter().map(|&v| v as u32).sum::<u32>() + 2) / 4) as u8
                    };
                }
            }
        }
        start += w * h * 4;
        data.extend_from_slice(&next);
        w = nw;
        h = nh;
        levels += 1;
    }
    image.texture_descriptor.mip_level_count = levels;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_list_is_found_in_glb_and_gltf() {
        let dir = std::env::temp_dir().join(format!("pooltool_loader_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let json = br#"{"asset":{"version":"2.0"},"extensionsUsed":["KHR_x","BP_zup"]}"#;
        let plain = dir.join("a.gltf");
        std::fs::write(&plain, json).unwrap();
        assert!(lists_extension(&plain, "BP_zup"));
        assert!(!lists_extension(&plain, "KHR_y"));

        let mut glb = Vec::new();
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&((20 + json.len()) as u32).to_le_bytes());
        glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
        glb.extend_from_slice(b"JSON");
        glb.extend_from_slice(json);
        let binary = dir.join("a.glb");
        std::fs::write(&binary, &glb).unwrap();
        assert!(lists_extension(&binary, "BP_zup"));

        let none = dir.join("b.gltf");
        std::fs::write(&none, br#"{"asset":{"version":"2.0"}}"#).unwrap();
        assert!(!lists_extension(&none, "BP_zup"));
        assert!(!lists_extension(&dir.join("missing.glb"), "BP_zup"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mip_chain_has_all_levels() {
        let mut image = Image::new_fill(
            bevy::render::render_resource::Extent3d {
                width: 8,
                height: 4,
                depth_or_array_layers: 1,
            },
            bevy::render::render_resource::TextureDimension::D2,
            &[255, 0, 0, 255],
            TextureFormat::Rgba8UnormSrgb,
            bevy::asset::RenderAssetUsages::default(),
        );
        assert!(generate_mipmaps(&mut image));
        // 8x4, 4x2, 2x1, 1x1.
        assert_eq!(image.texture_descriptor.mip_level_count, 4);
        assert_eq!(image.data.as_ref().unwrap().len(), (32 + 8 + 2 + 1) * 4);
        // A second call does nothing.
        assert!(!generate_mipmaps(&mut image));
    }
}
