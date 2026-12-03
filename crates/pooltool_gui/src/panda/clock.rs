//! No Python original (Panda3D `ClockObject`, `globalClock`).
//!
//! The clock of the frame loop. pooltool uses three things of it:
//!
//! * `Global.clock.setMode(ClockObject.MLimited)` and `setFrameRate(fps)`: the
//!   frame limiter (45 fps while focused, 5 in purgatory, 10000 for offscreen
//!   rendering). The limiter sleeps at the end of each frame, in [`Clock::tick`].
//! * `Mouse(ClockObject)`: a clock of its own that is never ticked and only
//!   serves `getRealTime()` and `getDt()` (see `mouse.rs`).
//! * the frame time the task manager and the intervals measure with.
//!
//! The frame time (`get_frame_time`) is constant during a frame and advances in
//! [`Clock::tick`], which the task manager calls once at the end of every
//! frame, exactly where Panda does it (a task added between two frames sees the
//! time of the frame that is about to run).

use std::time::{Duration, Instant};

/// `ClockObject.Mode` (the subset that makes sense without a network).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockMode {
    /// `M_normal`: frame time follows the real time.
    Normal,
    /// `M_non_real_time`: every frame lasts exactly `dt` (`set_dt`), whatever
    /// the real time; used by the headless tests and by offscreen stepping.
    NonRealTime,
    /// `M_limited`: like normal, but `tick` sleeps until `1 / frame_rate` seconds
    /// have passed since the previous tick.
    Limited,
}

/// The time source of [`Clock::real_time`]: the system clock, or a value the
/// test sets by hand.
#[derive(Debug, Clone)]
enum Source {
    System(Instant),
    Manual(f64),
}

/// Seconds over which `get_average_frame_rate` averages (`ClockObject`'s
/// default `average-frame-rate-interval`).
const AVERAGE_INTERVAL: f64 = 3.0;

/// Port of the parts of `ClockObject` that pooltool and the runtime use.
#[derive(Debug, Clone)]
pub struct Clock {
    mode: ClockMode,
    /// Panda's `_user_frame_rate` (`set_frame_rate`, and `set_dt` as `1 / dt`): the
    /// limit of [`ClockMode::Limited`] and the rate of [`ClockMode::NonRealTime`].
    frame_rate: f64,
    /// Panda's `_reported_frame_time_epoch`: in [`ClockMode::NonRealTime`] the frame time
    /// is `epoch + frame_count / frame_rate`, not a running sum (see [`Clock::tick`]).
    epoch: f64,
    source: Source,
    frame_time: f64,
    dt: f64,
    frame_count: u64,
    /// Real time of the previous tick.
    last_tick_real: f64,
    /// The limiter's schedule: the real time the next tick is due at. Ticks
    /// are scheduled on a fixed grid of `1 / frame_rate`, so one late wake-up
    /// (a loaded machine, the operating system's timer) is made up for by the
    /// next frame and the average rate stays on target; a frame that is more
    /// than one period late restarts the grid instead of bursting.
    deadline: Option<f64>,
    /// Real times of the ticks of the last [`AVERAGE_INTERVAL`] seconds.
    samples: std::collections::VecDeque<f64>,
}

impl Default for Clock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock {
    /// A clock in `M_normal` mode that starts at time 0 and frame 0.
    pub fn new() -> Self {
        Self {
            mode: ClockMode::Normal,
            // `clock-frame-rate` of Panda's config.
            frame_rate: 1.0,
            epoch: 0.0,
            source: Source::System(Instant::now()),
            frame_time: 0.0,
            dt: 0.0,
            frame_count: 0,
            last_tick_real: 0.0,
            deadline: None,
            samples: std::collections::VecDeque::new(),
        }
    }

    /// A clock whose real time only changes through [`Clock::set_real_time`]
    /// (tests of code that reads `get_real_time`).
    pub fn manual() -> Self {
        let mut clock = Self::new();
        clock.source = Source::Manual(0.0);
        clock
    }

