//! No Python original (Panda3D `DynamicTextFont`, `FreetypeFont`, `DynamicTextPage`, `DynamicTextGlyph`)
//!
//! A dynamic font: the metrics FreeType would report for a TrueType face at the
//! font's size, the glyph cache, and the texture pages the glyphs are rendered
//! into.
//!
//! # What is re-created
//!
//! Panda3D sets a face to `pixels_per_unit * scale_factor` pixels per em
//! (`FT_Set_Char_Size(10pt, dpi = ppu * sf * 7.2)`; the pixel size is 80 for the
//! default 40 and 2, 180 for the menu's 90). FreeType's fixed point arithmetic is
//! reproduced where the numbers reach the layout:
//!
//! * the scale is `FT_DivFix(ppem * 64, units_per_EM)` and every metric goes
//!   through `FT_MulFix` / `FT_MulDiv` (26.6 values, 16.16 scales);
//! * the hinted advance of a glyph (`TextGlyph::advance`, what word wrap uses) is
//!   the scaled advance rounded to a whole pixel; the unhinted advance in 26.6
//!   (what HarfBuzz reports through `hb-ft`) is `(MulDiv(adv, scale, 64) + 512) >> 10`;
//! * the line height and space advance come from the hinted metrics;
//! * the bitmap of a glyph has the size of the pixel-aligned control box of the
//!   scaled outline (`FT_Outline_Get_CBox`, floor and ceil to whole pixels), is
//!   rendered at the scaled size, and reduced by `scale_factor` into the texture
//!   (`PNMImage::quick_filter_from`), with `texture_margin` blank texels around it.
//!
//! Not re-created: TrueType bytecode hinting (the outlines are rendered unhinted,
//! so glyph shapes can differ from Panda's by sub-pixel amounts, never the layout),
//! outline and distance-field render modes, glyph garbage collection.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use ttf_parser::{Face, GlyphId, OutlineBuilder};

/// `FT_MulFix(a, b)`: `a * b / 0x10000`, rounded, sign symmetric.
pub fn ft_mul_fix(a: i64, b: i64) -> i64 {
    let negative = (a < 0) != (b < 0);
    let c = (a.abs() * b.abs() + 0x8000) >> 16;
    if negative { -c } else { c }
}

/// `FT_MulDiv(a, b, c)`: `a * b / c`, rounded, sign symmetric.
pub fn ft_mul_div(a: i64, b: i64, c: i64) -> i64 {
    let negative = (a < 0) != (b < 0);
    let d = (a.abs() * b.abs() + c / 2) / c;
    if negative { -d } else { d }
}

/// `FT_DivFix(a, b)`: `a * 0x10000 / b`, rounded, sign symmetric.
pub fn ft_div_fix(a: i64, b: i64) -> i64 {
    let negative = (a < 0) != (b < 0);
    let q = ((a.abs() << 16) + b.abs() / 2) / b.abs();
    if negative { -q } else { q }
}

/// `FT_PIX_ROUND` of a 26.6 value.
fn pix_round(v: i64) -> i64 {
    (v + 32) & !63
}

/// What FreeType's hinting made of one glyph: its advance in whole pixels and
/// the bitmap it rendered as `[left, top, width, rows]` (zeros for none).
#[derive(Debug, Clone, Copy)]
struct Hinted {
    advance: i32,
    bitmap: [i32; 4],
}

/// The hinted advances and bitmaps of the shipped fonts, per character code, by font and pixel
/// size (`data/hinted_glyph_boxes.tsv`, written by `oracle/gen_g02.py`).
///
/// The TrueType bytecode interpreter (and FreeType's autohinter for the font
/// without instructions) is not ported. Hinting moves the vertical extremes of a
/// glyph (and, for the default font, the horizontal ones) by up to a pixel, which
/// changes the size of the bitmap and so the tight bounds of the text; the table
/// carries the result for every character of printable ASCII and the Latin-1
/// supplement at the sizes the interface uses. Anything else (other fonts, other
/// sizes, other characters) gets the box of the unhinted outline.
fn hinted_boxes() -> &'static HashMap<(String, i64), HashMap<u32, Hinted>> {
    static TABLE: OnceLock<HashMap<(String, i64), HashMap<u32, Hinted>>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table: HashMap<(String, i64), HashMap<u32, Hinted>> = HashMap::new();
        for line in include_str!("../data/hinted_glyph_boxes.tsv").lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() != 8 {
                continue;
            }
            let num = |i: usize| f[i].parse::<i64>().unwrap_or(0);
            table.entry((f[0].to_string(), num(1))).or_default().insert(
                num(2) as u32,
                Hinted {
                    advance: num(3) as i32,
                    bitmap: [num(4) as i32, num(5) as i32, num(6) as i32, num(7) as i32],
                },
            );
        }
        table
    })
}

/// `Config.prc` defaults of the text system (`text-*` variables).
pub mod defaults {
    /// `text-point-size`.
    pub const POINT_SIZE: f32 = 10.0;
    /// `text-pixels-per-unit`.
    pub const PIXELS_PER_UNIT: f32 = 40.0;
    /// `text-scale-factor`.
    pub const SCALE_FACTOR: f32 = 2.0;
    /// `text-texture-margin`.
    pub const TEXTURE_MARGIN: i32 = 2;
    /// `text-poly-margin`.
    pub const POLY_MARGIN: f32 = 0.0;
    /// `text-page-size` (a square page).
    pub const PAGE_SIZE: u32 = 256;
    /// `FreetypeFont::_points_per_unit`.
    pub const POINTS_PER_UNIT: f32 = 10.0;
    /// `FreetypeFont::_points_per_inch`.
    pub const POINTS_PER_INCH: f32 = 72.0;
}

