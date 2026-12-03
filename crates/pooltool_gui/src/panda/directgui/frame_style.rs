//! No Python original (Panda3D `PGFrameStyle`, panda/src/pgui/pgFrameStyle.cxx)
//!
//! The frame behind a DirectGui widget: a flat rectangle, a bevel (`RAISED`,
//! `SUNKEN`), a groove or a ridge, with the colors, vertex order and triangle
//! strips of Panda's `generate_into`. The geometry is described by
//! [`FrameGeom`] (what the oracle dumps as `geom`) and turned into a
//! [`DrawBatch`] for the 2D layer by [`FrameGeom::batch`].
//!
//! Colors of the bevel styles are shaded per side (`1.2`, `0.8`, `0.7`, `1.3`
//! times the frame color, `0.8`, `1.2`, `0.7`, `1.3` for the sunken ones),
//! clamped at white, and **packed to bytes** the way Panda stores a vertex
//! color (`(c * 255)` truncated), which is why the dumps read `0.5568628` for
//! `0.8 * 0.7`.
//!
//! The colors are interpolated across a triangle (Gouraud shading, Panda's
//! default): the middle of a bevel is one quad of the strip whose vertices carry
//! the colors of the right and the left side, and the oracle shows it as a
//! gradient across the button (`0.8` on the left, `0.639` on the right). An earlier
//! version took the color of the last vertex of each triangle (flat shading) and
//! drew the middle flat (P02, M-5).

use bevy::prelude::*;

use crate::panda::gui2d::{DrawBatch, DrawGeometry, GuiVertex};

/// `PGFrameStyle::Type`; the numbers are the values of `DGG.FLAT` and friends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FrameType {
    /// `T_none`: no frame (relief `None`).
    #[default]
    None = 0,
    /// `T_flat` (`DGG.FLAT`).
    Flat = 1,
    /// `T_bevel_out` (`DGG.RAISED`).
    BevelOut = 2,
    /// `T_bevel_in` (`DGG.SUNKEN`).
    BevelIn = 3,
    /// `T_groove` (`DGG.GROOVE`).
    Groove = 4,
    /// `T_ridge` (`DGG.RIDGE`).
    Ridge = 5,
    /// `T_texture_border` (`DGG.TEXTUREBORDER`).
    TextureBorder = 6,
}

/// `PGFrameStyle`.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameStyle {
    pub ty: FrameType,
    pub color: [f32; 4],
    pub texture: Option<Handle<Image>>,
    pub width: [f32; 2],
    pub uv_width: [f32; 2],
    pub visible_scale: [f32; 2],
}

impl Default for FrameStyle {
    /// `PGFrameStyle()`: no frame, white, width and uv width 0.1, visible scale 1.
    fn default() -> Self {
        Self {
            ty: FrameType::None,
            color: [1.0; 4],
            texture: None,
            width: [0.1, 0.1],
            uv_width: [0.1, 0.1],
            visible_scale: [1.0, 1.0],
        }
    }
}

/// The geometry `generate_into` builds, in Panda's vertex order.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameGeom {
    /// The name of the `GeomNode`: `flat`, `bevel` or `groove` (ridges are
    /// grooves with the colors swapped).
    pub name: &'static str,
    pub vertices: Vec<[f32; 3]>,
    /// Per vertex colors (bevel, groove, ridge); `None` for a flat frame, whose
    /// one color is [`flat_color`](Self::flat_color).
    pub colors: Option<Vec<[f32; 4]>>,
    pub uvs: Option<Vec<[f32; 2]>>,
    /// Each tristrip as a list of vertex indices.
    pub strips: Vec<Vec<u32>>,
    pub flat_color: [f32; 4],
    /// `SM_flat_last_vertex`: a triangle takes the color of its last vertex. No
    /// generator sets it (Panda shades smoothly); the flag stays for a frame that needs it.
    pub flat_shaded: bool,
    /// The node carries `TransparencyAttrib::M_alpha` (color alpha is not 1).
    pub transparent: bool,
    pub texture: Option<Handle<Image>>,
}

