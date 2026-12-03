//! No Python original (Panda3D 2D layer: `OnscreenText`, `OnscreenImage`, `CardMaker`, `LineSegs`, cull bins)
//!
//! Everything below `render2d` is drawn by one orthographic camera after the 3D
//! pass. The nodes of that layer are ordinary [`NodePath`]s; what they draw is
//! held by **draw entities**: children of the node that carry a mesh, an unlit
//! alpha-blended material and the [`Draw2d`] component. A [`DrawBatch`] describes
//! one draw entity; [`update_draw_set`] gives a node its batches.
//!
//! # Draw order
//!
//! Panda3D draws the 2D scene in cull bins: a node without a bin goes to
//! `opaque` (20), or to `transparent` (30) when its (inherited) transparency is
//! on; `fixed` (40) sorts by draw order, `unsorted` (50) keeps the traversal
//! order and `gui-popup` (60, added by ShowBase) draws on top. With the depth
//! test off, the order inside a bin is the order of the scene graph traversal.
//! [`sync_gui2d`] runs every frame after the game's tasks: it walks `render2d`
//! depth first (children by their `sort`, then by attachment order), derives the
//! inherited state of every draw entity (bin, transparency, color scale and
//! color, texture) and sorts the entities by `(bin, draw order, traversal index)`.
//! `aspect2d` is a `PGTop` in Panda and puts everything below it into `unsorted`
//! (P07: the HUD is drawn over the translucent backdrop of an overlay, which sits
//! directly under `render2d`).
//! The position in that order becomes the `depth_bias` of the material, which is
//! how Bevy orders blended meshes at equal depth.
//!
//! # Colors
//!
//! Panda3D puts the numbers of a color and the bytes of a texture on the screen
//! unchanged, and blends translucent draws as plain numbers. The layer is drawn
//! the same way: the colors given here (sRGB-valued, as in pooltool) go to the
//! shader as they are (`Color::linear_rgba` is the Bevy name for "do not convert"),
//! textures are `Rgba8Unorm` so that they are read as they are, and the draw
//! entities are drawn into an image of their own that blends the numbers (see
//! [`composite`]), which is put on the scene with the same arithmetic. A color
//! alpha without `TransparencyAttrib` is ignored, as in Panda: the material is
//! forced opaque (alpha 1, and an opaque copy of the texture).
//!
//! # Scissors
//!
//! A [`ScissorRect`](directgui::item::ScissorRect) on a node (the canvas parent of
//! a scrolled frame, the text of an overflowing entry) cuts the geometry of
//! everything below it, in `sync_gui2d`, to the rectangle: triangles are clipped
//! and the texture coordinates and colors interpolated at the cuts. The mouse
//! regions are cut to it as well (`directgui::mouse`).
//!
//! # Not re-created
//!
//! 3D `LineSegs` (they would need a 3D line renderer: G09 and G10 build their
//! own), the `decal` effect, `TextNode.flatten`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use bevy::asset::RenderAssetUsages;
use bevy::camera::ClearColorConfig;
use bevy::camera::ScalingMode;
use bevy::camera::visibility::{NoFrustumCulling, RenderLayers, VisibilitySystems};
use bevy::image::{
    ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerBorderColor,
    ImageSamplerDescriptor,
};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use pooltool::error::{Error, Result};

use super::NodePath;
use super::directgui;
use super::nodepath::{NodeAttribs, Transparency};
use super::text::assembler::Alignment;
use super::text::{FontId, FontPool, TextNode};
use crate::globals::Global;

pub mod composite;

/// The Bevy render layer of everything under `render2d`.
pub const GUI_LAYER: usize = 2;

/// Panda's built-in bins as `(name, sort)`; `gui-popup` is added by ShowBase.
pub const BINS: [(&str, i32); 6] = [
    ("background", 10),
    ("opaque", 20),
    ("transparent", 30),
    ("fixed", 40),
    ("unsorted", 50),
    ("gui-popup", 60),
];

/// The sort of a bin by name (`CullBinManager::find_bin`); unknown names sort as `unsorted`.
pub fn bin_sort(name: &str) -> i32 {
    BINS.iter()
        .find(|(n, _)| *n == name)
        .map(|(_, s)| *s)
        .unwrap_or(50)
}

// ---------------------------------------------------------------------------
// geometry descriptions
// ---------------------------------------------------------------------------

/// One vertex of a 2D batch, in Panda's frame (`x` right, `y` depth, `z` up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GuiVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    /// sRGB-valued, as written in the Python code.
    pub color: [f32; 4],
}

/// What a batch draws.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawGeometry {
    Triangles {
        vertices: Vec<GuiVertex>,
        indices: Vec<u32>,
    },
    /// Poly-lines drawn `thickness` pixels wide on the screen (`LineSegs`,
    /// the frame of a text node). Points are in the node's frame.
    Lines {
        strips: Vec<Vec<[f32; 3]>>,
        color: [f32; 4],
        thickness: f32,
    },
}

/// One draw entity's worth of geometry and state.
#[derive(Debug, Clone)]
pub struct DrawBatch {
    pub name: String,
    pub geometry: DrawGeometry,
    pub texture: Option<Handle<Image>>,
    /// The geometry's own `TransparencyAttrib` (M_alpha): glyph quads, cards with alpha.
    pub alpha: bool,
    /// The geometry's own cull bin (`CullBinAttrib`): `(name, draw order)`.
    pub bin: Option<(String, i32)>,
    /// The vertex colors are meant (text); otherwise the color comes from the node.
    pub vertex_colors: bool,
}

/// A node's draw entities, in drawing order.
#[derive(Component, Debug, Clone, Default)]
pub struct DrawSet {
    pub entities: Vec<Entity>,
}

/// The sort of a node among its siblings (`attachNewNode(node, sort)`); children
/// without it sort as 0.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct ChildSort(pub i32);

/// What `Draw2d` last wrote into its material (to touch the asset only on change).
#[derive(Debug, Clone, Default, PartialEq)]
struct Applied {
    color: [f32; 4],
    depth_bias: f32,
    texture: Option<AssetId<Image>>,
    lines: Option<(Mat4, (u32, u32))>,
    /// The scissor the mesh was cut with: the net matrix of the entity and the
    /// rectangle in `render2d`.
    clip: Option<(Mat4, [f32; 4])>,
    reachable: bool,
}

/// Marks a draw entity of the 2D layer.
#[derive(Component, Debug, Clone)]
pub struct Draw2d {
    pub alpha: bool,
    pub texture: Option<Handle<Image>>,
    pub bin: Option<(String, i32)>,
    pub vertex_colors: bool,
    /// Poly-line state: the mesh is rebuilt when the node's transform or the window changes.
    pub lines: Option<LineState>,
    /// The triangles of the batch as they were made, kept to cut them against a
    /// scissor (`ScissorEffect`) and to restore them when the scissor is gone.
    source: Option<std::sync::Arc<TriangleSource>>,
    applied: Applied,
}

/// The geometry of a triangle batch before any clipping.
#[derive(Debug, PartialEq)]
struct TriangleSource {
    vertices: Vec<GuiVertex>,
    indices: Vec<u32>,
}

/// The data of a poly-line draw entity.
#[derive(Debug, Clone, PartialEq)]
pub struct LineState {
    pub strips: Vec<Vec<[f32; 3]>>,
    pub thickness: f32,
}

/// The flat color of a poly-line batch.
#[derive(Component, Debug, Clone, Copy)]
pub struct LineColor(pub [f32; 4]);

// ---------------------------------------------------------------------------
// textures
// ---------------------------------------------------------------------------

/// A texture loaded from a file (`Texture`, `TexturePool.loadTexture`).
#[derive(Debug, Clone)]
pub struct Texture {
    pub handle: Handle<Image>,
    /// `getOrigFileXSize()` / `getOrigFileYSize()`.
    pub orig_file_x_size: u32,
    pub orig_file_y_size: u32,
}

