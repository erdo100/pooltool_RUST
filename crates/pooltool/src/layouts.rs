//! Port of pooltool/layouts.py
//!
//! Work package C11 (see `port/packages.md`).
//!
//! Functions and utilities for creating predetermined ball layouts: a
//! *blueprint* (a list of [`BallPos`], each placed relative to another position
//! or to a table anchor by a sequence of jumps), [`generate_layout`] (turns a
//! blueprint into balls on a table) and [`get_rack`] (the blueprint of every
//! game).
//!
//! Randomness (CONTRACT.md 5.5): [`generate_layout`] draws, per blueprint
//! entry and in this order, two numbers from numpy's legacy generator
//! ([`_wiggle`]), one `random.choice` from Python's generator, and (through
//! `Ball.create`) four numbers from numpy's generator for the orientation.
//! Python's `list(set_of_str)` order depends on string hashing; the port uses
//! the sorted order instead (D7), so a seeded rack matches the oracle in every
//! position and orientation, and in the ball id wherever only one id was
//! allowed.
//!
//! Python's `set[str]` is an `IndexSet<String>` here (CONTRACT.md 2.5); set
//! equality ignores the order, as in Python.
//!
//! Python's default arguments are written out: `Jump.LEFT()` is
//! `Jump::LEFT(1)`, `get_rack(.., spacing_factor=1e-3)` is
//! [`DEFAULT_SPACING_FACTOR`], and `**kwargs` of the rack functions is
//! [`LayoutKwargs`].

use std::f64::consts::PI;
use std::sync::Arc;

use crate::compat::py_random;
use crate::compat::{IndexMap, IndexSet};
use crate::error::{Error, Result};
use crate::game::datatypes::GameType;
use crate::objects::ball::datatypes::Ball;
use crate::objects::ball::params::BallParams;
use crate::objects::ball::sets::{BallSet, get_ballset};
use crate::objects::table::datatypes::Table;
use crate::ptmath::compat::random as np_random;

/// `spacing_factor` default of `generate_layout`, `get_rack` and the rack
/// functions.
pub const DEFAULT_SPACING_FACTOR: f64 = 1e-3;

/// `DEFAULT_STANDARD_BALLSET = get_ballset("pooltool_pocket")` (a module
/// constant in Python, evaluated at import).
pub fn default_standard_ballset() -> Result<BallSet> {
    get_ballset("pooltool_pocket")
}

/// `DEFAULT_SNOOKER_BALLSET = get_ballset("generic_snooker")`.
pub fn default_snooker_ballset() -> Result<BallSet> {
    get_ballset("generic_snooker")
}

/// `DEFAULT_THREECUSH_BALLSET = get_ballset("billiard")`.
pub fn default_threecush_ballset() -> Result<BallSet> {
    get_ballset("billiard")
}

/// `DEFAULT_SUMTOTHREE_BALLSET = None`.
pub fn default_sumtothree_ballset() -> Option<BallSet> {
    None
}

crate::str_enum! {
    /// Movement directions
    ///
    /// The diagonal positions are not true diagonals (45 degrees), but rather
    /// the diagonals seen when creating a triangular rack pattern (60
    /// degrees).
    pub enum Dir {
        LEFT = "left",
        RIGHT = "right",
        UP = "up",
        DOWN = "down",
        UPRIGHT = "upright",
        DOWNRIGHT = "downright",
        DOWNLEFT = "downleft",
        UPLEFT = "upleft",
    }
}

