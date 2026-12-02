//! Port of pooltool/ani/hud.py
//!
//! The head-up display: eight elements ([`HudElement`]) on top of the 3D scene,
//! updated by the task `update_hud`.
//!
//! | Python | Rust |
//! |---|---|
//! | the module singleton `hud = HUD()` | [`Hud`], kept in a slot of [`Global`](crate::globals::Global) ([`Hud::install`]); other modules reach it with `ctx.slot_scope::<Hud, _>(..)` |
//! | `Global.game` | [`set_game_access`] (the ruleset cannot sit in a slot, see [`GameAccess`]) |
//! | `BaseHUDElement` | the trait [`BaseHudElement`] (`init`, `show`, `hide`, `destroy`) |
//! | `hud.elements[HUDElement.x]` | [`Elements`], and [`Elements::get_mut`] for the dict lookup |
//! | `LerpFunc` of the log fade | [`Interval::lerp_func`](crate::panda::lerp::Interval::lerp_func) |
//!
//! Every method that touches nodes takes the [`Ctx`] (nodes, tasks and
//! intervals). Python exceptions are [`pooltool::error::Error`]s.
//!
//! # Quirks of the original, ported as they are
//!
//! * `hud.py:62`: the `hide` loop of `HUD.init` names the module global `hud`
//!   instead of `self`; the same object in practice, so `self` is used here.
//! * `hud.py:110-111`: `update_hud` shows the help hint again in every frame,
//!   also when there is no game, so `init(hide=[help_text])` hides the hint for
//!   one frame only.
//! * `hud.py:122-124`: the player texts are destroyed and built again in every
//!   frame; `Global.game.update_player_stats = False` sets an attribute nothing
//!   reads, so there is no counterpart.
//! * `hud.py:171-173,273-286,550-563`: `Help`, `PlayerStats` and `LogWindow` do
//!   not call `BaseHUDElement.__init__` and have no `dummy_right`;
//!   `BallInHand` makes one and removes it again in its own `init`.
//! * `hud.py:238-239`: the help row "Move ball" has an unclosed parenthesis.
//! * `hud.py:266-270`: `Help.toggle` flips the node, never `display`, so
//!   `Help.show` never shows the body.
//! * `hud.py:400`: `English.set` writes `(a,b)` without a space, the initial
//!   text is `(0.000, 0.000)`.
//! * `hud.py:429`: the arguments `min_strike` and `max_strike` of `Power` are
//!   unused; the constants of `ani/constants.py` count.
//! * `hud.py:546-547`: `Jack.destroy` removes the arc only; the cartoon goes
//!   with it because it hangs below the arc.
//! * `hud.py:686-688`: `BallInHand` resets its color to the active one when it
//!   hides, not the inactive one it started with.

use std::collections::VecDeque;

use bevy::prelude::*;

use pooltool::error::{Error, Result};
use pooltool::objects::ball::datatypes::Ball;
use pooltool::objects::ball::params::BallParams;
use pooltool::objects::cue::datatypes::{Cue, CueSpecs};
use pooltool::physics::utils::tip_center_offset;
use pooltool::ruleset::datatypes::{BallInHandOptions, Ruleset, RulesetBase};
use pooltool::str_enum;

use crate::constants::{MAX_STROKE_SPEED, MENU_TEXT_SCALE, MIN_STROKE_SPEED, logo_path, model_dir};
use crate::panda::Ctx;
use crate::panda::NodePath;
use crate::panda::gui2d::{
    CardMaker, ImageSource, OnscreenImage, OnscreenImageOptions, OnscreenText, OnscreenTextOptions,
};
use crate::panda::lerp::{self, Blend, Interval, IntervalId};
use crate::panda::nodepath::Transparency;
use crate::panda::task::{Task, TaskStatus};
use crate::panda::text::assembler::Alignment;
use crate::tasks;
use crate::utils::gui::{C, CL, CR, LR, align_to, custom_onscreen_text};

/// The name of the task that updates the HUD.
pub const UPDATE_HUD_TASK: &str = "update_hud";

/// The name of the task that pulses the "BALL IN HAND" text.
pub const BALL_IN_HAND_TASK: &str = "ball_in_hand_animation";

str_enum! {
    /// The elements of the HUD (`HUDElement`).
    pub enum HudElement {
        help_text = "help_text",
        logo = "logo",
        log_win = "log_win",
        english = "english",
        jack = "jack",
        power = "power",
        player_stats = "player_stats",
        ball_in_hand = "ball_in_hand",
    }
}

fn rgba(c: [f64; 4]) -> [f32; 4] {
    c.map(|v| v as f32)
}

fn text_options(
    text: &str,
    pos: (f64, f64),
    scale: f64,
    fg: [f64; 4],
    align: Alignment,
) -> OnscreenTextOptions {
    OnscreenTextOptions {
        text: text.to_string(),
        pos: (pos.0 as f32, pos.1 as f32),
        scale: Some((scale as f32, scale as f32)),
        fg: Some(rgba(fg)),
        align: Some(align),
        may_change: true,
        ..Default::default()
    }
}

/// `BaseHUDElement`: the four calls every element answers.
pub trait BaseHudElement {
    /// `init()`.
    fn init(&mut self, ctx: &mut Ctx) -> Result<()>;
    /// `show()`.
    fn show(&mut self, ctx: &mut Ctx);
    /// `hide()`.
    fn hide(&mut self, ctx: &mut Ctx);
    /// `destroy()`.
    fn destroy(&mut self, ctx: &mut Ctx);
}

/// `BaseHUDElement.__init__`: `dummy_right`, a node at (1.25, 0, 0) under `aspect2d`
/// that the elements on the right side of the window hang from.
fn make_dummy_right(ctx: &mut Ctx) -> NodePath {
    let aspect2d = ctx.global().aspect2d;
    let world = ctx.world();
    let dummy = aspect2d.attach_new_node(world, "right_panel_hud");
    dummy.set_pos(world, Vec3::new(1.25, 0.0, 0.0));
    dummy
}