/// The quad a glyph is drawn as: corners in text units and texture coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphQuad {
    /// `(left, bottom, right, top)`.
    pub dimensions: [f32; 4],
    /// `(u_left, v_bottom, u_right, v_top)`.
    pub uvs: [f32; 4],
    /// The index of the page that holds the glyph image.
    pub page: usize,
}

/// `TextGlyph`: what the assembler needs of one glyph.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextGlyph {
    /// The glyph index in the face (0 is the notdef glyph).
    pub glyph_index: u16,
    /// The hinted advance in text units (`slot->advance.x / 64 / pixels per unit`).
    pub advance: f32,
    /// The quad, or `None` for a glyph without a bitmap (a space). For the invalid
    /// glyph ([`TextGlyph::invalid`]) only `dimensions` is meaningful: the corners of
    /// the box outline.
    pub quad: Option<GlyphQuad>,
    /// Panda's invalid glyph (`TextFont::get_invalid_glyph`): the outline of a box,
    /// drawn for a character the font does not have.
    pub invalid: bool,
}

impl TextGlyph {
    /// `TextGlyph::is_whitespace`: no geometry.
    pub fn is_whitespace(&self) -> bool {
        self.quad.is_none()
    }
}

/// One texture page of a font (`DynamicTextPage`): a one-channel alpha image
/// and the slots taken so far.
#[derive(Debug, Clone)]
pub struct TextPage {
    pub x_size: u32,
    pub y_size: u32,
    /// One byte per texel, row 0 at the **bottom** (Panda stores images bottom-up);
    /// use [`TextPage::rgba_for_upload`] for an upload.
    pub alpha: Vec<u8>,
    /// Bumped whenever a glyph is written, for the uploader.
    pub version: u32,
    slots: Vec<Slot>,
}

#[derive(Debug, Clone, Copy)]
struct Slot {
    x: i32,
    y: i32,
    x_size: i32,
    y_size: i32,
}

impl Slot {
    fn intersects(&self, x: i32, y: i32, x_size: i32, y_size: i32) -> bool {
        !(x >= self.x + self.x_size
            || x + x_size <= self.x
            || y >= self.y + self.y_size
            || y + y_size <= self.y)
    }
}

impl TextPage {
    fn new(x_size: u32, y_size: u32) -> Self {
        Self {
            x_size,
            y_size,
            alpha: vec![0; (x_size * y_size) as usize],
            version: 0,
            slots: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// `DynamicTextPage::find_hole`: scans rows from the top left for a free rectangle.
    fn find_hole(&self, x_size: i32, y_size: i32) -> Option<(i32, i32)> {
        let (w, h) = (self.x_size as i32, self.y_size as i32);
        let mut y = 0;
        while y + y_size <= h {
            let mut next_y = h;
            let mut x = 0;
            while x + x_size <= w {
                match self
                    .slots
                    .iter()
                    .find(|s| s.intersects(x, y, x_size, y_size))
                {
                    None => return Some((x, y)),
                    Some(overlap) => {
                        next_y = next_y.min(overlap.y + overlap.y_size);
                        x = overlap.x + overlap.x_size;
                    }
                }
            }
            y = next_y;
        }
        None
    }

    /// RGBA bytes of the page, bottom row first, white with the glyph coverage as
    /// alpha (what a `StandardMaterial` samples). The order is Panda's texture
    /// memory order: the uvs of the glyph quads have `v` pointing up, while wgpu
    /// samples `v = 0` at the first row of the data.
    pub fn rgba_for_upload(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity((self.x_size * self.y_size * 4) as usize);
        for &a in &self.alpha[..(self.x_size * self.y_size) as usize] {
            out.extend_from_slice(&[255, 255, 255, a]);
        }
        out
    }
}

/// A TrueType face kept alive for the program's lifetime.
struct StaticFace {
    face: Face<'static>,
}

/// A font as pooltool uses it: `loader.loadFont(path)` returns one of these.
pub struct DynamicTextFont {
    name: String,
    /// The file stem the font was loaded as (the key of the hinted-box table).
    key: String,
    face: Option<Arc<StaticFace>>,
    hinted: HashMap<u16, Hinted>,
    // -- configuration (`FreetypeFont`, `DynamicTextFont`) --
    point_size: f32,
    requested_pixels_per_unit: f32,
    requested_scale_factor: f32,
    texture_margin: i32,
    poly_margin: f32,
    page_size: (u32, u32),
    native_antialias: bool,
    // -- derived by `reset_scale` --
    font_pixels_per_unit: f32,
    tex_pixels_per_unit: f32,
    scale_factor: f32,
    x_scale: i64,
    ppem: i64,
    /// `FreetypeFont::_line_height` and `_space_advance`, as `reset_scale` last found them.
    ft_line_height: f32,
    ft_space_advance: f32,
    /// `TextFont::_line_height` and `_space_advance`: copied from the FreeType values when the
    /// font is created and **not** updated when the size changes (a quirk of Panda: the menu's
    /// `setPixelsPerUnit(90)` leaves the line height and the space of the 40-unit font).
    line_height: f32,
    space_advance: f32,
    // -- state --
    cache: HashMap<u16, TextGlyph>,
    pages: Vec<TextPage>,
    preferred_page: usize,
    modified: u32,
}

impl std::fmt::Debug for DynamicTextFont {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DynamicTextFont")
            .field("name", &self.name)
            .field("pixels_per_unit", &self.tex_pixels_per_unit)
            .field("pages", &self.pages.len())
            .finish()
    }
}

impl DynamicTextFont {
    /// `DynamicTextFont(font_data, data_length, face_index)`: reads a font from
    /// memory. The data is kept for the rest of the program (fonts live as long as
    /// Panda's font pool does).
    pub fn from_bytes(name: &str, data: Vec<u8>) -> Option<Self> {
        let data: &'static [u8] = Box::leak(data.into_boxed_slice());
        Self::from_static(name, data)
    }