impl FrameGeom {
    /// The number of triangles (`faces` in the dump).
    pub fn num_faces(&self) -> usize {
        self.strips.iter().map(|s| s.len().saturating_sub(2)).sum()
    }

    /// The 2D-layer batch of the geometry: strips become triangles, the
    /// last-vertex shading is baked into unshared vertices.
    pub fn batch(&self) -> DrawBatch {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let color_of = |i: u32| -> [f32; 4] {
            match &self.colors {
                Some(c) => c[i as usize],
                None => self.flat_color,
            }
        };
        for strip in &self.strips {
            for k in 0..strip.len().saturating_sub(2) {
                let tri = [strip[k], strip[k + 1], strip[k + 2]];
                let provoking = color_of(tri[2]);
                for &i in &tri {
                    let uv = self.uvs.as_ref().map(|u| u[i as usize]).unwrap_or([0.0; 2]);
                    vertices.push(GuiVertex {
                        pos: self.vertices[i as usize],
                        uv,
                        color: if self.flat_shaded {
                            provoking
                        } else {
                            color_of(i)
                        },
                    });
                    indices.push(vertices.len() as u32 - 1);
                }
            }
        }
        DrawBatch {
            name: self.name.to_string(),
            geometry: DrawGeometry::Triangles { vertices, indices },
            texture: self.texture.clone(),
            alpha: self.transparent,
            bin: None,
            vertex_colors: true,
        }
    }
}

/// Panda stores a vertex color as four bytes: `(unsigned char)(c * 255)`.
fn pack(c: f32) -> f32 {
    f32::from((c * 255.0).clamp(0.0, 255.0) as u8) / 255.0
}

fn pack4(c: [f32; 4]) -> [f32; 4] {
    [pack(c[0]), pack(c[1]), pack(c[2]), pack(c[3])]
}

fn scaled(color: [f32; 4], scale: f32) -> [f32; 4] {
    pack4([
        (color[0] * scale).min(1.0),
        (color[1] * scale).min(1.0),
        (color[2] * scale).min(1.0),
        color[3],
    ])
}