/// `NodePath.wrtReparentTo(parent)`, with the matrix product in double precision.
///
/// The Panda original keeps the world transform; `NodePath::wrt_reparent_to` multiplies
/// the f32 matrices, which leaves 1e-5 of noise in a component that should be zero
/// when the parent is scaled 0.15 below a scale of 0.075 (the cue cartoon of the
/// jack), the size of the tolerance. The result here is the exact one.
fn wrt_reparent_to(world: &mut World, node: NodePath, parent: NodePath) {
    let local = parent.net_mat(world).as_dmat4().inverse() * node.net_mat(world).as_dmat4();
    node.reparent_to(world, parent);
    node.set_mat(world, local.as_mat4());
}

fn image(
    ctx: &mut Ctx,
    path: std::path::PathBuf,
    parent: NodePath,
    pos: Option<Vec3>,
    scale: Vec3,
) -> Result<OnscreenImage> {
    let img = OnscreenImage::new(
        ctx.world(),
        ImageSource::File(path),
        OnscreenImageOptions {
            pos,
            scale: Some(scale),
            parent: Some(parent),
            ..Default::default()
        },
    )?;
    img.set_transparency(ctx.world(), Transparency::Alpha);
    Ok(img)
}

// ---------------------------------------------------------------------------
// HUD
// ---------------------------------------------------------------------------

/// The eight elements, in the order of the dict of `HUD.init`.
pub struct Elements {
    pub help_text: Help,
    pub logo: Logo,
    pub log_win: LogWindow,
    pub english: English,
    pub jack: Jack,
    pub power: Power,
    pub player_stats: PlayerStats,
    pub ball_in_hand: BallInHand,
}

impl Elements {
    /// `self.elements[element]`.
    pub fn get_mut(&mut self, element: HudElement) -> &mut dyn BaseHudElement {
        match element {
            HudElement::help_text => &mut self.help_text,
            HudElement::logo => &mut self.logo,
            HudElement::log_win => &mut self.log_win,
            HudElement::english => &mut self.english,
            HudElement::jack => &mut self.jack,
            HudElement::power => &mut self.power,
            HudElement::player_stats => &mut self.player_stats,
            HudElement::ball_in_hand => &mut self.ball_in_hand,
        }
    }
}

/// `HUD`.
#[derive(Default)]
pub struct Hud {
    /// `elements`: `None` until the first `init`; kept after `destroy`.
    pub elements: Option<Elements>,
    /// `initialized`.
    pub initialized: bool,
}

impl Hud {
    /// `HUD()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// The module singleton `hud = HUD()`: puts a fresh [`Hud`] into its slot of
    /// [`Global`](crate::globals::Global) unless one is there.
    pub fn install(ctx: &mut Ctx) {
        let mut global = ctx.global();
        if global.get::<Hud>().is_none() {
            global.register(Hud::new());
        }
    }

    /// `init(hide)`: builds all elements (the constructors first, then every
    /// `init`), hides the requested ones, and starts the task `update_hud`.
    pub fn init(&mut self, ctx: &mut Ctx, hide: Option<&[HudElement]>) -> Result<()> {
        let hide = hide.unwrap_or(&[]);

        self.elements = Some(Elements {
            help_text: Help::new(),
            logo: Logo::new(ctx)?,
            log_win: LogWindow::new(),
            english: English::new(ctx)?,
            jack: Jack::new(ctx)?,
            power: Power::new(ctx),
            player_stats: PlayerStats::new(),
            ball_in_hand: BallInHand::new(ctx),
        });
        let elements = self.elements.as_mut().expect("just set");

        for element in HudElement::ALL {
            elements.get_mut(*element).init(ctx)?;
        }

        for element in hide {
            elements.get_mut(*element).hide(ctx);
        }

        self.initialized = true;
        tasks::add(ctx, UPDATE_HUD_TASK, |ctx, _task| {
            let result = ctx.slot_scope::<Hud, _>(|ctx, hud| hud.update_hud(ctx));
            if let Some(Err(e)) = result {
                panic!("{e}");
            }
            TaskStatus::Cont
        });
        Ok(())
    }

    /// `destroy()`.
    pub fn destroy(&mut self, ctx: &mut Ctx) {
        if !self.initialized {
            return;
        }

        if let Some(elements) = self.elements.as_mut() {
            for element in HudElement::ALL {
                elements.get_mut(*element).destroy(ctx);
            }
        }

        self.initialized = false;
        tasks::remove(ctx, UPDATE_HUD_TASK);
    }

    /// `toggle_help()`: does nothing before `init`.
    pub fn toggle_help(&mut self, ctx: &mut Ctx) {
        if !self.initialized {
            return;
        }
        if let Some(elements) = self.elements.as_mut() {
            elements.help_text.toggle(ctx);
        }
    }

    /// `update_cue(cue, cue_ball)`: english, jack and power follow the cue.
    /// Returns silently if the HUD is not initialized.
    pub fn update_cue(&mut self, ctx: &mut Ctx, cue: &Cue, cue_ball: Option<&Ball>) -> Result<()> {
        if !self.initialized {
            return Ok(());
        }
        let elements = self.elements.as_mut().expect("initialized");

        if let Some(ball) = cue_ball {
            let [tip_offset_a, tip_offset_b] =
                tip_center_offset(&[cue.a, cue.b], cue.specs.tip_radius, ball.params.R)?;
            elements
                .english
                .set_tip_center(ctx, tip_offset_a, tip_offset_b);
            elements.english.set_shaft_to_ball_diameter_ratio(
                ctx,
                cue.specs.shaft_radius_at_tip / ball.params.R,
            );
        }

        elements.english.set(ctx, cue.a, cue.b);
        elements.jack.set(ctx, cue.theta);
        elements.power.set(ctx, cue.V0);
        Ok(())
    }

