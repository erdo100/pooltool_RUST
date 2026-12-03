//! Port of pooltool/ani/playback.py
//!
//! Playback of a shot's animation.
//!
//! In Python the animation of a shot is a static Panda3D interval tree built from the
//! ball histories and the cue stroke; [`ShotPlayback`] owns that tree and is the only
//! place that starts, pauses, or seeks it. Panda's interval tree is replaced here
//! (decision, `port/gui.md` section 1) by a pure function of the playback time:
//!
//! * [`ShotTree`] is the tree: its duration in Panda's ticks and the tracks it drives
//!   (one `BallSequence` per ball, one [`StrokeTrack`] per cue). Its only operation
//!   is to be sampled at a root time ([`ShotTree::ball_samples`]).
//! * [`TreeClock`] is the play state of the root interval (`CInterval`: initial,
//!   started, paused, final; `start`, `loop`, `pause`, `resume`, `set_t`,
//!   `clearToInitial` and the `ivalLoop` step), with the timing semantics measured on
//!   Panda3D (`fixtures/g11/playback.json`, `fixtures/gui/g01/intervals.json`).
//! * [`ShotPlayback`] is the Python class on top of both: the states
//!   [`PlaybackState`], time in simulation seconds with the strike at zero, speed,
//!   loop, seek and step, and the hooks that fire for the events passed.
//!
//! # What differs from Python
//!
//! * **The frame time is an argument.** Python reads `globalClock.getFrameTime()` inside
//!   `start`, `resume` and the interval step. Every method that does takes `now`, the
//!   frame time (`Clock::frame_time`), and [`ShotPlayback::step_frame`] is the
//!   `ivalLoop` step (sort 20), which the scene calls once per frame.
//! * **The nodes are not touched here.** Whatever Panda would have done to the nodes
//!   (a `setT`, an interval step, a finalize) is recorded as the root time the tree was
//!   last set to; [`ShotPlayback::take_effect`] hands it out and the owner of the
//!   render objects samples [`ShotTree`] there (the scene does so after every call).
//!   What the nodes show is a function of that time alone (the intervals of a ball
//!   start where the previous one left off, which `BallSequence::sample` accounts
//!   for), so only the last time matters. `clearToInitial` does not move nodes
//!   (measured: `fixtures/g11/interval_effects.json`), so [`ShotPlayback::destroy`]
//!   sets no effect.
//! * **Hooks are ids.** A Python hook is a closure `(event, index)`; a Rust one would
//!   need the Panda context, which only the caller has. [`ShotPlayback::add_hook`]
//!   registers the filter and returns a [`HookId`], and [`ShotPlayback::tick`] returns
//!   the [`FiredHook`]s in the order Python would have called the hooks (events in
//!   time order, for each event the hooks in registration order).
//!
//! # Panda's interval timing
//!
//! A `Sequence` (a `CMetaInterval`) counts in whole milliseconds: the duration of
//! every child is rounded with `floor(d * 1000 + 0.5)` and the duration of the tree
//! is the sum (a `Parallel`: the maximum) of the ticks, `get_duration()` returns
//! `ticks / 1000`. [`ShotTree::new`] does the same, and so does `from_parts` in
//! Python through `Sequence(Parallel(stroke, balls), Wait(trailing_buffer))`.
//! `get_t()` of a playing tree is the raw `now - start` (not rounded).

use pooltool::events::datatypes::Event;

use crate::objects::ball::render::{BallSample, BallSequence};
use crate::objects::cue::render::StrokeSequence;

/// The ticks per second of a `CMetaInterval`.
const TICKS_PER_SECOND: f64 = 1000.0;

/// `double_to_int_time`: `floor(t * 1000 + 0.5)`.
pub fn to_ticks(t: f64) -> i64 {
    (t * TICKS_PER_SECOND + 0.5).floor() as i64
}

/// `int_to_double_time`: `ticks / 1000`.
pub fn from_ticks(ticks: i64) -> f64 {
    ticks as f64 / TICKS_PER_SECOND
}

/// `PlaybackState` (a `StrEnum` of `auto()` values: the lower case names).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlaybackState {
    Stopped,
    Playing,
    Paused,
    Finished,
}