impl Dir {
    /// `Dir.translation_map`: the displacement of every direction in units of
    /// the ball radius, in upstream's insertion order.
    pub fn translation_map() -> IndexMap<Dir, (f64, f64)> {
        let mut map = IndexMap::new();
        map.insert(Dir::LEFT, Dir::LEFT.translation());
        map.insert(Dir::RIGHT, Dir::RIGHT.translation());
        map.insert(Dir::UP, Dir::UP.translation());
        map.insert(Dir::DOWN, Dir::DOWN.translation());
        map.insert(Dir::UPRIGHT, Dir::UPRIGHT.translation());
        map.insert(Dir::DOWNRIGHT, Dir::DOWNRIGHT.translation());
        map.insert(Dir::UPLEFT, Dir::UPLEFT.translation());
        map.insert(Dir::DOWNLEFT, Dir::DOWNLEFT.translation());
        map
    }

    /// `Dir.translation_map[self]`.
    pub fn translation(self) -> (f64, f64) {
        let a = 3.0f64.sqrt();
        match self {
            Dir::LEFT => (-2.0, 0.0),
            Dir::RIGHT => (2.0, 0.0),
            Dir::UP => (0.0, 2.0),
            Dir::DOWN => (0.0, -2.0),
            Dir::UPRIGHT => (1.0, a),
            Dir::DOWNRIGHT => (1.0, -a),
            Dir::UPLEFT => (-1.0, a),
            Dir::DOWNLEFT => (-1.0, -a),
        }
    }
}

/// `Translation = Dir | float`: a discrete direction, or an angle in radians
/// (0 = right, pi/2 = up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Translation {
    /// A direction.
    Dir(Dir),
    /// An angle in radians.
    Angle(f64),
}

impl From<Dir> for Translation {
    fn from(dir: Dir) -> Self {
        Translation::Dir(dir)
    }
}

impl From<f64> for Translation {
    fn from(radians: f64) -> Self {
        Translation::Angle(radians)
    }
}

/// `[x] * quantity`: a negative quantity gives an empty list.
fn repeat(translation: Translation, quantity: i64) -> Vec<Translation> {
    vec![translation; usize::try_from(quantity).unwrap_or(0)]
}

/// The jump constructors. Every constructor takes `quantity` (Python's default
/// is 1) and returns that many equal translations.
pub struct Jump;

impl Jump {
    /// `Jump.LEFT(quantity)`.
    pub fn LEFT(quantity: i64) -> Vec<Translation> {
        repeat(Translation::Dir(Dir::LEFT), quantity)
    }

    /// `Jump.RIGHT(quantity)`.
    pub fn RIGHT(quantity: i64) -> Vec<Translation> {
        repeat(Translation::Dir(Dir::RIGHT), quantity)
    }

    /// `Jump.UP(quantity)`.
    pub fn UP(quantity: i64) -> Vec<Translation> {
        repeat(Translation::Dir(Dir::UP), quantity)
    }

    /// `Jump.DOWN(quantity)`.
    pub fn DOWN(quantity: i64) -> Vec<Translation> {
        repeat(Translation::Dir(Dir::DOWN), quantity)
    }

    /// `Jump.UPLEFT(quantity)`.
    pub fn UPLEFT(quantity: i64) -> Vec<Translation> {
        repeat(Translation::Dir(Dir::UPLEFT), quantity)
    }

    /// `Jump.UPRIGHT(quantity)`.
    pub fn UPRIGHT(quantity: i64) -> Vec<Translation> {
        repeat(Translation::Dir(Dir::UPRIGHT), quantity)
    }

    /// `Jump.DOWNRIGHT(quantity)`.
    pub fn DOWNRIGHT(quantity: i64) -> Vec<Translation> {
        repeat(Translation::Dir(Dir::DOWNRIGHT), quantity)
    }

    /// `Jump.DOWNLEFT(quantity)`.
    pub fn DOWNLEFT(quantity: i64) -> Vec<Translation> {
        repeat(Translation::Dir(Dir::DOWNLEFT), quantity)
    }

    /// `Jump.ANGLE(degrees, quantity)`: `np.radians(degrees)`, which is
    /// `degrees * (pi / 180)`.
    pub fn ANGLE(degrees: f64, quantity: i64) -> Vec<Translation> {
        let radians = degrees * (PI / 180.0);
        repeat(Translation::Angle(radians), quantity)
    }

