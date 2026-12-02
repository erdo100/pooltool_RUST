//! The style presets of the procedural carom table.
//!
//! Port of `Public/Table/PtCaromStyle.h` and `Private/Table/PtCaromStyle.cpp` of
//! pooltool_unreal. The playing surface, the cushion profile, the rail top height, the table
//! height and the diamond positions always come from the table geometry (`geometry`); a style
//! decides everything around them: rail width and edge, apron height and profile, corners,
//! diamond shape, base (legs or pedestals), lamp, and the look of every part. Lengths are in
//! metres, like the geometry.
//!
//! Presets (the ids are stable, the display names are for menus):
//!
//! | id                   | display name              | what it is                                       |
//! |----------------------|---------------------------|--------------------------------------------------|
//! | `tournament`         | Tournament                | plain match table: dark walnut, six legs, canopy |
//! | `black_ash_fluted`   | Black ash, fluted legs    | cerused black ash, bullnose rail, fluted legs    |
//! | `anthracite_curved`  | Anthracite curved apron   | anthracite powder coat, pillow apron, pedestals  |
//! | `black_frame_v_legs` | Black frame, V legs       | black frame, flat apron, two V legs per side     |
//!
//! The cloth is a separate choice (blue, green, grey); each style has a default.

/// Linear RGB.
pub type Rgb = [f32; 3];

/// Decode an 8-bit sRGB color to linear.
pub fn srgb(r: u8, g: u8, b: u8) -> Rgb {
    let f = |c: u8| {
        let c = c as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    [f(r), f(g), f(b)]
}

/// What a surface is made of; decides how the glTF material is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceKind {
    /// Cloth: the color times the fabric's fine variation (a baked texture).
    Cloth,
    /// Wood: base and grain color mixed by the wood texture's grain (a baked texture).
    Wood,
    /// Paint, powder coat, plastic, rubber, metal: plain material factors.
    Paint,
    /// Lamp diffusers, LED strips, displays.
    Emissive,
}

/// The look of one part. Colors are linear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceLook {
    pub kind: SurfaceKind,
    pub color: Rgb,
    /// Wood: the color where the grain mask is 1.
    pub grain_color: Rgb,
    pub roughness: f32,
    pub metallic: f32,
    /// Wood: luminance of the wood texture where the grain starts.
    pub grain_pivot: f32,
    /// Wood: how sharply the grain shows; negative picks the dark grain lines.
    pub grain_contrast: f32,
    /// Wood and cloth: texture repeats per metre.
    pub texture_scale: f32,
    /// Emissive: strength of the emitted color (the color is `color`).
    pub emissive: f32,
    /// Wood and paint: the clear coat (lacquer) amount, 0 for none, and how rough it is.
    pub coat: f32,
    pub coat_roughness: f32,
}

impl SurfaceLook {
    pub fn paint(color: Rgb, roughness: f32, metallic: f32) -> Self {
        SurfaceLook {
            kind: SurfaceKind::Paint,
            color,
            grain_color: [0.02; 3],
            roughness,
            metallic,
            grain_pivot: 0.3,
            grain_contrast: 0.0,
            texture_scale: 1.0,
            emissive: 0.0,
            coat: 0.0,
            coat_roughness: 0.15,
        }
    }

    pub fn wood(
        base: Rgb,
        grain: Rgb,
        pivot: f32,
        contrast: f32,
        roughness: f32,
        scale: f32,
    ) -> Self {
        SurfaceLook {
            kind: SurfaceKind::Wood,
            color: base,
            grain_color: grain,
            grain_pivot: pivot,
            grain_contrast: contrast,
            texture_scale: scale,
            ..SurfaceLook::paint(base, roughness, 0.0)
        }
    }

    pub fn cloth(color: Rgb) -> Self {
        SurfaceLook {
            kind: SurfaceKind::Cloth,
            texture_scale: 6.0,
            ..SurfaceLook::paint(color, 0.88, 0.0)
        }
    }

    pub fn glow(color: Rgb, strength: f32) -> Self {
        SurfaceLook {
            kind: SurfaceKind::Emissive,
            emissive: strength,
            ..SurfaceLook::paint(color, 0.6, 0.0)
        }
    }

