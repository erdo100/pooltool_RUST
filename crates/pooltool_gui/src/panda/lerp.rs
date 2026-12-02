//! No Python original (Panda3D `direct.interval`).
//!
//! The short UI animations of pooltool: `LerpFunc(func, fromData, toData,
//! duration, blendType)` (HUD fades, call-shot ball highlight), grouped with
//! `Parallel`, and the interval verbs `start()`, `loop()`, `pause()`,
//! `resume()`, `finish()`. Shot playback does not use this module (it is a
//! pure function of time, `port/gui.md` section 1); `Sequence` and `Wait` are here
//! because the same interval manager runs them.
//!
//! Measured on Panda3D (`fixtures/gui/g01/intervals.json`):
//!
//! * `start()` remembers the frame time; the functions are not called yet. The
//!   `ivalLoop` task (sort 20) steps every playing interval once per frame with
//!   `t = frame time - start time`, so the first call, at local time 0, comes in
//!   the frame of `start()` when it was called before the frame, and a step at
//!   the time of the previous step does nothing.
//! * When `t` reaches the duration, the interval calls its functions with the
//!   end values once (`finalize`) and stops playing. `Parallel` stops with its
//!   longest child, children that are done are not called again; `Sequence`
//!   starts a child at its offset with the *actual* local time (no call at 0
//!   if the frame lands later).
//! * `loop()` plays again from the start: when `t >= duration` it calls the end
//!   values and the start time moves forward by one duration (so the phase of
//!   the cycles stays, and a slow frame needs one frame per cycle).
//! * `pause()` keeps the local time of the last step. `resume()` continues from
//!   it; the next step calls the functions at that time again. `finish()` calls
//!   the end values at once.
//! * Blends: `noBlend` t; `easeIn` `(3t^2 - t^3) / 2`; `easeOut`
//!   `1 - easeIn(1 - t)`; `easeInOut` `3t^2 - 2t^3`.

use super::Ctx;

/// `blendType` of a lerp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Blend {
    /// `"noBlend"` (the default of `LerpFunc`).
    #[default]
    NoBlend,
    EaseIn,
    EaseOut,
    EaseInOut,
}

impl Blend {
    /// `blendType` strings of the Python code.
    pub fn from_name(name: &str) -> Option<Blend> {
        match name {
            "noBlend" => Some(Blend::NoBlend),
            "easeIn" => Some(Blend::EaseIn),
            "easeOut" => Some(Blend::EaseOut),
            "easeInOut" => Some(Blend::EaseInOut),
            _ => None,
        }
    }

    /// The blend function on t in [0, 1].
    pub fn apply(self, t: f64) -> f64 {
        match self {
            Blend::NoBlend => t,
            Blend::EaseIn => (3.0 * t * t - t * t * t) / 2.0,
            Blend::EaseOut => {
                let u = 1.0 - t;
                1.0 - (3.0 * u * u - u * u * u) / 2.0
            }
            Blend::EaseInOut => t * t * (3.0 - 2.0 * t),
        }
    }
}

/// The function of a `LerpFunc`: receives the blended value.
pub type LerpCallback = Box<dyn FnMut(&mut Ctx, f64) + Send + Sync>;

/// Progress of a `LerpFunc` (internal).
#[derive(Debug, Clone, Copy, PartialEq)]
#[doc(hidden)]
pub enum LeafState {
    Initial,
    Active,
    Final,
}

/// An interval: the building blocks of pooltool's UI animations.
pub enum Interval {
    /// `LerpFunc(func, fromData, toData, duration, blendType)`.
    LerpFunc {
        func: LerpCallback,
        from: f64,
        to: f64,
        duration: f64,
        blend: Blend,
        state: LeafState,
        last_t: f64,
    },
    /// `Wait(duration)`.
    Wait { duration: f64 },
    /// `Parallel(*children)`.
    Parallel(Vec<Interval>),
    /// `Sequence(*children)`.
    Sequence(Vec<Interval>),
}

impl Interval {
    /// `LerpFunc(func, fromData, toData, duration, blendType)`.
    pub fn lerp_func(
        func: impl FnMut(&mut Ctx, f64) + Send + Sync + 'static,
        from: f64,
        to: f64,
        duration: f64,
        blend: Blend,
    ) -> Self {
        Interval::LerpFunc {
            func: Box::new(func),
            from,
            to,
            duration,
            blend,
            state: LeafState::Initial,
            last_t: f64::NAN,
        }
    }

    /// `Wait(duration)`.
    pub fn wait(duration: f64) -> Self {
        Interval::Wait { duration }
    }

