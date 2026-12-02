//! Port of pooltool/ani/table_box.py
//!
//! The table's outer extent as an axis-aligned box, plus the floor around it.
//! The playing surface spans `0 <= x <= w` and `0 <= y <= l` at height zero;
//! the cushions and rails extend to the box outline, with their tops flush at
//! `top`. The box is built by `TableRender.bounding_box()` (G09) from the tight
//! bounds of the table model.
//!
//! Numerics are `f64` as in Python (inventory gui_scene.md, section 6).

/// Python `TableBox` (`@attrs.define(frozen=True)`, eight required floats).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TableBox {
    /// Width of the playing surface.
    pub w: f64,
    /// Length of the playing surface.
    pub l: f64,
    /// Outer edge of the rails on the low-x side.
    pub x_min: f64,
    /// Outer edge of the rails on the high-x side.
    pub x_max: f64,
    /// Outer edge of the rails on the low-y side.
    pub y_min: f64,
    /// Outer edge of the rails on the high-y side.
    pub y_max: f64,
    /// Height of the rail top, in the same frame as ball positions.
    pub top: f64,
    /// Height of the floor surrounding the table.
    pub floor: f64,
}

impl TableBox {
    /// Python `TableBox(w=..., l=..., x_min=..., x_max=..., y_min=..., y_max=..., top=..., floor=...)`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        w: f64,
        l: f64,
        x_min: f64,
        x_max: f64,
        y_min: f64,
        y_max: f64,
        top: f64,
        floor: f64,
    ) -> Self {
        Self {
            w,
            l,
            x_min,
            x_max,
            y_min,
            y_max,
            top,
            floor,
        }
    }

    /// Whether `(x, y)` lies within the rail outline (`contains`, table_box.py:33).
    ///
    /// Both bounds are inclusive on every edge; a NaN coordinate is outside.
    pub fn contains(&self, x: f64, y: f64) -> bool {
        self.x_min <= x && x <= self.x_max && self.y_min <= y && y <= self.y_max
    }

    /// The height of the surface under each ball position (`surface_heights`,
    /// table_box.py:43-67).
    ///
    /// Over the playing surface that is the cloth, over the rails it is the
    /// rail top when the ball is above it, beyond the rails it is the floor. A
    /// ball below the cloth (dropping into a pocket) has no surface under it,
    /// and the value follows the ball's bottom instead.
    ///
    /// Upstream order of the masked assignments is kept: start from `floor`,
    /// then `top` where `on_rail`, then `cloth` where `follows_ball` (the later
    /// assignment wins).
    pub fn surface_heights(&self, xyz: &[[f64; 3]], r: f64) -> Vec<f64> {
        xyz.iter()
            .map(|p| {
                let (x, y, z) = (p[0], p[1], p[2]);
                let bottom = z - r;
                // numpy `np.minimum(0.0, bottom)`: the first operand unless it is
                // greater than the second; a NaN in `bottom` propagates.
                let cloth = if 0.0 <= bottom { 0.0 } else { bottom };

                let over_playing_surface = (0.0 <= x) & (x <= self.w) & (0.0 <= y) & (y <= self.l);
                let inside_outline =
                    (self.x_min <= x) & (x <= self.x_max) & (self.y_min <= y) & (y <= self.y_max);
                let on_rail = inside_outline & !over_playing_surface & (bottom >= self.top);
                let follows_ball = over_playing_surface | (inside_outline & (bottom < self.top));

                let mut height = self.floor;
                if on_rail {
                    height = self.top;
                }
                if follows_ball {
                    height = cloth;
                }
                height
            })
            .collect()
    }
}
