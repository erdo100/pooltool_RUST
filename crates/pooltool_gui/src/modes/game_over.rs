//! Port of pooltool/ani/modes/game_over.py
//!
//! The game over screen: a title with the winner and a table of points per
//! player. The mode has no task; `escape` only sets `quit` and nobody consumes it.
//! Quirk Q-GU12 (trace `game_over`): the real game never shows this mode as the
//! current one, the overlay appears over the aim mode and is never hidden. That
//! comes from `ShotMode.exit` (G15) and the manager, not from this file.

use std::any::Any;

use super::datatypes::{BaseMode, Mode, ModeArgs, ModeBase, Overlay};
use crate::action::Action;
use crate::mouse::MouseMode;
use crate::panda::Ctx;
use crate::panda::gui2d::{OnscreenText, OnscreenTextOptions, TextStyle};
use crate::utils::gui::custom_onscreen_text;

/// `GameOverMode.default_keymap`.
pub const DEFAULT_KEYMAP: &[(Action, bool)] = &[(Action::quit, false)];

pub const COL_SPACING: f32 = 0.25;
pub const ROW_SPACING: f32 = 0.04;
pub const STAT_FONT_SIZE: f32 = 0.04;
pub const LEFT_MOST: f32 = -0.33;
pub const TOP_MOST: f32 = 0.4;

/// One `CustomOnscreenText(text, style=1, fg=white, shadow=(0, 0, 0, 0.5), pos, scale)`.
#[derive(Debug, Clone, PartialEq)]
pub struct StatText {
    pub key: String,
    pub text: String,
    pub pos: [f32; 2],
    pub scale: f32,
}

/// What `render_game_over_screen` builds, before any widget exists.
#[derive(Debug, Clone, PartialEq)]
pub struct GameOverLayout {
    pub title: String,
    /// `"stat_names"` first, then one per player, in seating order.
    pub texts: Vec<StatText>,
}

/// The title and the texts: `winner` is `shot_info.winner.name`, `scores` the
/// players in seating order with their points.
pub fn game_over_layout(winner: Option<&str>, scores: &[(String, i64)]) -> GameOverLayout {
    let title = match winner {
        Some(name) => format!("Game over! {name} wins!"),
        None => "Game over! Tie game!".to_string(),
    };
    let mut texts = vec![StatText {
        key: "stat_names".to_string(),
        text: "Points\n".to_string(),
        pos: [LEFT_MOST, TOP_MOST - ROW_SPACING],
        scale: STAT_FONT_SIZE,
    }];
    for (i, (name, points)) in scores.iter().enumerate() {
        texts.push(StatText {
            key: name.clone(),
            text: format!("{name}\n{points}"),
            pos: [LEFT_MOST + COL_SPACING * (i as f32 + 1.0), TOP_MOST],
            scale: STAT_FONT_SIZE,
        });
    }
    GameOverLayout { title, texts }
}

/// What the screen reads of `Global.game`: `shot_info.winner.name` and the
/// players with `score[player.name]`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GameSummary {
    pub winner: Option<String>,
    pub scores: Vec<(String, i64)>,
}

/// `Global.game` as far as this mode needs it.
///
/// PREWORK(G12): needs G16 (and G11): `Box<dyn Ruleset>` is not `Send + Sync`,
/// so it cannot be a slot of `Global` as it is; the real agent reads whatever
/// slot G16 registers for the game (`game.base().shot_info()` for the winner,
/// `game.base().players` and `game.base().score.get(name)` for the points) and
/// builds the summary from it. Until then the summary is a slot of its own.
pub fn read_game(ctx: &mut Ctx) -> GameSummary {
    ctx.global()
        .get::<GameSummary>()
        .cloned()
        .expect("Global.game has not been registered")
}

/// `GameOverMode`.
pub struct GameOverMode {
    base: ModeBase,
    /// `self.game_over_menu` (`del` in `exit`).
    pub game_over_menu: Option<Overlay>,
    /// `self.text`: the shown texts (`del` in `exit`).
    pub text: Vec<StatText>,
    /// The onscreen texts built from `text`.
    pub texts: Vec<OnscreenText>,
}

impl GameOverMode {
    pub fn new(_ctx: &mut Ctx) -> Self {
        Self {
            base: ModeBase::new(Mode::game_over, DEFAULT_KEYMAP).expect("non-empty keymap"),
            game_over_menu: None,
            text: Vec::new(),
            texts: Vec::new(),
        }
    }

    /// The factory for `all_modes`.
    pub fn factory(ctx: &mut Ctx) -> Box<dyn BaseMode> {
        Box::new(Self::new(ctx))
    }

    /// `render_game_over_screen()`.
    fn render_game_over_screen(&mut self, ctx: &mut Ctx) {
        let summary = read_game(ctx);
        let (winner, scores) = (summary.winner, summary.scores);
        let layout = game_over_layout(winner.as_deref(), &scores);

        let mut overlay = Overlay::new(ctx, &layout.title, [0.0, 0.0, 0.0, 0.5], [0.0, 0.0, 0.55]);
        overlay.show(ctx);
        self.game_over_menu = Some(overlay);

        // One text per entry of `layout.texts` with style 1, fg (1, 1, 1, 1),
        // shadow (0, 0, 0, 0.5), at `pos` and `scale`.
        for entry in &layout.texts {
            let text = custom_onscreen_text(
                ctx.world(),
                None,
                OnscreenTextOptions {
                    text: entry.text.clone(),
                    style: TextStyle::Plain,
                    fg: Some([1.0, 1.0, 1.0, 1.0]),
                    shadow: Some([0.0, 0.0, 0.0, 0.5]),
                    pos: (entry.pos[0], entry.pos[1]),
                    scale: Some((entry.scale, entry.scale)),
                    ..Default::default()
                },
            );
            self.texts.push(text);
        }
        self.text = layout.texts;
    }
}

impl BaseMode for GameOverMode {
    fn base(&self) -> &ModeBase {
        &self.base
    }

    fn enter(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        ctx.global().mouse.mode(MouseMode::ABSOLUTE);

        self.base
            .register_keymap_event(ctx, "escape", Action::quit, true);
        self.render_game_over_screen(ctx);
    }

    fn exit(&mut self, ctx: &mut Ctx, _args: ModeArgs) {
        if let Some(mut menu) = self.game_over_menu.take() {
            menu.hide(ctx);
        }
        for text in self.texts.drain(..) {
            text.np.hide(ctx.world());
        }
        self.text.clear();
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_of_a_win_and_a_tie() {
        let scores = vec![("Player 1".to_string(), 3), ("Player 2".to_string(), 0)];
        let layout = game_over_layout(Some("Player 1"), &scores);
        assert_eq!(layout.title, "Game over! Player 1 wins!");
        assert_eq!(layout.texts.len(), 3);
        assert_eq!(layout.texts[0].key, "stat_names");
        assert_eq!(layout.texts[0].text, "Points\n");
        assert!((layout.texts[0].pos[1] - 0.36).abs() < 1e-6);
        assert_eq!(layout.texts[1].text, "Player 1\n3");
        assert!((layout.texts[1].pos[0] - (-0.08)).abs() < 1e-6);
        assert!((layout.texts[2].pos[0] - 0.17).abs() < 1e-6);
        assert_eq!(
            game_over_layout(None, &scores).title,
            "Game over! Tie game!"
        );
    }
}