impl Texture {
    pub fn get_orig_file_x_size(&self) -> u32 {
        self.orig_file_x_size
    }
    pub fn get_orig_file_y_size(&self) -> u32 {
        self.orig_file_y_size
    }
}

/// Wrap modes of a texture (`Texture.WMBorderColor` is what pooltool sets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WrapMode {
    #[default]
    Repeat,
    Clamp,
    BorderColor,
}

/// `TexturePool`: loaded textures by path, and the opaque variants of textures
/// (a texture used without `TransparencyAttrib` ignores its alpha).
#[derive(Resource, Default)]
pub struct TexturePool {
    by_path: HashMap<PathBuf, Texture>,
    opaque: HashMap<AssetId<Image>, Handle<Image>>,
}

/// `TexturePool.loadTexture(path)`: reads a PNG or JPEG file into an image. The
/// same path returns the same texture.
pub fn load_texture(world: &mut World, path: &Path) -> Result<Texture> {
    world.init_resource::<TexturePool>();
    if let Some(t) = world.resource::<TexturePool>().by_path.get(path) {
        return Ok(t.clone());
    }
    // Panda keeps a texture bottom row first and its uvs have `v` pointing up; wgpu
    // samples `v = 0` at the first row of the data, so the rows are reversed.
    let mut decoded = image::open(path)
        .map_err(|e| Error::Io(format!("Could not load texture: {} ({e})", path.display())))?
        .to_rgba8();
    image::imageops::flip_vertical_in_place(&mut decoded);
    let (w, h) = decoded.dimensions();
    let mut image = Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        decoded.into_raw(),
        // read as they are: Panda blends and filters the numbers of the file
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    );
    // Panda's default `texture-minfilter` is `linear`: plain bilinear minification,
    // no mipmaps (the crosshairs of the HUD are drawn at a third of their size and keep
    // their crisp dark lines).
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Nearest,
        ..default()
    });
    let handle = world
        .get_resource_mut::<Assets<Image>>()
        .map(|mut a| a.add(image))
        .unwrap_or_default();
    let texture = Texture {
        handle,
        orig_file_x_size: w,
        orig_file_y_size: h,
    };
    world
        .resource_mut::<TexturePool>()
        .by_path
        .insert(path.to_path_buf(), texture.clone());
    Ok(texture)
}

/// `Texture.setWrapU/V` and `setBorderColor` for the border-color wrap that
/// `_load_image_as_plane` sets: the image is clamped to a transparent black
/// border.
pub fn set_wrap(world: &mut World, texture: &Texture, mode: WrapMode) {
    let Some(mut images) = world.get_resource_mut::<Assets<Image>>() else {
        return;
    };
    let Some(mut image) = images.get_mut(&texture.handle) else {
        return;
    };
    let mut descriptor = match &image.sampler {
        ImageSampler::Descriptor(d) => d.clone(),
        _ => ImageSamplerDescriptor::default(),
    };
    let (address, border) = match mode {
        WrapMode::Repeat => (ImageAddressMode::Repeat, None),
        WrapMode::Clamp => (ImageAddressMode::ClampToEdge, None),
        WrapMode::BorderColor => (
            ImageAddressMode::ClampToBorder,
            Some(ImageSamplerBorderColor::TransparentBlack),
        ),
    };
    descriptor.address_mode_u = address;
    descriptor.address_mode_v = address;
    descriptor.border_color = border;
    image.sampler = ImageSampler::Descriptor(descriptor);
}

/// The handle of an image with the alpha channel forced to 255.
fn opaque_variant(world: &mut World, handle: &Handle<Image>) -> Handle<Image> {
    world.init_resource::<TexturePool>();
    if let Some(h) = world.resource::<TexturePool>().opaque.get(&handle.id()) {
        return h.clone();
    }
    let Some(mut images) = world.get_resource_mut::<Assets<Image>>() else {
        return handle.clone();
    };
    let Some(src) = images.get(handle) else {
        return handle.clone();
    };
    let mut copy = src.clone();
    if let Some(data) = copy.data.as_mut()
        && matches!(
            src.texture_descriptor.format,
            TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb
        )
    {
        for px in data.as_chunks_mut::<4>().0.iter_mut() {
            px[3] = 255;
        }
    }
    let opaque = images.add(copy);
    world
        .resource_mut::<TexturePool>()
        .opaque
        .insert(handle.id(), opaque.clone());
    opaque
}

// ---------------------------------------------------------------------------
// draw entities
// ---------------------------------------------------------------------------

fn triangle_mesh(vertices: &[GuiVertex], indices: &[u32]) -> Mesh {
    // Bevy warns "contains no vertices" for every mesh it uploads without a vertex (a text
    // node without text, a line without points, a widget before its first content: dozens
    // on the first game screen). An empty mesh stays in the main world only (its bounds
    // are still readable and it draws nothing); once it has vertices it is a new mesh
    // with the usual usage and goes to the renderer.
    let usage = if vertices.is_empty() {
        RenderAssetUsages::MAIN_WORLD
    } else {
        RenderAssetUsages::default()
    };
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, usage);
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vertices.iter().map(|v| v.pos).collect::<Vec<_>>(),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_UV_0,
        vertices.iter().map(|v| v.uv).collect::<Vec<_>>(),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_COLOR,
        vertices.iter().map(|v| v.color).collect::<Vec<_>>(),
    );
    mesh.insert_indices(Indices::U32(indices.to_vec()));
    mesh
}

/// Gives `entity` the geometry `mesh`.
///
/// A mesh without vertices is kept in the main world only (see [`triangle_mesh`]). The
/// renderer keeps the data of an asset it has seen, even when the asset is replaced by one
/// that is not extracted, so an entity whose geometry becomes empty gets a new asset: the
/// old one is dropped and leaves the renderer.
fn replace_mesh(world: &mut World, entity: Entity, mesh: Mesh) {
    let Some(handle) = world.get::<Mesh3d>(entity).map(|m| m.0.clone()) else {
        return;
    };
    let mut meshes = world.resource_mut::<Assets<Mesh>>();
    let in_renderer = meshes
        .get(&handle)
        .is_some_and(|m| m.asset_usage.contains(RenderAssetUsages::RENDER_WORLD));
    let to_renderer = mesh.asset_usage.contains(RenderAssetUsages::RENDER_WORLD);
    if to_renderer || !in_renderer {
        let _ = meshes.insert(&handle, mesh);
    } else {
        let new = meshes.add(mesh);
        world.entity_mut(entity).insert(Mesh3d(new));
    }
}

fn empty_mesh() -> Mesh {
    triangle_mesh(&[], &[])
}

/// The quads of poly-lines `thickness` pixels wide on a window of `window`
/// pixels, for a node whose frame reaches `render2d` through `net`.
fn line_mesh(
    strips: &[Vec<[f32; 3]>],
    thickness: f32,
    net: Mat4,
    window: (u32, u32),
    clip: Option<[f32; 4]>,
) -> Mesh {
    let half_w = window.0.max(1) as f32 / 2.0;
    let half_h = window.1.max(1) as f32 / 2.0;
    let inverse = net.inverse();
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for strip in strips {
        for pair in strip.windows(2) {
            let (a, b) = (Vec3::from(pair[0]), Vec3::from(pair[1]));
            // Screen pixels: render2d x, z scaled to the window.
            let pa = net.transform_point3(a);
            let pb = net.transform_point3(b);
            let sa = Vec2::new(pa.x * half_w, pa.z * half_h);
            let sb = Vec2::new(pb.x * half_w, pb.z * half_h);
            let d = sb - sa;
            if d.length_squared() == 0.0 {
                continue;
            }
            let n = Vec2::new(-d.y, d.x).normalize() * (thickness / 2.0);
            // Back to the node's frame: pixels to render2d, then through the inverse matrix.
            let corner = |s: Vec2, off: Vec2, depth: f32| -> [f32; 3] {
                let p = s + off;
                let r = Vec3::new(p.x / half_w, depth, p.y / half_h);
                inverse.transform_point3(r).to_array()
            };
            let base = vertices.len() as u32;
            for (s, off, depth) in [(sa, n, pa.y), (sa, -n, pa.y), (sb, n, pb.y), (sb, -n, pb.y)] {
                vertices.push(GuiVertex {
                    pos: corner(s, off, depth),
                    uv: [0.0, 0.0],
                    color: [1.0; 4],
                });
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 1, base + 3]);
        }
    }
    if let Some(rect) = clip {
        let (v, i) = clip_triangles(&vertices, &indices, net, rect);
        return triangle_mesh(&v, &i);
    }
    triangle_mesh(&vertices, &indices)
}