    /// `Jump.eval(translations, radius)`: the summed displacement `(dx, dy)`.
    pub fn eval(translations: &[Translation], radius: f64) -> (f64, f64) {
        let (mut dx, mut dy) = (0.0f64, 0.0f64);

        for translation in translations {
            let (i, j) = match translation {
                Translation::Dir(dir) => dir.translation(),
                Translation::Angle(angle) => (2.0 * angle.cos(), 2.0 * angle.sin()),
            };
            dx += i * radius;
            dy += j * radius;
        }

        (dx, dy)
    }
}

/// What a position is relative to: another [`Pos`], a [`BallPos`] (a `Pos`
/// subclass in Python), or a 2D table coordinate. Shared, as Python shares
/// the parent object.
#[derive(Debug, Clone, PartialEq)]
pub enum RelativeTo {
    /// A 2D table coordinate, normalized by the table's width and height.
    Anchor((f64, f64)),
    /// Another position.
    Pos(Arc<Pos>),
    /// Another ball position.
    BallPos(Arc<BallPos>),
}

impl From<(f64, f64)> for RelativeTo {
    fn from(anchor: (f64, f64)) -> Self {
        RelativeTo::Anchor(anchor)
    }
}

impl From<Pos> for RelativeTo {
    fn from(pos: Pos) -> Self {
        RelativeTo::Pos(Arc::new(pos))
    }
}

impl From<BallPos> for RelativeTo {
    fn from(pos: BallPos) -> Self {
        RelativeTo::BallPos(Arc::new(pos))
    }
}

impl From<Arc<Pos>> for RelativeTo {
    fn from(pos: Arc<Pos>) -> Self {
        RelativeTo::Pos(pos)
    }
}

impl From<Arc<BallPos>> for RelativeTo {
    fn from(pos: Arc<BallPos>) -> Self {
        RelativeTo::BallPos(pos)
    }
}

/// What `Pos` and `BallPos` have in common (`BallPos` subclasses `Pos`): a
/// sequence of translations and what they are relative to.
pub trait PosLike {
    /// The translations.
    fn loc(&self) -> &[Translation];
    /// What the translations are relative to.
    fn relative_to(&self) -> &RelativeTo;
}

/// Defines a position relative to another position, or a 2D table coordinate.
///
/// `loc` is a sequence of translations, each either a [`Dir`] for discrete
/// directions or an angle in radians (0 = right, pi/2 = up); use
/// `Jump::ANGLE(degrees, quantity)` for convenience. `relative_to` is what the
/// translation is with respect to: another position, or a 2D coordinate,
/// normalized by the table's width and height. The origin is the bottom-left
/// corner of the table, so `(0.0, 0.0)` is bottom-left and `(1.0, 1.0)` is top
/// right.
#[derive(Debug, Clone, PartialEq)]
pub struct Pos {
    /// A sequence of translations.
    pub loc: Vec<Translation>,
    /// What the translations are with respect to.
    pub relative_to: RelativeTo,
}

impl Pos {
    /// `Pos(loc, relative_to)`.
    pub fn new(loc: Vec<Translation>, relative_to: RelativeTo) -> Pos {
        Pos { loc, relative_to }
    }
}

impl PosLike for Pos {
    fn loc(&self) -> &[Translation] {
        &self.loc
    }

    fn relative_to(&self) -> &RelativeTo {
        &self.relative_to
    }
}

/// A subclass of [`Pos`] with ball id info: `ids` says which ball ids can
/// exist at the given position.
#[derive(Debug, Clone, PartialEq)]
pub struct BallPos {
    /// A sequence of translations.
    pub loc: Vec<Translation>,
    /// What the translations are with respect to.
    pub relative_to: RelativeTo,
    /// Which ball ids can exist at the given position.
    pub ids: IndexSet<String>,
}