    /// Like [`DynamicTextFont::from_bytes`] for data that is already `'static`.
    pub fn from_static(name: &str, data: &'static [u8]) -> Option<Self> {
        let face = Face::parse(data, 0).ok()?;
        let mut font = Self {
            name: name.to_string(),
            key: name.to_string(),
            hinted: HashMap::new(),
            face: Some(Arc::new(StaticFace { face })),
            point_size: defaults::POINT_SIZE,
            requested_pixels_per_unit: defaults::PIXELS_PER_UNIT,
            requested_scale_factor: defaults::SCALE_FACTOR,
            texture_margin: defaults::TEXTURE_MARGIN,
            poly_margin: defaults::POLY_MARGIN,
            page_size: (defaults::PAGE_SIZE, defaults::PAGE_SIZE),
            native_antialias: true,
            font_pixels_per_unit: 0.0,
            tex_pixels_per_unit: 0.0,
            scale_factor: 0.0,
            x_scale: 0,
            ppem: 0,
            ft_line_height: 1.0,
            ft_space_advance: 0.0,
            line_height: 1.0,
            space_advance: 0.0,
            cache: HashMap::new(),
            pages: Vec::new(),
            preferred_page: 0,
            modified: 1,
        };
        font.reset_scale();
        font.line_height = font.ft_line_height;
        font.space_advance = font.ft_space_advance;
        Some(font)
    }

    /// `DynamicTextFont(filename)`.
    pub fn load(path: &std::path::Path) -> Option<Self> {
        let data = std::fs::read(path).ok()?;
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        Self::from_bytes(&name, data)
    }

    fn face(&self) -> &Face<'static> {
        &self.face.as_ref().expect("a valid font").face
    }

    /// `is_valid()`.
    pub fn is_valid(&self) -> bool {
        self.face.is_some()
    }

    // -- configuration ---------------------------------------------------

    /// `get_name()`.
    pub fn get_name(&self) -> &str {
        &self.name
    }

    /// `set_name(name)`.
    pub fn set_name(&mut self, name: &str) {
        self.name = name.to_string();
    }

    /// `get_pixels_per_unit()`: the size of the texture pixels (the requested one).
    pub fn get_pixels_per_unit(&self) -> f32 {
        self.tex_pixels_per_unit
    }

    /// `set_pixels_per_unit(ppu)`: changes the size of the font. Panda asserts that the
    /// font has no pages yet ("you didn't call clear() first") and refuses otherwise;
    /// `false` here. The glyph cache is not cleared, and neither are the line height and
    /// the space advance recomputed (see [`DynamicTextFont::get_line_height`]).
    pub fn set_pixels_per_unit(&mut self, pixels_per_unit: f32) -> bool {
        if !self.pages.is_empty() {
            return false;
        }
        self.modified += 1;
        self.requested_pixels_per_unit = pixels_per_unit;
        self.reset_scale();
        true
    }

    /// `get_scale_factor()`.
    pub fn get_scale_factor(&self) -> f32 {
        self.scale_factor
    }

    /// `set_scale_factor(sf)`.
    pub fn set_scale_factor(&mut self, scale_factor: f32) {
        self.requested_scale_factor = scale_factor;
        self.reset_scale();
        self.modified += 1;
    }

    /// `get_point_size()`.
    pub fn get_point_size(&self) -> f32 {
        self.point_size
    }

    /// `get_texture_margin()`.
    pub fn get_texture_margin(&self) -> i32 {
        self.texture_margin
    }

    /// `set_texture_margin(margin)`.
    pub fn set_texture_margin(&mut self, margin: i32) {
        self.texture_margin = margin;
        self.clear();
        self.modified += 1;
    }

    /// `get_poly_margin()`.
    pub fn get_poly_margin(&self) -> f32 {
        self.poly_margin
    }

    /// `set_poly_margin(margin)`.
    pub fn set_poly_margin(&mut self, margin: f32) {
        self.poly_margin = margin;
        self.clear();
        self.modified += 1;
    }

    /// `get_page_size()`.
    pub fn get_page_size(&self) -> (u32, u32) {
        self.page_size
    }

    /// `set_page_size(x, y)`.
    pub fn set_page_size(&mut self, x: u32, y: u32) {
        self.page_size = (x, y);
        self.clear();
        self.modified += 1;
    }

    /// `get_native_antialias()`.
    pub fn get_native_antialias(&self) -> bool {
        self.native_antialias
    }

