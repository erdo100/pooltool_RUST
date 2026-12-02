//! No Python original (Panda3D `TextNode`, `FontPool`)
//!
//! Text as Panda3D draws it. The pieces:
//!
//! | module | Panda3D |
//! |---|---|
//! | [`font`] | `DynamicTextFont`, `FreetypeFont`, `DynamicTextPage`: FreeType-faithful metrics, glyph cache, texture pages |
//! | [`assembler`] | `TextAssembler`, `TextProperties`: word wrap, rows, alignment, HarfBuzz shaping, extents |
//! | this file | `FontPool`, `TextNode`: the node that holds a string, its properties and the generated geometry |

pub mod assembler;
pub mod font;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bevy::asset::RenderAssetUsages;
use bevy::image::{
    ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerBorderColor,
    ImageSamplerDescriptor,
};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::NodePath;
use super::gui2d::{DrawBatch, DrawGeometry, GuiVertex, detached_node, update_draw_set};

pub use assembler::{Alignment, Assembly, PlacedGlyph, TextProps};
pub use font::{DynamicTextFont, GlyphQuad, TextGlyph, TextPage};

/// The bytes of Panda3D's compiled-in default font (Perspective Sans,
/// `panda/src/text/persans.ttf_src.c`).
static DEFAULT_FONT_DATA: &[u8] = include_bytes!("data/persans.ttf");

/// `TextProperties::get_default_font()` as a new font object: Perspective Sans
/// at Panda's default settings, named `default_font`.
pub fn default_text_font() -> DynamicTextFont {
    let mut font = DynamicTextFont::from_static("default_font", DEFAULT_FONT_DATA)
        .expect("the compiled-in font is valid");
    font.set_name("default_font");
    font
}

/// Index of a font in the [`FontPool`]. Fonts are never removed (Panda's
/// `FontPool` keeps them for the program's lifetime too).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FontId(pub usize);

/// `FontPool`: every font loaded so far, by path, and the default font.
#[derive(Resource, Default)]
pub struct FontPool {
    fonts: Vec<DynamicTextFont>,
    by_path: HashMap<PathBuf, FontId>,
    default: Option<FontId>,
    /// The Bevy image of every texture page of every font, with the page version it holds.
    images: Vec<Vec<(Handle<Image>, u32)>>,
}

impl FontPool {
    /// `FontPool.load_font(path)` / `loader.loadFont(path)`: loads the font the
    /// first time and returns the same font afterwards.
    pub fn load_font(&mut self, path: &Path) -> Option<FontId> {
        if let Some(id) = self.by_path.get(path) {
            return Some(*id);
        }
        let font = DynamicTextFont::load(path)?;
        let id = self.add_font(font);
        self.by_path.insert(path.to_path_buf(), id);
        Some(id)
    }

    /// Adds a font that was built in memory.
    pub fn add_font(&mut self, font: DynamicTextFont) -> FontId {
        self.fonts.push(font);
        self.images.push(Vec::new());
        FontId(self.fonts.len() - 1)
    }