impl PlaybackState {
    /// The `StrEnum` value (`"stopped"`, `"playing"`, `"paused"`, `"finished"`).
    pub fn value(self) -> &'static str {
        match self {
            PlaybackState::Stopped => "stopped",
            PlaybackState::Playing => "playing",
            PlaybackState::Paused => "paused",
            PlaybackState::Finished => "finished",
        }
    }
}

/// `EventFilter`: decides whether a hook fires for an event.
pub type EventFilter = Box<dyn Fn(&Event) -> bool + Send + Sync>;

/// A registered hook: [`ShotPlayback::add_hook`] returns it, [`FiredHook`] names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct HookId(pub usize);

/// A hook that [`ShotPlayback::tick`] fires: call `EventHook(event, index)`.
#[derive(Debug, Clone, PartialEq)]
pub struct FiredHook {
    /// The hook that passed its filter.
    pub hook: HookId,
    /// The event whose time was passed.
    pub event: Event,
    /// The index of the system the event belongs to.
    pub index: usize,
}

// ---------------------------------------------------------------------------
// The tree
// ---------------------------------------------------------------------------

/// What the stroke of one cue leaves on its nodes at one instant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrokeSample {
    /// Whether `cue_stick` is shown: `ShowInterval` has run and `HideInterval` has not,
    /// which is the case from the start of the stroke up to, not including, its end.
    pub shown: bool,
    /// The position of `cue_stick` the stroke's lerps leave. `None` for a stroke of no
    /// lerps (a shot taken without stroking), which never moves the stick.
    pub pos: Option<[f32; 3]>,
}

/// The stroke of one cue as a function of time (`Sequence(ShowInterval(cue_stick),
/// cue.get_stroke_sequence(stroke), HideInterval(cue_stick))`, delayed by `Wait` so that
/// all strikes land together).
///
/// A pure function of the time: `fixtures/g11/stroke_tracks.json` has what Panda leaves
/// on the nodes after `setT` from the initial, the paused and the finished state, going
/// forward and backward, and all of it is this function (the reverse steps of the
/// intervals restore the nodes of before the stroke).
pub trait StrokeTrack: std::fmt::Debug + Send + Sync {
    /// `get_duration()` in ticks (without the delay).
    fn duration_ticks(&self) -> i64;
    /// The nodes' state after `setT(ticks / 1000)` of the stroke (the delay excluded). A
    /// negative `ticks` is the time before the stroke begins.
    fn sample(&self, ticks: i64) -> StrokeSample;
}

/// The stroke of [`crate::objects::cue::render::CueRender::get_stroke_sequence`] with the
/// `Show` and `Hide` intervals around it.
#[derive(Debug, Clone, PartialEq)]
pub struct CueStroke {
    /// The lerps of the stick.
    pub sequence: StrokeSequence,
    /// The position of `cue_stick` when the stroke was built: where the first lerp starts
    /// (the intervals have no start value) and what the stick goes back to before the
    /// stroke.
    pub start: [f32; 3],
}

impl StrokeTrack for CueStroke {
    fn duration_ticks(&self) -> i64 {
        to_ticks(self.sequence.duration())
    }

    fn sample(&self, ticks: i64) -> StrokeSample {
        let duration = self.duration_ticks();
        let shown = (0..duration).contains(&ticks);
        let pos = if self.sequence.is_empty() {
            None
        } else if ticks < 0 {
            Some(self.start)
        } else {
            self.sequence.sample(from_ticks(ticks), self.start)
        };
        StrokeSample { shown, pos }
    }
}

/// The motion of one ball in the tree.
#[derive(Debug, Clone)]
pub struct BallTrack {
    /// The index of the system the ball belongs to (the key of `SceneController::systems`).
    pub system: usize,
    /// The ball's id.
    pub ball_id: String,
    /// `BallRender.get_playback_sequence(playback_speed, hold)`.
    pub sequence: BallSequence,
}

/// One stroke in the tree, delayed by `hold - duration` ticks (`Wait(hold - d)`).
#[derive(Debug)]
pub struct StrokeEntry {
    /// The index of the system the cue belongs to.
    pub system: usize,
    /// The stroke.
    pub track: Box<dyn StrokeTrack>,
}