impl FrameStyle {
    /// `set_color`.
    pub fn set_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.color = [r, g, b, a];
    }

    /// `set_width`.
    pub fn set_width(&mut self, x: f32, y: f32) {
        self.width = [x, y];
    }

    /// `get_internal_frame(frame)`: the frame minus the border, for the styles
    /// that have one.
    pub fn get_internal_frame(&self, frame: [f32; 4]) -> [f32; 4] {
        let scaled_frame = self.scaled_frame(frame);
        match self.ty {
            FrameType::None | FrameType::Flat => scaled_frame,
            _ => [
                scaled_frame[0] + self.width[0],
                scaled_frame[1] - self.width[0],
                scaled_frame[2] + self.width[1],
                scaled_frame[3] - self.width[1],
            ],
        }
    }

    fn scaled_frame(&self, frame: [f32; 4]) -> [f32; 4] {
        let cx = (frame[0] + frame[1]) / 2.0;
        let cz = (frame[2] + frame[3]) / 2.0;
        [
            (frame[0] - cx) * self.visible_scale[0] + cx,
            (frame[1] - cx) * self.visible_scale[0] + cx,
            (frame[2] - cz) * self.visible_scale[1] + cz,
            (frame[3] - cz) * self.visible_scale[1] + cz,
        ]
    }

    /// `generate_into(parent, frame)`: the geometry for the frame `[left, right,
    /// bottom, top]`, or `None` for `T_none`.
    pub fn generate(&self, frame: [f32; 4]) -> Option<FrameGeom> {
        let f = self.scaled_frame(frame);
        let mut geom = match self.ty {
            FrameType::None => return None,
            FrameType::Flat => self.flat_geom(f),
            FrameType::BevelOut => self.bevel_geom(f, false),
            FrameType::BevelIn => self.bevel_geom(f, true),
            FrameType::Groove => self.groove_geom(f, true),
            FrameType::Ridge => self.groove_geom(f, false),
            FrameType::TextureBorder => self.texture_border_geom(f),
        };
        geom.transparent = self.color[3] != 1.0;
        geom.texture = self.texture.clone();
        Some(geom)
    }

    fn flat_geom(&self, [left, right, bottom, top]: [f32; 4]) -> FrameGeom {
        let uvs = self
            .texture
            .is_some()
            .then(|| vec![[0.0, 1.0], [0.0, 0.0], [1.0, 1.0], [1.0, 0.0]]);
        FrameGeom {
            name: "flat",
            vertices: vec![
                [left, 0.0, top],
                [left, 0.0, bottom],
                [right, 0.0, top],
                [right, 0.0, bottom],
            ],
            colors: None,
            uvs,
            strips: vec![vec![0, 1, 2, 3]],
            flat_color: self.color,
            flat_shaded: false,
            transparent: false,
            texture: None,
        }
    }

    fn side_colors(&self, inward: bool) -> (SideColors, f32) {
        let (mut l, mut r, mut b, mut t) = (1.2_f32, 0.8_f32, 0.7_f32, 1.3_f32);
        if inward {
            r = 1.2;
            l = 0.8;
            t = 0.7;
            b = 1.3;
        }
        (
            SideColors {
                left: scaled(self.color, l),
                right: scaled(self.color, r),
                bottom: scaled(self.color, b),
                top: scaled(self.color, t),
            },
            0.0,
        )
    }

    fn bevel_geom(&self, [left, right, bottom, top]: [f32; 4], inward: bool) -> FrameGeom {
        let cx = (left + right) * 0.5;
        let cy = (top + bottom) * 0.5;
        let inner_left = (left + self.width[0]).min(cx);
        let inner_right = (right - self.width[0]).max(cx);
        let inner_bottom = (bottom + self.width[1]).min(cy);
        let inner_top = (top - self.width[1]).max(cy);
        let (c, _) = self.side_colors(inward);
        let base = pack4(self.color);

        let vertices = vec![
            [right, 0.0, bottom],
            [inner_right, 0.0, inner_bottom],
            [left, 0.0, bottom],
            [inner_left, 0.0, inner_bottom],
            [left, 0.0, top],
            [inner_left, 0.0, inner_top],
            [right, 0.0, top],
            [inner_right, 0.0, inner_top],
            [right, 0.0, bottom],
            [right, 0.0, top],
            [inner_right, 0.0, inner_bottom],
            [inner_right, 0.0, inner_top],
            [inner_left, 0.0, inner_bottom],
            [inner_left, 0.0, inner_top],
        ];
        let colors = vec![
            c.bottom, c.bottom, c.bottom, c.bottom, c.left, c.left, c.top, c.top, c.right, c.right,
            c.right, c.right, base, base,
        ];
        let uvs = self.texture.is_some().then(|| {
            let (l, r, b, t) = (0.0_f32, 1.0_f32, 0.0_f32, 1.0_f32);
            let cx = (l + r) * 0.5;
            let cy = (t + b) * 0.5;
            let il = (l + self.uv_width[0]).min(cx);
            let ir = (r - self.uv_width[0]).max(cx);
            let ib = (b + self.uv_width[1]).min(cy);
            let it = (t - self.uv_width[1]).max(cy);
            vec![
                [r, b],
                [ir, ib],
                [l, b],
                [il, ib],
                [l, t],
                [il, it],
                [r, t],
                [ir, it],
                [r, b],
                [r, t],
                [ir, ib],
                [ir, it],
                [il, ib],
                [il, it],
            ]
        });
        FrameGeom {
            name: "bevel",
            vertices,
            colors: Some(colors),
            uvs,
            strips: vec![(0..8).collect(), (8..14).collect()],
            flat_color: self.color,
            flat_shaded: false,
            transparent: false,
            texture: None,
        }
    }

    fn groove_geom(&self, [left, right, bottom, top]: [f32; 4], inward: bool) -> FrameGeom {
        let cx = (left + right) * 0.5;
        let cy = (top + bottom) * 0.5;
        let mid_left = (left + 0.5 * self.width[0]).min(cx);
        let mid_right = (right - 0.5 * self.width[0]).max(cx);
        let mid_bottom = (bottom + 0.5 * self.width[1]).min(cy);
        let mid_top = (top - 0.5 * self.width[1]).max(cy);
        let inner_left = (left + self.width[0]).min(cx);
        let inner_right = (right - self.width[0]).max(cx);
        let inner_bottom = (bottom + self.width[1]).min(cy);
        let inner_top = (top - self.width[1]).max(cy);
        let (c, _) = self.side_colors(inward);
        let base = pack4(self.color);

        let vertices = vec![
            // strip 1
            [right, 0.0, bottom],
            [mid_right, 0.0, mid_bottom],
            [left, 0.0, bottom],
            [mid_left, 0.0, mid_bottom],
            [left, 0.0, top],
            [mid_left, 0.0, mid_top],
            [right, 0.0, top],
            [mid_right, 0.0, mid_top],
            // strip 2
            [mid_right, 0.0, mid_bottom],
            [inner_right, 0.0, inner_bottom],
            [mid_left, 0.0, mid_bottom],
            [inner_left, 0.0, inner_bottom],
            [mid_left, 0.0, mid_top],
            [inner_left, 0.0, inner_top],
            [mid_right, 0.0, mid_top],
            [inner_right, 0.0, inner_top],
            // strip 3
            [right, 0.0, bottom],
            [right, 0.0, top],
            [mid_right, 0.0, mid_bottom],
            [mid_right, 0.0, mid_top],
            [inner_right, 0.0, inner_bottom],
            [inner_right, 0.0, inner_top],
            [inner_left, 0.0, inner_bottom],
            [inner_left, 0.0, inner_top],
        ];
        let colors = vec![
            c.bottom, c.bottom, c.bottom, c.bottom, c.left, c.left, c.top, c.top, //
            c.top, c.top, c.top, c.top, c.right, c.right, c.bottom, c.bottom, //
            c.right, c.right, c.right, c.right, c.left, c.left, base, base,
        ];
        let uvs = self.texture.is_some().then(|| {
            let (l, r, b, t) = (0.0_f32, 1.0_f32, 0.0_f32, 1.0_f32);
            let cx = (l + r) * 0.5;
            let cy = (t + b) * 0.5;
            let ml = (l + 0.5 * self.width[0]).min(cx);
            let mr = (r - 0.5 * self.width[0]).max(cx);
            let mb = (b + 0.5 * self.width[1]).min(cy);
            let mt = (t - 0.5 * self.width[1]).max(cy);
            let il = (l + self.width[0]).min(cx);
            let ir = (r - self.width[0]).max(cx);
            let ib = (b + self.width[1]).min(cy);
            let it = (t - self.width[1]).max(cy);
            vec![
                [r, b],
                [mr, mb],
                [l, b],
                [ml, mb],
                [l, t],
                [ml, mt],
                [r, t],
                [mr, mt],
                [mr, mb],
                [ir, ib],
                [ml, mb],
                [il, ib],
                [ml, mt],
                [il, it],
                [mr, mt],
                [ir, it],
                [r, b],
                [r, t],
                [mr, mb],
                [mr, mt],
                [ir, ib],
                [ir, it],
                [il, ib],
                [il, it],
            ]
        });
        FrameGeom {
            name: "groove",
            vertices,
            colors: Some(colors),
            uvs,
            strips: vec![(0..8).collect(), (8..16).collect(), (16..24).collect()],
            flat_color: self.color,
            flat_shaded: false,
            transparent: false,
            texture: None,
        }
    }

    fn texture_border_geom(&self, [left, right, bottom, top]: [f32; 4]) -> FrameGeom {
        let cx = (left + right) * 0.5;
        let cy = (top + bottom) * 0.5;
        let inner_left = (left + self.width[0]).min(cx);
        let inner_right = (right - self.width[0]).max(cx);
        let inner_bottom = (bottom + self.width[1]).min(cy);
        let inner_top = (top - self.width[1]).max(cy);
        let vertices = vec![
            [left, 0.0, top],
            [left, 0.0, inner_top],
            [inner_left, 0.0, top],
            [inner_left, 0.0, inner_top],
            [inner_right, 0.0, top],
            [inner_right, 0.0, inner_top],
            [right, 0.0, top],
            [right, 0.0, inner_top],
            [left, 0.0, inner_bottom],
            [left, 0.0, bottom],
            [inner_left, 0.0, inner_bottom],
            [inner_left, 0.0, bottom],
            [inner_right, 0.0, inner_bottom],
            [inner_right, 0.0, bottom],
            [right, 0.0, inner_bottom],
            [right, 0.0, bottom],
        ];
        let uvs = self.texture.is_some().then(|| {
            let (l, r, b, t) = (0.0_f32, 1.0_f32, 0.0_f32, 1.0_f32);
            let cx = (l + r) * 0.5;
            let cy = (t + b) * 0.5;
            let il = (l + self.uv_width[0]).min(cx);
            let ir = (r - self.uv_width[0]).max(cx);
            let ib = (b + self.uv_width[1]).min(cy);
            let it = (t - self.uv_width[1]).max(cy);
            vec![
                [l, t],
                [l, it],
                [il, t],
                [il, it],
                [ir, t],
                [ir, it],
                [r, t],
                [r, it],
                [l, ib],
                [l, b],
                [il, ib],
                [il, b],
                [ir, ib],
                [ir, b],
                [r, ib],
                [r, b],
            ]
        });
        FrameGeom {
            name: "flat",
            vertices,
            colors: None,
            uvs,
            strips: vec![
                (0..8).collect(),
                vec![1, 8, 3, 10, 5, 12, 7, 14],
                (8..16).collect(),
            ],
            flat_color: self.color,
            flat_shaded: false,
            transparent: false,
            texture: None,
        }
    }
}