impl BallPos {
    /// `BallPos(loc, relative_to, ids)`.
    pub fn new(loc: Vec<Translation>, relative_to: RelativeTo, ids: IndexSet<String>) -> BallPos {
        BallPos {
            loc,
            relative_to,
            ids,
        }
    }
}

impl PosLike for BallPos {
    fn loc(&self) -> &[Translation] {
        &self.loc
    }

    fn relative_to(&self) -> &RelativeTo {
        &self.relative_to
    }
}

/// `JumpSequence = list[tuple[list[Translation], set[str]]]`.
pub type JumpSequence = Vec<(Vec<Translation>, IndexSet<String>)>;

/// Define a blueprint with a seed ball position and a sequence of quantized
/// jumps: every entry is placed relative to the one before it.
pub fn ball_cluster_blueprint(seed: BallPos, jump_sequence: JumpSequence) -> Vec<BallPos> {
    let mut anchor = Arc::new(seed);
    let mut blueprint: Vec<BallPos> = vec![(*anchor).clone()];

    for (jump, ids) in jump_sequence {
        let next = BallPos::new(jump, RelativeTo::BallPos(Arc::clone(&anchor)), ids);
        anchor = Arc::new(next);
        blueprint.push((*anchor).clone());
    }

    blueprint
}

/// The union of the ids of every position.
pub fn _get_ball_ids(positions: &[BallPos]) -> IndexSet<String> {
    let mut ids = IndexSet::new();
    for pos in positions {
        ids.extend(pos.ids.iter().cloned());
    }
    ids
}

/// Traverse the position's parent hierarchy until the anchor is found: the
/// anchor, and the translations of the position followed by those of every
/// ancestor.
pub fn _get_anchor_translation<P: PosLike + ?Sized>(pos: &P) -> ((f64, f64), Vec<Translation>) {
    let mut translation_from_anchor: Vec<Translation> = pos.loc().to_vec();

    let mut parent = pos.relative_to();

    loop {
        match parent {
            RelativeTo::Anchor(anchor) => return (*anchor, translation_from_anchor),
            RelativeTo::Pos(p) => {
                translation_from_anchor.extend_from_slice(&p.loc);
                parent = &p.relative_to;
            }
            RelativeTo::BallPos(p) => {
                translation_from_anchor.extend_from_slice(&p.loc);
                parent = &p.relative_to;
            }
        }
    }
}

/// `np.random.seed(seed)`: an integer between 0 and 2**32 - 1.
fn seed_numpy(seed: i128) -> Result<()> {
    match u32::try_from(seed) {
        Ok(seed) => {
            np_random::seed(seed);
            Ok(())
        }
        Err(_) => Err(Error::Value("Seed must be between 0 and 2**32 - 1".into())),
    }
}