    /// `setMode`. Like Panda, entering the non-real-time mode recomputes the epoch, so
    /// that the frame time stays where it is.
    pub fn set_mode(&mut self, mode: ClockMode) {
        self.mode = mode;
        self.deadline = None;
        self.rebase_epoch();
    }

    /// The epoch and `dt` that `set_mode`, `set_frame_rate` and `set_dt` recompute in the
    /// non-real-time mode (`ClockObject::set_mode`, `set_frame_rate`).
    fn rebase_epoch(&mut self) {
        if self.mode == ClockMode::NonRealTime {
            self.epoch = self.frame_time - self.frame_count as f64 / self.frame_rate;
            self.dt = 1.0 / self.frame_rate;
        }
    }

    /// `getMode`.
    pub fn mode(&self) -> ClockMode {
        self.mode
    }

    /// `setFrameRate`: the limit of [`ClockMode::Limited`], in frames per second, and the
    /// rate of [`ClockMode::NonRealTime`]. Panda refuses 0 (`nassertv`), so does this.
    pub fn set_frame_rate(&mut self, frame_rate: f64) {
        if frame_rate == 0.0 {
            return;
        }
        self.frame_rate = frame_rate;
        self.deadline = None;
        self.rebase_epoch();
    }

    /// `getFrameRate`.
    pub fn frame_rate(&self) -> f64 {
        self.frame_rate
    }

    /// `setDt`: the frame duration of [`ClockMode::NonRealTime`]. Panda stores it as the
    /// frame rate `1 / dt` (`set_dt` calls `set_frame_rate(1.0 / dt)`); 0 is refused.
    pub fn set_dt(&mut self, dt: f64) {
        if dt != 0.0 {
            self.set_frame_rate(1.0 / dt);
        }
    }

    /// `getDt`: the duration of the previous frame.
    pub fn dt(&self) -> f64 {
        self.dt
    }

    /// `getFrameTime`: constant during a frame.
    pub fn frame_time(&self) -> f64 {
        self.frame_time
    }

    /// `getFrameCount`.
    pub fn frame_count(&self) -> u64 {
        self.frame_count
    }

    /// `getRealTime`: seconds since the clock was created.
    pub fn real_time(&self) -> f64 {
        match &self.source {
            Source::System(start) => start.elapsed().as_secs_f64(),
            Source::Manual(t) => *t,
        }
    }

    /// Moves a [`Clock::manual`] clock.
    pub fn set_real_time(&mut self, t: f64) {
        self.source = Source::Manual(t);
    }

    /// `getAverageFrameRate`: ticks per second over the last three seconds.
    pub fn average_frame_rate(&self) -> f64 {
        match (self.samples.front(), self.samples.back()) {
            (Some(first), Some(last)) if self.samples.len() > 1 && last > first => {
                (self.samples.len() - 1) as f64 / (last - first)
            }
            _ => 0.0,
        }
    }

    /// `tick()`: ends the frame. In [`ClockMode::Limited`] it first sleeps until
    /// the frame has lasted `1 / frame_rate` seconds; then the frame time, `dt`
    /// and the frame count advance.
    ///
    /// In [`ClockMode::NonRealTime`] Panda does not add `dt` to the frame time: it
    /// increments the frame count and reports `epoch + frame_count / frame_rate`
    /// (`ClockObject::tick`), with `frame_rate = 1 / dt` as `set_dt` stores it. A running
    /// sum drifts (40 ticks of 0.1 give 4.000000000000002, Panda reports exactly 4.0);
    /// the division does not, and its rounding is the one of the fixture
    /// `g11/playback.json`. `dt` stays what `set_mode`, `set_frame_rate` and `set_dt`
    /// made it.
    pub fn tick(&mut self) {
        if self.mode == ClockMode::Limited && self.frame_rate > 0.0 {
            let period = 1.0 / self.frame_rate;
            let now = self.real_time();
            let mut due = self.deadline.unwrap_or(self.last_tick_real) + period;
            if now > due + period {
                due = now;
            }
            self.sleep_until(due);
            self.deadline = Some(due);
        }
        let real = self.real_time();
        self.frame_count += 1;
        let new_time = match self.mode {
            ClockMode::NonRealTime => self.epoch + self.frame_count as f64 / self.frame_rate,
            _ => real,
        };
        if self.mode != ClockMode::NonRealTime {
            self.dt = if self.frame_count == 1 {
                0.0
            } else {
                new_time - self.frame_time
            };
        }
        self.frame_time = new_time;
        self.last_tick_real = real;
        self.samples.push_back(real);
        while let Some(front) = self.samples.front() {
            if real - front > AVERAGE_INTERVAL {
                self.samples.pop_front();
            } else {
                break;
            }
        }
    }