/// Cuts triangles (in a node's frame, which reaches `render2d` through `net`)
/// against the rectangle `[left, right, bottom, top]` of `render2d`: what the
/// scissor of Panda does to the pixels, done on the geometry. Position, texture
/// coordinate and color are interpolated at the cuts.
fn clip_triangles(
    vertices: &[GuiVertex],
    indices: &[u32],
    net: Mat4,
    rect: [f32; 4],
) -> (Vec<GuiVertex>, Vec<u32>) {
    let mut out_vertices: Vec<GuiVertex> = Vec::new();
    let mut out_indices: Vec<u32> = Vec::new();
    let screen = |v: &GuiVertex| {
        let p = net.transform_point3(Vec3::from(v.pos));
        Vec2::new(p.x, p.z)
    };
    // The four edges as (axis, bound, keep-greater).
    let edges = [
        (0usize, rect[0], true),
        (0, rect[1], false),
        (1, rect[2], true),
        (1, rect[3], false),
    ];
    for tri in indices.as_chunks::<3>().0 {
        let mut poly: Vec<(GuiVertex, Vec2)> = tri
            .iter()
            .map(|&i| {
                let v = vertices[i as usize];
                (v, screen(&v))
            })
            .collect();
        for (axis, bound, keep_greater) in edges {
            if poly.is_empty() {
                break;
            }
            let inside = |s: Vec2| {
                if keep_greater {
                    s[axis] >= bound
                } else {
                    s[axis] <= bound
                }
            };
            let mut next: Vec<(GuiVertex, Vec2)> = Vec::with_capacity(poly.len() + 1);
            for k in 0..poly.len() {
                let (a, sa) = poly[k];
                let (b, sb) = poly[(k + 1) % poly.len()];
                let (ia, ib) = (inside(sa), inside(sb));
                if ia {
                    next.push((a, sa));
                }
                if ia != ib {
                    let t = (bound - sa[axis]) / (sb[axis] - sa[axis]);
                    let lerp = |x: f32, y: f32| x + (y - x) * t;
                    let v = GuiVertex {
                        pos: [
                            lerp(a.pos[0], b.pos[0]),
                            lerp(a.pos[1], b.pos[1]),
                            lerp(a.pos[2], b.pos[2]),
                        ],
                        uv: [lerp(a.uv[0], b.uv[0]), lerp(a.uv[1], b.uv[1])],
                        color: [
                            lerp(a.color[0], b.color[0]),
                            lerp(a.color[1], b.color[1]),
                            lerp(a.color[2], b.color[2]),
                            lerp(a.color[3], b.color[3]),
                        ],
                    };
                    next.push((v, screen(&v)));
                }
            }
            poly = next;
        }
        if poly.len() < 3 {
            continue;
        }
        let base = out_vertices.len() as u32;
        out_vertices.extend(poly.iter().map(|(v, _)| *v));
        for k in 1..poly.len() as u32 - 1 {
            out_indices.extend_from_slice(&[base, base + k, base + k + 1]);
        }
    }
    (out_vertices, out_indices)
}

/// Gives `owner` the draw entities of `batches` (reusing the ones it has).
/// Does nothing visible when the world has no mesh or material assets (a headless test).
pub fn update_draw_set(world: &mut World, owner: NodePath, batches: Vec<DrawBatch>) {
    let Some(owner_entity) = owner.entity() else {
        return;
    };
    let mut set = world
        .get::<DrawSet>(owner_entity)
        .map(|s| s.entities.clone())
        .unwrap_or_default();
    let renderable = world.contains_resource::<Assets<Mesh>>()
        && world.contains_resource::<Assets<StandardMaterial>>();
    if !renderable {
        for e in set.drain(..) {
            if let Ok(entity) = world.get_entity_mut(e) {
                entity.despawn();
            }
        }
        world.entity_mut(owner_entity).insert(DrawSet::default());
        return;
    }

    for (i, batch) in batches.iter().enumerate() {
        let (mesh, lines, line_color) = match &batch.geometry {
            DrawGeometry::Triangles { vertices, indices } => {
                (triangle_mesh(vertices, indices), None, None)
            }
            DrawGeometry::Lines {
                strips,
                thickness,
                color,
            } => (
                empty_mesh(),
                Some(LineState {
                    strips: strips.clone(),
                    thickness: *thickness,
                }),
                Some(LineColor(*color)),
            ),
        };
        let source = match &batch.geometry {
            DrawGeometry::Triangles { vertices, indices } => {
                Some(std::sync::Arc::new(TriangleSource {
                    vertices: vertices.clone(),
                    indices: indices.clone(),
                }))
            }
            DrawGeometry::Lines { .. } => None,
        };
        let mut draw = Draw2d {
            alpha: batch.alpha,
            texture: batch.texture.clone(),
            bin: batch.bin.clone(),
            vertex_colors: batch.vertex_colors,
            lines,
            source,
            // A new draw entity is spawned visible; `sync_gui2d` hides it again if no
            // path leads from `render2d` to it.
            applied: Applied {
                reachable: true,
                ..Applied::default()
            },
        };
        if let Some(&entity) = set.get(i) {
            // Reuse: the visibility the entity has stays what `sync_gui2d` made of it.
            if let Some(old) = world.get::<Draw2d>(entity) {
                draw.applied.reachable = old.applied.reachable;
            }
            // Reuse: replace the mesh in place.
            replace_mesh(world, entity, mesh);
            if let Ok(mut e) = world.get_entity_mut(entity) {
                e.insert((Name::new(batch.name.clone()), draw));
            }
        } else {
            let mesh_handle = world.resource_mut::<Assets<Mesh>>().add(mesh);
            let material = world
                .resource_mut::<Assets<StandardMaterial>>()
                .add(StandardMaterial {
                    base_color: Color::WHITE,
                    unlit: true,
                    alpha_mode: AlphaMode::Blend,
                    cull_mode: None,
                    double_sided: true,
                    fog_enabled: false,
                    ..default()
                });
            let entity = world
                .spawn((
                    Name::new(batch.name.clone()),
                    Transform::IDENTITY,
                    Visibility::Inherited,
                    RenderLayers::layer(GUI_LAYER),
                    NoFrustumCulling,
                    draw,
                    Mesh3d(mesh_handle),
                    MeshMaterial3d(material),
                    ChildOf(owner_entity),
                ))
                .id();
            set.push(entity);
        }
        match line_color {
            Some(c) => {
                world.entity_mut(set[i]).insert(c);
            }
            None => {
                world.entity_mut(set[i]).remove::<LineColor>();
            }
        }
    }
    // Despawn the draw entities that are no longer needed.
    while set.len() > batches.len() {
        let e = set.pop().expect("an entity");
        if let Ok(entity) = world.get_entity_mut(e) {
            entity.despawn();
        }
    }
    world
        .entity_mut(owner_entity)
        .insert(DrawSet { entities: set });
}

// ---------------------------------------------------------------------------
// the frame system
// ---------------------------------------------------------------------------

