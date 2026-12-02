//! Port of pooltool/utils/__init__.py
//!
//! Work package C01 (see `port/packages.md`).
//!
//! | Python | Rust |
//! |---|---|
//! | `Run` | [`Run`] (rich output approximated, see its docs) |
//! | `Timer` | [`Timer`] and [`TimeDelta`] |
//! | `TimeCode` (a context manager) | [`TimeCode`], finished by [`TimeCode::exit`] or by dropping it |
//! | `human_readable_file_size` | [`human_readable_file_size`] |
//! | `get_total_memory_usage` | [`get_total_memory_usage`] (this process only, no children) |
//! | `panda_path`, `classproperty` | not ported (modules.md): paths are plain `Path`s, a class property is an associated function |

use std::io::IsTerminal;
use std::time::SystemTime;

use crate::compat::python;

pub mod dataclasses;
pub mod strenum;

// ---------------------------------------------------------------------------
// Run (rich console output)
// ---------------------------------------------------------------------------

/// A value of a [`Run::table`] row. Python formats `int` with the thousands
/// separator (`f"{value:,}"`, a `bool` is an `int`) and everything else with
/// `str(value)`.
#[derive(Debug, Clone, PartialEq)]
pub enum TableValue {
    /// A Python `int`.
    Int(i64),
    /// A Python `bool` (formatted as the int 0 or 1).
    Bool(bool),
    /// A Python `float` (`str(x)`).
    Float(f64),
    /// A Python `str`.
    Str(String),
}

impl TableValue {
    /// The cell text: `f"{value:,}"` for ints, `str(value)` otherwise.
    pub fn to_cell(&self) -> String {
        match self {
            TableValue::Int(v) => thousands(*v),
            TableValue::Bool(b) => thousands(*b as i64),
            TableValue::Float(x) => python::float_str(*x),
            TableValue::Str(s) => s.clone(),
        }
    }
}

impl From<i64> for TableValue {
    fn from(v: i64) -> Self {
        TableValue::Int(v)
    }
}

impl From<bool> for TableValue {
    fn from(v: bool) -> Self {
        TableValue::Bool(v)
    }
}

impl From<f64> for TableValue {
    fn from(v: f64) -> Self {
        TableValue::Float(v)
    }
}

impl From<&str> for TableValue {
    fn from(v: &str) -> Self {
        TableValue::Str(v.to_owned())
    }
}

impl From<String> for TableValue {
    fn from(v: String) -> Self {
        TableValue::Str(v)
    }
}

/// `f"{value:,}"`.
fn thousands(v: i64) -> String {
    let digits = v.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if v < 0 { format!("-{out}") } else { out }
}

/// `pooltool.utils.Run`: messages to standard error through a rich `Console`.
///
/// The port writes the text rich would write to a console of the given width,
/// without markup and highlighting: the same wrapping (`rich._wrap.divide_line`,
/// tabs to 8 columns), the same panel and table boxes. On a terminal the
/// styles become plain ANSI colour codes (rich's number and string highlighting
/// is not reproduced). A character is counted as one cell wide, so
/// East-Asian wide characters misalign the box. `fixtures/c01/run_*.json` holds
/// what rich wrote.
#[derive(Debug, Clone)]
pub struct Run {
    /// Console width in cells; rich asks the terminal and falls back to 80.
    pub width: usize,
    /// Write ANSI styles (standard error is a terminal).
    pub color: bool,
}

impl Default for Run {
    fn default() -> Self {
        Run::new()
    }
}

/// `rich._wrap.words`: `\s*\S+\s*` pieces as (start, end) in chars.
fn rich_words(chars: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < chars.len() {
        let mut j = pos;
        while j < chars.len() && python::is_space(chars[j]) {
            j += 1;
        }
        let word_start = j;
        while j < chars.len() && !python::is_space(chars[j]) {
            j += 1;
        }
        if j == word_start {
            break; // only whitespace is left: `\S+` cannot match
        }
        while j < chars.len() && python::is_space(chars[j]) {
            j += 1;
        }
        out.push((pos, j));
        pos = j;
    }
    out
}

/// `rich._wrap.divide_line`.
fn divide_line(chars: &[char], width: usize, fold: bool) -> Vec<usize> {
    let mut breaks = Vec::new();
    let mut cell_offset = 0usize;
    for (start, end) in rich_words(chars) {
        let word = &chars[start..end];
        let word_len = word.len();
        let rstripped = word
            .iter()
            .rposition(|&c| !python::is_space(c))
            .map_or(0, |p| p + 1);
        if width >= cell_offset && width - cell_offset >= rstripped {
            cell_offset += word_len;
        } else if rstripped > width {
            if fold {
                let mut s = start;
                let pieces: Vec<usize> = word.chunks(width.max(1)).map(<[char]>::len).collect();
                for (k, len) in pieces.iter().enumerate() {
                    if s > 0 {
                        breaks.push(s);
                    }
                    if k + 1 == pieces.len() {
                        cell_offset = *len;
                    } else {
                        s += len;
                    }
                }
            } else {
                if start > 0 {
                    breaks.push(start);
                }
                cell_offset = word_len;
            }
        } else if cell_offset > 0 && start > 0 {
            breaks.push(start);
            cell_offset = word_len;
        }
    }
    breaks
}