    /// `update_hud(task)`: the body of the task `update_hud`.
    pub fn update_hud(&mut self, ctx: &mut Ctx) -> Result<()> {
        if has_game() {
            self.update_log_window(ctx)?;
            self.update_player_stats(ctx)?;
            self.update_ball_in_hand(ctx)?;
        }

        let elements = self.elements.as_mut().expect("the task runs after init");
        let hint = elements
            .help_text
            .help_hint
            .expect("the help is initialized");
        if hint.is_hidden(ctx.world()) {
            hint.show(ctx.world());
        }
        Ok(())
    }

    /// `update_ball_in_hand()`.
    pub fn update_ball_in_hand(&mut self, ctx: &mut Ctx) -> Result<()> {
        let elements = self.elements.as_mut().expect("initialized");
        with_game(ctx, |ctx, game| {
            elements
                .ball_in_hand
                .update(ctx, game.base().shot_constraints.ball_in_hand);
        })
    }

    /// `update_player_stats()`.
    pub fn update_player_stats(&mut self, ctx: &mut Ctx) -> Result<()> {
        let elements = self.elements.as_mut().expect("initialized");
        with_game(ctx, |ctx, game| {
            elements.player_stats.update(ctx, game.base());
        })
    }

    /// `update_log_window()`: sends the new, not quiet messages of the game log
    /// to the log window.
    pub fn update_log_window(&mut self, ctx: &mut Ctx) -> Result<()> {
        let elements = self.elements.as_mut().expect("initialized");
        with_game(ctx, |ctx, game| {
            let log = &mut game.base_mut().log;
            if !log.update {
                return Ok(());
            }

            for msg in log.msgs.iter_mut() {
                if msg.broadcast {
                    continue;
                }
                if !msg.quiet {
                    let color = elements.log_win.color(&msg.sentiment)?;
                    elements.log_win.broadcast_msg(
                        ctx,
                        &format!("({}) {}", msg.elapsed, msg.msg),
                        Some(color),
                    );
                    msg.broadcast = true;
                }
            }

            log.update = false;
            Ok(())
        })?
    }
}