    /// `Parallel(*children)`.
    pub fn parallel(children: Vec<Interval>) -> Self {
        Interval::Parallel(children)
    }

    /// `Sequence(*children)`.
    pub fn sequence(children: Vec<Interval>) -> Self {
        Interval::Sequence(children)
    }

    /// `getDuration()`.
    pub fn duration(&self) -> f64 {
        match self {
            Interval::LerpFunc { duration, .. } | Interval::Wait { duration } => *duration,
            Interval::Parallel(children) => {
                children.iter().map(Interval::duration).fold(0.0, f64::max)
            }
            Interval::Sequence(children) => children.iter().map(Interval::duration).sum(),
        }
    }

    fn reset(&mut self) {
        match self {
            Interval::LerpFunc { state, last_t, .. } => {
                *state = LeafState::Initial;
                *last_t = f64::NAN;
            }
            Interval::Wait { .. } => {}
            Interval::Parallel(c) | Interval::Sequence(c) => c.iter_mut().for_each(Interval::reset),
        }
    }

    /// Calls the functions for local time `t` (`force`: even when `t` is the
    /// time of the previous call).
    fn step(&mut self, ctx: &mut Ctx, t: f64, force: bool) {
        match self {
            Interval::LerpFunc {
                func,
                from,
                to,
                duration,
                blend,
                state,
                last_t,
            } => {
                if *state == LeafState::Final {
                    return;
                }
                if t >= *duration {
                    *state = LeafState::Final;
                    func(ctx, *to);
                } else if force || *state == LeafState::Initial || t != *last_t {
                    *state = LeafState::Active;
                    *last_t = t;
                    let delta = blend.apply(t / *duration);
                    func(ctx, *from + (*to - *from) * delta);
                }
            }
            Interval::Wait { .. } => {}
            Interval::Parallel(children) => {
                for child in children {
                    child.step(ctx, t, force);
                }
            }
            Interval::Sequence(children) => {
                let mut offset = 0.0;
                for child in children {
                    if t >= offset {
                        child.step(ctx, t - offset, force);
                    }
                    offset += child.duration();
                }
            }
        }
    }

    /// Calls the end values of everything that has not finished.
    fn finalize(&mut self, ctx: &mut Ctx) {
        match self {
            Interval::LerpFunc {
                func, to, state, ..
            } => {
                if *state != LeafState::Final {
                    *state = LeafState::Final;
                    func(ctx, *to);
                }
            }
            Interval::Wait { .. } => {}
            Interval::Parallel(c) | Interval::Sequence(c) => {
                c.iter_mut().for_each(|i| i.finalize(ctx))
            }
        }
    }
}

/// Handle of an interval in the manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IntervalId(u64);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Play {
    Stopped,
    /// `curr_t` is the local time of the last step (what `pause` keeps).
    Playing {
        start_time: f64,
        looping: bool,
        curr_t: f64,
        /// The next step is the first after `start` or `resume`: it calls the functions even at an unchanged time.
        fresh: bool,
    },
    Paused {
        t: f64,
        looping: bool,
    },
}

struct Slot {
    id: IntervalId,
    /// Taken out while it runs.
    interval: Option<Interval>,
    play: Play,
}

/// `CIntervalManager`.
#[derive(Default)]
pub struct IntervalMgr {
    slots: Vec<Slot>,
    next_id: u64,
}

impl IntervalMgr {
    /// Hands an interval to the manager (it does not play yet).
    pub fn add(&mut self, interval: Interval) -> IntervalId {
        self.next_id += 1;
        let id = IntervalId(self.next_id);
        self.slots.push(Slot {
            id,
            interval: Some(interval),
            play: Play::Stopped,
        });
        id
    }

    /// Drops an interval (Python: the object goes away).
    pub fn remove(&mut self, id: IntervalId) {
        self.slots.retain(|s| s.id != id);
    }

    /// `isPlaying()`.
    pub fn is_playing(&self, id: IntervalId) -> bool {
        self.slots
            .iter()
            .find(|s| s.id == id)
            .is_some_and(|s| matches!(s.play, Play::Playing { .. }))
    }

    fn slot(&mut self, id: IntervalId) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|s| s.id == id)
    }
}

fn take(ctx: &mut Ctx, id: IntervalId) -> Option<(Interval, Play)> {
    let mgr = &mut ctx.runtime().intervals;
    let slot = mgr.slot(id)?;
    Some((slot.interval.take()?, slot.play))
}

fn put(ctx: &mut Ctx, id: IntervalId, interval: Interval, play: Play) {
    if let Some(slot) = ctx.runtime().intervals.slot(id) {
        slot.interval = Some(interval);
        slot.play = play;
    }
}