/// `Text.wrap` of an unstyled text: tabs expanded, split at newlines, every
/// line divided by `divide_line`, trailing blanks beyond the width removed and
/// the rest cropped (`fold`) or cut with an ellipsis.
fn rich_wrap(text: &str, width: usize, fold: bool) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let line = python::expandtabs(line, 8);
        let chars: Vec<char> = line.chars().collect();
        let mut cuts = divide_line(&chars, width, fold);
        cuts.sort_unstable();
        cuts.dedup();
        cuts.push(chars.len());
        let mut prev = 0;
        for cut in cuts {
            if cut < prev {
                continue;
            }
            let mut piece: Vec<char> = chars[prev..cut].to_vec();
            prev = cut;
            // `rstrip_end`: remove whitespace that sticks out beyond the width.
            while piece.len() > width && piece.last().is_some_and(|&c| python::is_space(c)) {
                piece.pop();
            }
            if piece.len() > width {
                if fold {
                    piece.truncate(width);
                } else {
                    piece.truncate(width - 1);
                    piece.push('\u{2026}');
                }
            }
            lines.push(piece.into_iter().collect());
        }
    }
    lines
}

impl Run {
    /// `Run()`: a console on standard error.
    pub fn new() -> Self {
        let width = std::env::var("COLUMNS")
            .ok()
            .and_then(|c| c.trim().parse::<usize>().ok())
            .filter(|&w| w > 0)
            .unwrap_or(80);
        Run {
            width,
            color: std::io::stderr().is_terminal(),
        }
    }

    fn styled(&self, code: &str, text: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }

    fn style_code(style: &str) -> &'static str {
        match style {
            "red" => "31",
            "green" => "32",
            "yellow" => "33",
            "blue" => "34",
            "magenta" => "35",
            "white" => "37",
            _ => "36", // cyan
        }
    }

    /// What `info` writes: `"* {message}"` wrapped to the console width.
    pub fn info_text(&self, message: &str, style: &str) -> String {
        let mut out = String::new();
        for line in rich_wrap(&format!("* {message}"), self.width, true) {
            out.push_str(&self.styled(Self::style_code(style), &line));
            out.push('\n');
        }
        out
    }

    /// `Run.info(message, style="cyan")`: prints `"* {message}"` to standard error.
    pub fn info(&self, message: &str, style: &str) {
        eprint!("{}", self.info_text(message, style));
    }

    /// What `table` writes: a rounded panel of width 80 (`title_align="left"`)
    /// around a table with the cyan column "Key" and the white, expanding
    /// column "Value".
    pub fn table_text(
        &self,
        data: &[(String, TableValue)],
        title: &str,
        border_style: &str,
    ) -> String {
        const PANEL: usize = 80;
        let border = Self::style_code(border_style);
        let b = |s: &str| self.styled(border, s);
        let inner = PANEL - 4; // panel border and padding: the table is 76 wide
        let rows: Vec<(String, String)> =
            data.iter().map(|(k, v)| (k.clone(), v.to_cell())).collect();
        // Key column: the widest line of its cells (at most what leaves a few cells for the value).
        let widest = |s: &str| {
            python::expandtabs(s, 8)
                .split('\n')
                .map(|l| l.chars().count())
                .max()
                .unwrap_or(0)
        };
        let key_content = rows
            .iter()
            .map(|(k, _)| widest(k))
            .chain(std::iter::once(3))
            .max()
            .unwrap_or(3)
            .min(inner - 3 - 4 - 8);
        let key_w = key_content + 2;
        let val_w = inner - 3 - key_w;
        let (kc, vc) = (key_w - 2, val_w - 2);
        let bar = |n: usize, c: char| c.to_string().repeat(n);

        let mut lines: Vec<String> = Vec::new();
        lines.push(format!(
            "{}{}{}{}{}",
            b("\u{250f}"),
            b(&bar(key_w, '\u{2501}')),
            b("\u{2533}"),
            b(&bar(val_w, '\u{2501}')),
            b("\u{2513}")
        ));
        lines.push(format!(
            "{} {} {} {} {}",
            b("\u{2503}"),
            self.styled("1", &format!("{:<kc$}", "Key")),
            b("\u{2503}"),
            self.styled("1", &format!("{:<vc$}", "Value")),
            b("\u{2503}")
        ));
        lines.push(format!(
            "{}{}{}{}{}",
            b("\u{2521}"),
            b(&bar(key_w, '\u{2501}')),
            b("\u{2547}"),
            b(&bar(val_w, '\u{2501}')),
            b("\u{2529}")
        ));
        for (k, v) in &rows {
            let kl = rich_wrap(k, kc, false);
            let vl = rich_wrap(v, vc, false);
            for i in 0..kl.len().max(vl.len()) {
                let ks = kl.get(i).map_or("", String::as_str);
                let vs = vl.get(i).map_or("", String::as_str);
                lines.push(format!(
                    "{} {} {} {} {}",
                    b("\u{2502}"),
                    self.styled("36", &python::ljust(ks, kc)),
                    b("\u{2502}"),
                    self.styled("37", &python::ljust(vs, vc)),
                    b("\u{2502}")
                ));
            }
        }
        lines.push(format!(
            "{}{}{}{}{}",
            b("\u{2514}"),
            b(&bar(key_w, '\u{2500}')),
            b("\u{2534}"),
            b(&bar(val_w, '\u{2500}')),
            b("\u{2518}")
        ));

        let mut title_chars: Vec<char> = title.chars().collect();
        if title_chars.len() > PANEL - 4 - 2 {
            title_chars.truncate(PANEL - 4 - 3);
            title_chars.push('\u{2026}');
        }
        let title_len = title_chars.len();
        let title: String = title_chars.into_iter().collect();
        // corner, dash, space, title, space, fill, corner
        let fill = PANEL - 5 - title_len;
        let mut out = String::new();
        out.push_str(&format!(
            "{}{} {} {}{}\n",
            b("\u{256d}"),
            b("\u{2500}"),
            title,
            b(&bar(fill, '\u{2500}')),
            b("\u{256e}")
        ));
        for l in &lines {
            out.push_str(&format!("{} {} {}\n", b("\u{2502}"), l, b("\u{2502}")));
        }
        out.push_str(&format!(
            "{}{}{}\n",
            b("\u{2570}"),
            b(&bar(PANEL - 2, '\u{2500}')),
            b("\u{256f}")
        ));
        out
    }

    /// `Run.table(data, title="Info", border_style="cyan")`: prints the panel to standard error.
    pub fn table(&self, data: &[(String, TableValue)], title: &str, border_style: &str) {
        eprint!("{}", self.table_text(data, title, border_style));
    }
}