/// `Sequence(Parallel(stroke, balls), Wait(trailing_buffer))` as a pure function of
/// time (see the module docs).
#[derive(Debug)]
pub struct ShotTree {
    stroke_ticks: i64,
    balls_ticks: i64,
    trailing_ticks: i64,
    /// The ball motions.
    pub balls: Vec<BallTrack>,
    /// The strokes of the cues.
    pub strokes: Vec<StrokeEntry>,
}

impl ShotTree {
    /// The timing of `from_parts`: `stroke_ticks` is the duration of the `Parallel` of
    /// the delayed strokes (`stroke_animation.get_duration()`), `balls_ticks` that of the
    /// `Parallel` of the ball sequences, `trailing_buffer` in seconds. No tracks.
    pub fn new(stroke_ticks: i64, balls_ticks: i64, trailing_buffer: f64) -> Self {
        Self {
            stroke_ticks,
            balls_ticks,
            trailing_ticks: to_ticks(trailing_buffer),
            balls: Vec::new(),
            strokes: Vec::new(),
        }
    }

    /// The tree of the motions of `balls` and the strokes `strokes`: the strokes are
    /// delayed so that all of them end together (`hold = max(duration)`), and the
    /// durations of the parts follow from the tracks.
    pub fn from_tracks(
        balls: Vec<BallTrack>,
        strokes: Vec<StrokeEntry>,
        trailing_buffer: f64,
    ) -> Self {
        let stroke_ticks = strokes
            .iter()
            .map(|s| s.track.duration_ticks())
            .max()
            .unwrap_or(0);
        let balls_ticks = balls
            .iter()
            .map(|b| to_ticks(b.sequence.duration()))
            .max()
            .unwrap_or(0);
        Self {
            stroke_ticks,
            balls_ticks,
            trailing_ticks: to_ticks(trailing_buffer),
            balls,
            strokes,
        }
    }

    /// `get_duration()` in ticks.
    pub fn duration_ticks(&self) -> i64 {
        self.stroke_ticks.max(self.balls_ticks) + self.trailing_ticks
    }

    /// `get_duration()` in seconds.
    pub fn duration(&self) -> f64 {
        from_ticks(self.duration_ticks())
    }

    /// The duration of the stroke part (`stroke.get_duration()`), seconds of playback.
    pub fn stroke_seconds(&self) -> f64 {
        from_ticks(self.stroke_ticks)
    }

    /// What the intervals of every ball leave on the nodes after `setT(root_t)`: the
    /// samples of the balls that move (balls without motion, whose sequence is empty,
    /// are left out).
    pub fn ball_samples(&self, root_t: f64) -> Vec<(&BallTrack, BallSample)> {
        self.balls
            .iter()
            .filter_map(|track| track.sequence.sample(root_t).map(|s| (track, s)))
            .collect()
    }