    /// `get_line_height()`.
    pub fn get_line_height(&self) -> f32 {
        self.line_height
    }

    /// `set_line_height(h)` (`Loader.loadFont(lineHeight=...)`).
    pub fn set_line_height(&mut self, line_height: f32) {
        self.line_height = line_height;
        self.modified += 1;
    }

    /// `get_space_advance()`.
    pub fn get_space_advance(&self) -> f32 {
        self.space_advance
    }

    /// `set_space_advance(a)` (`Loader.loadFont(spaceAdvance=...)`).
    pub fn set_space_advance(&mut self, space_advance: f32) {
        self.space_advance = space_advance;
        self.modified += 1;
    }

    /// `get_modified()`: bumped whenever something that changes the look of text
    /// changes; text nodes compare it to know when to rebuild.
    pub fn get_modified(&self) -> u32 {
        self.modified
    }

    /// `font_pixels_per_unit`: `pixels_per_unit * scale_factor`.
    pub fn font_pixels_per_unit(&self) -> f32 {
        self.font_pixels_per_unit
    }

    /// The pixel size of the face (`x_ppem`).
    pub fn ppem(&self) -> i64 {
        self.ppem
    }

    /// The 16.16 scale FreeType derived from the size (`size->metrics.x_scale`).
    pub fn x_scale(&self) -> i64 {
        self.x_scale
    }

    /// `FreetypeFont::reset_scale`.
    fn reset_scale(&mut self) {
        let tex_ppu = self.requested_pixels_per_unit;
        let scale_factor = self.requested_scale_factor;
        let font_ppu = tex_ppu * scale_factor;
        self.tex_pixels_per_unit = tex_ppu;
        self.scale_factor = scale_factor;
        self.font_pixels_per_unit = font_ppu;

        let face_arc = self.face.clone().expect("a valid font");
        let face = &face_arc.face;
        let upem = i64::from(face.units_per_em());
        // units_per_inch = 72 / 10 in float; the dpi is truncated.
        let units_per_inch = defaults::POINTS_PER_INCH / defaults::POINTS_PER_UNIT;
        let dpi = (font_ppu * units_per_inch) as i64;
        let char_size = (self.point_size * 64.0) as i64;
        // FT_Request_Metrics, nominal request: scaled_w = FT_MulDiv(width, dpi, 72).
        let scaled = ft_mul_div(char_size, dpi, 72);
        let x_scale = ft_div_fix(scaled, upem);
        // The hinted metrics of FT_Size (`ft_recompute_scaled_metrics`).
        let ascender = face.ascender() as i64;
        let descender = face.descender() as i64;
        let height_units = ascender - descender + face.line_gap() as i64;
        let height = pix_round(ft_mul_fix(height_units, x_scale));
        let space_advance = face
            .glyph_index(' ')
            .and_then(|g| face.glyph_hor_advance(g))
            .map(|a| pix_round(ft_mul_fix(i64::from(a), x_scale)));

        self.x_scale = x_scale;
        self.ppem = (scaled + 32) >> 6;
        self.hinted = HashMap::new();
        if let Some(entries) = hinted_boxes().get(&(self.key.clone(), (font_ppu.round()) as i64)) {
            for (&code, b) in entries {
                if let Some(gid) = char::from_u32(code).and_then(|c| face.glyph_index(c)) {
                    self.hinted.insert(gid.0, *b);
                }
            }
        }
        self.ft_line_height = height as f32 / (font_ppu * 64.0_f32);
        self.ft_space_advance = match space_advance {
            Some(adv) => adv as f32 / (font_ppu * 64.0_f32),
            None => 0.25_f32 * self.ft_line_height,
        };
    }

    /// `clear()`: drops the glyph cache and the pages.
    pub fn clear(&mut self) {
        self.cache.clear();
        self.pages.clear();
        self.preferred_page = 0;
    }

    // -- pages ------------------------------------------------------------

    /// `get_num_pages()`: zero until the first glyph with a bitmap is rendered.
    pub fn get_num_pages(&self) -> usize {
        self.pages.len()
    }

    /// `get_page(n)`.
    pub fn get_page(&self, n: usize) -> Option<&TextPage> {
        self.pages.get(n)
    }

    // -- glyph metrics ---------------------------------------------------

    /// The glyph index of a character (`FT_Get_Char_Index`; 0 when missing).
    pub fn glyph_index(&self, character: char) -> u16 {
        self.face().glyph_index(character).map(|g| g.0).unwrap_or(0)
    }

    /// The advance HarfBuzz reports through `hb-ft` (`FT_LOAD_NO_HINTING`), in
    /// 26.6 pixels.
    pub fn hb_advance(&self, glyph_index: u16) -> i32 {
        let units = self
            .face()
            .glyph_hor_advance(GlyphId(glyph_index))
            .map(i64::from)
            .unwrap_or(0);
        let v = ft_mul_div(units, self.x_scale, 64);
        ((v + 512) >> 10) as i32
    }

    /// The hinted advance of a glyph in whole pixels, as 26.6
    /// (`slot->advance.x` after `FT_Load_Glyph` with hinting on).
    pub fn hinted_advance_26_6(&self, glyph_index: u16) -> i64 {
        if let Some(h) = self.hinted.get(&glyph_index) {
            return i64::from(h.advance) * 64;
        }
        let units = self
            .face()
            .glyph_hor_advance(GlyphId(glyph_index))
            .map(i64::from)
            .unwrap_or(0);
        pix_round(ft_mul_fix(units, self.x_scale))
    }