struct SideColors {
    left: [f32; 4],
    right: [f32; 4],
    bottom: [f32; 4],
    top: [f32; 4],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_raised_bevel_has_fourteen_vertices_and_ten_faces() {
        let mut style = FrameStyle {
            ty: FrameType::BevelOut,
            ..FrameStyle::default()
        };
        style.set_color(0.8, 0.8, 0.8, 1.0);
        let g = style.generate([-0.2, 0.2, -0.12, 0.12]).unwrap();
        assert_eq!(g.vertices.len(), 14);
        assert_eq!(g.num_faces(), 10);
        // 0.8 * 0.7 = 0.56, packed: 142 / 255
        assert!((g.colors.unwrap()[0][0] - 142.0 / 255.0).abs() < 1e-7);
    }

    #[test]
    fn the_middle_of_a_bevel_shades_from_the_left_to_the_right_side() {
        let mut style = FrameStyle {
            ty: FrameType::BevelOut,
            ..FrameStyle::default()
        };
        style.set_color(0.8, 0.8, 0.8, 1.0);
        let g = style.generate([-0.2, 0.2, -0.12, 0.12]).unwrap();
        let DrawGeometry::Triangles { vertices, .. } = g.batch().geometry else {
            panic!("a bevel is made of triangles");
        };
        // a triangle of the middle keeps the colors of its vertices: 0.8 (204) on the
        // left side and 0.639 (163) on the right side, as in the dump of the oracle
        let mixed = vertices.as_chunks::<3>().0.iter().any(|tri| {
            let reds: Vec<u32> = tri
                .iter()
                .map(|v| (v.color[0] * 255.0).round() as u32)
                .collect();
            reds.contains(&204) && reds.contains(&163)
        });
        assert!(mixed, "a triangle across the middle has two colors");
    }

    #[test]
    fn the_internal_frame_loses_the_border_of_bevels_only() {
        let mut style = FrameStyle {
            ty: FrameType::Flat,
            ..Default::default()
        };
        assert_eq!(
            style.get_internal_frame([0.0, 2.0, 0.0, 1.0]),
            [0.0, 2.0, 0.0, 1.0]
        );
        style.ty = FrameType::BevelOut;
        style.width = [0.1, 0.2];
        assert_eq!(
            style.get_internal_frame([0.0, 2.0, 0.0, 1.0]),
            [0.1, 1.9, 0.2, 0.8]
        );
    }
}