    /// What the strokes leave on the cues after `setT(root_t)`, per stroke. A stroke is
    /// delayed by `hold - duration` where `hold` is the longest stroke
    /// (`Sequence(Wait(hold - d), stroke)` inside the `Parallel`).
    pub fn stroke_samples(&self, root_t: f64) -> Vec<(&StrokeEntry, StrokeSample)> {
        let hold = self.stroke_ticks;
        let ticks = to_ticks(root_t.max(0.0));
        self.strokes
            .iter()
            .map(|entry| {
                let delay = hold - entry.track.duration_ticks();
                (entry, entry.track.sample(ticks - delay))
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// The play state of the root interval
// ---------------------------------------------------------------------------

/// `CInterval.State`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntervalState {
    /// `S_initial`.
    Initial,
    /// `S_started`: playing (in the interval manager).
    Started,
    /// `S_paused`.
    Paused,
    /// `S_final`: played to the end.
    Final,
}

/// The play state of the root interval of a shot: `start`, `loop`, `pause`, `resume`,
/// `set_t`, `clearToInitial` and the step of the `ivalLoop` task, as Panda3D does them.
#[derive(Debug, Clone)]
pub struct TreeClock {
    duration: f64,
    state: IntervalState,
    curr_t: f64,
    clock_start: f64,
    looping: bool,
    /// The root time the nodes were last set to (see the module docs).
    effect: Option<f64>,
}

impl TreeClock {
    /// A tree of `duration_ticks`, initial, at time zero.
    pub fn new(duration_ticks: i64) -> Self {
        Self {
            duration: from_ticks(duration_ticks),
            state: IntervalState::Initial,
            curr_t: 0.0,
            clock_start: 0.0,
            looping: false,
            effect: None,
        }
    }

    /// `get_duration()`.
    pub fn duration(&self) -> f64 {
        self.duration
    }

    /// `get_state()`.
    pub fn state(&self) -> IntervalState {
        self.state
    }

    /// `isPlaying()`.
    pub fn is_playing(&self) -> bool {
        self.state == IntervalState::Started
    }

    /// `get_t()`: the time of the last step or `set_t`.
    pub fn get_t(&self) -> f64 {
        self.curr_t
    }

    /// `start()` / `loop()`: plays from the start of the clock at `now`. The nodes are
    /// not touched; the tree steps in the next frame at `now - start`.
    pub fn start(&mut self, now: f64, looping: bool) {
        self.state = IntervalState::Started;
        self.clock_start = now;
        self.looping = looping;
        self.curr_t = 0.0;
    }

    /// `pause()`: keeps the time of the last step. Only a playing tree pauses.
    pub fn pause(&mut self) {
        if self.state == IntervalState::Started {
            self.state = IntervalState::Paused;
        }
    }

    /// `resume()`: continues from the paused time.
    pub fn resume(&mut self, now: f64) {
        if self.state == IntervalState::Paused {
            self.state = IntervalState::Started;
            self.clock_start = now - self.curr_t;
        }
    }

    /// `setT(t)` of `Interval.py`: an initial or final tree becomes paused at `t`; a
    /// playing tree keeps playing, but the clock decides the time of its next step
    /// (the seek is discarded, which is why [`ShotPlayback`] pauses around it); a paused
    /// tree stays paused.
    pub fn set_t(&mut self, t: f64) {
        match self.state {
            IntervalState::Initial | IntervalState::Final => self.state = IntervalState::Paused,
            IntervalState::Started | IntervalState::Paused => {}
        }
        self.curr_t = t;
        self.effect = Some(t);
    }

    /// `clearToInitial()`: pauses and resets the state flag and the time. The nodes stay
    /// where they are (`fixtures/g11/interval_effects.json`).
    pub fn clear_to_initial(&mut self) {
        self.pause();
        self.state = IntervalState::Initial;
        self.curr_t = 0.0;
    }

    /// The `ivalLoop` step of this interval at frame time `now`.
    pub fn step(&mut self, now: f64) {
        if self.state != IntervalState::Started {
            return;
        }
        let t = now - self.clock_start;
        if t >= self.duration {
            // the step that reaches the end leaves the end values and `get_t() == duration`,
            // looping or not (measured: `fixtures/g11/playback.json`); a looping tree plays
            // on from the end of the cycle
            self.effect = Some(self.duration);
            self.curr_t = self.duration;
            if self.looping {
                self.clock_start += self.duration;
            } else {
                self.state = IntervalState::Final;
            }
        } else {
            self.curr_t = t;
            self.effect = Some(t);
        }
    }

    /// The root time the nodes were last set to since the previous call.
    pub fn take_effect(&mut self) -> Option<f64> {
        self.effect.take()
    }
}

// ---------------------------------------------------------------------------
// ShotPlayback
// ---------------------------------------------------------------------------

/// The interval tree of a shot animation and its playback state.
///
/// `state` is the only playback state. A non-looping playback that has run off the end
/// of the tree reports [`PlaybackState::Finished`].
///
/// Time is simulation seconds with the cue strike at zero. The stroke, if animated,
/// plays in negative time, and `duration` runs to the end of the trailing buffer. The
/// tree itself runs in seconds of playback, which differ from simulation seconds by the
/// playback speed; the conversion never leaves this class.
///
/// Hooks fire from [`ShotPlayback::tick`] for each event whose time is passed while
/// playing. Seeking never fires hooks.
pub struct ShotPlayback {
    tree: ShotTree,
    clock: TreeClock,
    stroke_seconds: f64,
    speed: f64,
    loop_: bool,
    state: PlaybackState,
    events: Vec<(f64, Event, usize)>,
    times: Vec<f64>,
    hooks: Vec<EventFilter>,
    cursor: usize,
    last_t: f64,
}

impl std::fmt::Debug for ShotPlayback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShotPlayback")
            .field("state", &self.state())
            .field("t", &self.t())
            .field("duration", &self.duration())
            .field("speed", &self.speed)
            .field("loop", &self.loop_)
            .finish_non_exhaustive()
    }
}

/// `bisect_right(times, x)`.
fn bisect_right(times: &[f64], x: f64) -> usize {
    times.partition_point(|&t| t <= x)
}

impl ShotPlayback {
    /// `ShotPlayback(tree, stroke_seconds, speed, loop, events)`: `events` are the events
    /// of each animated system, keyed by the system's index (in the order Python's dict
    /// iterates).
    pub fn new(
        tree: ShotTree,
        stroke_seconds: f64,
        speed: f64,
        loop_: bool,
        events: &[(usize, &[Event])],
    ) -> Self {
        let mut flat: Vec<(f64, Event, usize)> = events
            .iter()
            .flat_map(|(index, evs)| evs.iter().map(move |e| (e.time, e.clone(), *index)))
            .collect();
        // `sorted(key=time)`: stable
        flat.sort_by(|a, b| a.0.total_cmp(&b.0));
        let times = flat.iter().map(|(t, _, _)| *t).collect();
        let clock = TreeClock::new(tree.duration_ticks());
        let mut playback = Self {
            tree,
            clock,
            stroke_seconds,
            speed,
            loop_,
            state: PlaybackState::Stopped,
            events: flat,
            times,
            hooks: Vec::new(),
            cursor: 0,
            last_t: 0.0,
        };
        playback._mark();
        playback
    }