    /// The horizontal kerning of the `kern` table between two glyphs, in font
    /// units: the sum of the horizontal subtables (what HarfBuzz applies when the
    /// font has no GPOS `kern` feature). Zero for fonts without a `kern` table.
    pub fn kern_units(&self, left: u16, right: u16) -> i32 {
        let Some(kern) = self.face().tables().kern else {
            return 0;
        };
        let mut sum = 0i32;
        for subtable in kern.subtables {
            if !subtable.horizontal || subtable.has_state_machine || subtable.has_cross_stream {
                continue;
            }
            if let Some(k) = subtable.glyphs_kerning(GlyphId(left), GlyphId(right)) {
                sum += i32::from(k);
            }
        }
        sum
    }

    /// `hb_font_t::em_scale_x(v)`: font units to the 26.6 grid, `(v * x_mult) >> 16`
    /// with `x_mult = (x_scale << 16) / upem` (floor, not rounded).
    pub fn em_scale_x(&self, units: i32) -> i32 {
        let upem = i64::from(self.face().units_per_em());
        // hb scale = x_scale (16.16) * upem >> 16 = ppem * 64
        let scale = (self.x_scale * upem + 0x8000) >> 16;
        let x_mult = (scale << 16) / upem;
        ((i64::from(units) * x_mult) >> 16) as i32
    }

    /// `TextFont::get_glyph`: the glyph of a character, rendering it into a page
    /// on first use.
    pub fn get_glyph(&mut self, character: char) -> TextGlyph {
        let index = self.glyph_index(character);
        self.get_glyph_by_index(index)
    }

    /// `DynamicTextFont::get_glyph_by_index`.
    pub fn get_glyph_by_index(&mut self, glyph_index: u16) -> TextGlyph {
        if glyph_index == 0 {
            // `make_glyph` loads the glyph without rendering it, so the bitmap of glyph 0
            // is always empty and the glyph is replaced by Panda's invalid glyph.
            return self.invalid_glyph();
        }
        if let Some(g) = self.cache.get(&glyph_index) {
            return *g;
        }
        let glyph = self.make_glyph(glyph_index);
        self.cache.insert(glyph_index, glyph);
        glyph
    }

    /// `TextFont::make_invalid_glyph`: a box outline of `0.5 x 0.6` line heights that
    /// advances `0.7` line heights.
    pub fn invalid_glyph(&self) -> TextGlyph {
        let lh = self.line_height;
        TextGlyph {
            glyph_index: 0,
            advance: lh * 0.7_f32,
            quad: Some(GlyphQuad {
                dimensions: [
                    (f64::from(lh) * 0.2) as f32,
                    lh * 0.1_f32,
                    lh * 0.5_f32,
                    lh * 0.7_f32,
                ],
                uvs: [0.0; 4],
                page: usize::MAX,
            }),
            invalid: true,
        }
    }

    /// `calc_width` of one character, without kerning: the hinted advance (the
    /// space is a special case, as in `TextAssembler::calc_width`).
    pub fn char_advance(&mut self, character: char) -> f32 {
        if character == ' ' {
            return self.space_advance;
        }
        self.get_glyph(character).advance
    }

    /// The glyph as a pixel-aligned control box: `(left, top, width, height)` of
    /// the bitmap FreeType would render, in pixels (top is the y of the upper
    /// edge above the baseline).
    pub fn bitmap_box(&self, glyph_index: u16) -> Option<(i32, i32, i32, i32)> {
        let outline = self.scaled_outline(glyph_index)?;
        let (x_min, y_min, x_max, y_max) = outline.cbox()?;
        let left = x_min.div_euclid(64);
        let right = (x_max + 63).div_euclid(64);
        let bottom = y_min.div_euclid(64);
        let top = (y_max + 63).div_euclid(64);
        Some((
            left as i32,
            top as i32,
            (right - left) as i32,
            (top - bottom) as i32,
        ))
    }

    fn scaled_outline(&self, glyph_index: u16) -> Option<ScaledOutline> {
        let mut builder = PathBuilder::new(self.x_scale);
        self.face()
            .outline_glyph(GlyphId(glyph_index), &mut builder)?;
        Some(builder.finish())
    }

