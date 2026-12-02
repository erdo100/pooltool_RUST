//! No Python original (Panda3D `TextAssembler`, `TextProperties`, and the HarfBuzz shaping step of Panda's text)
//!
//! Turns a string, a font and the text properties into glyph placements and the
//! extents of the text block. This is `TextAssembler::set_wtext` (word wrap),
//! `assemble_paragraph` / `assemble_row` (rows, alignment, extents) and
//! `shape_buffer` (the glyph run HarfBuzz returns), in `f32` and in the same
//! operation order, because the extents of the text decide every menu layout
//! (`alignTo` reads them).
//!
//! # Shaping
//!
//! Panda 1.11 shapes the text of a [`DynamicTextFont`] with HarfBuzz (`text-use-harfbuzz`
//! is on in the official builds). For the fonts pooltool ships, shaping reduces to:
//! the nominal glyph of every character, its unhinted advance from `hb-ft`
//! ([`DynamicTextFont::hb_advance`]) and the `kern` table when the font has one
//! (`LABTSECS` and `LABTSECW`; `HackNerdFontMono-Regular` and the default font have
//! no kerning). HarfBuzz splits a kern value `k` between the two glyphs: the first
//! advance grows by `k >> 1`, the second by `k - (k >> 1)` and the second glyph is
//! offset by that amount. GSUB features and complex scripts are not applied.
//!
//! Not ported: embedded property and graphic keys, `small_caps`, `underscore`,
//! right-to-left runs, cheesy accents and ligatures for characters the font lacks,
//! the old (non-HarfBuzz) kerning path.

use super::font::{DynamicTextFont, TextGlyph};

/// `TextProperties::Alignment` (the values are Panda's: `TextNode.ALeft` is 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Alignment {
    #[default]
    Left = 0,
    Right = 1,
    Center = 2,
    BoxedLeft = 3,
    BoxedRight = 4,
    BoxedCenter = 5,
}

/// The text properties the assembler reads.
#[derive(Debug, Clone, PartialEq)]
pub struct TextProps {
    pub align: Alignment,
    /// `get_wordwrap()`: the width a row is wrapped at; `None` for no wrapping.
    pub wordwrap: Option<f32>,
    pub preserve_trailing_whitespace: bool,
    pub slant: f32,
    pub glyph_scale: f32,
    pub glyph_shift: f32,
    pub text_scale: f32,
    pub tab_width: f32,
    /// `set_max_rows`: 0 for no limit.
    pub max_rows: usize,
}

impl Default for TextProps {
    fn default() -> Self {
        Self {
            align: Alignment::Left,
            wordwrap: None,
            preserve_trailing_whitespace: false,
            slant: 0.0,
            glyph_scale: 1.0,
            glyph_shift: 0.0,
            text_scale: 1.0,
            tab_width: 5.0,
            max_rows: 0,
        }
    }
}

/// One glyph placed in the text block (`GlyphPlacement`), in text units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedGlyph {
    pub glyph: TextGlyph,
    pub xpos: f32,
    pub ypos: f32,
    pub scale: f32,
    pub slant: f32,
}

/// The result of assembling a text.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Assembly {
    pub placed: Vec<PlacedGlyph>,
    /// Upper left corner of the text block: `(left, top)` (`get_ul`).
    pub ul: [f32; 2],
    /// Lower right corner: `(right, bottom)` (`get_lr`).
    pub lr: [f32; 2],
    pub num_rows: usize,
    /// The text with the line breaks word wrap inserted (`get_wordwrapped_wtext`).
    pub wordwrapped: String,
    /// `set_max_rows` cut the text.
    pub has_overflow: bool,
}

const SOFT_HYPHEN_KEY: char = '\u{3}';
const SOFT_BREAK_KEY: char = '\u{4}';
const HYPHEN_RATIO: f32 = 0.7;
const MAX_NEVER_BREAK: usize = 3;
const NEVER_BREAK_BEFORE: &str = ",.-:?!;";

/// `isspacew`: ASCII whitespace.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r')
}

/// `isbreakpoint`: whitespace other than the newline, and the soft keys.
fn is_breakpoint(c: char) -> bool {
    c == ' ' || c == '\t' || c == SOFT_HYPHEN_KEY || c == SOFT_BREAK_KEY
}

#[derive(Debug, Clone, Default)]
struct Row {
    chars: Vec<char>,
    /// An end-of-row newline character ended the row (`_eol_cprops`).
    eol: bool,
}

