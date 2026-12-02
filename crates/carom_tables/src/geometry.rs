//! The geometry of the carom table that comes from pooltool, not from a style.
//!
//! The numbers are those of the `BILLIARD_WIP` (and `SUMTOTHREE_WIP`) table specs of pooltool
//! (`pooltool/objects/table/collection.py` and `specs.py` at the pinned commit) and the
//! design numbers of `ptserver/geometry.py` of pooltool_unreal (cushion profile, diamond
//! rule, rail top). Lengths are in metres, pooltool's axes: x across the table
//! (`0..w`), y along it (`0..l`), z up with the cloth at `z = 0`.

/// How far the rail top stands above the cushion nose (m), `RAIL_TOP_ABOVE_NOSE` of
/// `ptserver/geometry.py`.
pub const RAIL_TOP_ABOVE_NOSE: f64 = 0.008;
/// Width of the rail outside the cushion that the server's box and diamond offset assume
/// (m), `RAIL_WIDTH` of `ptserver/geometry.py`.
pub const RAIL_WIDTH: f64 = 0.10;
/// A long side has 8 divisions, so 7 diamonds.
pub const LONG_DIVISIONS: usize = 8;
/// A short side has 4 divisions, so 3 diamonds.
pub const SHORT_DIVISIONS: usize = 4;

/// The table geometry the builder needs.
#[derive(Clone, Debug)]
pub struct TableGeometry {
    /// Length of the playing surface (along pooltool's y).
    pub l: f64,
    /// Width of the playing surface (along pooltool's x).
    pub w: f64,
    /// Height of the cloth above the floor.
    pub height: f64,
    /// Height of the lamp above the cloth.
    pub lights_height: f64,
    /// Distance from the playing surface edge to the rail.
    pub cushion_width: f64,
    /// Height of the cushion nose above the cloth.
    pub cushion_height: f64,
    pub cushion_nose_radius: f64,
    /// One cushion's cross-section: `(distance outwards, height)`, `(0, 0)` is the playing
    /// surface edge at the cloth.
    pub cushion_profile: Vec<[f64; 2]>,
    /// Height of the rail top above the cloth.
    pub rail_top: f64,
    /// Positions of the diamonds along a long side (pooltool y).
    pub diamonds_long: Vec<f64>,
    /// Positions of the diamonds along a short side (pooltool x).
    pub diamonds_short: Vec<f64>,
    /// Distance of the diamonds outside the cushion line (where the server puts them).
    pub diamond_offset: f64,
}

impl TableGeometry {
    /// The carom table of pooltool: `BILLIARD_WIP` and `SUMTOTHREE_WIP`.
    pub fn billiard_wip() -> TableGeometry {
        let l = 2.84;
        Self::new(l, l / 2.0, 2.0 * 2.54 / 100.0, 0.037, 0.001, 0.708, 1.99)
    }

    /// A carom table of other dimensions with the rules of `ptserver/geometry.py`.
    pub fn new(
        l: f64,
        w: f64,
        cushion_width: f64,
        cushion_height: f64,
        nose_radius: f64,
        height: f64,
        lights_height: f64,
    ) -> TableGeometry {
        let cushion_profile = vec![
            [0.0, 0.0],
            [0.0, cushion_height - nose_radius],
            [nose_radius, cushion_height],
            [cushion_width, cushion_height + RAIL_TOP_ABOVE_NOSE / 2.0],
            [cushion_width, 0.0],
        ];
        TableGeometry {
            l,
            w,
            height,
            lights_height,
            cushion_width,
            cushion_height,
            cushion_nose_radius: nose_radius,
            cushion_profile,
            rail_top: cushion_height + RAIL_TOP_ABOVE_NOSE,
            diamonds_long: (1..LONG_DIVISIONS)
                .map(|i| l * i as f64 / LONG_DIVISIONS as f64)
                .collect(),
            diamonds_short: (1..SHORT_DIVISIONS)
                .map(|i| w * i as f64 / SHORT_DIVISIONS as f64)
                .collect(),
            diamond_offset: cushion_width + RAIL_WIDTH / 2.0,
        }
    }

    /// The outer extent the server assumes for the table: the playing surface plus the
    /// cushion width plus the rail, on every side. Returns `(x_min, x_max, y_min, y_max)`.
    pub fn server_box(&self) -> (f64, f64, f64, f64) {
        let margin = self.cushion_width + RAIL_WIDTH;
        (-margin, self.w + margin, -margin, self.l + margin)
    }
}