/// What a node passes down to its children while the 2D scene is traversed.
#[derive(Clone)]
struct Inherited {
    bin: Option<(String, i32)>,
    alpha: bool,
    color_scale: Vec4,
    color: Option<Vec4>,
    texture: Option<Handle<Image>>,
    /// The scissors above the node, cut together: `[left, right, bottom, top]` in `render2d`.
    clip: Option<[f32; 4]>,
}

struct Item {
    entity: Entity,
    rank: i32,
    draw_order: i32,
    index: usize,
    state: Inherited,
}

/// Visits `render2d` and styles every draw entity: material color, texture,
/// transparency, draw order, poly-line geometry. Registered by [`Gui2dPlugin`].
pub fn sync_gui2d(world: &mut World) {
    let Some((render2d, window)) = world
        .get_resource::<Global>()
        .map(|g| (g.render2d, g.win.size()))
    else {
        return;
    };
    let Some(root) = render2d.entity() else {
        return;
    };
    let aspect2d = world
        .get_resource::<Global>()
        .and_then(|g| g.aspect2d.entity());
    if !world.contains_resource::<Assets<StandardMaterial>>() {
        return;
    }

    let mut items: Vec<Item> = Vec::new();
    let mut visited_draws: HashSet<Entity> = HashSet::new();
    let mut index = 0usize;
    let mut stack: Vec<(Entity, Inherited)> = vec![(
        root,
        Inherited {
            bin: None,
            alpha: false,
            color_scale: Vec4::ONE,
            color: None,
            texture: None,
            clip: None,
        },
    )];
    while let Some((entity, parent_state)) = stack.pop() {
        let mut state = parent_state;
        if Some(entity) == aspect2d {
            // `aspect2d` is a `PGTop`, which draws everything below it in the `unsorted` bin
            // (traversal order, no depth test): over what sits directly under `render2d`
            // in `opaque` or `transparent`, such as the translucent backdrop of an overlay.
            state.bin = Some(("unsorted".to_string(), 0));
        }
        if let Some(attribs) = world.get::<NodeAttribs>(entity) {
            if attribs.bin.is_some() {
                state.bin = attribs.bin.clone();
            }
            if attribs.transparency == Transparency::Alpha {
                state.alpha = true;
            }
            state.color_scale *= attribs.color_scale;
            if let Some(c) = attribs.color {
                state.color = Some(c);
            }
            if attribs.texture.is_some() {
                state.texture = attribs.texture.clone();
            }
        }
        if let Some(rect) = directgui::item::scissor_in_render2d(world, entity) {
            state.clip = Some(match state.clip {
                Some(outer) => directgui::item::intersect_rects(outer, rect),
                None => rect,
            });
        }
        if let Some(set) = world.get::<DrawSet>(entity) {
            for &draw_entity in &set.entities {
                items.push(Item {
                    entity: draw_entity,
                    rank: 0,
                    draw_order: 0,
                    index,
                    state: state.clone(),
                });
                index += 1;
                visited_draws.insert(draw_entity);
            }
        }
        if matches!(world.get::<Visibility>(entity), Some(Visibility::Hidden)) {
            continue;
        }
        if let Some(children) = world.get::<Children>(entity) {
            let mut kids: Vec<(i32, usize, Entity)> = children
                .iter()
                .enumerate()
                .map(|(i, c)| (world.get::<ChildSort>(c).map(|s| s.0).unwrap_or(0), i, c))
                .collect();
            kids.sort_by_key(|&(sort, i, _)| (sort, i));
            // The stack pops from the end: push in reverse.
            for (_, _, child) in kids.into_iter().rev() {
                stack.push((child, state.clone()));
            }
        }
    }

    // Rank every draw entity by its bin and draw order.
    for item in &mut items {
        let Some(draw) = world.get::<Draw2d>(item.entity) else {
            continue;
        };
        let effective_alpha = item.state.alpha || draw.alpha;
        let (bin_name, order) = match (&draw.bin, &item.state.bin) {
            (Some((n, o)), _) => (n.as_str(), *o),
            (None, Some((n, o))) => (n.as_str(), *o),
            (None, None) => (
                if effective_alpha {
                    "transparent"
                } else {
                    "opaque"
                },
                0,
            ),
        };
        item.rank = bin_sort(bin_name);
        item.draw_order = if matches!(bin_name, "fixed" | "gui-popup") {
            order
        } else {
            0
        };
    }
    items.sort_by_key(|i| (i.rank, i.draw_order, i.index));

    // Style the entities in that order.
    for (position, item) in items.iter().enumerate() {
        style_entity(world, item, position as f32, window);
    }

    // Draw entities the traversal did not reach (detached nodes) are hidden.
    let mut query = world.query::<(Entity, &mut Draw2d)>();
    let mut changes: Vec<(Entity, bool)> = Vec::new();
    for (entity, mut draw) in query.iter_mut(world) {
        let reachable = visited_draws.contains(&entity);
        if draw.applied.reachable != reachable {
            draw.applied.reachable = reachable;
            changes.push((entity, reachable));
        }
    }
    for (entity, reachable) in changes {
        if let Ok(mut e) = world.get_entity_mut(entity) {
            e.insert(if reachable {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }
}

fn style_entity(world: &mut World, item: &Item, depth_bias: f32, window: (u32, u32)) {
    let entity = item.entity;
    let Some(draw) = world.get::<Draw2d>(entity) else {
        return;
    };
    let draw = draw.clone();
    let effective_alpha = item.state.alpha || draw.alpha;

    // Color: the node's color (or white) times the color scale; alpha ignored without transparency.
    let mut color = if draw.vertex_colors {
        Vec4::ONE
    } else {
        item.state.color.unwrap_or(Vec4::ONE)
    };
    if let Some(LineColor(c)) = world.get::<LineColor>(entity).copied() {
        color = Vec4::from(c);
    }
    color *= item.state.color_scale;
    if !effective_alpha {
        color.w = 1.0;
    }

    // Texture: the draw's own, else the inherited one (poly-lines take none).
    let mut texture = draw.texture.clone();
    if texture.is_none() && draw.lines.is_none() {
        texture = item.state.texture.clone();
    }
    if let Some(t) = &texture
        && !effective_alpha
    {
        texture = Some(opaque_variant(world, t));
    }

    let mut next = Applied {
        color: color.to_array(),
        depth_bias,
        texture: texture.as_ref().map(|t| t.id()),
        lines: None,
        clip: None,
        reachable: draw.applied.reachable,
    };

    // The scissor of the scrolled frames and overflowing entries above the node.
    let clip = item.state.clip;
    let net = (draw.lines.is_some() || clip.is_some())
        .then(|| NodePath::from_entity(entity).net_mat(world));
    if let (Some(net), Some(rect)) = (net, clip) {
        next.clip = Some((net, rect));
    }

    // Poly-lines: rebuild the quads when the frame to render2d, the window or the scissor changed.
    if let Some(lines) = &draw.lines {
        let net = net.expect("computed for a poly-line");
        next.lines = Some((net, window));
        if draw.applied.lines != next.lines || draw.applied.clip != next.clip {
            let mesh = line_mesh(&lines.strips, lines.thickness, net, window, clip);
            replace_mesh(world, entity, mesh);
        }
    } else if let Some(source) = &draw.source
        && draw.applied.clip != next.clip
    {
        // Triangles: cut them to the scissor, or put the whole batch back.
        let mesh = match (net, clip) {
            (Some(net), Some(rect)) => {
                let (v, i) = clip_triangles(&source.vertices, &source.indices, net, rect);
                triangle_mesh(&v, &i)
            }
            _ => triangle_mesh(&source.vertices, &source.indices),
        };
        replace_mesh(world, entity, mesh);
    }

    if draw.applied != next {
        if let Some(handle) = world
            .get::<MeshMaterial3d<StandardMaterial>>(entity)
            .map(|m| m.0.clone())
            && let Some(mut material) = world
                .resource_mut::<Assets<StandardMaterial>>()
                .get_mut(&handle)
        {
            // the numbers as they are, see the module documentation
            material.base_color = Color::linear_rgba(color.x, color.y, color.z, color.w);
            material.base_color_texture = texture.clone();
            material.depth_bias = depth_bias;
            material.alpha_mode = AlphaMode::Blend;
        }
        if let Some(mut d) = world.get_mut::<Draw2d>(entity) {
            d.applied = next;
        }
    }
}

// ---------------------------------------------------------------------------
// the plugin and the camera
// ---------------------------------------------------------------------------

/// Marks the 2D camera: the one that puts the layer on the scene (it draws no
/// mesh itself) and renders into the window, or into the image a caller gave it
/// (`image::get_graphics_texture`).
#[derive(Component)]
pub struct Gui2dCamera;

/// Marks the camera that draws `render2d` (x, z in [-1, 1]) into the image of
/// the layer.
#[derive(Component)]
pub struct Gui2dLayerCamera;

/// The render layer no mesh is on: the composite camera draws nothing itself.
const EMPTY_LAYER: usize = 3;

/// Spawns the two cameras of the 2D layer (see [`composite`]): the layer camera,
/// which draws `render2d` into an image once the size of the target is known, and
/// the camera on top of the 3D cameras that puts that image on the scene.
pub fn spawn_gui_camera(mut commands: Commands) {
    commands.spawn((
        Name::new("camera2d"),
        Gui2dCamera,
        Camera3d::default(),
        // Panda puts the numbers of a color on the screen unchanged.
        bevy::core_pipeline::tonemapping::Tonemapping::None,
        bevy::core_pipeline::tonemapping::DebandDither::Disabled,
        Camera {
            order: 10,
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
        RenderLayers::layer(EMPTY_LAYER),
        Msaa::Off,
    ));
    commands.spawn((
        Name::new("camera2d_layer"),
        Gui2dLayerCamera,
        Camera3d::default(),
        bevy::core_pipeline::tonemapping::Tonemapping::None,
        bevy::core_pipeline::tonemapping::DebandDither::Disabled,
        // A high dynamic range camera blends the numbers as they are
        bevy::camera::Hdr,
        Camera {
            order: 9,
            // until the image exists
            is_active: false,
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
        Projection::Orthographic(OrthographicProjection {
            near: 0.0,
            far: 1000.0,
            scaling_mode: ScalingMode::Fixed {
                width: 2.0,
                height: 2.0,
            },
            ..OrthographicProjection::default_3d()
        }),
        Transform::from_xyz(0.0, 0.0, 500.0),
        RenderLayers::layer(GUI_LAYER),
        Msaa::Off,
    ));
}

/// The size of the image of the layer, and the image.
#[derive(Resource, Default)]
struct LayerImage {
    size: UVec2,
    handle: Option<Handle<Image>>,
}

/// Keeps the image of the layer as large as the target of the composite camera.
fn sync_layer_image(
    mut commands: Commands,
    mut state: ResMut<LayerImage>,
    mut images: ResMut<Assets<Image>>,
    composite: Query<(Entity, &Camera), With<Gui2dCamera>>,
    mut layer: Query<(Entity, &mut Camera), (With<Gui2dLayerCamera>, Without<Gui2dCamera>)>,
) {
    let Ok((composite_entity, camera)) = composite.single() else {
        return;
    };
    let Some(size) = camera.physical_target_size() else {
        return;
    };
    if size.x == 0 || size.y == 0 || size == state.size {
        return;
    }
    let image = images.add(Image::new_target_texture(
        size.x,
        size.y,
        TextureFormat::Rgba16Float,
        None,
    ));
    state.size = size;
    state.handle = Some(image.clone());
    if let Ok((entity, mut layer_camera)) = layer.single_mut() {
        layer_camera.is_active = true;
        commands
            .entity(entity)
            .insert(bevy::camera::RenderTarget::Image(image.clone().into()));
    }
    commands
        .entity(composite_entity)
        .insert(composite::Gui2dComposite { layer: image });
}

/// Puts the composite pass on the camera that holds the scene.
///
/// Bevy keeps one main texture per target, format and multisampling. The cameras of the
/// scene are `Hdr` with 4 samples, the camera of the 2D layer is not, so the layer
/// camera's main texture is its own and empty: its composite would see no scene, and
/// the hardware would blend its result onto the window in linear light (P07: the
/// translucent backdrop of an overlay darkened the scene to 0.6 in linear light, where
/// Panda gives 0.6 of the numbers; the 2D layer itself is blended in numbers). So the
/// pass runs on the last camera of the scene that draws into the same target, after its
/// tonemapping, where it sees the scene; only a window without a scene (the menus)
/// keeps it on the layer camera.
fn route_composite(
    mut commands: Commands,
    layer: Res<LayerImage>,
    layer_camera: Query<(Entity, &Camera, Option<&bevy::camera::RenderTarget>), With<Gui2dCamera>>,
    cameras: Query<
        (Entity, &Camera, Option<&bevy::camera::RenderTarget>),
        (
            With<Camera3d>,
            Without<Gui2dCamera>,
            Without<Gui2dLayerCamera>,
        ),
    >,
    carrying: Query<(Entity, &composite::Gui2dComposite)>,
) {
    let (Some(handle), Ok((layer_entity, _, layer_target))) =
        (layer.handle.clone(), layer_camera.single())
    else {
        return;
    };
    let target_of = |t: Option<&bevy::camera::RenderTarget>| format!("{t:?}");
    let layer_target = target_of(layer_target);
    let scene = cameras
        .iter()
        .filter(|(_, camera, target)| camera.is_active && target_of(*target) == layer_target)
        .max_by_key(|(_, camera, _)| camera.order)
        .map(|(entity, _, _)| entity);
    let chosen = scene.unwrap_or(layer_entity);
    for (entity, _) in &carrying {
        if entity != chosen {
            commands
                .entity(entity)
                .remove::<composite::Gui2dComposite>();
        }
    }
    // The chosen camera keeps the image it carries only while it is the current one: after
    // a resize `sync_layer_image` makes a new image, and a camera that carried the old one
    // would go on drawing the frozen old layer, at the old size, over the scene.
    let current = carrying
        .iter()
        .any(|(entity, composite)| entity == chosen && composite.layer == handle);
    if !current {
        commands
            .entity(chosen)
            .insert(composite::Gui2dComposite { layer: handle });
    }
}

/// The 2D layer: the camera, the font pool and the per-frame styling and
/// draw-order system. Add it to an `App` that has `DefaultPlugins` (the headless
/// tests use [`PandaRuntimePlugin`](crate::panda::PandaRuntimePlugin) alone and
/// call [`sync_gui2d`] directly).
pub struct Gui2dPlugin;

impl Plugin for Gui2dPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FontPool>()
            .init_resource::<TexturePool>()
            .init_resource::<LayerImage>()
            .add_plugins(composite::CompositePlugin)
            .add_systems(Startup, spawn_gui_camera)
            .add_systems(PostUpdate, (sync_layer_image, route_composite).chain())
            .add_systems(
                PostUpdate,
                (
                    super::text::rebuild_modified_text,
                    super::frame_rate_meter::update_frame_rate_meter,
                    sync_gui2d,
                )
                    .chain()
                    .before(VisibilitySystems::VisibilityPropagate),
            );
    }
}

// ---------------------------------------------------------------------------
// CardMaker
// ---------------------------------------------------------------------------

/// `CardMaker`: a flat rectangle.
#[derive(Debug, Clone)]
pub struct CardMaker {
    name: String,
    frame: [f32; 4],
    color: Option<[f32; 4]>,
    uv_range: [f32; 4],
    has_uvs: bool,
}

impl CardMaker {
    /// `CardMaker(name)`: frame (-1, 1, -1, 1).
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            frame: [-1.0, 1.0, -1.0, 1.0],
            color: None,
            uv_range: [0.0, 1.0, 0.0, 1.0],
            has_uvs: true,
        }
    }

    /// `set_frame(left, right, bottom, top)`.
    pub fn set_frame(&mut self, left: f32, right: f32, bottom: f32, top: f32) {
        self.frame = [left, right, bottom, top];
    }

    /// `set_frame_fullscreen_quad()`: (0, 1, 0, 1).
    pub fn set_frame_fullscreen_quad(&mut self) {
        self.frame = [0.0, 1.0, 0.0, 1.0];
    }

    /// `set_color(r, g, b, a)`: a vertex color (a color set on the node with
    /// `NodePath::set_color` replaces it, as in Panda).
    pub fn set_color(&mut self, color: [f32; 4]) {
        self.color = Some(color);
    }

    /// `set_uv_range` as `(u0, u1, v0, v1)`.
    pub fn set_uv_range(&mut self, u0: f32, u1: f32, v0: f32, v1: f32) {
        self.uv_range = [u0, u1, v0, v1];
    }

    /// `set_has_uvs(flag)`.
    pub fn set_has_uvs(&mut self, flag: bool) {
        self.has_uvs = flag;
    }

    /// `get_frame()` as `(left, right, bottom, top)`.
    pub fn get_frame(&self) -> [f32; 4] {
        self.frame
    }

    /// `generate()`: the card as a new detached node (`NodePath(cm.generate())`).
    pub fn generate(&self, world: &mut World) -> NodePath {
        let np = detached_node(world, &self.name);
        update_draw_set(world, np, vec![self.batch()]);
        np
    }

    /// The card as a batch (for packages that build their own node).
    pub fn batch(&self) -> DrawBatch {
        let [l, r, b, t] = self.frame;
        let [u0, u1, v0, v1] = if self.has_uvs {
            self.uv_range
        } else {
            [0.0; 4]
        };
        let color = self.color.unwrap_or([1.0; 4]);
        let vertex = |x: f32, z: f32, u: f32, v: f32| GuiVertex {
            pos: [x, 0.0, z],
            uv: [u, v],
            color,
        };
        DrawBatch {
            name: self.name.clone(),
            geometry: DrawGeometry::Triangles {
                vertices: vec![
                    vertex(l, t, u0, v1),
                    vertex(l, b, u0, v0),
                    vertex(r, t, u1, v1),
                    vertex(r, b, u1, v0),
                ],
                indices: vec![0, 1, 2, 2, 1, 3],
            },
            texture: None,
            alpha: self.color.map(|c| c[3] != 1.0).unwrap_or(false),
            bin: None,
            vertex_colors: self.color.is_some(),
        }
    }
}

/// A new node without a parent (`NodePath(PandaNode(name))`).
pub fn detached_node(world: &mut World, name: &str) -> NodePath {
    let e = world
        .spawn((
            Name::new(name.to_string()),
            Transform::IDENTITY,
            Visibility::Inherited,
            super::nodepath::PandaXform::default(),
            NodeAttribs::default(),
        ))
        .id();
    NodePath::from_entity(e)
}

/// `NodePath.get_tight_bounds()` for the 2D layer: the box around every vertex of
/// the subtree in the node's own frame, poly-lines (a text frame, `LineSegs`)
/// included by their points. [`NodePath::get_tight_bounds`] looks at meshes only
/// and so misses the lines, which are drawn as screen-space ribbons.
pub fn get_tight_bounds(world: &World, np: NodePath) -> Option<(Vec3, Vec3)> {
    let meshes = world.get_resource::<Assets<Mesh>>()?;
    let inverse = np.net_mat(world).inverse();
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    let mut stack = vec![np.entity()?];
    while let Some(e) = stack.pop() {
        let m = inverse * NodePath::from_entity(e).net_mat(world);
        let mut add = |p: Vec3| {
            let q = m.transform_point3(p);
            min = min.min(q);
            max = max.max(q);
        };
        match world.get::<Draw2d>(e).and_then(|d| d.lines.as_ref()) {
            Some(lines) => {
                for p in lines.strips.iter().flatten() {
                    add(Vec3::from(*p));
                }
            }
            None => {
                if let Some(handle) = world.get::<Mesh3d>(e)
                    && let Some(mesh) = meshes.get(&handle.0)
                    && let Some(bevy::mesh::VertexAttributeValues::Float32x3(positions)) =
                        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
                {
                    for p in positions {
                        add(Vec3::from(*p));
                    }
                }
            }
        }
        if let Some(children) = world.get::<Children>(e) {
            stack.extend(children.iter());
        }
    }
    (min.x <= max.x).then_some((min, max))
}

// ---------------------------------------------------------------------------
// LineSegs
// ---------------------------------------------------------------------------

/// `LineSegs`: poly-lines drawn with a thickness in pixels. Only the 2D use is
/// supported ([`LineSegs::create`] builds a node for the 2D layer).
#[derive(Debug, Clone)]
pub struct LineSegs {
    name: String,
    color: [f32; 4],
    thickness: f32,
    strips: Vec<(Vec<[f32; 3]>, [f32; 4])>,
}

impl LineSegs {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            color: [1.0; 4],
            thickness: 1.0,
            strips: Vec::new(),
        }
    }

    /// `set_color(r, g, b, a)`: applies to the vertices added afterwards.
    pub fn set_color(&mut self, color: [f32; 4]) {
        self.color = color;
    }

    /// `set_thickness(px)`.
    pub fn set_thickness(&mut self, thickness: f32) {
        self.thickness = thickness;
    }

    /// `move_to(x, y, z)`: starts a new strip.
    pub fn move_to(&mut self, x: f32, y: f32, z: f32) {
        self.strips.push((vec![[x, y, z]], self.color));
    }

    /// `draw_to(x, y, z)`: extends the current strip.
    pub fn draw_to(&mut self, x: f32, y: f32, z: f32) {
        match self.strips.last_mut() {
            Some((points, _)) => points.push([x, y, z]),
            None => self.strips.push((vec![[x, y, z]], self.color)),
        }
    }

    /// `is_empty()`.
    pub fn is_empty(&self) -> bool {
        self.strips.iter().all(|(p, _)| p.len() < 2)
    }

    /// `create()`: a new detached node that draws the lines (`NodePath(lines.create())`).
    pub fn create(&self, world: &mut World) -> NodePath {
        let np = detached_node(world, &self.name);
        update_draw_set(world, np, self.batches());
        np
    }

    /// The strips as batches, one per strip.
    pub fn batches(&self) -> Vec<DrawBatch> {
        self.strips
            .iter()
            .filter(|(points, _)| points.len() >= 2)
            .map(|(points, color)| DrawBatch {
                name: self.name.clone(),
                geometry: DrawGeometry::Lines {
                    strips: vec![points.clone()],
                    color: *color,
                    thickness: self.thickness,
                },
                texture: None,
                alpha: color[3] != 1.0,
                bin: None,
                vertex_colors: false,
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// OnscreenImage
// ---------------------------------------------------------------------------

/// What an [`OnscreenImage`] shows.
#[derive(Debug, Clone)]
pub enum ImageSource {
    /// A texture file.
    File(PathBuf),
    /// A texture that was loaded already.
    Texture(Texture),
}

/// Arguments of `OnscreenImage.__init__`.
#[derive(Debug, Clone, Default)]
pub struct OnscreenImageOptions {
    pub pos: Option<Vec3>,
    pub hpr: Option<Vec3>,
    pub scale: Option<Vec3>,
    pub color: Option<[f32; 4]>,
    /// `None` is `aspect2d`.
    pub parent: Option<NodePath>,
    pub sort: i32,
}

/// `OnscreenImage`: a card from -1 to 1 with a texture, under a 2D parent.
#[derive(Debug, Clone, Copy)]
pub struct OnscreenImage {
    pub np: NodePath,
}

impl std::ops::Deref for OnscreenImage {
    type Target = NodePath;
    fn deref(&self) -> &NodePath {
        &self.np
    }
}

impl OnscreenImage {
    /// `OnscreenImage(image, pos, hpr, scale, color, parent, sort)`.
    pub fn new(
        world: &mut World,
        image: ImageSource,
        options: OnscreenImageOptions,
    ) -> Result<Self> {
        let parent = match options.parent {
            Some(p) => p,
            None => world.resource::<Global>().aspect2d,
        };
        let np = Self::make_image(world, &image, parent, options.sort)?;
        if let Some(pos) = options.pos {
            np.set_pos(world, pos);
        }
        if let Some(hpr) = options.hpr {
            np.set_hpr(world, hpr);
        }
        if let Some(scale) = options.scale {
            np.set_scale(world, scale);
        }
        if let Some(color) = options.color {
            np.set_color(world, Vec4::from(color));
        }
        Ok(Self { np })
    }

    fn make_image(
        world: &mut World,
        image: &ImageSource,
        parent: NodePath,
        sort: i32,
    ) -> Result<NodePath> {
        let texture = match image {
            ImageSource::File(path) => load_texture(world, path)?,
            ImageSource::Texture(t) => t.clone(),
        };
        let mut cm = CardMaker::new("OnscreenImage");
        cm.set_frame(-1.0, 1.0, -1.0, 1.0);
        let np = cm.generate(world);
        np.reparent_to(world, parent);
        if sort != 0
            && let Some(e) = np.entity()
        {
            world.entity_mut(e).insert(ChildSort(sort));
        }
        np.set_texture(world, texture.handle);
        Ok(np)
    }

    /// `setImage(image)`: replaces the picture, keeping parent, sort and transform.
    pub fn set_image(&mut self, world: &mut World, image: ImageSource) -> Result<()> {
        let parent = self.np.get_parent(world);
        let mat = self.np.get_mat(world);
        let sort = self
            .np
            .entity()
            .and_then(|e| world.get::<ChildSort>(e).map(|s| s.0))
            .unwrap_or(0);
        self.np.remove_node(world);
        self.np = Self::make_image(world, &image, parent, sort)?;
        self.np.set_mat(world, mat);
        Ok(())
    }

    /// `destroy()`.
    pub fn destroy(&self, world: &mut World) {
        self.np.remove_node(world);
    }
}

// ---------------------------------------------------------------------------
// OnscreenText
// ---------------------------------------------------------------------------

/// The pre-canned styles of `OnscreenText` (`Plain` and the others).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextStyle {
    #[default]
    Plain = 1,
    ScreenTitle = 2,
    ScreenPrompt = 3,
    NameConfirm = 4,
    BlackOnWhite = 5,
}

/// Arguments of `OnscreenText.__init__` (Python defaults when `None`).
#[derive(Debug, Clone)]
pub struct OnscreenTextOptions {
    pub text: String,
    pub style: TextStyle,
    pub pos: (f32, f32),
    pub roll: f32,
    /// Uniform scale or `(sx, sy)`.
    pub scale: Option<(f32, f32)>,
    pub fg: Option<[f32; 4]>,
    pub bg: Option<[f32; 4]>,
    pub shadow: Option<[f32; 4]>,
    pub shadow_offset: (f32, f32),
    pub frame: Option<[f32; 4]>,
    pub align: Option<Alignment>,
    pub wordwrap: Option<f32>,
    pub draw_order: Option<i32>,
    pub decal: bool,
    pub font: Option<FontId>,
    pub parent: Option<NodePath>,
    pub sort: i32,
    pub may_change: bool,
}

impl Default for OnscreenTextOptions {
    fn default() -> Self {
        Self {
            text: String::new(),
            style: TextStyle::Plain,
            pos: (0.0, 0.0),
            roll: 0.0,
            scale: None,
            fg: None,
            bg: None,
            shadow: None,
            shadow_offset: (0.04, 0.04),
            frame: None,
            align: None,
            wordwrap: None,
            draw_order: None,
            decal: false,
            font: None,
            parent: None,
            sort: 0,
            may_change: true,
        }
    }
}

/// `OnscreenText`: a text node under a 2D parent, placed by position, roll and
/// scale (applied to the text itself, not to the node).
#[derive(Debug, Clone, Copy)]
pub struct OnscreenText {
    pub np: NodePath,
    pub text_node: TextNode,
}

impl std::ops::Deref for OnscreenText {
    type Target = NodePath;
    fn deref(&self) -> &NodePath {
        &self.np
    }
}

/// The per-OnscreenText values kept on the node (`__scale`, `__pos`, `__roll`, `__wordwrap`).
#[derive(Component, Debug, Clone)]
pub struct OnscreenTextState {
    pub scale: (f32, f32),
    pub pos: (f32, f32),
    pub roll: f32,
    pub wordwrap: Option<f32>,
    pub may_change: bool,
}

type StyleDefaults = (f32, [f32; 4], [f32; 4], [f32; 4], [f32; 4]);

impl OnscreenText {
    /// `OnscreenText(text, style, pos, roll, scale, fg, bg, shadow, shadowOffset, frame, align,
    /// wordwrap, drawOrder, decal, font, parent, sort, mayChange)`.
    pub fn new(world: &mut World, options: OnscreenTextOptions) -> Self {
        let parent = match options.parent {
            Some(p) => p,
            None => world.resource::<Global>().aspect2d,
        };
        let (def_scale, def_fg, def_bg, def_shadow, def_frame): StyleDefaults = match options.style
        {
            TextStyle::Plain => (0.07, [0.0, 0.0, 0.0, 1.0], [0.0; 4], [0.0; 4], [0.0; 4]),
            TextStyle::ScreenTitle => (
                0.15,
                [1.0, 0.2, 0.2, 1.0],
                [0.0; 4],
                [0.0, 0.0, 0.0, 1.0],
                [0.0; 4],
            ),
            TextStyle::ScreenPrompt => (
                0.1,
                [1.0, 1.0, 0.0, 1.0],
                [0.0; 4],
                [0.0, 0.0, 0.0, 1.0],
                [0.0; 4],
            ),
            TextStyle::NameConfirm => (0.1, [0.0, 1.0, 0.0, 1.0], [0.0; 4], [0.0; 4], [0.0; 4]),
            TextStyle::BlackOnWhite => (0.1, [0.0, 0.0, 0.0, 1.0], [1.0; 4], [0.0; 4], [0.0; 4]),
        };
        // Python's `scale or 0.07`: a scale of 0 falls back to the default as well.
        let scale = match options.scale {
            Some((sx, sy)) if sx != 0.0 || sy != 0.0 => (sx, sy),
            _ => (def_scale, def_scale),
        };
        let fg = options.fg.unwrap_or(def_fg);
        let bg = options.bg.unwrap_or(def_bg);
        let shadow = options.shadow.unwrap_or(def_shadow);
        let frame = options.frame.unwrap_or(def_frame);
        let align = options.align.unwrap_or(Alignment::Center);

        world.init_resource::<FontPool>();
        let font = match options.font {
            Some(f) => f,
            None => world.resource_mut::<FontPool>().default_font(),
        };
        let text_node = TextNode::new(world, "");
        let may_change = options.may_change || options.text.is_empty();
        text_node.edit(world, |d| {
            if options.decal {
                d.card_decal = true;
            }
            d.set_font(font);
            d.set_text_color(fg);
            d.set_align(align);
            if let Some(w) = options.wordwrap
                && w != 0.0
            {
                d.set_wordwrap(Some(w));
            }
            if bg[3] != 0.0 {
                d.set_card_color(bg);
                d.set_card_as_margin(0.1, 0.1, 0.1, 0.1);
            }
            if shadow[3] != 0.0 {
                d.set_shadow_color(shadow);
                d.set_shadow(options.shadow_offset.0, options.shadow_offset.1);
            }
            if frame[3] != 0.0 {
                d.set_frame_color(frame);
                d.set_frame_as_margin(0.1, 0.1, 0.1, 0.1);
            }
            d.set_transform(text_transform(scale, options.roll, options.pos));
            if let Some(order) = options.draw_order {
                d.set_bin("fixed", order);
            }
            d.set_text(&options.text);
        });
        let np = text_node.node_path();
        np.reparent_to(world, parent);
        if let Some(e) = np.entity() {
            if options.sort != 0 {
                world.entity_mut(e).insert(ChildSort(options.sort));
            }
            world.entity_mut(e).insert(OnscreenTextState {
                scale,
                pos: options.pos,
                roll: options.roll,
                wordwrap: options.wordwrap,
                may_change,
            });
        }
        Self { np, text_node }
    }

    fn state(&self, world: &World) -> OnscreenTextState {
        self.np
            .entity()
            .and_then(|e| world.get::<OnscreenTextState>(e).cloned())
            .expect("an OnscreenText node")
    }

    fn update_state(&self, world: &mut World, f: impl FnOnce(&mut OnscreenTextState)) {
        let Some(e) = self.np.entity() else { return };
        let (scale, roll, pos) = {
            let Some(mut s) = world.get_mut::<OnscreenTextState>(e) else {
                return;
            };
            f(&mut s);
            (s.scale, s.roll, s.pos)
        };
        self.text_node
            .edit(world, |d| d.set_transform(text_transform(scale, roll, pos)));
    }

    /// `setText(text)`.
    pub fn set_text(&self, world: &mut World, text: &str) {
        self.text_node.set_text(world, text);
    }

    /// `getText()`.
    pub fn get_text(&self, world: &World) -> String {
        self.text_node.get_text(world)
    }

    /// `setTextPos(x, y)`.
    pub fn set_text_pos(&self, world: &mut World, x: f32, y: f32) {
        self.update_state(world, |s| s.pos = (x, y));
    }

    /// `getTextPos()`.
    pub fn get_text_pos(&self, world: &World) -> (f32, f32) {
        self.state(world).pos
    }

    /// `setTextX(x)`.
    pub fn set_text_x(&self, world: &mut World, x: f32) {
        self.update_state(world, |s| s.pos.0 = x);
    }

    /// `setTextY(y)`.
    pub fn set_text_y(&self, world: &mut World, y: f32) {
        self.update_state(world, |s| s.pos.1 = y);
    }

    /// `setTextR(r)`: `roll = -r`.
    pub fn set_text_r(&self, world: &mut World, r: f32) {
        self.update_state(world, |s| s.roll = -r);
    }

    /// `getTextR()`.
    pub fn get_text_r(&self, world: &World) -> f32 {
        -self.state(world).roll
    }

    /// `setTextScale(sx, sy)`.
    pub fn set_text_scale(&self, world: &mut World, sx: f32, sy: f32) {
        self.update_state(world, |s| s.scale = (sx, sy));
    }

    /// `getTextScale()`.
    pub fn get_text_scale(&self, world: &World) -> (f32, f32) {
        self.state(world).scale
    }

    /// `setFg(fg)`.
    pub fn set_fg(&self, world: &mut World, fg: [f32; 4]) {
        self.text_node.edit(world, |d| d.set_text_color(fg));
    }

    /// `getFg()`.
    pub fn get_fg(&self, world: &World) -> [f32; 4] {
        self.text_node.get_text_color(world)
    }

    /// `setBg(bg)`: a card behind the text, or none for an alpha of 0.
    pub fn set_bg(&self, world: &mut World, bg: [f32; 4]) {
        self.text_node.edit(world, |d| {
            if bg[3] != 0.0 {
                d.set_card_color(bg);
                d.set_card_as_margin(0.1, 0.1, 0.1, 0.1);
            } else {
                d.clear_card();
            }
        });
    }

    /// `setShadow(shadow)`: the default offset 0.04, 0.04.
    pub fn set_shadow(&self, world: &mut World, shadow: [f32; 4]) {
        self.text_node.edit(world, |d| {
            if shadow[3] != 0.0 {
                d.set_shadow_color(shadow);
                d.set_shadow(0.04, 0.04);
            } else {
                d.clear_shadow();
            }
        });
    }

    /// `setFrame(frame)`.
    pub fn set_frame(&self, world: &mut World, frame: [f32; 4]) {
        self.text_node.edit(world, |d| {
            if frame[3] != 0.0 {
                d.set_frame_color(frame);
                d.set_frame_as_margin(0.1, 0.1, 0.1, 0.1);
            } else {
                d.clear_frame();
            }
        });
    }

    /// `setAlign(align)`.
    pub fn set_align(&self, world: &mut World, align: Alignment) {
        self.text_node.edit(world, |d| d.set_align(align));
    }

    /// `setWordwrap(wordwrap)`: `None` (or 0) clears it.
    pub fn set_wordwrap(&self, world: &mut World, wordwrap: Option<f32>) {
        let w = wordwrap.filter(|w| *w != 0.0);
        self.update_state(world, |s| s.wordwrap = w);
        self.text_node.edit(world, |d| d.set_wordwrap(w));
    }

    /// `setFont(font)`.
    pub fn set_font(&self, world: &mut World, font: FontId) {
        self.text_node.edit(world, |d| d.set_font(font));
    }

    /// `destroy()` / `cleanup()`: removes the node.
    pub fn destroy(&self, world: &mut World) {
        self.np.remove_node(world);
    }
}

/// `updateTransformMat`: `scale_mat(sx, 1, sy) * rotate_mat(roll, back) * translate_mat(x, 0, y)`
/// in Panda's row-vector convention, as the matrix that is applied to a column vector.
pub fn text_transform(scale: (f32, f32), roll: f32, pos: (f32, f32)) -> Mat4 {
    let s = Mat4::from_scale(Vec3::new(scale.0, 1.0, scale.1));
    // `rotateMat(roll, Vec3.back())`: `back` is (0, -1, 0).
    let r = Mat4::from_axis_angle(Vec3::NEG_Y, roll.to_radians());
    let t = Mat4::from_translation(Vec3::new(pos.0, 0.0, pos.1));
    t * r * s
}

#[cfg(test)]
mod layer_routing_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    fn image(world: &mut World, width: u32) -> Handle<Image> {
        world
            .resource_mut::<Assets<Image>>()
            .add(Image::new_target_texture(
                width,
                10,
                TextureFormat::Rgba16Float,
                None,
            ))
    }

    /// P09: after a window resize `sync_layer_image` makes a new image of the layer. The
    /// camera that carries the composite must take the new one; with the old one it went
    /// on drawing the frozen layer at the old size (the menu stayed at 1400x875 in a
    /// resized or maximized window).
    #[test]
    fn the_composite_camera_takes_the_new_layer_image_after_a_resize() {
        let mut world = World::new();
        world.init_resource::<Assets<Image>>();
        let old = image(&mut world, 1400);
        let new = image(&mut world, 2560);
        let composite_cam = world
            .spawn((
                Gui2dCamera,
                Camera3d::default(),
                composite::Gui2dComposite { layer: new.clone() },
            ))
            .id();
        world.spawn((Gui2dLayerCamera, Camera3d::default()));
        let scene = world
            .spawn((
                Camera3d::default(),
                composite::Gui2dComposite { layer: old },
            ))
            .id();
        world.insert_resource(LayerImage {
            size: UVec2::new(2560, 10),
            handle: Some(new.clone()),
        });
        world.run_system_once(route_composite).unwrap();
        assert!(
            world
                .get::<composite::Gui2dComposite>(composite_cam)
                .is_none()
        );
        let carried = world.get::<composite::Gui2dComposite>(scene).unwrap();
        assert_eq!(carried.layer, new);
    }
}