    /// This look under a clear coat (lacquer): `amount` 0..1, a rougher coat for satin.
    pub fn with_coat(mut self, amount: f32, coat_roughness: f32) -> Self {
        self.coat = amount;
        self.coat_roughness = coat_roughness;
        self
    }
}

/// The parts of the carom table; each is one mesh with one material.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// Bed and cushions (one cloth).
    Cloth,
    /// Flat rail top.
    Rail,
    /// The rail's outer edge where it differs from the rail (bullnose, pillow apron).
    RailEdge,
    /// Apron (frame sides).
    Apron,
    /// Thin metal lines: under the rail edge, along the long sides.
    Trim,
    /// Strip along the cushion on the rail top carrying the diamonds.
    Insert,
    Diamond,
    /// Corner posts and caps.
    Corner,
    /// The closed bottom of the frame.
    Underside,
    /// Legs, pedestals, V legs.
    Leg,
    /// Posts, stretchers and cross members of the base.
    LegTrim,
    /// Foot plates and levellers.
    Foot,
    /// Slats under the apron between the legs.
    Skirt,
    /// Lamp housing and suspension.
    Lamp,
    /// The lamp's light-emitting side.
    LampLight,
    /// Heater control panel.
    Panel,
    /// Its display.
    PanelDisplay,
}

/// Number of parts.
pub const PART_COUNT: usize = 17;

impl Part {
    pub const ALL: [Part; PART_COUNT] = [
        Part::Cloth,
        Part::Rail,
        Part::RailEdge,
        Part::Apron,
        Part::Trim,
        Part::Insert,
        Part::Diamond,
        Part::Corner,
        Part::Underside,
        Part::Leg,
        Part::LegTrim,
        Part::Foot,
        Part::Skirt,
        Part::Lamp,
        Part::LampLight,
        Part::Panel,
        Part::PanelDisplay,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    /// Name of a part as a node and material name in the glTF files.
    pub fn name(self) -> &'static str {
        match self {
            Part::Cloth => "cloth",
            Part::Rail => "rail",
            Part::RailEdge => "rail_edge",
            Part::Apron => "apron",
            Part::Trim => "trim",
            Part::Insert => "insert",
            Part::Diamond => "diamond",
            Part::Corner => "corner",
            Part::Underside => "underside",
            Part::Leg => "leg",
            Part::LegTrim => "leg_trim",
            Part::Foot => "foot",
            Part::Skirt => "skirt",
            Part::Lamp => "lamp_body",
            Part::LampLight => "lamp_light",
            Part::Panel => "panel",
            Part::PanelDisplay => "panel_display",
        }
    }

    /// Whether the part belongs to the lamp, which the GUI can hide as one node.
    pub fn is_lamp(self) -> bool {
        matches!(self, Part::Lamp | Part::LampLight)
    }
}