// ---------------------------------------------------------------------------
// Timer, TimeDelta, TimeCode
// ---------------------------------------------------------------------------

/// `datetime.timedelta`, as a number of microseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct TimeDelta {
    /// Total microseconds (negative for a negative timedelta).
    pub microseconds: i64,
}

impl TimeDelta {
    /// `timedelta(seconds=x)`: the integer part exactly, the fraction rounded
    /// to whole microseconds (half to even), like CPython's `accum`.
    pub fn from_seconds(seconds: f64) -> TimeDelta {
        let intpart = seconds.trunc();
        let frac = seconds - intpart;
        let leftover_us = frac * 1e6;
        let mut whole_us = leftover_us.round();
        if (whole_us - leftover_us).abs() == 0.5 {
            // Exactly halfway: round to even.
            whole_us = 2.0 * (leftover_us / 2.0).round();
        }
        TimeDelta {
            microseconds: intpart as i64 * 1_000_000 + whole_us as i64,
        }
    }

    /// `td.total_seconds()`.
    pub fn total_seconds(&self) -> f64 {
        self.microseconds as f64 / 1e6
    }
}

impl std::fmt::Display for TimeDelta {
    /// `str(timedelta)`: `[D day[s], ]H:MM:SS[.ffffff]`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let us_per_day = 86_400_000_000i64;
        let days = self.microseconds.div_euclid(us_per_day);
        let rest = self.microseconds.rem_euclid(us_per_day);
        let seconds = rest / 1_000_000;
        let us = rest % 1_000_000;
        let (h, m, s) = (seconds / 3600, (seconds % 3600) / 60, seconds % 60);
        if days != 0 {
            let plural = if days.abs() != 1 { "s" } else { "" };
            write!(f, "{days} day{plural}, ")?;
        }
        write!(f, "{h}:{m:02}:{s:02}")?;
        if us != 0 {
            write!(f, ".{us:06}")?;
        }
        Ok(())
    }
}

/// `pooltool.utils.Timer`: measures the time since its creation.
#[derive(Debug, Clone)]
pub struct Timer {
    /// `timer_start`.
    pub timer_start: SystemTime,
}

impl Default for Timer {
    fn default() -> Self {
        Timer::new()
    }
}

impl Timer {
    /// `Timer()`.
    pub fn new() -> Timer {
        Timer {
            timer_start: Timer::timestamp(),
        }
    }