    /// `ShotPlayback.from_parts`: the root sequence from the stroke and the ball
    /// motions. The stroke and the balls play together from the root's start, so each
    /// ball motion is expected to hold its initial state for the stroke's duration.
    ///
    /// The trailing buffer (seconds of playback appended after the balls come to rest)
    /// is part of `tree`; `speed` is the simulation seconds per second of playback that
    /// the ball motions were built with.
    pub fn from_parts(
        tree: ShotTree,
        loop_: bool,
        speed: f64,
        events: &[(usize, &[Event])],
    ) -> Self {
        let stroke_seconds = tree.stroke_seconds();
        Self::new(tree, stroke_seconds, speed, loop_, events)
    }

    /// The tree the playback drives (to sample it, see [`ShotPlayback::take_effect`]).
    pub fn tree(&self) -> &ShotTree {
        &self.tree
    }

    /// The root time the nodes were last set to since the previous call, in seconds of
    /// playback: sample [`ShotTree::ball_samples`] and [`ShotTree::stroke_samples`] there.
    pub fn take_effect(&mut self) -> Option<f64> {
        self.clock.take_effect()
    }

    /// `state`.
    pub fn state(&self) -> PlaybackState {
        if self.state == PlaybackState::Playing && !self.clock.is_playing() {
            return PlaybackState::Finished;
        }
        self.state
    }

    /// `loop`.
    pub fn loop_(&self) -> bool {
        self.loop_
    }

    /// `loop = value`: a playing tree restarts in the new mode at its time.
    pub fn set_loop(&mut self, now: f64, value: bool) {
        if value == self.loop_ {
            return;
        }
        self.loop_ = value;
        if self.state() == PlaybackState::Playing {
            self._start_tree(now, self.clock.get_t());
        }
    }

    /// `speed`.
    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// `t`: simulation seconds since the cue strike. Negative during the stroke.
    pub fn t(&self) -> f64 {
        self._to_sim(self.clock.get_t())
    }

    /// `start`: the time the playback begins at, which is the start of the stroke.
    pub fn start(&self) -> f64 {
        -self.stroke_seconds * self.speed
    }

    /// `duration`: the time the playback ends at, after the trailing buffer.
    pub fn duration(&self) -> f64 {
        self._to_sim(self.clock.duration())
    }

    /// `finished`.
    pub fn finished(&self) -> bool {
        self.state() == PlaybackState::Finished
    }

    /// `add_hook(when, hook)`: the hook fires for each event passing `when` as playback
    /// passes its time. Returns the id [`FiredHook`] carries.
    pub fn add_hook(&mut self, when: EventFilter) -> HookId {
        self.hooks.push(when);
        HookId(self.hooks.len() - 1)
    }