/// How the rail's outer edge runs into the apron.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailEdge {
    /// Square frame, the edge rounded with `edge_radius`; the apron flush below it.
    Rounded,
    /// A half-round strip of radius `edge_radius` around the rail; the apron set back below.
    Bullnose,
    /// Rail and apron one convex curve bulging `edge_radius` outside the rail's edge.
    Pillow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableBase {
    /// Square legs, tapering towards the floor.
    TaperedLegs,
    /// Legs of vertical fins flaring towards the floor, on foot plates.
    FlutedLegs,
    /// Three trapezoid pedestals across the table with two stretchers.
    Pedestals,
    /// Two V shapes of flat bars under each long side.
    VLegs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiamondShape {
    Round,
    /// Long axis along the rail.
    Rhombus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LampStyle {
    /// A flat box over the table with a glowing underside.
    Canopy,
    /// A thin rectangular frame with an LED strip underneath.
    Frame,
}

/// One style preset of the carom table. Lengths in metres.
#[derive(Clone, Debug)]
pub struct Style {
    pub id: &'static str,
    pub display_name: &'static str,
    /// The cloth this style comes with (see [`CLOTHS`]).
    pub default_cloth: &'static str,

    // -- Frame ------------------------------------------------------------------------
    /// Rail top outside the cushion.
    pub rail_width: f64,
    /// From the rail top down to the apron's lower edge.
    pub apron_height: f64,
    pub rail_edge: RailEdge,
    /// Rounded: edge radius. Bullnose: radius of the half round. Pillow: bulge outside the rail.
    pub edge_radius: f64,
    /// Plan-view radius of the frame's corners at the rail's outer edge.
    pub corner_radius: f64,
    /// Bullnose: how far the apron face sits behind the rail's outer edge.
    pub apron_setback: f64,
    /// A thin metal line between the rail edge and the apron.
    pub trim_line: bool,
    /// Square posts at the corners, standing proud of the apron.
    pub corner_posts: bool,
    pub corner_post_size: f64,
    pub corner_post_proud: f64,
    /// Width of a dark strip along the cushion on the rail top (0: none); the diamonds sit on it.
    pub insert_width: f64,
    /// A thin satin line along the middle of each long apron.
    pub side_line: bool,

    // -- Diamonds ---------------------------------------------------------------------
    pub diamond_shape: DiamondShape,
    /// Diameter (round) or length along the rail (rhombus).
    pub diamond_size: f64,

    // -- Base -------------------------------------------------------------------------
    pub base: TableBase,
    /// 4 or 6 (two more in the middle of the long sides).
    pub leg_count: usize,
    /// Leg width at the top.
    pub leg_size: f64,
    /// Leg centre inside the apron's outer face.
    pub leg_inset: f64,
    /// Slats under the long aprons between the legs, their lower ends on an arch.
    pub skirt: bool,
    /// A heater control panel under one long apron.
    pub heater_panel: bool,

    // -- Lamp -------------------------------------------------------------------------
    pub lamp: LampStyle,

    /// The look of every part (the cloth entry's color is replaced by the chosen cloth).
    pub looks: [SurfaceLook; PART_COUNT],
}

impl Style {
    pub fn look(&self, part: Part) -> &SurfaceLook {
        &self.looks[part.index()]
    }

    fn look_mut(&mut self, part: Part) -> &mut SurfaceLook {
        &mut self.looks[part.index()]
    }

    /// Name of the table model of this style, the folder and file stem under
    /// `assets/models/table/`.
    pub fn model_name(&self) -> String {
        format!("carom_{}", self.id)
    }

    fn base(id: &'static str, display_name: &'static str, default_cloth: &'static str) -> Style {
        Style {
            id,
            display_name,
            default_cloth,
            rail_width: 0.10,
            apron_height: 0.20,
            rail_edge: RailEdge::Rounded,
            edge_radius: 0.012,
            corner_radius: 0.03,
            apron_setback: 0.0,
            trim_line: false,
            corner_posts: false,
            corner_post_size: 0.075,
            corner_post_proud: 0.01,
            insert_width: 0.0,
            side_line: false,
            diamond_shape: DiamondShape::Round,
            diamond_size: 0.012,
            base: TableBase::TaperedLegs,
            leg_count: 6,
            leg_size: 0.12,
            leg_inset: 0.10,
            skirt: false,
            heater_panel: false,
            lamp: LampStyle::Canopy,
            looks: [SurfaceLook::paint([0.02; 3], 0.5, 0.0); PART_COUNT],
        }
    }

    fn fill_all(&mut self, look: SurfaceLook) {
        self.looks = [look; PART_COUNT];
    }
}

fn tournament() -> Style {
    let mut s = Style::base("tournament", "Tournament", "blue");
    s.rail_width = 0.10;
    s.apron_height = 0.20;
    s.rail_edge = RailEdge::Rounded;
    s.edge_radius = 0.014;
    s.corner_radius = 0.035;
    s.diamond_shape = DiamondShape::Rhombus;
    s.diamond_size = 0.026;
    s.base = TableBase::TaperedLegs;
    s.leg_count = 6;
    s.leg_size = 0.13;
    s.leg_inset = 0.11;
    s.lamp = LampStyle::Canopy;

    // Dark walnut under a satin lacquer: the light parts of the wood texture lift the base
    // color; the coat gives the soft reflection of the lamp along the rail.
    let walnut = SurfaceLook::wood(srgb(58, 33, 19), srgb(112, 68, 38), 0.30, 3.0, 0.5, 0.8)
        .with_coat(0.65, 0.16);
    s.fill_all(walnut);
    *s.look_mut(Part::Diamond) =
        SurfaceLook::paint(srgb(236, 230, 214), 0.35, 0.0).with_coat(0.8, 0.05); // mother of pearl
    *s.look_mut(Part::Underside) = SurfaceLook::paint(srgb(14, 12, 11), 0.9, 0.0);
    *s.look_mut(Part::Foot) = SurfaceLook::paint(srgb(16, 16, 16), 0.5, 0.0);
    *s.look_mut(Part::LegTrim) = SurfaceLook::paint(srgb(16, 16, 16), 0.5, 0.0);
    *s.look_mut(Part::Lamp) = SurfaceLook::paint(srgb(34, 34, 36), 0.5, 0.2);
    *s.look_mut(Part::LampLight) = SurfaceLook::glow([1.0, 0.95, 0.88], 6.0);
    s
}

fn black_ash_fluted() -> Style {
    let mut s = Style::base("black_ash_fluted", "Black ash, fluted legs", "grey");
    s.rail_width = 0.115;
    s.apron_height = 0.245;
    s.rail_edge = RailEdge::Bullnose;
    s.edge_radius = 0.022;
    s.corner_radius = 0.07;
    s.apron_setback = 0.014;
    s.trim_line = true;
    s.corner_posts = true;
    s.corner_post_size = 0.075;
    s.corner_post_proud = 0.012;
    s.diamond_shape = DiamondShape::Round;
    s.diamond_size = 0.012;
    s.base = TableBase::FlutedLegs;
    s.leg_count = 6;
    s.leg_size = 0.21;
    s.leg_inset = 0.20;
    s.skirt = true;
    s.heater_panel = true;
    s.lamp = LampStyle::Frame;

    // Black-stained ash, the open grain filled light gold (cerused): the dark lines of the
    // wood texture become gold; a finer grain than the walnut (more repeats per metre) and
    // an oiled, almost matt finish with a trace of coat.
    let ash = SurfaceLook::wood(srgb(11, 10, 9), srgb(204, 178, 124), 0.25, -12.0, 0.6, 2.2)
        .with_coat(0.2, 0.4);
    let bronze = SurfaceLook::paint(srgb(40, 35, 30), 0.5, 0.75);
    s.fill_all(ash);
    *s.look_mut(Part::RailEdge) = SurfaceLook::paint(srgb(12, 12, 13), 0.62, 0.0);
    *s.look_mut(Part::Trim) = SurfaceLook::paint(srgb(160, 158, 152), 0.32, 1.0);
    *s.look_mut(Part::Diamond) = SurfaceLook::paint(srgb(218, 221, 225), 0.22, 0.6);
    *s.look_mut(Part::Corner) = SurfaceLook::paint(srgb(40, 42, 45), 0.45, 0.6);
    *s.look_mut(Part::Underside) = SurfaceLook::paint(srgb(10, 10, 10), 0.9, 0.0);
    *s.look_mut(Part::Leg) = bronze;
    *s.look_mut(Part::LegTrim) = bronze;
    *s.look_mut(Part::Skirt) = bronze;
    *s.look_mut(Part::Foot) = SurfaceLook::paint(srgb(58, 58, 60), 0.4, 0.9);
    *s.look_mut(Part::Lamp) = SurfaceLook::paint(srgb(14, 14, 14), 0.7, 0.0);
    *s.look_mut(Part::LampLight) = SurfaceLook::glow([1.0, 0.78, 0.52], 9.0);
    *s.look_mut(Part::Panel) = SurfaceLook::paint(srgb(176, 146, 86), 0.35, 1.0);
    *s.look_mut(Part::PanelDisplay) = SurfaceLook::glow([1.0, 0.32, 0.04], 4.0);
    s
}

fn anthracite_curved() -> Style {
    let mut s = Style::base("anthracite_curved", "Anthracite curved apron", "blue");
    s.rail_width = 0.08;
    s.apron_height = 0.205;
    s.rail_edge = RailEdge::Pillow;
    s.edge_radius = 0.04;
    s.corner_radius = 0.11;
    s.insert_width = 0.03;
    s.side_line = true;
    s.diamond_shape = DiamondShape::Round;
    s.diamond_size = 0.011;
    s.base = TableBase::Pedestals;
    s.leg_size = 0.08;
    s.lamp = LampStyle::Canopy;

    // Blue-grey anthracite in matt powder coat (rough, a little metallic), black panels.
    let anthracite = SurfaceLook::paint(srgb(66, 73, 84), 0.62, 0.3);
    s.fill_all(anthracite);
    *s.look_mut(Part::Trim) = SurfaceLook::paint(srgb(196, 198, 200), 0.3, 1.0);
    *s.look_mut(Part::Insert) = SurfaceLook::paint(srgb(10, 10, 11), 0.45, 0.0);
    *s.look_mut(Part::Diamond) =
        SurfaceLook::paint(srgb(242, 242, 242), 0.35, 0.0).with_coat(0.8, 0.05);
    *s.look_mut(Part::Underside) = SurfaceLook::paint(srgb(12, 12, 13), 0.9, 0.0);
    *s.look_mut(Part::Leg) = SurfaceLook::paint(srgb(24, 24, 26), 0.55, 0.2);
    *s.look_mut(Part::Lamp) = SurfaceLook::paint(srgb(50, 55, 63), 0.5, 0.35);
    *s.look_mut(Part::LampLight) = SurfaceLook::glow([1.0, 0.98, 0.95], 6.0);
    s
}

fn black_frame_v_legs() -> Style {
    let mut s = Style::base("black_frame_v_legs", "Black frame, V legs", "blue");
    s.rail_width = 0.095;
    s.apron_height = 0.165;
    s.rail_edge = RailEdge::Rounded;
    s.edge_radius = 0.008;
    s.corner_radius = 0.018;
    s.diamond_shape = DiamondShape::Round;
    s.diamond_size = 0.011;
    s.base = TableBase::VLegs;
    s.leg_size = 0.11;
    s.leg_inset = 0.15;
    s.lamp = LampStyle::Canopy;

    let black = SurfaceLook::paint(srgb(15, 15, 16), 0.58, 0.15);
    s.fill_all(black);
    *s.look_mut(Part::Rail) = SurfaceLook::paint(srgb(17, 17, 18), 0.6, 0.1);
    *s.look_mut(Part::Diamond) =
        SurfaceLook::paint(srgb(238, 238, 238), 0.35, 0.0).with_coat(0.8, 0.05);
    *s.look_mut(Part::Underside) = SurfaceLook::paint(srgb(10, 10, 10), 0.9, 0.0);
    *s.look_mut(Part::Leg) = SurfaceLook::paint(srgb(18, 18, 19), 0.55, 0.25);
    *s.look_mut(Part::Foot) = SurfaceLook::paint(srgb(24, 24, 24), 0.85, 0.0); // rubber
    *s.look_mut(Part::Lamp) = SurfaceLook::paint(srgb(20, 20, 21), 0.5, 0.0);
    *s.look_mut(Part::LampLight) = SurfaceLook::glow([1.0, 0.98, 0.95], 7.0);
    s
}

/// The style's cloth entry is its default cloth.
fn with_default_cloth(mut style: Style) -> Style {
    let color = cloth_color(style.default_cloth).expect("a known default cloth");
    *style.look_mut(Part::Cloth) = SurfaceLook::cloth(color);
    style
}

/// Every preset; the first is the default.
pub fn styles() -> Vec<Style> {
    [
        tournament(),
        black_ash_fluted(),
        anthracite_curved(),
        black_frame_v_legs(),
    ]
    .into_iter()
    .map(with_default_cloth)
    .collect()
}

/// The preset with this id.
pub fn find_style(id: &str) -> Option<Style> {
    styles().into_iter().find(|s| s.id == id)
}

/// The id of the default style.
pub const DEFAULT_STYLE: &str = "tournament";

/// The cloths a carom table can have: name and 8-bit sRGB color. Blue (tournament blue) is
/// the default of most styles.
pub const CLOTHS: [(&str, [u8; 3]); 3] = [
    ("blue", [18, 84, 168]),
    ("green", [24, 108, 54]),
    ("grey", [98, 104, 112]),
];

/// The default cloth.
pub const DEFAULT_CLOTH: &str = "blue";

/// A cloth's color (linear); `None` for an unknown name.
pub fn cloth_color(name: &str) -> Option<Rgb> {
    CLOTHS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, c)| srgb(c[0], c[1], c[2]))
}