    /// `Timer.timestamp()`: now.
    pub fn timestamp() -> SystemTime {
        SystemTime::now()
    }

    /// `timedelta_to_checkpoint(timestamp)`: `timestamp - timer_start`.
    pub fn timedelta_to_checkpoint(&self, timestamp: SystemTime) -> TimeDelta {
        let microseconds = match timestamp.duration_since(self.timer_start) {
            Ok(d) => d.as_micros() as i64,
            Err(e) => -(e.duration().as_micros() as i64),
        };
        TimeDelta { microseconds }
    }

    /// `time_elapsed()`: `"HH:MM:SS"` since the start.
    pub fn time_elapsed(&self) -> String {
        Timer::format_time(self.timedelta_to_checkpoint(Timer::timestamp()))
    }

    /// `format_time(timedelta)`: `int(total_seconds)` split by `divmod` into
    /// hours, minutes and seconds, each `:02d`.
    pub fn format_time(timedelta: TimeDelta) -> String {
        let total_seconds = timedelta.total_seconds().trunc() as i64;
        let (hours, remainder) = (
            total_seconds.div_euclid(3600),
            total_seconds.rem_euclid(3600),
        );
        let (minutes, seconds) = (remainder / 60, remainder % 60);
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    }

    /// `Timer.factory()`.
    pub fn factory() -> Timer {
        Timer::new()
    }
}

/// `pooltool.utils.TimeCode`: times a block of code and reports it on
/// standard error when it ends. Python's `with` block becomes the lifetime of
/// the value: create it where the block starts, call [`TimeCode::exit`] (or
/// let it drop) where the block ends. A drop during a panic reports the error
/// message.
#[derive(Debug)]
pub struct TimeCode {
    /// No output; read the result from [`TimeCode::time`].
    pub quiet: bool,
    /// Prefix of the report (default "Code finished after").
    pub message: String,
    start_time: f64,
    /// `self.time`, set when the block ends.
    pub time: Option<TimeDelta>,
    finished: bool,
}

fn unix_time() -> f64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

impl TimeCode {
    /// `TimeCode(quiet, message)` followed by `__enter__`. An empty message
    /// gives the default, as `message or "Code finished after"` does.
    pub fn new(quiet: bool, message: Option<&str>) -> TimeCode {
        TimeCode {
            quiet,
            message: match message {
                Some(m) if !m.is_empty() => m.to_owned(),
                _ => "Code finished after".to_owned(),
            },
            start_time: unix_time(),
            time: None,
            finished: false,
        }
    }

    /// The line `__exit__` prints for a block that took `time`.
    pub fn report(&self, time: TimeDelta, error: bool) -> String {
        if error {
            format!("Code encountered error after {time}")
        } else {
            format!("{} {time}", self.message)
        }
    }

    /// `__exit__(exception_type, ...)`: stores `time` and prints the report
    /// (green, or red for `error`) unless quiet.
    pub fn exit(&mut self, error: bool) {
        if self.finished {
            return;
        }
        self.finished = true;
        let time = TimeDelta::from_seconds(unix_time() - self.start_time);
        self.time = Some(time);
        if !self.quiet {
            let run = Run::new();
            let text = self.report(time, error);
            let code = if error { "31" } else { "32" };
            for line in rich_wrap(&text, run.width, true) {
                eprintln!("{}", run.styled(code, &line));
            }
        }
    }
}

impl Drop for TimeCode {
    fn drop(&mut self) {
        self.exit(std::thread::panicking());
    }
}

// ---------------------------------------------------------------------------
// Memory, file sizes
// ---------------------------------------------------------------------------

/// `get_total_memory_usage()`: the resident memory of this process in bytes.
/// Python adds the resident memory of all child processes; the port starts
/// none (the GUI simulates on threads), so this is the process alone. Returns
/// 0 where the platform gives no figure.
pub fn get_total_memory_usage() -> u64 {
    memory_stats::memory_stats().map_or(0, |m| m.physical_mem as u64)
}

/// `human_readable_file_size(nbytes)`: `"0 B"`, `"100 B"`, `"1 KB"`, `"1.5 KB"`:
/// divides by 1024 while at least 1024, prints two decimals and strips
/// trailing zeros and the point.
pub fn human_readable_file_size(nbytes: f64) -> String {
    const SUFFIXES: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if nbytes == 0.0 {
        return "0 B".to_owned();
    }
    let mut nbytes = nbytes;
    let mut i = 0;
    while nbytes >= 1024.0 && i < SUFFIXES.len() - 1 {
        nbytes /= 1024.0;
        i += 1;
    }
    let f = python::format_f(nbytes, 2);
    let f = f.trim_end_matches('0').trim_end_matches('.');
    format!("{f} {}", SUFFIXES[i])
}