/// `TextAssembler::calc_width(char32_t, properties)`: the advance of a single
/// character, without kerning.
pub fn calc_width(font: &mut DynamicTextFont, props: &TextProps, c: char) -> f32 {
    let glyph_scale = props.glyph_scale * props.text_scale;
    if c == ' ' {
        return font.get_space_advance() * props.glyph_scale * props.text_scale;
    }
    let mut glyph = font.get_glyph(c);
    if glyph.invalid
        && let Some(base) = latin_ascii_equivalent(c)
    {
        // `get_character_glyphs`: a character the font lacks is drawn as its unaccented
        // ASCII equivalent (plus a cheesy accent); the width is the base letter's.
        let equivalent = font.get_glyph(base);
        if !equivalent.invalid {
            glyph = equivalent;
        }
    }
    glyph.advance * 1.0 * glyph_scale
}

/// The `_ascii_equiv` of the accented letters of the Latin-1 supplement in Panda's
/// `UnicodeLatinMap` (Panda tries the dotless `i` first; the plain letter is used
/// here). Ligatures, `ß` and the letters with another base (`Ð`, `Þ`, `ð`, `þ`) are
/// not part of this table.
fn latin_ascii_equivalent(c: char) -> Option<char> {
    Some(match c {
        '\u{c0}'..='\u{c5}' => 'A',
        '\u{c7}' => 'C',
        '\u{c8}'..='\u{cb}' => 'E',
        '\u{cc}'..='\u{cf}' => 'I',
        '\u{d1}' => 'N',
        '\u{d2}'..='\u{d6}' | '\u{d8}' => 'O',
        '\u{d9}'..='\u{dc}' => 'U',
        '\u{dd}' => 'Y',
        '\u{e0}'..='\u{e5}' => 'a',
        '\u{e7}' => 'c',
        '\u{e8}'..='\u{eb}' => 'e',
        '\u{ec}'..='\u{ef}' => 'i',
        '\u{f1}' => 'n',
        '\u{f2}'..='\u{f6}' | '\u{f8}' => 'o',
        '\u{f9}'..='\u{fc}' => 'u',
        '\u{fd}' | '\u{ff}' => 'y',
        _ => return None,
    })
}

/// `TextAssembler::set_wtext` + `assemble_text` without the geometry.
pub fn assemble(font: &mut DynamicTextFont, text: &str, props: &TextProps) -> Assembly {
    let chars: Vec<char> = text.chars().collect();
    let (rows, overflow) = wordwrap_text(font, props, &chars);
    let mut out = assemble_paragraph(font, props, &rows);
    out.has_overflow = overflow;
    out.wordwrapped = wordwrapped_text(&rows);
    out
}

/// `get_wordwrapped_wtext`: the rows joined by newlines, with the soft keys removed.
fn wordwrapped_text(rows: &[Row]) -> String {
    let mut s = String::new();
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            s.push('\n');
        }
        s.extend(row.chars.iter());
    }
    s
}