/// Generate Ball objects based on a given blueprint and table dimensions.
///
/// The function calculates the absolute position of each ball on the table
/// using the translations provided in the blueprint relative to table anchors.
/// It then randomly assigns ball IDs to each position, ensuring no ball ID is
/// used more than once.
///
/// * `blueprint`: a list of ball positions, which describe their location
///   relative to table anchors or other positions.
/// * `table`: the rack is created with respect to the table's dimensions
///   (normalized such that the bottom-left corner is `(0.0, 0.0)` and the
///   top-right corner is `(1.0, 1.0)`).
/// * `ball_params`: all balls are created with these (`None`: the default
///   `BallParams`).
/// * `spacing_factor`: each ball is allocated within a virtual radius
///   `(1 + spacing_factor) * R`, within which its position is determined
///   randomly. Setting this to 0 is not recommended.
/// * `seed`: seed for reproducibility: `random.seed(seed)` and
///   `np.random.seed(seed)`. Two random procedures are involved: the choice of
///   a ball id among several allowed ones, and the `spacing_factor`
///   perturbation.
///
/// `AssertionError` if the ball requirements of the blueprint are
/// unsatisfiable; `ValueError` for a seed outside `0..2**32` (after
/// `random.seed` has already run).
pub fn generate_layout(
    blueprint: &[BallPos],
    table: &Table,
    ballset: Option<BallSet>,
    ball_params: Option<BallParams>,
    spacing_factor: f64,
    seed: Option<i128>,
) -> Result<IndexMap<String, Ball>> {
    let ball_params = ball_params.unwrap_or_else(|| BallParams::default_for(GameType::EIGHTBALL));

    if let Some(seed) = seed {
        py_random::seed(seed);
        seed_numpy(seed)?;
    }

    let ball_radius = ball_params.R;
    let radius = ball_radius * (1.0 + spacing_factor);

    let mut balls: IndexMap<String, Ball> = IndexMap::new();

    let mut ball_ids = _get_ball_ids(blueprint);

    for ball in blueprint {
        let ((mut x, mut y), translation) = _get_anchor_translation(ball);

        x *= table.w()?;
        y *= table.l()?;

        let (dx, dy) = Jump::eval(&translation, radius);

        x += dx;
        y += dy;

        let (x, y) = _wiggle(x, y, ball_radius * spacing_factor);

        // Choose ball: Python's `list(remaining)` follows string hashing; the
        // port sorts (D7).
        let mut remaining: Vec<String> = ball_ids
            .iter()
            .filter(|id| ball.ids.contains(*id))
            .cloned()
            .collect();
        remaining.sort();

        if remaining.is_empty() {
            return Err(Error::Assertion(
                "Ball requirements of blueprint unsatisfiable".into(),
            ));
        }
        let ball_id = py_random::choice(&remaining)?;
        ball_ids.shift_remove(&ball_id);

        // Create ball (`BallParams(**attrs.asdict(ball_params))` validates).
        ball_params.validate()?;
        let created = Ball::create(&ball_id, Some([x, y]), ballset.clone(), ball_params);
        balls.insert(ball_id, created);
    }

    Ok(balls)
}

/// Two draws from numpy's global generator: a random direction and a random
/// distance of at most `spacer`.
pub fn _wiggle(x: f64, y: f64, spacer: f64) -> (f64, f64) {
    let ang = 2.0 * PI * np_random::rand();
    let rad = spacer * np_random::rand();

    (x + rad * ang.cos(), y + rad * ang.sin())
}

/// The keyword arguments the rack functions forward to [`generate_layout`]
/// (`**kwargs`): `spacing_factor` (default [`DEFAULT_SPACING_FACTOR`]) and
/// `seed`. [`get_rack`] only ever passes `spacing_factor`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LayoutKwargs {
    /// `spacing_factor=...`.
    pub spacing_factor: Option<f64>,
    /// `seed=...`.
    pub seed: Option<i128>,
}

impl LayoutKwargs {
    fn spacing_factor(&self) -> f64 {
        self.spacing_factor.unwrap_or(DEFAULT_SPACING_FACTOR)
    }
}

fn id_set(ids: &[&str]) -> IndexSet<String> {
    ids.iter().map(|id| id.to_string()).collect()
}

fn id_range(from: i64, to: i64) -> IndexSet<String> {
    (from..=to).map(|i| i.to_string()).collect()
}

/// No Python counterpart: the blueprint that [`_get_nine_ball_rack`] builds
/// inline (the diamond of nine balls and the cue ball).
pub fn nine_ball_blueprint() -> Vec<BallPos> {
    let others = id_range(2, 8);

    let mut blueprint = ball_cluster_blueprint(
        BallPos::new(vec![], (0.5, 0.75).into(), id_set(&["1"])),
        vec![
            // row 2
            (Jump::UPLEFT(1), others.clone()),
            (Jump::RIGHT(1), others.clone()),
            // row 3
            (Jump::UPRIGHT(1), others.clone()),
            (Jump::LEFT(1), id_set(&["9"])),
            (Jump::LEFT(1), others.clone()),
            // row 4
            (Jump::UPRIGHT(1), others.clone()),
            (Jump::RIGHT(1), others.clone()),
            // row 5
            (Jump::UPLEFT(1), others),
        ],
    );

    let cue = BallPos::new(vec![], (0.85, 0.23).into(), id_set(&["cue"]));
    blueprint.push(cue);
    blueprint
}