/// How the HUD reaches `Global.game`: calls the closure with the game, or with
/// `None` when no game is attached.
///
/// `Global.game` is a `Box<dyn Ruleset>`, which cannot sit in a slot of
/// [`Global`](crate::globals::Global) (slots need `Send + Sync`, the trait has no such
/// supertrait). The owner of the game (`animate.rs`, package G16, keeps it in a
/// thread-local) installs its accessor once with [`set_game_access`]; until then the
/// HUD sees no game.
pub type GameAccess = fn(&mut dyn FnMut(Option<&mut (dyn Ruleset + 'static)>));

thread_local! {
    static GAME_ACCESS: std::cell::Cell<Option<GameAccess>> = const { std::cell::Cell::new(None) };
}

/// Installs the accessor of `Global.game` for this thread (the one that runs the
/// GUI: all of it runs in one exclusive system).
pub fn set_game_access(access: GameAccess) {
    GAME_ACCESS.with(|a| a.set(Some(access)));
}

/// `Global.game is not None`.
pub fn has_game() -> bool {
    let mut present = false;
    if let Some(access) = GAME_ACCESS.with(|a| a.get()) {
        access(&mut |game| present = game.is_some());
    }
    present
}

/// Runs `f` with `Global.game`. Python raises `AttributeError` for
/// `None.<attribute>` when there is no game.
fn with_game<R>(ctx: &mut Ctx, f: impl FnOnce(&mut Ctx, &mut dyn Ruleset) -> R) -> Result<R> {
    let mut f = Some(f);
    let mut result = None;
    if let Some(access) = GAME_ACCESS.with(|a| a.get()) {
        access(&mut |game| {
            if let (Some(game), Some(f)) = (game, f.take()) {
                result = Some(f(ctx, game));
            }
        });
    }
    result.ok_or_else(|| {
        Error::Attribute("'NoneType' object has no attribute 'shot_constraints'".to_string())
    })
}

// ---------------------------------------------------------------------------
// Help
// ---------------------------------------------------------------------------

/// The rows of the help text: the text and whether it is a title.
pub const HELP_ROWS: [(&str, bool); 27] = [
    ("Exit", true),
    ("Leave - [escape]", false),
    ("Camera controls", true),
    ("Rotate - [mouse]", false),
    ("Pan - [hold v + mouse]", false),
    ("Zoom - [hold left-click + mouse]", false),
    ("Aim controls", true),
    ("Enter aim mode - [a]", false),
    ("Apply english - [hold e + mouse]", false),
    ("Elevate cue - [hold b + mouse]", false),
    ("Adjust power - [hold x + mouse]", false),
    ("Precise aiming - [hold f + mouse]", false),
    ("Raise head - [hold t + mouse]", false),
    ("Shot controls", true),
    ("Stroke - [hold s] (move mouse down then up)", false),
    ("Take next shot - [a]", false),
    ("Undo shot - [z]", false),
    ("Replay shot - [r]", false),
    ("Pause shot - [space]", false),
    ("Rewind - [hold left-arrow] (must be paused)", false),
    ("Fast forward - [hold right-arrow] (must be paused)", false),
    ("Slow down - [down-arrow]", false),
    ("Speed up - [up-arrow]", false),
    ("Situational controls (not always active)", true),
    (
        "Call shot - [hold c] (mouse, click to confirm ball, mouse, click to confirm pocket)",
        false,
    ),
    // upstream bug: the parenthesis is never closed (hud.py:238-239)
    (
        "Move ball - [hold g] (mouse, click confirm ball, mouse, click to confirm move",
        false,
    ),
    (
        "Cue different ball - [hold q] (mouse, click to confirm)",
        false,
    ),
];

/// `Help`: the hint "Press 'h' to toggle help" and the help text.
pub struct Help {
    /// `row_num`: not reset by `init`.
    pub row_num: u32,
    /// `help_hint` (Python: absent before `init` and after `destroy`).
    pub help_hint: Option<OnscreenText>,
    /// `help_node`.
    pub help_node: Option<NodePath>,
    /// `display`: always false after `init`.
    pub display: bool,
}

impl Help {
    /// `Help()`: does not call `BaseHUDElement.__init__`.
    pub fn new() -> Self {
        Self {
            row_num: 0,
            help_hint: None,
            help_node: None,
            display: false,
        }
    }

    fn add(&mut self, ctx: &mut Ctx, msg: &str, title: bool) {
        let pos = 0.06 * f64::from(self.row_num);
        let node = self.help_node.expect("created by init");
        // Python creates the text under `a2dTopLeft` and then `reparentTo`s it,
        // which keeps the local transform: it ends up below `help_node` with
        // the position and scale of the text itself.
        let options = OnscreenTextOptions {
            parent: Some(node),
            ..text_options(
                msg,
                (if title { -1.55 } else { -1.45 }, 0.85 - pos),
                if title {
                    MENU_TEXT_SCALE
                } else {
                    0.7 * MENU_TEXT_SCALE
                },
                [1.0, 1.0, 1.0, 1.0],
                Alignment::Left,
            )
        };
        custom_onscreen_text(ctx.world(), None, options);
        self.row_num += 1;
    }

    /// `toggle()`: flips the hidden state of the body (not `display`).
    pub fn toggle(&mut self, ctx: &mut Ctx) {
        let node = self.help_node.expect("initialized");
        if node.is_hidden(ctx.world()) {
            node.show(ctx.world());
        } else {
            node.hide(ctx.world());
        }
    }
}

impl Default for Help {
    fn default() -> Self {
        Self::new()
    }
}

impl BaseHudElement for Help {
    fn init(&mut self, ctx: &mut Ctx) -> Result<()> {
        self.destroy(ctx);

        let aspect2d = ctx.global().aspect2d;
        let hint = custom_onscreen_text(
            ctx.world(),
            Some("LABTSECS"),
            OnscreenTextOptions {
                parent: Some(aspect2d),
                ..text_options(
                    "Press 'h' to toggle help",
                    (-1.55, 0.93),
                    MENU_TEXT_SCALE * 0.9,
                    [1.0, 1.0, 1.0, 1.0],
                    Alignment::Left,
                )
            },
        );
        self.help_hint = Some(hint);
        self.help_node = Some(aspect2d.attach_new_node(ctx.world(), "help"));

        for (msg, title) in HELP_ROWS {
            self.add(ctx, msg, title);
        }

        self.display = false;
        hint.hide(ctx.world());
        self.help_node.expect("set above").hide(ctx.world());
        Ok(())
    }

    fn destroy(&mut self, ctx: &mut Ctx) {
        if let Some(hint) = self.help_hint.take() {
            hint.remove_node(ctx.world());
        }
        if let Some(node) = self.help_node.take() {
            node.remove_node(ctx.world());
        }
    }

    fn show(&mut self, ctx: &mut Ctx) {
        self.help_hint.expect("initialized").show(ctx.world());
        if self.display {
            self.help_node.expect("initialized").show(ctx.world());
        }
    }

    fn hide(&mut self, ctx: &mut Ctx) {
        self.help_node.expect("initialized").hide(ctx.world());
        self.help_hint.expect("initialized").hide(ctx.world());
    }
}

// ---------------------------------------------------------------------------
// PlayerStats
// ---------------------------------------------------------------------------

/// `PlayerStats`: one line per player at the upper right, the active one larger
/// and green.
pub struct PlayerStats {
    pub top_spot: f64,
    pub spacer: f64,
    pub scale1: f64,
    pub scale2: f64,
    pub on_screen: Vec<OnscreenText>,
    /// `colors["inactive"]`.
    pub inactive: [f64; 4],
    /// `colors["active"]`.
    pub active: [f64; 4],
}

impl PlayerStats {
    /// `PlayerStats()`: does not call `BaseHUDElement.__init__`.
    pub fn new() -> Self {
        Self {
            top_spot: -0.18,
            spacer: 0.05,
            scale1: 0.06,
            scale2: 0.05,
            on_screen: Vec::new(),
            inactive: [1.0, 1.0, 1.0, 1.0],
            active: [0.5, 1.0, 0.5, 1.0],
        }
    }

    /// `init_text_object(i, msg, color, is_active)`.
    pub fn init_text_object(
        &self,
        ctx: &mut Ctx,
        i: usize,
        msg: &str,
        color: [f64; 4],
        is_active: bool,
    ) -> OnscreenText {
        let scale = if is_active { self.scale1 } else { self.scale2 };
        let vertical_position = self.top_spot - self.spacer * i as f64;
        custom_onscreen_text(
            ctx.world(),
            None,
            text_options(
                msg,
                (1.55, vertical_position),
                scale,
                color,
                Alignment::Right,
            ),
        )
    }

    /// `update(game)`: rebuilds the texts (every frame).
    pub fn update(&mut self, ctx: &mut Ctx, game: &RulesetBase) {
        // `self.init()`
        self.destroy(ctx);
        self.on_screen = Vec::new();

        for (i, player) in game.players.iter().enumerate() {
            let msg = format!("{}: {}", player.name, game.score.get(&player.name));
            let is_active = i == game.active_idx;
            let color = if is_active {
                self.active
            } else {
                self.inactive
            };
            let text = self.init_text_object(ctx, i, &msg, color, is_active);
            self.on_screen.push(text);
        }
    }
}

impl Default for PlayerStats {
    fn default() -> Self {
        Self::new()
    }
}

impl BaseHudElement for PlayerStats {
    fn init(&mut self, ctx: &mut Ctx) -> Result<()> {
        self.destroy(ctx);
        self.on_screen = Vec::new();
        Ok(())
    }

    /// Deletes the on screen text nodes.
    fn destroy(&mut self, ctx: &mut Ctx) {
        while let Some(text) = self.on_screen.pop() {
            text.remove_node(ctx.world());
        }
    }

    fn show(&mut self, ctx: &mut Ctx) {
        for text in &self.on_screen {
            text.show(ctx.world());
        }
    }

    fn hide(&mut self, ctx: &mut Ctx) {
        for text in &self.on_screen {
            text.hide(ctx.world());
        }
    }
}

// ---------------------------------------------------------------------------
// Logo
// ---------------------------------------------------------------------------

/// `Logo`: the pooltool logo at the upper right (in `render2d`).
pub struct Logo {
    pub dummy_right: NodePath,
    pub img: OnscreenImage,
}

impl Logo {
    /// `Logo()`.
    pub fn new(ctx: &mut Ctx) -> Result<Self> {
        let dummy_right = make_dummy_right(ctx);
        let render2d = ctx.global().render2d;
        let path = logo_path("pt_smaller").expect("a known logo");
        let img = image(
            ctx,
            path,
            render2d,
            Some(Vec3::new(0.94, 0.0, 0.89)),
            Vec3::new((0.08 * 0.49) as f32, 1.0, 0.08),
        )?;
        Ok(Self { dummy_right, img })
    }
}

impl BaseHudElement for Logo {
    fn init(&mut self, ctx: &mut Ctx) -> Result<()> {
        self.show(ctx);
        Ok(())
    }

    fn show(&mut self, ctx: &mut Ctx) {
        self.img.show(ctx.world());
    }

    fn hide(&mut self, ctx: &mut Ctx) {
        self.img.hide(ctx.world());
    }

    fn destroy(&mut self, ctx: &mut Ctx) {
        self.img.remove_node(ctx.world());
        self.dummy_right.remove_node(ctx.world());
    }
}

// ---------------------------------------------------------------------------
// English
// ---------------------------------------------------------------------------

/// `English`: the ball with the tip outline and the crosshairs, below it the
/// numbers.
pub struct English {
    pub dummy_right: NodePath,
    pub text_scale: f64,
    pub ball_scale: f64,
    pub text_color: [f64; 4],
    pub circle: OnscreenImage,
    pub tip_circle: OnscreenImage,
    pub crosshairs: OnscreenImage,
    pub text: OnscreenText,
}

impl English {
    /// `English()`.
    pub fn new(ctx: &mut Ctx) -> Result<Self> {
        let dummy_right = make_dummy_right(ctx);
        let dir = model_dir().join("hud").join("english");
        let text_scale = 0.2;
        let ball_scale = 0.15;
        let text_color = [1.0, 1.0, 1.0, 1.0];

        let circle = image(
            ctx,
            dir.join("circle.png"),
            dummy_right,
            None,
            Vec3::splat(ball_scale as f32),
        )?;
        align_to(ctx.world(), circle.np, dummy_right, CL, Some(C), (0.0, 0.0))
            .unwrap_or_else(|e| panic!("{e}"));
        circle.set_z(ctx.world(), -0.65);

        let ratio = CueSpecs::default().shaft_radius_at_tip / BallParams::default().R;
        let tip_circle = image(
            ctx,
            dir.join("tip-outline.png"),
            circle.np,
            None,
            Vec3::splat(ratio as f32),
        )?;

        let crosshairs = image(
            ctx,
            dir.join("crosshairs.png"),
            circle.np,
            Some(Vec3::ZERO),
            Vec3::splat(0.14),
        )?;

        let text = custom_onscreen_text(
            ctx.world(),
            None,
            OnscreenTextOptions {
                parent: Some(circle.np),
                ..text_options(
                    "(0.000, 0.000)",
                    (0.0, -1.25),
                    text_scale,
                    text_color,
                    Alignment::Center,
                )
            },
        );

        Ok(Self {
            dummy_right,
            text_scale,
            ball_scale,
            text_color,
            circle,
            tip_circle,
            crosshairs,
            text,
        })
    }

    /// `set(a, b)`.
    pub fn set(&mut self, ctx: &mut Ctx, a: f64, b: f64) {
        self.crosshairs
            .set_pos(ctx.world(), Vec3::new(-a as f32, 0.0, b as f32));
        self.text.set_text(ctx.world(), &format!("({a:.3},{b:.3})"));
    }

    /// `set_shaft_to_ball_diameter_ratio(ratio)`.
    pub fn set_shaft_to_ball_diameter_ratio(&mut self, ctx: &mut Ctx, ratio: f64) {
        self.tip_circle.set_scale_all(ctx.world(), ratio as f32);
    }

    /// `set_tip_center(a, b)`.
    pub fn set_tip_center(&mut self, ctx: &mut Ctx, a: f64, b: f64) {
        self.tip_circle
            .set_pos(ctx.world(), Vec3::new(-a as f32, 0.0, b as f32));
    }
}

impl BaseHudElement for English {
    fn init(&mut self, ctx: &mut Ctx) -> Result<()> {
        self.show(ctx);
        Ok(())
    }

    fn show(&mut self, ctx: &mut Ctx) {
        self.circle.show(ctx.world());
    }

    fn hide(&mut self, ctx: &mut Ctx) {
        self.circle.hide(ctx.world());
    }

    fn destroy(&mut self, ctx: &mut Ctx) {
        self.circle.remove_node(ctx.world());
        self.dummy_right.remove_node(ctx.world());
    }
}

// ---------------------------------------------------------------------------
// Power
// ---------------------------------------------------------------------------

/// `Power`: the bar of the strike speed. A `NodePath` named `powerbar` in
/// Python; `np` here.
pub struct Power {
    pub dummy_right: NodePath,
    pub np: NodePath,
    pub text_scale: f64,
    pub text_color: [f64; 4],
    pub fg: NodePath,
    pub bg: NodePath,
    pub text: OnscreenText,
}

impl Power {
    /// `Power()`. (The arguments `min_strike` and `max_strike` of Python are
    /// unused and left out.)
    pub fn new(ctx: &mut Ctx) -> Self {
        let dummy_right = make_dummy_right(ctx);
        let text_scale = 0.11;
        let text_color = [1.0, 1.0, 1.0, 1.0];

        let np = dummy_right.attach_new_node(ctx.world(), "powerbar");

        let mut cmfg = CardMaker::new("fg");
        cmfg.set_frame(0.0, 1.0, -0.04, 0.04);
        let fg = cmfg.generate(ctx.world());
        fg.reparent_to(ctx.world(), np);

        let mut cmbg = CardMaker::new("bg");
        cmbg.set_frame(-1.0, 0.0, -0.04, 0.04);
        let bg = cmbg.generate(ctx.world());
        bg.reparent_to(ctx.world(), np);
        bg.set_pos(ctx.world(), Vec3::new(1.0, 0.0, 0.0));

        fg.set_color(ctx.world(), Vec4::new(1.0, 0.0, 0.0, 1.0));
        bg.set_color(ctx.world(), Vec4::new(0.5, 0.5, 0.5, 1.0));

        np.set_scale_all(ctx.world(), 0.3);

        let start_value = 2.0;
        let text = custom_onscreen_text(
            ctx.world(),
            None,
            OnscreenTextOptions {
                parent: Some(np),
                ..text_options(
                    &format!("{start_value:.2} m/s"),
                    (0.0, 0.0),
                    text_scale,
                    text_color,
                    Alignment::Center,
                )
            },
        );
        text.set_text_pos(ctx.world(), 0.5, -0.15);
        np.set_pos(ctx.world(), Vec3::new(0.0, 0.0, -0.9));

        let mut power = Self {
            dummy_right,
            np,
            text_scale,
            text_color,
            fg,
            bg,
            text,
        };
        power.set(ctx, start_value);
        power
    }

    /// `set(V0)`.
    pub fn set(&mut self, ctx: &mut Ctx, v0: f64) {
        self.text.set_text(ctx.world(), &format!("{v0:.2} m/s"));

        let value = (v0 - MIN_STROKE_SPEED) / (MAX_STROKE_SPEED - MIN_STROKE_SPEED);
        let value = value.max(0.0);
        let value = value.min(1.0);
        self.fg
            .set_scale(ctx.world(), Vec3::new(value as f32, 1.0, 1.0));
        self.bg
            .set_scale(ctx.world(), Vec3::new((1.0 - value) as f32, 1.0, 1.0));
    }
}

impl BaseHudElement for Power {
    fn init(&mut self, ctx: &mut Ctx) -> Result<()> {
        self.show(ctx);
        Ok(())
    }

    /// Inherited from `NodePath`.
    fn show(&mut self, ctx: &mut Ctx) {
        self.np.show(ctx.world());
    }

    /// Inherited from `NodePath`.
    fn hide(&mut self, ctx: &mut Ctx) {
        self.np.hide(ctx.world());
    }

    fn destroy(&mut self, ctx: &mut Ctx) {
        self.np.remove_node(ctx.world());
        self.dummy_right.remove_node(ctx.world());
    }
}

// ---------------------------------------------------------------------------
// Jack
// ---------------------------------------------------------------------------

/// `Jack`: the cue and the arc of its elevation.
pub struct Jack {
    pub dummy_right: NodePath,
    pub text_scale: f64,
    pub text_color: [f64; 4],
    pub arc: OnscreenImage,
    pub cue_cartoon: OnscreenImage,
    pub rotational_point: OnscreenImage,
    pub text: OnscreenText,
}

impl Jack {
    /// `Jack()`.
    pub fn new(ctx: &mut Ctx) -> Result<Self> {
        let dummy_right = make_dummy_right(ctx);
        let dir = model_dir().join("hud").join("jack");
        let text_scale = 0.4;
        let text_color = [1.0, 1.0, 1.0, 1.0];
        let aspect2d = ctx.global().aspect2d;

        let arc = image(
            ctx,
            dir.join("arc.png"),
            aspect2d,
            Some(Vec3::new(1.4, 0.0, -0.45)),
            Vec3::splat(0.075),
        )?;

        let cue_cartoon = image(
            ctx,
            dir.join("cue.png"),
            aspect2d,
            Some(Vec3::ZERO),
            Vec3::new(0.15, 1.0, 0.01),
        )?;
        align_to(
            ctx.world(),
            cue_cartoon.np,
            dummy_right,
            CL,
            Some(C),
            (0.0, 0.0),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        cue_cartoon.set_z(ctx.world(), -0.40);

        align_to(
            ctx.world(),
            arc.np,
            cue_cartoon.np,
            LR,
            Some(CR),
            (0.0, 0.0),
        )
        .unwrap_or_else(|e| panic!("{e}"));

        let rotational_point = image(
            ctx,
            model_dir().join("hud").join("english").join("circle.png"),
            arc.np,
            None,
            Vec3::splat(0.15),
        )?;
        align_to(
            ctx.world(),
            rotational_point.np,
            arc.np,
            C,
            Some(LR),
            (0.0, 0.0),
        )
        .unwrap_or_else(|e| panic!("{e}"));

        wrt_reparent_to(ctx.world(), cue_cartoon.np, rotational_point.np);

        let text = custom_onscreen_text(
            ctx.world(),
            None,
            OnscreenTextOptions {
                parent: Some(arc.np),
                ..text_options(
                    "0.00 deg",
                    (-1.0, -1.4),
                    text_scale,
                    text_color,
                    Alignment::Center,
                )
            },
        );

        Ok(Self {
            dummy_right,
            text_scale,
            text_color,
            arc,
            cue_cartoon,
            rotational_point,
            text,
        })
    }

    /// `set(theta)`.
    pub fn set(&mut self, ctx: &mut Ctx, theta: f64) {
        self.text.set_text(ctx.world(), &format!("{theta:.2} deg"));
        self.rotational_point.set_r(ctx.world(), theta as f32);
    }
}

impl BaseHudElement for Jack {
    fn init(&mut self, ctx: &mut Ctx) -> Result<()> {
        self.show(ctx);
        Ok(())
    }

    fn show(&mut self, ctx: &mut Ctx) {
        self.arc.show(ctx.world());
        self.cue_cartoon.show(ctx.world());
    }

    fn hide(&mut self, ctx: &mut Ctx) {
        self.arc.hide(ctx.world());
        self.cue_cartoon.hide(ctx.world());
    }

    fn destroy(&mut self, ctx: &mut Ctx) {
        self.arc.remove_node(ctx.world());
        self.dummy_right.remove_node(ctx.world());
    }
}

// ---------------------------------------------------------------------------
// LogWindow
// ---------------------------------------------------------------------------

/// `LogWindow`: the last ten messages of the game at the lower left, new ones
/// at the bottom, fading in.
pub struct LogWindow {
    pub top_spot: f64,
    pub spacer: f64,
    /// Scale of the latest message.
    pub scale1: f64,
    pub scale2: f64,
    /// `on_screen`: the newest message first.
    pub on_screen: VecDeque<OnscreenText>,
    pub on_screen_max: usize,
    /// `fades`: the running (or finished) fade-in of a message.
    pub fades: Vec<(NodePath, IntervalId)>,
}

impl LogWindow {
    /// `LogWindow()`: does not call `BaseHUDElement.__init__`.
    pub fn new() -> Self {
        Self {
            top_spot: -0.95,
            spacer: 0.05,
            scale1: 0.04,
            scale2: 0.04,
            on_screen: VecDeque::new(),
            on_screen_max: 10,
            fades: Vec::new(),
        }
    }

    /// `colors[sentiment]`; `KeyError` for any other word than `bad`, `neutral`
    /// and `good`.
    pub fn color(&self, sentiment: &str) -> Result<[f64; 4]> {
        match sentiment {
            "bad" => Ok([0.8, 0.2, 0.2, 1.0]),
            "neutral" => Ok([0.4, 0.7, 0.9, 1.0]),
            "good" => Ok([0.2, 0.8, 0.2, 1.0]),
            other => Err(Error::Key(format!("'{other}'"))),
        }
    }

    /// `init_text_object(i, msg, color)`; the color defaults to `neutral`.
    pub fn init_text_object(
        &self,
        ctx: &mut Ctx,
        i: usize,
        msg: &str,
        color: Option<[f64; 4]>,
    ) -> OnscreenText {
        let color = color.unwrap_or([0.4, 0.7, 0.9, 1.0]);
        custom_onscreen_text(
            ctx.world(),
            None,
            text_options(
                msg,
                (-1.55, self.top_spot + self.spacer * i as f64),
                self.scale1,
                color,
                Alignment::Left,
            ),
        )
    }

    /// `_remove_message(on_screen_text)`: stops the fade-in, then removes the node.
    pub fn _remove_message(&mut self, ctx: &mut Ctx, on_screen_text: OnscreenText) {
        if let Some(pos) = self
            .fades
            .iter()
            .position(|(np, _)| *np == on_screen_text.np)
        {
            let (_, fade) = self.fades.remove(pos);
            lerp::pause(ctx, fade);
            ctx.runtime().intervals.remove(fade);
        }
        on_screen_text.remove_node(ctx.world());
    }

    /// `broadcast_msg(msg, color)`.
    pub fn broadcast_msg(&mut self, ctx: &mut Ctx, msg: &str, color: Option<[f64; 4]>) {
        if self.on_screen.len() >= self.on_screen_max
            && let Some(oldest) = self.on_screen.pop_back()
        {
            self._remove_message(ctx, oldest);
        }

        // Add the new message to the screen and set its alpha scale to 0 to make
        // it invisible
        let new_message = self.init_text_object(ctx, 0, msg, color);
        new_message.set_alpha_scale(ctx.world(), 0.0);
        self.on_screen.push_front(new_message);

        // Update positions of existing messages without animating
        for (i, on_screen_text) in self.on_screen.iter().enumerate() {
            on_screen_text.set_text_pos(
                ctx.world(),
                -1.55,
                (self.top_spot + self.spacer * i as f64) as f32,
            );
            let scale = if i == 0 { self.scale1 } else { self.scale2 } as f32;
            on_screen_text.set_text_scale(ctx.world(), scale, scale);
        }

        // Animate the alpha scale of the new message to fade in: from 0
        // (completely transparent) to 1 (completely opaque) in 0.6 seconds.
        let target = new_message.np;
        let fade_in = Interval::lerp_func(
            move |ctx, alpha| target.set_alpha_scale(ctx.world(), alpha as f32),
            0.0,
            1.0,
            0.6,
            Blend::NoBlend,
        );
        let id = ctx.runtime().intervals.add(fade_in);
        self.fades.push((target, id));
        lerp::start(ctx, id);
    }
}

impl Default for LogWindow {
    fn default() -> Self {
        Self::new()
    }
}

impl BaseHudElement for LogWindow {
    fn init(&mut self, ctx: &mut Ctx) -> Result<()> {
        self.destroy(ctx);
        self.on_screen = VecDeque::new();
        self.on_screen_max = 10;
        for i in 0..self.on_screen_max {
            let text = self.init_text_object(ctx, i, "", None);
            self.on_screen.push_back(text);
        }
        Ok(())
    }

    /// Deletes the on screen text nodes, stopping any fade still running on them.
    fn destroy(&mut self, ctx: &mut Ctx) {
        while let Some(text) = self.on_screen.pop_back() {
            self._remove_message(ctx, text);
        }
    }

    fn show(&mut self, ctx: &mut Ctx) {
        for text in &self.on_screen {
            text.show(ctx.world());
        }
    }

    fn hide(&mut self, ctx: &mut Ctx) {
        for text in &self.on_screen {
            text.hide(ctx.world());
        }
    }
}

// ---------------------------------------------------------------------------
// BallInHand
// ---------------------------------------------------------------------------

/// `BallInHand`: the pulsing text "BALL IN HAND" while the player may place the
/// cue ball.
pub struct BallInHand {
    pub dummy_right: NodePath,
    pub vertical_position: f64,
    pub text_scale: f64,
    /// Green when active.
    pub active_color: [f64; 4],
    /// Gray when inactive.
    pub inactive_color: [f64; 4],
    pub text: Option<OnscreenText>,
    pub visible: bool,
    pub animation_active: bool,
    /// Cycles per second.
    pub glow_frequency: f64,
    pub glow_min: f64,
    pub glow_max: f64,
    pub scale_min: f64,
    pub scale_max: f64,
}

impl BallInHand {
    /// `BallInHand()`.
    pub fn new(ctx: &mut Ctx) -> Self {
        Self {
            dummy_right: make_dummy_right(ctx),
            vertical_position: -0.09,
            text_scale: 0.05,
            active_color: [0.5, 1.0, 0.5, 1.0],
            inactive_color: [0.5, 0.5, 0.5, 0.6],
            text: None,
            visible: false,
            animation_active: false,
            glow_frequency: 1.0,
            glow_min: 0.7,
            glow_max: 1.0,
            scale_min: 1.0,
            scale_max: 1.02,
        }
    }

    /// `update(ball_in_hand_option)`: shows or hides the text (every frame).
    pub fn update(&mut self, ctx: &mut Ctx, ball_in_hand_option: BallInHandOptions) {
        let text = self.text.expect("initialized");
        if ball_in_hand_option != BallInHandOptions::NONE {
            text.show(ctx.world());
            self.visible = true;

            // Start animation if not already active
            if !self.animation_active {
                tasks::add(ctx, BALL_IN_HAND_TASK, |ctx, task| {
                    ctx.slot_scope::<Hud, _>(|ctx, hud| match hud.elements.as_mut() {
                        Some(elements) => elements.ball_in_hand.animate_glow(ctx, task),
                        None => TaskStatus::Done,
                    })
                    .unwrap_or(TaskStatus::Done)
                });
                self.animation_active = true;
            }
        } else {
            // When ball in hand is not active, hide the text and stop animation
            text.hide(ctx.world());
            self.visible = false;

            if self.animation_active {
                tasks::remove(ctx, BALL_IN_HAND_TASK);
                self.animation_active = false;
                // Reset visual properties
                text.set_fg(ctx.world(), rgba(self.active_color));
                let s = self.text_scale as f32;
                text.set_text_scale(ctx.world(), s, s);
            }
        }
    }

    /// `animate_glow(task)`: the pulsing glow.
    pub fn animate_glow(&mut self, ctx: &mut Ctx, task: &Task) -> TaskStatus {
        if !self.visible {
            return TaskStatus::Done;
        }
        let text = self.text.expect("initialized");

        // Calculate phase based on time
        let phase = task.time * self.glow_frequency * 2.0 * std::f64::consts::PI;

        // Sine wave oscillation between min and max values
        let alpha_factor =
            self.glow_min + (self.glow_max - self.glow_min) * 0.5 * (1.0 + phase.sin());
        let scale_factor =
            self.scale_min + (self.scale_max - self.scale_min) * 0.5 * (1.0 + phase.sin());

        // Apply color with varying alpha
        let [r, g, b, _] = self.active_color;
        text.set_fg(ctx.world(), rgba([r, g, b, alpha_factor]));

        // Apply scaling
        let s = (self.text_scale * scale_factor) as f32;
        text.set_text_scale(ctx.world(), s, s);

        TaskStatus::Cont
    }
}

impl BaseHudElement for BallInHand {
    fn init(&mut self, ctx: &mut Ctx) -> Result<()> {
        self.destroy(ctx);

        // Create text display for ball in hand status
        let text = custom_onscreen_text(
            ctx.world(),
            None,
            text_options(
                "BALL IN HAND",
                (1.55, self.vertical_position),
                self.text_scale,
                self.inactive_color,
                Alignment::Right,
            ),
        );
        text.hide(ctx.world()); // Initially hidden
        self.text = Some(text);
        Ok(())
    }

    fn show(&mut self, ctx: &mut Ctx) {
        if self.visible {
            self.text.expect("initialized").show(ctx.world());
        }
    }

    fn hide(&mut self, ctx: &mut Ctx) {
        self.text.expect("initialized").hide(ctx.world());
    }

    fn destroy(&mut self, ctx: &mut Ctx) {
        if self.animation_active {
            tasks::remove(ctx, BALL_IN_HAND_TASK);
            self.animation_active = false;
        }

        if let Some(text) = self.text.take() {
            text.remove_node(ctx.world());
        }

        self.dummy_right.remove_node(ctx.world());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_rows_are_the_python_rows() {
        assert_eq!(HELP_ROWS.len(), 27);
        assert_eq!(HELP_ROWS.iter().filter(|(_, title)| *title).count(), 5);
        assert!(HELP_ROWS[25].0.ends_with("click to confirm move"));
    }

    #[test]
    fn hud_elements_in_declaration_order() {
        let names: Vec<_> = HudElement::ALL.iter().map(|e| e.value()).collect();
        assert_eq!(
            names,
            [
                "help_text",
                "logo",
                "log_win",
                "english",
                "jack",
                "power",
                "player_stats",
                "ball_in_hand"
            ]
        );
    }

    #[test]
    fn python_float_format_rounds_like_rust() {
        // f"{x:.3f}" of values on both sides of a tie, and negative zero
        assert_eq!(format!("{:.3}", 0.0625_f64), "0.062");
        assert_eq!(format!("{:.3}", -0.0_f64), "-0.000");
        assert_eq!(format!("{:.2}", 0.125_f64), "0.12");
        assert_eq!(format!("{:.2}", 3.456_f64), "3.46");
    }
}