/// `TextAssembler::wordwrap_text`: breaks the string into rows.
fn wordwrap_text(font: &mut DynamicTextFont, props: &TextProps, text: &[char]) -> (Vec<Row>, bool) {
    let mut block: Vec<Row> = Vec::new();
    if text.is_empty() {
        return (block, false);
    }
    let max_rows = props.max_rows;
    let mut p = 0usize;
    block.push(Row::default());

    // Preserve any initial whitespace and newlines.
    let mut initial_width = 0.0f32;
    while p < text.len() && is_space(text[p]) {
        if text[p] == '\n' {
            initial_width = 0.0;
            if max_rows > 0 && block.len() >= max_rows {
                return (block, true);
            }
            block.last_mut().expect("a row").eol = true;
            block.push(Row::default());
        } else {
            initial_width += calc_width(font, props, text[p]);
            block.last_mut().expect("a row").chars.push(text[p]);
        }
        p += 1;
    }
    let mut needs_newline = false;
    let wordwrap_prop = props.wordwrap.filter(|w| *w > 0.0);

    while p < text.len() {
        let mut q = p;
        let mut any_spaces = false;
        let mut last_space = 0usize;
        let mut last_space_width = 0.0f32;
        let mut any_hyphens = false;
        let mut last_hyphen = 0usize;
        let mut output_hyphen = false;
        let mut overflow = false;
        let wordwrap_width = wordwrap_prop.unwrap_or(-1.0);
        let mut last_was_space = false;
        let mut width = initial_width;
        while q < text.len() && text[q] != '\n' {
            if is_space(text[q]) || text[q] == SOFT_BREAK_KEY {
                if !last_was_space {
                    any_spaces = true;
                    any_hyphens = false;
                    last_space = q;
                    last_space_width = width;
                    last_was_space = true;
                }
            } else {
                last_was_space = false;
            }
            if text[q] == SOFT_HYPHEN_KEY {
                if wordwrap_width > 0.0
                    && q != p
                    && width + calc_width(font, props, '-') <= wordwrap_width
                {
                    any_hyphens = true;
                    last_hyphen = q;
                }
            } else {
                width += calc_width(font, props, text[q]);
            }
            q += 1;
            if wordwrap_width > 0.0 && width > wordwrap_width {
                q -= 1;
                overflow = true;
                break;
            }
        }

        if overflow {
            if any_spaces && last_space_width / wordwrap_width >= HYPHEN_RATIO {
                any_hyphens = false;
            }
            if any_hyphens {
                q = last_hyphen;
                output_hyphen = true;
            } else if any_spaces {
                q = last_space;
            } else {
                // A forced break: do not start the next line with a forbidden character.
                let mut i = 0usize;
                while i < MAX_NEVER_BREAK && q - i > p && NEVER_BREAK_BEFORE.contains(text[q - i]) {
                    i += 1;
                }
                if i < MAX_NEVER_BREAK {
                    q -= i;
                }
            }
        }

        // Skip additional whitespace between the lines.
        let mut next_start = q;
        while next_start < text.len() && is_breakpoint(text[next_start]) {
            next_start += 1;
        }
        // Trim off any more blanks on the end.
        while q > p && is_space(text[q - 1]) {
            q -= 1;
        }
        if next_start == p && initial_width == 0.0 {
            // No characters got in at all; let one in.
            q += 1;
            next_start += 1;
            while next_start < text.len() && is_breakpoint(text[next_start]) {
                next_start += 1;
            }
        }
        if needs_newline {
            if max_rows > 0 && block.len() >= max_rows {
                return (block, true);
            }
            block.push(Row::default());
        }
        // `get_multiline_mode()` is true by default.
        needs_newline = true;
        if props.preserve_trailing_whitespace {
            q = next_start;
        }
        for &c in &text[p..q] {
            if c != SOFT_HYPHEN_KEY && c != SOFT_BREAK_KEY {
                block.last_mut().expect("a row").chars.push(c);
            }
        }
        if output_hyphen {
            block.last_mut().expect("a row").chars.push('-');
        }

        // Now prepare to wrap the next line.
        if next_start < text.len() && text[next_start] == '\n' {
            if max_rows > 0 && block.len() >= max_rows {
                return (block, true);
            }
            block.last_mut().expect("a row").eol = true;
            next_start += 1;
            block.push(Row::default());
            needs_newline = false;
        }
        p = next_start;

        // Preserve any initial whitespace and newlines.
        initial_width = 0.0;
        while p < text.len() && is_space(text[p]) {
            if text[p] == '\n' {
                initial_width = 0.0;
                if max_rows > 0 && block.len() >= max_rows {
                    return (block, true);
                }
                block.last_mut().expect("a row").eol = true;
                block.push(Row::default());
            } else {
                initial_width += calc_width(font, props, text[p]);
                block.last_mut().expect("a row").chars.push(text[p]);
            }
            p += 1;
        }
    }
    (block, false)
}

/// What the shaper returns per glyph (`hb_glyph_position_t` and the character).
struct Shaped {
    glyph: TextGlyph,
    x_advance: i32,
    x_offset: i32,
}

/// Unicode's `Default_Ignorable_Code_Point` characters that HarfBuzz hides (replaced by the
/// space glyph with no advance).
fn is_default_ignorable(c: char) -> bool {
    matches!(c as u32,
        0x00AD | 0x034F | 0x061C | 0x115F..=0x1160 | 0x17B4..=0x17B5 | 0x180B..=0x180F
        | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0x3164 | 0xFE00..=0xFE0F
        | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFF8 | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A
        | 0xE0000..=0xE0FFF)
}

/// `hb_shape` for one run: nominal glyphs, `hb-ft` advances, the `kern` table.
fn shape(font: &mut DynamicTextFont, chars: &[char]) -> Vec<Shaped> {
    let space = font.glyph_index(' ');
    let indices: Vec<u16> = chars
        .iter()
        .map(|&c| {
            if is_default_ignorable(c) {
                space
            } else {
                font.glyph_index(c)
            }
        })
        .collect();
    let mut out: Vec<Shaped> = indices
        .iter()
        .zip(chars)
        .map(|(&gi, &c)| Shaped {
            glyph: font.get_glyph_by_index(gi),
            x_advance: if is_default_ignorable(c) {
                0
            } else {
                font.hb_advance(gi)
            },
            x_offset: 0,
        })
        .collect();
    for i in 0..out.len().saturating_sub(1) {
        let kern = font.kern_units(indices[i], indices[i + 1]);
        if kern == 0 {
            continue;
        }
        let kern = font.em_scale_x(kern);
        if kern == 0 {
            continue;
        }
        let kern1 = kern >> 1;
        let kern2 = kern - kern1;
        out[i].x_advance += kern1;
        out[i + 1].x_advance += kern2;
        out[i + 1].x_offset += kern2;
    }
    out
}