    /// `DynamicTextFont::make_glyph` for the texture render mode.
    fn make_glyph(&mut self, glyph_index: u16) -> TextGlyph {
        // `slot->advance.x / 64.0` is a double, narrowed to float, then divided.
        let advance_26_6 = self.hinted_advance_26_6(glyph_index);
        let advance = ((advance_26_6 as f64) / 64.0) as f32 / self.font_pixels_per_unit;

        let empty = TextGlyph {
            glyph_index,
            advance,
            quad: None,
            invalid: false,
        };
        let Some(outline) = self.scaled_outline(glyph_index) else {
            return empty;
        };
        let Some((x_min, y_min, x_max, y_max)) = outline.cbox() else {
            return empty;
        };
        let (bitmap_left, bitmap_top, width, rows) = match self.hinted.get(&glyph_index) {
            Some(h) => (h.bitmap[0], h.bitmap[1], h.bitmap[2], h.bitmap[3]),
            None => {
                let left = x_min.div_euclid(64) as i32;
                let top = (y_max + 63).div_euclid(64) as i32;
                let width = ((x_max + 63).div_euclid(64) - x_min.div_euclid(64)) as i32;
                let rows = (i64::from(top) - y_min.div_euclid(64)) as i32;
                (left, top, width, rows)
            }
        };
        if width <= 0 || rows <= 0 {
            return empty;
        }

        // The bitmap at the font size, reduced to the texture size.
        let sf = self.scale_factor;
        let mut tex_x_size = width as f32 / sf;
        let mut tex_y_size = rows as f32 / sf;
        let int_x_size = tex_x_size.ceil() as i32;
        let int_y_size = tex_y_size.ceil() as i32;
        let bmp_x_size = (int_x_size as f32 * sf + 0.5) as i32;
        let bmp_y_size = (int_y_size as f32 * sf + 0.5) as i32;

        let coverage = outline.rasterize(bitmap_left, bitmap_top, width, rows);
        let reduced = reduce(
            &coverage, width, rows, bmp_x_size, bmp_y_size, int_x_size, int_y_size,
        );

        let margin = self.texture_margin;
        let Some((page_index, x, y)) =
            self.slot_glyph(int_x_size + margin * 2, int_y_size + margin * 2)
        else {
            return empty;
        };
        // Copy the image into the page, below the margin; page rows run bottom-up.
        let page = &mut self.pages[page_index];
        for row in 0..int_y_size {
            let py = y + margin + row;
            let page_row = (page.y_size as i32 - 1 - py) as usize;
            let dst = page_row * page.x_size as usize + (x + margin) as usize;
            let src = (row * int_x_size) as usize;
            page.alpha[dst..dst + int_x_size as usize]
                .copy_from_slice(&reduced[src..src + int_x_size as usize]);
        }
        page.version += 1;
        page.slots.push(Slot {
            x,
            y,
            x_size: int_x_size + margin * 2,
            y_size: int_y_size + margin * 2,
        });

        tex_x_size += (margin * 2) as f32;
        tex_y_size += (margin * 2) as f32;

        let tex_poly_margin = self.poly_margin / self.tex_pixels_per_unit;
        let origin_y = bitmap_top as f32 / self.font_pixels_per_unit;
        let origin_x = bitmap_left as f32 / self.font_pixels_per_unit;
        let dimensions = [
            origin_x - tex_poly_margin,
            origin_y - tex_y_size / self.tex_pixels_per_unit - tex_poly_margin,
            origin_x + tex_x_size / self.tex_pixels_per_unit + tex_poly_margin,
            origin_y + tex_poly_margin,
        ];
        let (pw, ph) = (page.x_size as f32, page.y_size as f32);
        let uvs = [
            ((x as f32 - self.poly_margin) + 0.5) / pw,
            1.0 - ((y as f32 + self.poly_margin + tex_y_size) + 0.5) / ph,
            ((x as f32 + self.poly_margin + tex_x_size) + 0.5) / pw,
            1.0 - ((y as f32 - self.poly_margin) + 0.5) / ph,
        ];
        TextGlyph {
            glyph_index,
            advance,
            quad: Some(GlyphQuad {
                dimensions,
                uvs,
                page: page_index,
            }),
            invalid: false,
        }
    }

    /// `DynamicTextFont::slot_glyph`: finds room for a slot of this size (margins
    /// included), adding a page when every page is full.
    fn slot_glyph(&mut self, x_size: i32, y_size: i32) -> Option<(usize, i32, i32)> {
        if !self.pages.is_empty() {
            self.preferred_page %= self.pages.len();
            let mut pi = self.preferred_page;
            loop {
                if let Some((x, y)) = self.pages[pi].find_hole(x_size, y_size) {
                    self.preferred_page = pi;
                    return Some((pi, x, y));
                }
                if self.pages[pi].is_empty() {
                    return None;
                }
                pi = (pi + 1) % self.pages.len();
                if pi == self.preferred_page {
                    break;
                }
            }
        }
        self.preferred_page = self.pages.len();
        let page = TextPage::new(self.page_size.0, self.page_size.1);
        self.pages.push(page);
        self.pages[self.preferred_page]
            .find_hole(x_size, y_size)
            .map(|(x, y)| (self.preferred_page, x, y))
    }
}

/// Box-filters a coverage bitmap of `src_w x src_h` (padded with zeros to
/// `bmp_w x bmp_h`) down to `dst_w x dst_h`: the average of the source texels
/// each destination texel covers (`PNMImage::quick_filter_from`).
fn reduce(
    src: &[u8],
    src_w: i32,
    src_h: i32,
    bmp_w: i32,
    bmp_h: i32,
    dst_w: i32,
    dst_h: i32,
) -> Vec<u8> {
    let mut out = vec![0u8; (dst_w * dst_h) as usize];
    let sx = bmp_w as f32 / dst_w as f32;
    let sy = bmp_h as f32 / dst_h as f32;
    for y in 0..dst_h {
        let y0 = y as f32 * sy;
        let y1 = y0 + sy;
        for x in 0..dst_w {
            let x0 = x as f32 * sx;
            let x1 = x0 + sx;
            let mut sum = 0.0f32;
            let mut weight = 0.0f32;
            let mut yy = y0.floor() as i32;
            while (yy as f32) < y1 {
                let wy = (y1.min(yy as f32 + 1.0) - y0.max(yy as f32)).max(0.0);
                let mut xx = x0.floor() as i32;
                while (xx as f32) < x1 {
                    let wx = (x1.min(xx as f32 + 1.0) - x0.max(xx as f32)).max(0.0);
                    let v = if xx < src_w && yy < src_h {
                        f32::from(src[(yy * src_w + xx) as usize])
                    } else {
                        0.0
                    };
                    sum += v * wx * wy;
                    weight += wx * wy;
                    xx += 1;
                }
                yy += 1;
            }
            out[(y * dst_w + x) as usize] = if weight > 0.0 {
                (sum / weight + 0.5) as u8
            } else {
                0
            };
        }
    }
    out
}