/// `_get_nine_ball_rack(table, ballset, ball_params, **kwargs)`.
pub fn _get_nine_ball_rack(
    table: &Table,
    ballset: Option<BallSet>,
    ball_params: Option<BallParams>,
    kwargs: LayoutKwargs,
) -> Result<IndexMap<String, Ball>> {
    let ball_params = ball_params.unwrap_or_else(|| BallParams::default_for(GameType::NINEBALL));

    let ballset = match ballset {
        Some(ballset) => Some(ballset),
        None => Some(default_standard_ballset()?),
    };

    generate_layout(
        &nine_ball_blueprint(),
        table,
        ballset,
        Some(ball_params),
        kwargs.spacing_factor(),
        kwargs.seed,
    )
}

/// No Python counterpart: the blueprint that [`_get_eight_ball_rack`] builds
/// inline (the triangle of fifteen balls and the cue ball).
pub fn eight_ball_blueprint() -> Vec<BallPos> {
    let stripes = id_range(9, 15);
    let solids = id_range(1, 7);

    let mut blueprint = ball_cluster_blueprint(
        BallPos::new(vec![], (0.5, 0.75).into(), solids.clone()),
        vec![
            // row 2
            (Jump::UPLEFT(1), stripes.clone()),
            (Jump::RIGHT(1), solids.clone()),
            // row 3
            (Jump::UPRIGHT(1), stripes.clone()),
            (Jump::LEFT(1), id_set(&["8"])),
            (Jump::LEFT(1), solids.clone()),
            // row 4
            (Jump::UPLEFT(1), stripes.clone()),
            (Jump::RIGHT(1), solids.clone()),
            (Jump::RIGHT(1), stripes.clone()),
            (Jump::RIGHT(1), solids.clone()),
            // row 5
            (Jump::UPRIGHT(1), stripes.clone()),
            (Jump::LEFT(1), solids.clone()),
            (Jump::LEFT(1), stripes.clone()),
            (Jump::LEFT(1), stripes),
            (Jump::LEFT(1), solids),
        ],
    );

    let cue = BallPos::new(vec![], (0.6, 0.23).into(), id_set(&["cue"]));
    blueprint.push(cue);
    blueprint
}

/// `_get_eight_ball_rack(table, ballset, ball_params, **kwargs)`.
///
/// Upstream quirk (Q-L1): `ball_params` is never forwarded to
/// `generate_layout`, so the balls always get the default `BallParams()`,
/// whatever the caller passes.
pub fn _get_eight_ball_rack(
    table: &Table,
    ballset: Option<BallSet>,
    ball_params: Option<BallParams>,
    kwargs: LayoutKwargs,
) -> Result<IndexMap<String, Ball>> {
    // Upstream computes this default and then drops it (Q-L1).
    let _ball_params = ball_params.unwrap_or_else(|| BallParams::default_for(GameType::EIGHTBALL));

    let ballset = match ballset {
        Some(ballset) => Some(ballset),
        None => Some(default_standard_ballset()?),
    };

    generate_layout(
        &eight_ball_blueprint(),
        table,
        ballset,
        None,
        kwargs.spacing_factor(),
        kwargs.seed,
    )
}