/// `TextAssembler::assemble_row` for a row of one set of properties: the glyphs
/// placed from `x = 0`, the row width and its line height.
fn assemble_row(
    font: &mut DynamicTextFont,
    props: &TextProps,
    row: &Row,
    placed: &mut Vec<PlacedGlyph>,
) -> (f32, f32) {
    let mut line_height = 0.0f32;
    let mut xpos = 0.0f32;
    if !row.chars.is_empty() {
        line_height =
            line_height.max(font.get_line_height() * props.glyph_scale * props.text_scale);
        let glyph_scale = props.glyph_scale * props.text_scale;
        // `glyph_scale / (ppu * scale_factor * 64.0)`: the product is widened to double by the 64.0.
        let ppu = font.get_pixels_per_unit() * font.get_scale_factor();
        let scale = (f64::from(glyph_scale) / (f64::from(ppu) * 64.0)) as f32;
        for shaped in shape(font, &row.chars) {
            let advance = shaped.x_advance as f32 * scale;
            if shaped.glyph.is_whitespace() {
                xpos += advance;
                continue;
            }
            let x_offset = shaped.x_offset as f32 * scale;
            placed.push(PlacedGlyph {
                glyph: shaped.glyph,
                xpos: xpos + x_offset,
                ypos: props.glyph_shift,
                scale: glyph_scale,
                slant: props.slant,
            });
            xpos += advance;
        }
    }
    let row_width = xpos;
    if row.eol && line_height == 0.0 {
        line_height =
            line_height.max(font.get_line_height() * props.glyph_scale * props.text_scale);
    }
    (row_width, line_height)
}

/// `TextAssembler::assemble_paragraph`.
fn assemble_paragraph(font: &mut DynamicTextFont, props: &TextProps, rows: &[Row]) -> Assembly {
    let mut out = Assembly::default();
    let mut ul = [0.0f32, 0.0f32];
    let mut lr = [0.0f32, 0.0f32];
    let mut ypos = 0.0f32;
    let wordwrap = props.wordwrap.filter(|w| *w > 0.0).unwrap_or(0.0);

    for (num_rows, row) in rows.iter().enumerate() {
        let first_glyph = out.placed.len();
        let (row_width, line_height) = assemble_row(font, props, row, &mut out.placed);

        if num_rows == 0 {
            ul[1] = 0.8f32 * line_height;
        } else {
            ypos -= line_height;
        }
        // `0.2` is a double in the original.
        lr[1] = (f64::from(ypos) - 0.2 * f64::from(line_height)) as f32;

        let mut xpos = 0.0f32;
        match props.align {
            Alignment::Left => lr[0] = lr[0].max(row_width),
            Alignment::Right => {
                xpos = -row_width;
                ul[0] = ul[0].min(xpos);
            }
            Alignment::Center => {
                xpos = -0.5f32 * row_width;
                ul[0] = ul[0].min(xpos);
                lr[0] = lr[0].max(-xpos);
            }
            Alignment::BoxedLeft => lr[0] = lr[0].max(row_width.max(wordwrap)),
            Alignment::BoxedRight => {
                xpos = wordwrap - row_width;
                ul[0] = ul[0].min(xpos);
            }
            Alignment::BoxedCenter => {
                xpos = -0.5f32 * row_width;
                if wordwrap > row_width {
                    xpos += wordwrap * 0.5f32;
                }
                ul[0] = ul[0].min(xpos.max(wordwrap * 0.5f32));
                lr[0] = lr[0].max((-xpos).min(-(wordwrap * 0.5f32)));
            }
        }
        for g in &mut out.placed[first_glyph..] {
            g.xpos += xpos;
            g.ypos += ypos;
        }
    }
    out.ul = ul;
    out.lr = lr;
    out.num_rows = rows.len();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitespace_classes() {
        assert!(is_space(' ') && is_space('\n') && is_space('\t'));
        assert!(!is_space('a'));
        assert!(is_breakpoint(' ') && !is_breakpoint('\n'));
    }
}