/// `interval.start()`: plays from the beginning, calling the functions at time 0.
pub fn start(ctx: &mut Ctx, id: IntervalId) {
    start_with(ctx, id, false);
}

/// `interval.loop()`.
pub fn loop_(ctx: &mut Ctx, id: IntervalId) {
    start_with(ctx, id, true);
}

fn start_with(ctx: &mut Ctx, id: IntervalId, looping: bool) {
    let Some((mut interval, _)) = take(ctx, id) else {
        return;
    };
    let now = ctx.clock().frame_time();
    interval.reset();
    put(
        ctx,
        id,
        interval,
        Play::Playing {
            start_time: now,
            looping,
            curr_t: 0.0,
            fresh: true,
        },
    );
}

/// `interval.pause()`: keeps the local time.
pub fn pause(ctx: &mut Ctx, id: IntervalId) {
    let mgr = &mut ctx.runtime().intervals;
    if let Some(slot) = mgr.slot(id)
        && let Play::Playing {
            looping, curr_t, ..
        } = slot.play
    {
        slot.play = Play::Paused { t: curr_t, looping };
    }
}

/// `interval.resume()`: continues from the paused time, calling the functions
/// at that time again.
pub fn resume(ctx: &mut Ctx, id: IntervalId) {
    let now = ctx.clock().frame_time();
    let Some((mut interval, play)) = take(ctx, id) else {
        return;
    };
    if let Play::Paused { t, looping } = play {
        put(
            ctx,
            id,
            interval,
            Play::Playing {
                start_time: now - t,
                looping,
                curr_t: t,
                fresh: true,
            },
        );
    } else {
        put(ctx, id, interval, play);
    }
}

/// `interval.finish()`: calls the end values and stops.
pub fn finish(ctx: &mut Ctx, id: IntervalId) {
    let Some((mut interval, play)) = take(ctx, id) else {
        return;
    };
    if play != Play::Stopped || interval.duration() > 0.0 {
        interval.finalize(ctx);
    }
    put(ctx, id, interval, Play::Stopped);
}

/// The `ivalLoop` task: steps every playing interval.
pub(crate) fn step(ctx: &mut Ctx) {
    let ids: Vec<IntervalId> = ctx
        .runtime()
        .intervals
        .slots
        .iter()
        .filter(|s| matches!(s.play, Play::Playing { .. }))
        .map(|s| s.id)
        .collect();
    let now = ctx.clock().frame_time();
    for id in ids {
        let Some((mut interval, play)) = take(ctx, id) else {
            continue;
        };
        let Play::Playing {
            start_time,
            looping,
            fresh,
            ..
        } = play
        else {
            put(ctx, id, interval, play);
            continue;
        };
        let duration = interval.duration();
        let t = now - start_time;
        if t >= duration {
            interval.finalize(ctx);
            if looping {
                interval.reset();
                put(
                    ctx,
                    id,
                    interval,
                    Play::Playing {
                        start_time: start_time + duration,
                        looping,
                        curr_t: 0.0,
                        fresh: false,
                    },
                );
            } else {
                put(ctx, id, interval, Play::Stopped);
            }
        } else {
            interval.step(ctx, t, fresh);
            put(
                ctx,
                id,
                interval,
                Play::Playing {
                    start_time,
                    looping,
                    curr_t: t,
                    fresh: false,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blends_hit_their_end_points_and_midpoints() {
        for blend in [
            Blend::NoBlend,
            Blend::EaseIn,
            Blend::EaseOut,
            Blend::EaseInOut,
        ] {
            assert_eq!(blend.apply(0.0), 0.0);
            assert_eq!(blend.apply(1.0), 1.0);
        }
        assert_eq!(Blend::EaseInOut.apply(0.5), 0.5);
        assert_eq!(Blend::EaseIn.apply(0.5), 0.3125);
        assert_eq!(Blend::EaseOut.apply(0.5), 0.6875);
        assert_eq!(Blend::from_name("easeInOut"), Some(Blend::EaseInOut));
        assert_eq!(Blend::from_name("nope"), None);
    }

    #[test]
    fn durations_combine() {
        let leaf = |d| Interval::lerp_func(|_, _| {}, 0.0, 1.0, d, Blend::NoBlend);
        assert_eq!(
            Interval::parallel(vec![leaf(0.07), leaf(0.35)]).duration(),
            0.35
        );
        assert!(
            (Interval::sequence(vec![leaf(0.25), Interval::wait(0.12), leaf(0.25)]).duration()
                - 0.62)
                .abs()
                < 1e-12
        );
        assert_eq!(Interval::parallel(vec![]).duration(), 0.0);
    }
}