/// No Python counterpart: the blueprint that [`_get_three_cushion_rack`]
/// builds inline.
pub fn three_cushion_blueprint() -> Vec<BallPos> {
    let white = BallPos::new(
        vec![],
        (0.5 + 0.1825 / 1.42, 0.25).into(),
        id_set(&["white"]),
    );
    let yellow = BallPos::new(vec![], (0.5, 0.25).into(), id_set(&["yellow"]));
    let red = BallPos::new(vec![], (0.5, 0.75).into(), id_set(&["red"]));
    vec![white, yellow, red]
}

/// A three cushion starting position (white to break), based on
/// <https://www.3cushionbilliards.com/rules/106-official-us-billiard-association-rules-of-play>.
pub fn _get_three_cushion_rack(
    table: &Table,
    ballset: Option<BallSet>,
    ball_params: Option<BallParams>,
    kwargs: LayoutKwargs,
) -> Result<IndexMap<String, Ball>> {
    let ball_params =
        ball_params.unwrap_or_else(|| BallParams::default_for(GameType::THREECUSHION));

    let ballset = match ballset {
        Some(ballset) => Some(ballset),
        None => Some(default_threecush_ballset()?),
    };

    generate_layout(
        &three_cushion_blueprint(),
        table,
        ballset,
        Some(ball_params),
        kwargs.spacing_factor(),
        kwargs.seed,
    )
}

/// No Python counterpart: the blueprint that [`_get_sum_to_three_rack`] builds
/// inline.
pub fn sum_to_three_blueprint() -> Vec<BallPos> {
    let cue_ball = BallPos::new(vec![], (0.5, 0.25).into(), id_set(&["cue"]));
    let object_ball = BallPos::new(vec![], (0.5, 0.75).into(), id_set(&["object"]));
    vec![cue_ball, object_ball]
}

/// `_get_sum_to_three_rack(table, ballset, ball_params, **kwargs)`: borrows
/// the three-cushion ball params; no default ballset (`None`).
pub fn _get_sum_to_three_rack(
    table: &Table,
    ballset: Option<BallSet>,
    ball_params: Option<BallParams>,
    kwargs: LayoutKwargs,
) -> Result<IndexMap<String, Ball>> {
    // Borrow 3-cushion ball params
    let ball_params =
        ball_params.unwrap_or_else(|| BallParams::default_for(GameType::THREECUSHION));

    let ballset = match ballset {
        Some(ballset) => Some(ballset),
        None => default_sumtothree_ballset(),
    };

    generate_layout(
        &sum_to_three_blueprint(),
        table,
        ballset,
        Some(ball_params),
        kwargs.spacing_factor(),
        kwargs.seed,
    )
}

/// `snooker_color_locs`: the spots of the seven colors, in upstream's order
/// (white, yellow, green, brown, blue, black, pink).
pub fn snooker_color_locs() -> IndexMap<String, BallPos> {
    let spot = |color: &str, xy: (f64, f64)| {
        (
            color.to_string(),
            BallPos::new(vec![], xy.into(), id_set(&[color])),
        )
    };
    IndexMap::from_iter([
        spot("white", (7.0 / 12.0, 0.2045)),
        spot("yellow", (0.666, 0.2045)),
        spot("green", (0.333, 0.2045)),
        spot("brown", (0.5, 0.2045)),
        spot("blue", (0.5, 0.5)),
        spot("black", (0.5, 10.0 / 11.0)),
        spot("pink", (0.5, 0.75)),
    ])
}