    /// `tick()`: the hooks to fire for the events passed since the last tick. Call once
    /// per frame.
    pub fn tick(&mut self) -> Vec<FiredHook> {
        let t = self.t();
        let mut fired = Vec::new();
        if t == self.last_t {
            return fired;
        }
        if t < self.last_t {
            self.cursor = 0;
        }
        while self.cursor < self.events.len() && self.times[self.cursor] <= t {
            let (_, event, index) = &self.events[self.cursor];
            self.cursor += 1;
            for (id, when) in self.hooks.iter().enumerate() {
                if when(event) {
                    fired.push(FiredHook {
                        hook: HookId(id),
                        event: event.clone(),
                        index: *index,
                    });
                }
            }
        }
        self.last_t = t;
        fired
    }

    /// `play()`: play from the current time. A finished playback plays again from the
    /// start.
    pub fn play(&mut self, now: f64) {
        let state = self.state();
        if state == PlaybackState::Playing {
            return;
        }
        if state == PlaybackState::Finished {
            self.clock.clear_to_initial();
            self._start_tree(now, 0.0);
            return;
        }
        self._start_tree(now, self.clock.get_t());
    }

    /// `pause()`.
    pub fn pause(&mut self) {
        if self.state() == PlaybackState::Playing {
            self.clock.pause();
            self.state = PlaybackState::Paused;
        }
    }

    /// `resume()`.
    pub fn resume(&mut self, now: f64) {
        if self.state() == PlaybackState::Paused {
            self.play(now);
        }
    }

    /// `stop()`: stop without moving the animation.
    pub fn stop(&mut self) {
        if self.state() == PlaybackState::Stopped {
            return;
        }
        self.clock.pause();
        self.state = PlaybackState::Stopped;
    }

    /// `restart()`: move to the start, playing again if finished.
    pub fn restart(&mut self, now: f64) {
        if self.state() == PlaybackState::Finished {
            self.clock.clear_to_initial();
            self._start_tree(now, 0.0);
        } else {
            self._seek_root(now, 0.0);
        }
    }

    /// `seek(t)`: move to `t`, clamped to the playback. A finished playback becomes paused.
    pub fn seek(&mut self, now: f64, t: f64) {
        // `min(max(t, self.start), self.duration)` with Python's tie rules
        let lower = if self.start() > t { self.start() } else { t };
        let t = if self.duration() < lower {
            self.duration()
        } else {
            lower
        };
        if self.state() == PlaybackState::Finished {
            self.clock.clear_to_initial();
            self.state = PlaybackState::Paused;
        }
        self._seek_root(now, self._to_root(t));
    }

    /// `step(dt)`: move by `dt` simulation seconds. Does nothing while playing.
    pub fn step(&mut self, now: f64, dt: f64) {
        if self.state() == PlaybackState::Playing {
            return;
        }
        self.seek(now, self.t() + dt);
    }

    /// `destroy()`: stop and put the tree back to its initial state. The nodes stay where
    /// they are (see the module docs).
    pub fn destroy(&mut self) {
        self.clock.pause();
        self.clock.clear_to_initial();
        self.state = PlaybackState::Stopped;
    }

    /// The `ivalLoop` step (sort 20) of the root interval at frame time `now`.
    pub fn step_frame(&mut self, now: f64) {
        self.clock.step(now);
    }

    fn _to_sim(&self, root_t: f64) -> f64 {
        (root_t - self.stroke_seconds) * self.speed
    }

    fn _to_root(&self, t: f64) -> f64 {
        t / self.speed + self.stroke_seconds
    }

    /// Treat every event up to the current time as already passed.
    fn _mark(&mut self) {
        self.last_t = self.t();
        self.cursor = bisect_right(&self.times, self.last_t);
    }

    /// Move the tree to `root_t` seconds of playback.
    ///
    /// Panda3D discards a seek on a playing interval that has not been stepped since it
    /// was started or resumed, so a playing tree is paused around the seek.
    fn _seek_root(&mut self, now: f64, root_t: f64) {
        if self.state() == PlaybackState::Playing {
            self.clock.pause();
            self.clock.set_t(root_t);
            self.clock.resume(now);
        } else {
            self.clock.set_t(root_t);
        }
        self._mark();
    }

    /// Start the tree in the current loop mode, positioned at `root_t`.
    fn _start_tree(&mut self, now: f64, root_t: f64) {
        self.clock.start(now, self.loop_);
        self.state = PlaybackState::Playing;
        self._seek_root(now, root_t);
    }
}