    /// Brings the Bevy images of a font's pages up to date and returns one handle per page.
    pub fn sync_page_images(
        &mut self,
        id: FontId,
        images: &mut Assets<Image>,
    ) -> Vec<Handle<Image>> {
        let font = &self.fonts[id.0];
        let slots = &mut self.images[id.0];
        slots.truncate(font.get_num_pages());
        for n in 0..font.get_num_pages() {
            let page = font.get_page(n).expect("a page");
            match slots.get_mut(n) {
                Some((handle, version)) if *version == page.version => {
                    let _ = handle;
                }
                Some((handle, version)) => {
                    if let Some(mut image) = images.get_mut(&*handle) {
                        image.data = Some(page.rgba_for_upload());
                    }
                    *version = page.version;
                }
                None => {
                    let mut image = Image::new(
                        Extent3d {
                            width: page.x_size,
                            height: page.y_size,
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        page.rgba_for_upload(),
                        TextureFormat::Rgba8UnormSrgb,
                        RenderAssetUsages::default(),
                    );
                    // The font's `minfilter`/`magfilter` are linear; the page clamps to a transparent border.
                    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                        address_mode_u: ImageAddressMode::ClampToBorder,
                        address_mode_v: ImageAddressMode::ClampToBorder,
                        mag_filter: ImageFilterMode::Linear,
                        min_filter: ImageFilterMode::Linear,
                        border_color: Some(ImageSamplerBorderColor::TransparentBlack),
                        ..default()
                    });
                    slots.push((images.add(image), page.version));
                }
            }
        }
        slots.iter().map(|(h, _)| h.clone()).collect()
    }

    /// `TextNode.getDefaultFont()`: the compiled-in font, named `default_font`.
    pub fn default_font(&mut self) -> FontId {
        if let Some(id) = self.default {
            return id;
        }
        let id = self.add_font(default_text_font());
        self.default = Some(id);
        id
    }

    pub fn get(&self, id: FontId) -> &DynamicTextFont {
        &self.fonts[id.0]
    }

    pub fn get_mut(&mut self, id: FontId) -> &mut DynamicTextFont {
        &mut self.fonts[id.0]
    }

    pub fn len(&self) -> usize {
        self.fonts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fonts.is_empty()
    }
}

// ---------------------------------------------------------------------------
// TextNode
// ---------------------------------------------------------------------------

/// A card or frame around the text: its color and its dimensions as set.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoration {
    pub color: [f32; 4],
    /// `set_*_as_margin(left, right, bottom, top)` (true) or `set_*_actual` (false).
    pub as_margin: bool,
    /// `(left, right, bottom, top)` as set.
    pub dimensions: [f32; 4],
}

/// The state of a `TextNode`: the string, its properties and the assembled
/// result. It lives on the node's entity; read and change it through [`TextNode`].
#[derive(Component, Debug, Clone)]
pub struct TextNodeData {
    text: String,
    font: Option<FontId>,
    pub props: TextProps,
    text_color: [f32; 4],
    shadow: Option<[f32; 2]>,
    shadow_color: [f32; 4],
    /// The text transform (`set_transform`), as the matrix applied to a column vector.
    transform: Mat4,
    card: Option<Decoration>,
    frame: Option<Decoration>,
    frame_width: f32,
    bin: Option<(String, i32)>,
    draw_order: i32,
    /// `set_card_decal(true)` (kept for `get_card_decal`; not drawn differently).
    pub card_decal: bool,
    assembly: Assembly,
    font_modified: u32,
    dirty: bool,
}

impl Default for TextNodeData {
    fn default() -> Self {
        Self {
            text: String::new(),
            font: None,
            props: TextProps::default(),
            text_color: [1.0; 4],
            shadow: None,
            shadow_color: [0.0, 0.0, 0.0, 1.0],
            transform: Mat4::IDENTITY,
            card: None,
            frame: None,
            frame_width: 1.0,
            bin: None,
            draw_order: 0,
            card_decal: false,
            assembly: Assembly::default(),
            font_modified: 0,
            dirty: true,
        }
    }
}