/// No Python counterpart: the blueprint that [`_get_snooker_rack`] builds
/// inline (the fifteen reds and the seven colors). `AssertionError` if the
/// table has no length.
pub fn snooker_blueprint(
    table: &Table,
    ball_params: &BallParams,
    spacing_factor: f64,
) -> Result<Vec<BallPos>> {
    let red_ids: IndexSet<String> = (1..=15).map(|i| format!("red_{i:02}")).collect();

    let first_red_y = 0.75 + (2.0 * (spacing_factor + 1.0) * ball_params.R / table.l()?);

    let mut blueprint = ball_cluster_blueprint(
        BallPos::new(vec![], (0.5, first_red_y).into(), red_ids.clone()),
        vec![
            // row 2
            (Jump::UPLEFT(1), red_ids.clone()),
            (Jump::RIGHT(1), red_ids.clone()),
            // row 3
            (Jump::UPRIGHT(1), red_ids.clone()),
            (Jump::LEFT(1), red_ids.clone()),
            (Jump::LEFT(1), red_ids.clone()),
            // row 4
            (Jump::UPLEFT(1), red_ids.clone()),
            (Jump::RIGHT(1), red_ids.clone()),
            (Jump::RIGHT(1), red_ids.clone()),
            (Jump::RIGHT(1), red_ids.clone()),
            // row 5
            (Jump::UPRIGHT(1), red_ids.clone()),
            (Jump::LEFT(1), red_ids.clone()),
            (Jump::LEFT(1), red_ids.clone()),
            (Jump::LEFT(1), red_ids.clone()),
            (Jump::LEFT(1), red_ids),
        ],
    );

    blueprint.extend(snooker_color_locs().into_values());
    Ok(blueprint)
}

/// `_get_snooker_rack(table, ballset, ball_params, spacing_factor, **kwargs)`
/// (`spacing_factor` is `kwargs.spacing_factor`).
pub fn _get_snooker_rack(
    table: &Table,
    ballset: Option<BallSet>,
    ball_params: Option<BallParams>,
    kwargs: LayoutKwargs,
) -> Result<IndexMap<String, Ball>> {
    let ball_params = ball_params.unwrap_or_else(|| BallParams::default_for(GameType::SNOOKER));

    let ballset = match ballset {
        Some(ballset) => Some(ballset),
        None => Some(default_snooker_ballset()?),
    };

    let spacing_factor = kwargs.spacing_factor();
    let blueprint = snooker_blueprint(table, &ball_params, spacing_factor)?;

    generate_layout(
        &blueprint,
        table,
        ballset,
        Some(ball_params),
        spacing_factor,
        kwargs.seed,
    )
}

/// `GetRackProtocol`: `(table, ballset, ball_params, **kwargs) -> dict[str, Ball]`.
pub type GetRackProtocol =
    fn(&Table, Option<BallSet>, Option<BallParams>, LayoutKwargs) -> Result<IndexMap<String, Ball>>;

/// `_game_rack_map[game_type]`.
pub fn _game_rack_map(game_type: GameType) -> GetRackProtocol {
    match game_type {
        GameType::NINEBALL => _get_nine_ball_rack,
        GameType::EIGHTBALL => _get_eight_ball_rack,
        GameType::THREECUSHION => _get_three_cushion_rack,
        GameType::SNOOKER => _get_snooker_rack,
        GameType::SUMTOTHREE => _get_sum_to_three_rack,
    }
}

/// Generate a ball rack.
///
/// This function ultimately delegates to [`generate_layout`].
///
/// * `game_type`: determines what rack is returned.
/// * `table`: the rack is created with respect to the table's dimensions.
/// * `ball_params`: ball parameters that all balls will be created with
///   (`None`: the game's own; but see Q-L1 for eight ball).
/// * `ballset`: the ballset (`None`: the game's own).
/// * `spacing_factor`: see [`generate_layout`] (upstream's default is
///   [`DEFAULT_SPACING_FACTOR`]).
///
/// Returns a dictionary mapping ball IDs to their respective Ball objects,
/// with their absolute positions on the table.
pub fn get_rack(
    game_type: GameType,
    table: &Table,
    ball_params: Option<BallParams>,
    ballset: Option<BallSet>,
    spacing_factor: f64,
) -> Result<IndexMap<String, Ball>> {
    _game_rack_map(game_type)(
        table,
        ballset,
        ball_params,
        LayoutKwargs {
            spacing_factor: Some(spacing_factor),
            seed: None,
        },
    )
}
