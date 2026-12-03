//! Port of pooltool/system/render.py
//!
//! The rendered counterparts of a system's objects.
//!
//! The histories the balls are animated from are derived from the system by
//! [`SystemRender::resample`] and kept on the ball renders. Nothing here writes to the
//! system.
//!
//! # What differs from Python
//!
//! * **The system is a copy.** Python's `SystemRender` holds the `System` of the
//!   multisystem, and its ball and cue renders hold the system's balls and cue; the Rust
//!   one holds a clone made by [`SystemRender::from_system`] and the renders hold copies
//!   of their objects. The scene brings all of them up to date
//!   ([`SystemRender::set_system`]) when the multisystem's system changes, and
//!   [`SystemRender::pose_cue`] reads the cue of the system.
//! * **The table box is an argument.** `resample` reads it from
//!   `TableRender.bounding_box()`, which loads the table model and needs the world;
//!   [`SystemRender::resample`] does that and calls [`SystemRender::resample_in`], which
//!   takes the box (the numeric part, testable without a window,
//!   `fixtures/g11/off_table_shots.json`).

use bevy::prelude::*;
use pooltool::compat::IndexMap;
use pooltool::evolution::continuous::continuize_ball;
use pooltool::objects::ball::datatypes::BallHistory;
use pooltool::system::datatypes::System;

use crate::objects::ball::render::BallRender;
use crate::objects::cue::render::CueRender;
use crate::objects::datatypes::RenderError;
use crate::objects::table::render::TableRender;
use crate::off_table;
use crate::table_box::TableBox;
use pooltool::config::Settings;

/// `SystemRender`: the rendered counterparts of a system's objects.
#[derive(Debug)]
pub struct SystemRender {
    /// `system`: the system rendered (a copy, see the module docs).
    pub system: System,
    /// `balls`: one render per ball, by id.
    pub balls: IndexMap<String, BallRender>,
    /// `table`.
    pub table: TableRender,
    /// `cue`.
    pub cue: CueRender,
}

impl SystemRender {
    /// `SystemRender.from_system(system)`.
    pub fn from_system(system: &System) -> Self {
        Self {
            system: system.clone(),
            balls: system
                .balls
                .iter()
                .map(|(ball_id, ball)| (ball_id.clone(), BallRender::new(ball)))
                .collect(),
            table: TableRender::new(&system.table),
            cue: CueRender::new(&system.cue),
        }
    }

    /// Replaces the system by the multisystem's current one: the copies of its balls and
    /// of its cue in the renders follow (the render objects and their nodes stay).
    pub fn set_system(&mut self, system: &System) {
        self.system = system.clone();
        for (ball_id, ball_render) in self.balls.iter_mut() {
            if let Some(ball) = system.balls.get(ball_id) {
                ball_render.set_ball(ball);
            }
        }
        self.cue.set_cue(&system.cue);
    }

    /// `place_balls_initially()`: put each rendered ball at the start of its render
    /// history, if it has one.
    pub fn place_balls_initially(&self, world: &mut World) -> Result<(), RenderError> {
        for ball_render in self.balls.values() {
            if !ball_render.history.empty() {
                ball_render.set_render_state_from_history(world, 0)?;
            }
        }
        Ok(())
    }

    /// `pose_cue()`: point the cue at its ball as the system's cue state describes.
    ///
    /// The cue is placed at the ball's rendered position, so place the balls first.
    /// Python's cue render shares the cue of the system; the copy it holds here is
    /// brought up to date first.
    pub fn pose_cue(&mut self, world: &mut World) -> Result<(), RenderError> {
        self.cue.set_cue(&self.system.cue);
        if !self.cue.has_focus {
            let ball_render = self
                .balls
                .get(&self.system.cue.cue_ball_id)
                .ok_or_else(|| {
                    RenderError::Core(pooltool::error::Error::Key(format!(
                        "'{}'",
                        self.system.cue.cue_ball_id
                    )))
                })?;
            self.cue.init_focus(world, ball_render)?;
        }
        self.cue.set_render_state_as_object_state(world)
    }

    /// `resample(dt)`: derive each ball's render history from the system, one state every
    /// `dt`.
    ///
    /// A ball that left the table during the shot has its frozen off-table states
    /// replaced by the animated tail of [`crate::off_table`]. An unsimulated system
    /// leaves every ball with an empty history.
    pub fn resample(
        &mut self,
        world: &mut World,
        settings: &Settings,
        dt: f64,
    ) -> Result<(), RenderError> {
        let box_ = self.table.bounding_box(world, settings)?;
        self.resample_in(&box_, dt)
    }

    /// `resample(dt)` for a known table box (`self.table.bounding_box()`).
    pub fn resample_in(&mut self, box_: &TableBox, dt: f64) -> Result<(), RenderError> {
        let simulated = self.system.simulated();
        for (ball_id, ball_render) in self.balls.iter_mut() {
            if !simulated {
                ball_render.set_history(BallHistory::new(), box_, None)?;
                continue;
            }

            let ball = &self.system.balls[ball_id];
            let mut history = continuize_ball(ball, dt)?;
            let crossing = off_table::crossing_event(&self.system, ball_id);
            let mut left_table_at = None;
            if let Some(crossing) = crossing {
                history = off_table::with_tail(
                    &history,
                    &off_table::exit_state(crossing)?,
                    &ball.params,
                    box_,
                    dt,
                )?;
                left_table_at = Some(crossing.time);
            }
            ball_render.set_history(history, box_, left_table_at)?;
        }
        Ok(())
    }
}