// ---------------------------------------------------------------------------
// outlines
// ---------------------------------------------------------------------------

/// One path command of a scaled outline, in 26.6 pixels (y up).
#[derive(Debug, Clone, Copy)]
enum Seg {
    Move(i64, i64),
    Line(i64, i64),
    Quad(i64, i64, i64, i64),
    Cubic(i64, i64, i64, i64, i64, i64),
    Close,
}

struct PathBuilder {
    scale: i64,
    segs: Vec<Seg>,
}

impl PathBuilder {
    fn new(scale: i64) -> Self {
        Self {
            scale,
            segs: Vec::new(),
        }
    }

    fn p(&self, v: f32) -> i64 {
        ft_mul_fix(v.round() as i64, self.scale)
    }

    fn finish(self) -> ScaledOutline {
        ScaledOutline { segs: self.segs }
    }
}

impl OutlineBuilder for PathBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.segs.push(Seg::Move(self.p(x), self.p(y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.segs.push(Seg::Line(self.p(x), self.p(y)));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.segs
            .push(Seg::Quad(self.p(x1), self.p(y1), self.p(x), self.p(y)));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.segs.push(Seg::Cubic(
            self.p(x1),
            self.p(y1),
            self.p(x2),
            self.p(y2),
            self.p(x),
            self.p(y),
        ));
    }
    fn close(&mut self) {
        self.segs.push(Seg::Close);
    }
}

/// A glyph outline scaled to the font size, with 26.6 coordinates.
struct ScaledOutline {
    segs: Vec<Seg>,
}

impl ScaledOutline {
    /// `FT_Outline_Get_CBox`: the box of all points, on and off the curve.
    fn cbox(&self) -> Option<(i64, i64, i64, i64)> {
        let mut b: Option<(i64, i64, i64, i64)> = None;
        let mut add = |x: i64, y: i64| {
            b = Some(match b {
                None => (x, y, x, y),
                Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
            });
        };
        for s in &self.segs {
            match *s {
                Seg::Move(x, y) | Seg::Line(x, y) => add(x, y),
                Seg::Quad(x1, y1, x, y) => {
                    add(x1, y1);
                    add(x, y);
                }
                Seg::Cubic(x1, y1, x2, y2, x, y) => {
                    add(x1, y1);
                    add(x2, y2);
                    add(x, y);
                }
                Seg::Close => {}
            }
        }
        b
    }

    /// Anti-aliased coverage (0..255) of the outline on a pixel grid whose
    /// upper left corner is `(left, top)` (pixel coordinates, y up), `width` by
    /// `rows`, rows top down. Exact area coverage with the non-zero rule for
    /// the usual non-overlapping contours.
    fn rasterize(&self, left: i32, top: i32, width: i32, rows: i32) -> Vec<u8> {
        let mut acc = Accumulator::new(width as usize, rows as usize);
        let to_px = |x: i64, y: i64| -> (f32, f32) {
            (x as f32 / 64.0 - left as f32, top as f32 - y as f32 / 64.0)
        };
        let (mut start, mut cur) = ((0.0f32, 0.0f32), (0.0f32, 0.0f32));
        for s in &self.segs {
            match *s {
                Seg::Move(x, y) => {
                    acc.line(cur, start);
                    start = to_px(x, y);
                    cur = start;
                }
                Seg::Line(x, y) => {
                    let p = to_px(x, y);
                    acc.line(cur, p);
                    cur = p;
                }
                Seg::Quad(x1, y1, x, y) => {
                    let c = to_px(x1, y1);
                    let p = to_px(x, y);
                    flatten_quad(&mut acc, cur, c, p);
                    cur = p;
                }
                Seg::Cubic(x1, y1, x2, y2, x, y) => {
                    let c1 = to_px(x1, y1);
                    let c2 = to_px(x2, y2);
                    let p = to_px(x, y);
                    flatten_cubic(&mut acc, cur, c1, c2, p);
                    cur = p;
                }
                Seg::Close => {
                    acc.line(cur, start);
                    cur = start;
                }
            }
        }
        acc.line(cur, start);
        acc.finish()
    }
}

fn flatten_quad(acc: &mut Accumulator, p0: (f32, f32), c: (f32, f32), p1: (f32, f32)) {
    let dd = ((p0.0 - 2.0 * c.0 + p1.0).powi(2) + (p0.1 - 2.0 * c.1 + p1.1).powi(2)).sqrt();
    let n = ((dd * 0.25).sqrt().ceil() as usize).clamp(1, 32);
    let mut prev = p0;
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let u = 1.0 - t;
        let p = (
            u * u * p0.0 + 2.0 * u * t * c.0 + t * t * p1.0,
            u * u * p0.1 + 2.0 * u * t * c.1 + t * t * p1.1,
        );
        acc.line(prev, p);
        prev = p;
    }
}