    /// Sleeps until `target` seconds of real time. The operating system's sleep
    /// is coarse (about 15 ms on Windows), so the last two milliseconds spin.
    ///
    /// A [`Clock::manual`] clock has no operating system behind it: sleeping
    /// moves its time to `target`, so the limiter can be tested without
    /// waiting and without depending on how fast the machine wakes up.
    fn sleep_until(&mut self, target: f64) {
        let start = match &mut self.source {
            Source::System(start) => start,
            Source::Manual(t) => {
                if target > *t {
                    *t = target;
                }
                return;
            }
        };
        const SPIN: f64 = 0.002;
        loop {
            let now = start.elapsed().as_secs_f64();
            let left = target - now;
            if left <= 0.0 {
                return;
            }
            if left > SPIN {
                std::thread::sleep(Duration::from_secs_f64(left - SPIN));
            } else {
                std::hint::spin_loop();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_real_time_advances_by_dt() {
        let mut c = Clock::new();
        c.set_mode(ClockMode::NonRealTime);
        c.set_dt(0.1);
        for k in 1..=3u64 {
            c.tick();
            assert_eq!(c.frame_count(), k);
            assert!((c.frame_time() - 0.1 * k as f64).abs() < 1e-12);
            assert!((c.dt() - 0.1).abs() < 1e-12);
        }
    }

    #[test]
    fn manual_clock_reports_set_time() {
        let mut c = Clock::manual();
        assert_eq!(c.real_time(), 0.0);
        c.set_real_time(2.5);
        assert_eq!(c.real_time(), 2.5);
    }

    /// The limiter on a simulated clock: exact on every platform.
    #[test]
    fn limiter_holds_the_frame_rate() {
        for (fps, frames) in [(45.0, 30u32), (5.0, 6u32)] {
            let mut c = Clock::manual();
            c.set_mode(ClockMode::Limited);
            c.set_frame_rate(fps);
            c.tick();
            let t0 = c.real_time();
            for _ in 0..frames {
                c.tick();
            }
            let measured = f64::from(frames) / (c.real_time() - t0);
            assert!(
                (measured - fps).abs() <= 1e-9 * fps,
                "{fps} fps requested, {measured:.6} simulated"
            );
            assert!(c.average_frame_rate() > 0.0);
        }
    }

    /// The limiter against the system clock. On the reference platform the
    /// rate is held within 10 %. A shared CI runner on another platform can
    /// wake up late, so there the test only demands that the limiter never
    /// runs faster than requested (CONTRACT.md 5.6, timing tests).
    #[test]
    fn limiter_sleeps_in_real_time() {
        for (fps, frames) in [(45.0, 30u32), (5.0, 6u32)] {
            let mut c = Clock::new();
            c.set_mode(ClockMode::Limited);
            c.set_frame_rate(fps);
            c.tick();
            let t0 = c.real_time();
            for _ in 0..frames {
                c.tick();
            }
            let measured = f64::from(frames) / (c.real_time() - t0);
            if cfg!(all(windows, target_arch = "x86_64")) {
                assert!(
                    (measured - fps).abs() <= 0.1 * fps,
                    "{fps} fps requested, {measured:.2} measured"
                );
            } else {
                assert!(
                    measured <= 1.1 * fps,
                    "{fps} fps requested, {measured:.2} measured (too fast)"
                );
            }
            assert!(c.average_frame_rate() > 0.0);
        }
    }
}