macro_rules! setter {
    ($(#[$m:meta])* $name:ident, $field:ident, $ty:ty) => {
        $(#[$m])*
        pub fn $name(&mut self, value: $ty) {
            if self.$field != value {
                self.$field = value;
                self.dirty = true;
            }
        }
    };
}

impl TextNodeData {
    /// `set_text(text)`.
    pub fn set_text(&mut self, text: &str) {
        if self.text != text {
            self.text = text.to_string();
            self.dirty = true;
        }
    }

    /// `append_text(text)`.
    pub fn append_text(&mut self, text: &str) {
        self.text.push_str(text);
        self.dirty = true;
    }

    /// `clear_text()`.
    pub fn clear_text(&mut self) {
        self.set_text("");
    }

    /// `set_font(font)`.
    pub fn set_font(&mut self, font: FontId) {
        if self.font != Some(font) {
            self.font = Some(font);
            self.dirty = true;
        }
    }

    /// `set_align(align)`.
    pub fn set_align(&mut self, align: Alignment) {
        if self.props.align != align {
            self.props.align = align;
            self.dirty = true;
        }
    }

    /// `set_wordwrap(width)` / `clear_wordwrap()` (`None`).
    pub fn set_wordwrap(&mut self, wordwrap: Option<f32>) {
        if self.props.wordwrap != wordwrap {
            self.props.wordwrap = wordwrap;
            self.dirty = true;
        }
    }

    /// `set_slant(slant)`.
    pub fn set_slant(&mut self, slant: f32) {
        if self.props.slant != slant {
            self.props.slant = slant;
            self.dirty = true;
        }
    }

    /// `set_glyph_scale(scale)`.
    pub fn set_glyph_scale(&mut self, scale: f32) {
        if self.props.glyph_scale != scale {
            self.props.glyph_scale = scale;
            self.dirty = true;
        }
    }

    /// `set_glyph_shift(shift)`.
    pub fn set_glyph_shift(&mut self, shift: f32) {
        if self.props.glyph_shift != shift {
            self.props.glyph_shift = shift;
            self.dirty = true;
        }
    }

    /// `set_max_rows(n)`.
    pub fn set_max_rows(&mut self, rows: usize) {
        if self.props.max_rows != rows {
            self.props.max_rows = rows;
            self.dirty = true;
        }
    }

    setter!(
        /// `set_text_color(r, g, b, a)`.
        set_text_color,
        text_color,
        [f32; 4]
    );
    setter!(
        /// `set_shadow_color(r, g, b, a)`.
        set_shadow_color,
        shadow_color,
        [f32; 4]
    );
    setter!(
        /// `set_transform(mat)`: applied to the generated geometry.
        set_transform,
        transform,
        Mat4
    );
    setter!(
        /// `set_frame_line_width(px)`.
        set_frame_line_width,
        frame_width,
        f32
    );

    /// `set_shadow(x, y)`.
    pub fn set_shadow(&mut self, x: f32, y: f32) {
        if self.shadow != Some([x, y]) {
            self.shadow = Some([x, y]);
            self.dirty = true;
        }
    }

    /// `clear_shadow()`.
    pub fn clear_shadow(&mut self) {
        if self.shadow.is_some() {
            self.shadow = None;
            self.dirty = true;
        }
    }

    /// `set_bin(name)` with `set_draw_order(order)`.
    pub fn set_bin(&mut self, bin: &str, draw_order: i32) {
        self.bin = Some((bin.to_string(), draw_order));
        self.draw_order = draw_order;
        self.dirty = true;
    }

    /// `set_card_color(r, g, b, a)`: also creates the card (margin 0 until set otherwise).
    pub fn set_card_color(&mut self, color: [f32; 4]) {
        let card = self.card.get_or_insert(Decoration {
            color,
            as_margin: true,
            dimensions: [0.0; 4],
        });
        card.color = color;
        self.dirty = true;
    }

    /// `set_card_as_margin(left, right, bottom, top)`.
    pub fn set_card_as_margin(&mut self, left: f32, right: f32, bottom: f32, top: f32) {
        let card = self.card.get_or_insert(Decoration {
            color: [0.0; 4],
            as_margin: true,
            dimensions: [0.0; 4],
        });
        card.as_margin = true;
        card.dimensions = [left, right, bottom, top];
        self.dirty = true;
    }

    /// `set_card_actual(left, right, bottom, top)`.
    pub fn set_card_actual(&mut self, left: f32, right: f32, bottom: f32, top: f32) {
        let card = self.card.get_or_insert(Decoration {
            color: [0.0; 4],
            as_margin: false,
            dimensions: [0.0; 4],
        });
        card.as_margin = false;
        card.dimensions = [left, right, bottom, top];
        self.dirty = true;
    }

    /// `clear_card()`.
    pub fn clear_card(&mut self) {
        if self.card.take().is_some() {
            self.dirty = true;
        }
    }

    /// `set_frame_color(r, g, b, a)`.
    pub fn set_frame_color(&mut self, color: [f32; 4]) {
        let frame = self.frame.get_or_insert(Decoration {
            color,
            as_margin: true,
            dimensions: [0.0; 4],
        });
        frame.color = color;
        self.dirty = true;
    }

    /// `set_frame_as_margin(left, right, bottom, top)`.
    pub fn set_frame_as_margin(&mut self, left: f32, right: f32, bottom: f32, top: f32) {
        let frame = self.frame.get_or_insert(Decoration {
            color: [0.0; 4],
            as_margin: true,
            dimensions: [0.0; 4],
        });
        frame.as_margin = true;
        frame.dimensions = [left, right, bottom, top];
        self.dirty = true;
    }

    /// `set_frame_actual(left, right, bottom, top)`.
    pub fn set_frame_actual(&mut self, left: f32, right: f32, bottom: f32, top: f32) {
        let frame = self.frame.get_or_insert(Decoration {
            color: [0.0; 4],
            as_margin: false,
            dimensions: [0.0; 4],
        });
        frame.as_margin = false;
        frame.dimensions = [left, right, bottom, top];
        self.dirty = true;
    }

    /// `clear_frame()`.
    pub fn clear_frame(&mut self) {
        if self.frame.take().is_some() {
            self.dirty = true;
        }
    }

    // -- getters (valid after the node was built) -------------------------

    /// `get_text()`.
    pub fn get_text(&self) -> &str {
        &self.text
    }

    /// `get_text_color()`.
    pub fn get_text_color(&self) -> [f32; 4] {
        self.text_color
    }

    /// `get_font()`; `None` stands for the default font.
    pub fn get_font(&self) -> Option<FontId> {
        self.font
    }

    /// `get_transform()`.
    pub fn get_transform(&self) -> Mat4 {
        self.transform
    }

    /// `has_shadow()`.
    pub fn has_shadow(&self) -> bool {
        self.shadow.is_some()
    }

    /// `get_shadow()`: the offset of the shadow, if there is one.
    pub fn get_shadow(&self) -> Option<[f32; 2]> {
        self.shadow
    }

    /// `get_shadow_color()`.
    pub fn get_shadow_color(&self) -> [f32; 4] {
        self.shadow_color
    }

    /// `has_card()`.
    pub fn has_card(&self) -> bool {
        self.card.is_some()
    }

    /// `has_frame()`.
    pub fn has_frame(&self) -> bool {
        self.frame.is_some()
    }

    /// `get_card_color()`.
    pub fn get_card_color(&self) -> [f32; 4] {
        self.card.as_ref().map(|c| c.color).unwrap_or([0.0; 4])
    }

    /// `get_left()`: the left edge of the text block.
    pub fn get_left(&self) -> f32 {
        self.assembly.ul[0]
    }

    /// `get_right()`.
    pub fn get_right(&self) -> f32 {
        self.assembly.lr[0]
    }

    /// `get_top()`.
    pub fn get_top(&self) -> f32 {
        self.assembly.ul[1]
    }

    /// `get_bottom()`.
    pub fn get_bottom(&self) -> f32 {
        self.assembly.lr[1]
    }

    /// `get_width()`.
    pub fn get_width(&self) -> f32 {
        self.get_right() - self.get_left()
    }

    /// `get_height()`.
    pub fn get_height(&self) -> f32 {
        self.get_top() - self.get_bottom()
    }

    /// `get_num_rows()`.
    pub fn get_num_rows(&self) -> usize {
        self.assembly.num_rows
    }

    /// `get_wordwrapped_text()`.
    pub fn get_wordwrapped_text(&self) -> &str {
        &self.assembly.wordwrapped
    }

    /// `has_overflow()`.
    pub fn has_overflow(&self) -> bool {
        self.assembly.has_overflow
    }

    /// The assembled glyphs.
    pub fn assembly(&self) -> &Assembly {
        &self.assembly
    }

    /// The draw batches the node's geometry is made of (card, frame, glyph quads of
    /// every texture page, invalid glyph outlines), without a texture bound: the
    /// geometry `TextNode.generate()` returns.
    pub fn batches(&self) -> Vec<DrawBatch> {
        build_batches(self, &[])
    }

    fn deco_actual(&self, deco: &Option<Decoration>) -> [f32; 4] {
        // The dimensions of a card or frame: as set for an actual one, the text
        // block grown by the margins for a margin one, the text block itself without one.
        let (ul, lr) = (self.assembly.ul, self.assembly.lr);
        match deco {
            Some(d) if !d.as_margin => d.dimensions,
            Some(d) => [
                ul[0] - d.dimensions[0],
                lr[0] + d.dimensions[1],
                lr[1] - d.dimensions[2],
                ul[1] + d.dimensions[3],
            ],
            None => [ul[0], lr[0], lr[1], ul[1]],
        }
    }

    /// `get_card_actual()`: `(left, right, bottom, top)`.
    pub fn get_card_actual(&self) -> [f32; 4] {
        self.deco_actual(&self.card)
    }

    /// `get_frame_actual()`.
    pub fn get_frame_actual(&self) -> [f32; 4] {
        self.deco_actual(&self.frame)
    }

    /// `get_upper_left_3d()`: the upper left corner of the text block through the text transform.
    pub fn get_upper_left_3d(&self) -> Vec3 {
        self.transform
            .transform_point3(Vec3::new(self.assembly.ul[0], 0.0, self.assembly.ul[1]))
    }

    /// `get_lower_right_3d()`.
    pub fn get_lower_right_3d(&self) -> Vec3 {
        self.transform
            .transform_point3(Vec3::new(self.assembly.lr[0], 0.0, self.assembly.lr[1]))
    }
}

/// A `TextNode`: a node that draws a string. A handle to the node's entity;
/// every call takes the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextNode(NodePath);

impl TextNode {
    /// `TextNode(name)`: a new node without a parent.
    pub fn new(world: &mut World, name: &str) -> Self {
        world.init_resource::<FontPool>();
        let np = detached_node(world, name);
        if let Some(e) = np.entity() {
            let mut data = TextNodeData::default();
            rebuild(world, np, &mut data);
            world.entity_mut(e).insert(data);
        }
        Self(np)
    }

    /// `TextNode.getDefaultFont()`.
    pub fn get_default_font(world: &mut World) -> FontId {
        world.init_resource::<FontPool>();
        world.resource_mut::<FontPool>().default_font()
    }

    /// The `NodePath` of the node (`NodePath(text_node)`).
    pub fn node_path(&self) -> NodePath {
        self.0
    }

    /// Changes the node through `f` and rebuilds the text when something changed.
    pub fn edit<R>(&self, world: &mut World, f: impl FnOnce(&mut TextNodeData) -> R) -> Option<R> {
        let e = self.0.entity()?;
        let mut data = world.entity_mut(e).take::<TextNodeData>()?;
        let result = f(&mut data);
        if data.dirty {
            rebuild(world, self.0, &mut data);
        }
        world.entity_mut(e).insert(data);
        Some(result)
    }

    /// Reads the node's data, rebuilding first when its font changed since.
    pub fn read<R>(&self, world: &mut World, f: impl FnOnce(&TextNodeData) -> R) -> R {
        let e = self.0.entity().expect("a TextNode");
        let current = world
            .get::<TextNodeData>(e)
            .map(|d| (d.font, d.font_modified));
        if let Some((font, modified)) = current {
            let id = resolve_font(world, font);
            if world.resource::<FontPool>().get(id).get_modified() != modified {
                self.edit(world, |d| d.dirty = true);
            }
        }
        f(world.get::<TextNodeData>(e).expect("a TextNode"))
    }

    /// `set_text(text)`.
    pub fn set_text(&self, world: &mut World, text: &str) {
        self.edit(world, |d| d.set_text(text));
    }

    /// `get_text()`.
    pub fn get_text(&self, world: &World) -> String {
        self.0
            .entity()
            .and_then(|e| world.get::<TextNodeData>(e))
            .map(|d| d.text.clone())
            .unwrap_or_default()
    }

    /// `get_text_color()`.
    pub fn get_text_color(&self, world: &World) -> [f32; 4] {
        self.0
            .entity()
            .and_then(|e| world.get::<TextNodeData>(e))
            .map(|d| d.text_color)
            .unwrap_or([1.0; 4])
    }

    /// `set_font(font)`.
    pub fn set_font(&self, world: &mut World, font: FontId) {
        self.edit(world, |d| d.set_font(font));
    }

    /// `set_align(align)`.
    pub fn set_align(&self, world: &mut World, align: Alignment) {
        self.edit(world, |d| d.set_align(align));
    }

    /// `set_wordwrap(width)`.
    pub fn set_wordwrap(&self, world: &mut World, wordwrap: f32) {
        self.edit(world, |d| d.set_wordwrap(Some(wordwrap)));
    }

    /// `clear_wordwrap()`.
    pub fn clear_wordwrap(&self, world: &mut World) {
        self.edit(world, |d| d.set_wordwrap(None));
    }

    /// `set_text_color(r, g, b, a)`.
    pub fn set_text_color(&self, world: &mut World, color: [f32; 4]) {
        self.edit(world, |d| d.set_text_color(color));
    }

    /// `get_left()`.
    pub fn get_left(&self, world: &mut World) -> f32 {
        self.read(world, TextNodeData::get_left)
    }

    /// `get_right()`.
    pub fn get_right(&self, world: &mut World) -> f32 {
        self.read(world, TextNodeData::get_right)
    }

    /// `get_top()`.
    pub fn get_top(&self, world: &mut World) -> f32 {
        self.read(world, TextNodeData::get_top)
    }

    /// `get_bottom()`.
    pub fn get_bottom(&self, world: &mut World) -> f32 {
        self.read(world, TextNodeData::get_bottom)
    }

    /// `get_num_rows()`.
    pub fn get_num_rows(&self, world: &mut World) -> usize {
        self.read(world, TextNodeData::get_num_rows)
    }

    /// `calc_width(wchar_t)`: the advance of one character in the node's font, without kerning.
    pub fn calc_width_char(&self, world: &mut World, character: char) -> f32 {
        let (font, props) = self.font_and_props(world);
        world.resource_scope(|_, mut pool: Mut<FontPool>| {
            assembler::calc_width(pool.get_mut(font), &props, character)
        })
    }

    /// `calc_width(line)`: the width of a line of text (the sum of the advances).
    pub fn calc_width(&self, world: &mut World, line: &str) -> f32 {
        let (font, props) = self.font_and_props(world);
        world.resource_scope(|_, mut pool: Mut<FontPool>| {
            let font = pool.get_mut(font);
            let mut width = 0.0f32;
            for c in line.chars() {
                width += assembler::calc_width(font, &props, c);
            }
            width
        })
    }

    fn font_and_props(&self, world: &mut World) -> (FontId, TextProps) {
        let e = self.0.entity().expect("a TextNode");
        let (font, props) = {
            let d = world.get::<TextNodeData>(e).expect("a TextNode");
            (d.font, d.props.clone())
        };
        (resolve_font(world, font), props)
    }

    /// `get_font()`.
    pub fn get_font(&self, world: &mut World) -> FontId {
        let e = self.0.entity().expect("a TextNode");
        let font = world.get::<TextNodeData>(e).and_then(|d| d.font);
        resolve_font(world, font)
    }
}

fn resolve_font(world: &mut World, font: Option<FontId>) -> FontId {
    world.init_resource::<FontPool>();
    match font {
        Some(f) => f,
        None => world.resource_mut::<FontPool>().default_font(),
    }
}

/// Rebuilds a node's assembly and draw entities from its data.
fn rebuild(world: &mut World, owner: NodePath, data: &mut TextNodeData) {
    data.dirty = false;
    let font_id = resolve_font(world, data.font);
    let (assembly, modified) = {
        let mut pool = world.resource_mut::<FontPool>();
        let font = pool.get_mut(font_id);
        let assembly = assembler::assemble(font, &data.text, &data.props);
        (assembly, font.get_modified())
    };
    data.assembly = assembly;
    data.font_modified = modified;
    let pages = if world.contains_resource::<Assets<Image>>() {
        world.resource_scope(|world, mut pool: Mut<FontPool>| {
            let mut images = world.resource_mut::<Assets<Image>>();
            pool.sync_page_images(font_id, &mut images)
        })
    } else {
        Vec::new()
    };
    let batches = build_batches(data, &pages);
    update_draw_set(world, owner, batches);
}

/// The draw batches of a text node: card, frame, then the glyph quads (shadow first).
fn build_batches(data: &TextNodeData, pages: &[Handle<Image>]) -> Vec<DrawBatch> {
    let mut batches = Vec::new();
    let m = data.transform;
    let at = |x: f32, z: f32| -> [f32; 3] { m.transform_point3(Vec3::new(x, 0.0, z)).to_array() };
    let bin_at = |extra: i32| {
        data.bin
            .as_ref()
            .map(|(name, _)| (name.clone(), data.draw_order + extra))
    };
    let [ul, lr] = [data.assembly.ul, data.assembly.lr];
    let _ = (ul, lr);

    if let Some(card) = &data.card {
        let [l, r, b, t] = data.deco_actual(&data.card);
        let color = card.color;
        let v = |x: f32, z: f32, u: f32, w: f32| GuiVertex {
            pos: at(x, z),
            uv: [u, w],
            color,
        };
        batches.push(DrawBatch {
            name: "card".to_string(),
            geometry: DrawGeometry::Triangles {
                vertices: vec![
                    v(l, t, 0.0, 1.0),
                    v(l, b, 0.0, 0.0),
                    v(r, t, 1.0, 1.0),
                    v(r, b, 1.0, 0.0),
                ],
                indices: vec![0, 1, 2, 2, 1, 3],
            },
            texture: None,
            alpha: color[3] != 1.0,
            bin: bin_at(0),
            vertex_colors: true,
        });
    }
    if let Some(frame) = &data.frame {
        let [l, r, b, t] = data.deco_actual(&data.frame);
        batches.push(DrawBatch {
            name: "frame".to_string(),
            geometry: DrawGeometry::Lines {
                strips: vec![vec![at(l, t), at(l, b), at(r, b), at(r, t), at(l, t)]],
                color: frame.color,
                thickness: data.frame_width,
            },
            texture: None,
            alpha: frame.color[3] != 1.0,
            bin: bin_at(1),
            vertex_colors: false,
        });
    }

    // Glyph quads, one batch per texture page: the shadow's quads first, then the text's.
    let mut pages_used: Vec<usize> = data
        .assembly
        .placed
        .iter()
        .filter(|g| !g.glyph.invalid)
        .filter_map(|g| g.glyph.quad.map(|q| q.page))
        .collect();
    pages_used.sort_unstable();
    pages_used.dedup();
    for page in pages_used {
        let mut vertices: Vec<GuiVertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        let mut push_quad = |placed: &assembler::PlacedGlyph, offset: [f32; 2], color: [f32; 4]| {
            let Some(q) = placed.glyph.quad else { return };
            if placed.glyph.invalid || q.page != page {
                return;
            }
            let mut dims = [
                q.dimensions[0] * placed.scale,
                q.dimensions[1] * placed.scale,
                q.dimensions[2] * placed.scale,
                q.dimensions[3] * placed.scale,
            ];
            let slantl = dims[1] * placed.slant;
            let slanth = dims[3] * placed.slant;
            dims[0] += placed.xpos;
            dims[1] += placed.ypos;
            dims[2] += placed.xpos;
            dims[3] += placed.ypos;
            dims[0] += offset[0];
            dims[1] += -offset[1];
            dims[2] += offset[0];
            dims[3] += -offset[1];
            let uv = q.uvs;
            let base = vertices.len() as u32;
            for (x, z, u, v) in [
                (dims[0] + slanth, dims[3], uv[0], uv[3]),
                (dims[0] + slantl, dims[1], uv[0], uv[1]),
                (dims[2] + slanth, dims[3], uv[2], uv[3]),
                (dims[2] + slantl, dims[1], uv[2], uv[1]),
            ] {
                vertices.push(GuiVertex {
                    pos: at(x, z),
                    uv: [u, v],
                    color,
                });
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 1, base + 3]);
        };
        if let Some(offset) = data.shadow {
            for g in &data.assembly.placed {
                push_quad(g, offset, data.shadow_color);
            }
        }
        for g in &data.assembly.placed {
            push_quad(g, [0.0, 0.0], data.text_color);
        }
        batches.push(DrawBatch {
            name: "text".to_string(),
            geometry: DrawGeometry::Triangles { vertices, indices },
            texture: pages.get(page).cloned(),
            alpha: true,
            bin: bin_at(2),
            vertex_colors: true,
        });
    }
    // Invalid glyphs: a box outline each, in the text color (the shadow's first).
    let mut boxes = |offset: [f32; 2], color: [f32; 4]| {
        let strips: Vec<Vec<[f32; 3]>> = data
            .assembly
            .placed
            .iter()
            .filter(|g| g.glyph.invalid)
            .filter_map(|g| g.glyph.quad.map(|q| (g, q)))
            .map(|(placed, q)| {
                let d = q.dimensions.map(|v| v * placed.scale);
                let (slantl, slanth) = (d[1] * placed.slant, d[3] * placed.slant);
                let x = |v: f32| v + placed.xpos + offset[0];
                let z = |v: f32| v + placed.ypos - offset[1];
                // `make_invalid_glyph`: (0.2, 0.1) (0.5, 0.1) (0.5, 0.7) (0.2, 0.7) (0.2, 0.1)
                vec![
                    at(x(d[0] + slantl), z(d[1])),
                    at(x(d[2] + slantl), z(d[1])),
                    at(x(d[2] + slanth), z(d[3])),
                    at(x(d[0] + slanth), z(d[3])),
                    at(x(d[0] + slantl), z(d[1])),
                ]
            })
            .collect();
        if !strips.is_empty() {
            batches.push(DrawBatch {
                name: "invalid_glyphs".to_string(),
                geometry: DrawGeometry::Lines {
                    strips,
                    color,
                    thickness: 1.0,
                },
                texture: None,
                alpha: color[3] != 1.0,
                bin: bin_at(2),
                vertex_colors: false,
            });
        }
    };
    if let Some(offset) = data.shadow {
        boxes(offset, data.shadow_color);
    }
    boxes([0.0, 0.0], data.text_color);
    batches
}

/// Rebuilds the text nodes whose font changed since they were built (a font that
/// got a new `pixels_per_unit`). Registered by [`Gui2dPlugin`](super::gui2d::Gui2dPlugin).
pub fn rebuild_modified_text(world: &mut World) {
    let Some(pool) = world.get_resource::<FontPool>() else {
        return;
    };
    let modified: Vec<u32> = (0..pool.len())
        .map(|i| pool.get(FontId(i)).get_modified())
        .collect();
    let default = pool.default;
    let mut stale = Vec::new();
    let mut query = world.query::<(Entity, &TextNodeData)>();
    for (entity, data) in query.iter(world) {
        let font = match data.font {
            Some(f) => Some(f),
            None => default,
        };
        if let Some(f) = font
            && modified.get(f.0).copied() != Some(data.font_modified)
        {
            stale.push(entity);
        }
    }
    for entity in stale {
        TextNode(NodePath::from_entity(entity)).edit(world, |d| d.dirty = true);
    }
}