fn flatten_cubic(
    acc: &mut Accumulator,
    p0: (f32, f32),
    c1: (f32, f32),
    c2: (f32, f32),
    p1: (f32, f32),
) {
    let d1 = ((p0.0 - 2.0 * c1.0 + c2.0).powi(2) + (p0.1 - 2.0 * c1.1 + c2.1).powi(2)).sqrt();
    let d2 = ((c1.0 - 2.0 * c2.0 + p1.0).powi(2) + (c1.1 - 2.0 * c2.1 + p1.1).powi(2)).sqrt();
    let n = (((d1.max(d2)) * 0.75).sqrt().ceil() as usize).clamp(1, 48);
    let mut prev = p0;
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let u = 1.0 - t;
        let p = (
            u * u * u * p0.0 + 3.0 * u * u * t * c1.0 + 3.0 * u * t * t * c2.0 + t * t * t * p1.0,
            u * u * u * p0.1 + 3.0 * u * u * t * c1.1 + 3.0 * u * t * t * c2.1 + t * t * t * p1.1,
        );
        acc.line(prev, p);
        prev = p;
    }
}

/// Signed-area accumulation buffer (the algorithm of `font-rs`).
struct Accumulator {
    w: usize,
    h: usize,
    a: Vec<f32>,
}

impl Accumulator {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            a: vec![0.0; w * h + 4],
        }
    }

    fn line(&mut self, p0: (f32, f32), p1: (f32, f32)) {
        if p0.1 == p1.1 {
            return;
        }
        let (dir, p0, p1) = if p0.1 < p1.1 {
            (1.0f32, p0, p1)
        } else {
            (-1.0f32, p1, p0)
        };
        let dxdy = (p1.0 - p0.0) / (p1.1 - p0.1);
        let mut x = p0.0;
        let y0 = p0.1.max(0.0);
        if p0.1 < 0.0 {
            x -= p0.1 * dxdy;
        }
        let y_end = p1.1.min(self.h as f32);
        let mut y = y0 as usize;
        while (y as f32) < y_end {
            let linestart = y * self.w;
            let dy = ((y + 1) as f32).min(p1.1) - (y as f32).max(p0.1);
            let xnext = x + dxdy * dy;
            let d = dy * dir;
            let (x0, x1) = if x < xnext { (x, xnext) } else { (xnext, x) };
            let x0floor = x0.floor();
            let x0i = x0floor as i32;
            let x1ceil = x1.ceil();
            let x1i = x1ceil as i32;
            let wf = self.w as i32;
            if x1i <= x0i + 1 {
                let xmf = 0.5 * (x + xnext) - x0floor;
                self.add(linestart, x0i, wf, d - d * xmf);
                self.add(linestart, x0i + 1, wf, d * xmf);
            } else {
                let s = 1.0 / (x1 - x0);
                let x0f = x0 - x0floor;
                let a0 = 0.5 * s * (1.0 - x0f) * (1.0 - x0f);
                let x1f = x1 - x1ceil + 1.0;
                let am = 0.5 * s * x1f * x1f;
                self.add(linestart, x0i, wf, d * a0);
                if x1i == x0i + 2 {
                    self.add(linestart, x0i + 1, wf, d * (1.0 - a0 - am));
                } else {
                    let a1 = s * (1.5 - x0f);
                    self.add(linestart, x0i + 1, wf, d * (a1 - a0));
                    for xi in x0i + 2..x1i - 1 {
                        self.add(linestart, xi, wf, d * s);
                    }
                    let a2 = a1 + (x1i - x0i - 3) as f32 * s;
                    self.add(linestart, x1i - 1, wf, d * (1.0 - a2 - am));
                }
                self.add(linestart, x1i, wf, d * am);
            }
            x = xnext;
            y += 1;
        }
    }

    fn add(&mut self, linestart: usize, xi: i32, w: i32, v: f32) {
        // Contributions left of the bitmap fold into column 0, right of it are dropped.
        let xi = xi.max(0);
        if xi < w {
            self.a[linestart + xi as usize] += v;
        }
    }

    fn finish(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.w * self.h);
        let mut acc = 0.0f32;
        for (i, v) in self.a.iter().take(self.w * self.h).enumerate() {
            if i % self.w == 0 {
                acc = 0.0;
            }
            acc += v;
            out.push((acc.abs().min(1.0) * 255.0 + 0.5) as u8);
        }
        out
    }
}

impl DynamicTextFont {
    /// The control box of the scaled, unhinted outline in 26.6 pixels
    /// `(x_min, y_min, x_max, y_max)`; for the tests that study hinting.
    pub fn outline_cbox_26_6(&self, glyph_index: u16) -> Option<(i64, i64, i64, i64)> {
        self.scaled_outline(glyph_index)?.cbox()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freetype_fixed_point_rounds_like_freetype() {
        assert_eq!(ft_mul_fix(1233, 163_840), 3083); // 3082.5 rounds up
        assert_eq!(ft_mul_fix(-1233, 163_840), -3083);
        assert_eq!(ft_mul_div(1233, 163_840, 64), 3_156_480);
        assert_eq!(ft_div_fix(5120, 2048), 163_840);
        assert_eq!(pix_round(3083), 3072);
        assert_eq!(pix_round(3104), 3136);
    }
}
