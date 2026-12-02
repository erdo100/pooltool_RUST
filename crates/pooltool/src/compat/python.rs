//! No Python original: CPython semantics: float repr, `%`, `//`, `round`, `int()`, `textwrap.fill`, `collections.Counter`.
//!
//! Work package C01 (see `port/packages.md`). Everything here replaces a piece
//! of the Python standard library that pooltool uses and whose result is part of
//! the observable behavior (error text, file contents, log lines). The reference
//! is CPython 3.13.7; `fixtures/c01/` holds what it produced.
//!
//! | Python | Rust |
//! |---|---|
//! | `repr(x)`, `str(x)` of a float | [`float_repr`], [`float_str`] |
//! | `f"{x:.2f}"` | [`format_f`] |
//! | `a % b`, `a // b`, `divmod(a, b)` on floats | [`float_mod`], [`float_floordiv`], [`float_divmod`] |
//! | the same on ints | [`int_mod`], [`int_floordiv`], [`int_divmod`] |
//! | `a / b` on Python floats | [`float_div`] |
//! | `round(x)`, `round(x, n)` | [`round`], [`round_ndigits`] |
//! | `int(x)`, `math.floor(x)`, `math.ceil(x)` | [`int_from_float`], [`math_floor`], [`math_ceil`] |
//! | `" ".join(text.split())` | [`normalize_whitespace`] |
//! | `textwrap.fill`, `textwrap.wrap`, `TextWrapper` | [`textwrap_fill`], [`textwrap_wrap`], [`TextWrapper`] |
//! | `collections.Counter` | [`Counter`] |
//!
//! Python ints are unbounded; here they are `i64`. The only inputs where that
//! differs are results beyond `i64` (a float of magnitude 2**63 or more through
//! `round`/`int`/`floor`/`ceil`, `i64::MIN // -1`): they return
//! [`Error::Overflow`], where Python returns a big int. Nothing in pooltool
//! reaches them.

use std::fmt::Write as _;

use crate::compat::IndexMap;
use crate::error::{Error, Result};

// ---------------------------------------------------------------------------
// Character classes of the `str` and `re` modules
// ---------------------------------------------------------------------------

fn in_ranges(table: &[(u32, u32)], c: char) -> bool {
    let c = c as u32;
    table
        .binary_search_by(|&(lo, hi)| {
            if c < lo {
                std::cmp::Ordering::Greater
            } else if c > hi {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// `str.isspace()` of one character. Differs from [`char::is_whitespace`] in
/// U+001C to U+001F, which Python counts as whitespace.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

/// `str.isalnum()` of one character.
pub fn is_alnum(c: char) -> bool {
    in_ranges(unicode::ALNUM, c)
}

/// `str.isdecimal()` of one character; the regex class `\d` of a `str` pattern.
pub fn is_decimal(c: char) -> bool {
    in_ranges(unicode::DECIMAL, c)
}

/// The regex class `\w` of a `str` pattern: `str.isalnum()` or `_`.
pub fn is_word_char(c: char) -> bool {
    c == '_' || is_alnum(c)
}

/// `str.split()` without arguments: runs of whitespace separate the words, and
/// there are no empty words.
pub fn split_whitespace(text: &str) -> Vec<&str> {
    text.split(is_space).filter(|w| !w.is_empty()).collect()
}

/// `" ".join(text.split())` (`pooltool.error._normalize_whitespace`).
pub fn normalize_whitespace(text: &str) -> String {
    split_whitespace(text).join(" ")
}

/// `str.strip()` is empty: the text is empty or all whitespace.
fn is_blank(chars: &[char]) -> bool {
    chars.iter().all(|&c| is_space(c))
}

/// `str.ljust(width)` (counts code points).
pub fn ljust(text: &str, width: usize) -> String {
    let n = text.chars().count();
    let mut s = text.to_owned();
    for _ in n..width {
        s.push(' ');
    }
    s
}

/// `str.expandtabs(tabsize)`.
pub fn expandtabs(text: &str, tabsize: i64) -> String {
    let mut out = String::with_capacity(text.len());
    let mut column: i64 = 0;
    for c in text.chars() {
        match c {
            '\t' => {
                if tabsize > 0 {
                    let incr = tabsize - (column % tabsize);
                    for _ in 0..incr {
                        out.push(' ');
                    }
                    column += incr;
                }
            }
            '\n' | '\r' => {
                out.push(c);
                column = 0;
            }
            _ => {
                out.push(c);
                column += 1;
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Floats: repr and formatting
// ---------------------------------------------------------------------------

/// `repr(x)` of a Python float: the shortest digit string that reads back as
/// the same double, in fixed notation for decimal exponents -4 to 15 and in
/// exponent notation (`1e+16`, `1e-05`) otherwise; `nan`, `inf`, `-inf`; `-0.0`.
pub fn float_repr(x: f64) -> String {
    if x.is_nan() {
        return "nan".to_owned();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf" } else { "-inf" }.to_owned();
    }
    // Rust's `{:e}` writes the shortest round-trip digits, like CPython's
    // `float_repr_style = "short"` (David Gay's mode 0): "d.ddde-5", "0e0".
    let sci = format!("{x:e}");
    let (sign, rest) = match sci.strip_prefix('-') {
        Some(r) => ("-", r),
        None => ("", sci.as_str()),
    };
    let (mantissa, exp) = rest.split_once('e').expect("`{:e}` always has an exponent");
    let exp: i32 = exp.parse().expect("exponent of `{:e}` is an integer");
    let digits: String = mantissa.chars().filter(|&c| c != '.').collect();
    let n = digits.len() as i32;
    // The value is 0.<digits> * 10**decpt.
    let decpt = exp + 1;
    let mut out = String::from(sign);
    if decpt <= -4 || decpt > 16 {
        out.push_str(&digits[..1]);
        if n > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        let e = decpt - 1;
        let _ = write!(out, "e{}{:02}", if e < 0 { '-' } else { '+' }, e.abs());
    } else if decpt <= 0 {
        out.push_str("0.");
        for _ in 0..(-decpt) {
            out.push('0');
        }
        out.push_str(&digits);
    } else if decpt >= n {
        out.push_str(&digits);
        for _ in 0..(decpt - n) {
            out.push('0');
        }
        out.push_str(".0");
    } else {
        out.push_str(&digits[..decpt as usize]);
        out.push('.');
        out.push_str(&digits[decpt as usize..]);
    }
    out
}

/// `str(x)` of a Python float (the same as `repr`).
pub fn float_str(x: f64) -> String {
    float_repr(x)
}

/// `f"{x:.{prec}f}"`: fixed notation with `prec` decimals, correctly rounded
/// (ties to even on the exact value); `nan`, `inf`, `-inf`.
pub fn format_f(x: f64, prec: usize) -> String {
    if x.is_nan() {
        "nan".to_owned()
    } else if x.is_infinite() {
        if x > 0.0 { "inf" } else { "-inf" }.to_owned()
    } else {
        format!("{x:.prec$}")
    }
}

// ---------------------------------------------------------------------------
// `/`, `%`, `//`, `divmod`
// ---------------------------------------------------------------------------

/// `a / b` for Python floats: `ZeroDivisionError("float division by zero")`
/// when `b` is zero (numpy scalars and arrays do not raise: use `/` there).
pub fn float_div(a: f64, b: f64) -> Result<f64> {
    if b == 0.0 {
        return Err(Error::ZeroDivision("float division by zero".to_owned()));
    }
    Ok(a / b)
}

/// `a % b` for Python floats (CPython `float_rem`): the result has the sign of
/// `b`; a zero result takes the sign of `b` too.
pub fn float_mod(a: f64, b: f64) -> Result<f64> {
    if b == 0.0 {
        return Err(Error::ZeroDivision("float modulo by zero".to_owned()));
    }
    let mut m = a % b; // C fmod
    if m != 0.0 {
        if (b < 0.0) != (m < 0.0) {
            m += b;
        }
    } else {
        m = 0.0_f64.copysign(b);
    }
    Ok(m)
}

fn float_div_mod(vx: f64, wx: f64) -> (f64, f64) {
    let mut m = vx % wx;
    let mut div = (vx - m) / wx;
    if m != 0.0 {
        if (wx < 0.0) != (m < 0.0) {
            m += wx;
            div -= 1.0;
        }
    } else {
        m = 0.0_f64.copysign(wx);
    }
    let floordiv = if div != 0.0 {
        let mut f = div.floor();
        if div - f > 0.5 {
            f += 1.0;
        }
        f
    } else {
        0.0_f64.copysign(vx / wx)
    };
    (floordiv, m)
}

/// `a // b` for Python floats (CPython `float_floor_div`).
pub fn float_floordiv(a: f64, b: f64) -> Result<f64> {
    if b == 0.0 {
        return Err(Error::ZeroDivision(
            "float floor division by zero".to_owned(),
        ));
    }
    Ok(float_div_mod(a, b).0)
}

/// `divmod(a, b)` for Python floats: `(a // b, a % b)`.
pub fn float_divmod(a: f64, b: f64) -> Result<(f64, f64)> {
    if b == 0.0 {
        return Err(Error::ZeroDivision("float divmod()".to_owned()));
    }
    Ok(float_div_mod(a, b))
}

fn int_div_mod(a: i64, b: i64) -> Result<(i64, i64)> {
    let q = a.checked_div(b).ok_or_else(|| {
        Error::Overflow("integer result does not fit in a 64-bit integer".to_owned())
    })?;
    let r = a % b;
    if r != 0 && ((r < 0) != (b < 0)) {
        Ok((q - 1, r + b))
    } else {
        Ok((q, r))
    }
}

/// `a // b` for Python ints: floors toward minus infinity. `ZeroDivisionError`
/// for `b == 0`; [`Error::Overflow`] for `i64::MIN // -1`.
pub fn int_floordiv(a: i64, b: i64) -> Result<i64> {
    if b == 0 {
        return Err(Error::ZeroDivision(
            "integer division or modulo by zero".to_owned(),
        ));
    }
    Ok(int_div_mod(a, b)?.0)
}

/// `a % b` for Python ints: the result has the sign of `b`.
pub fn int_mod(a: i64, b: i64) -> Result<i64> {
    if b == 0 {
        return Err(Error::ZeroDivision("integer modulo by zero".to_owned()));
    }
    if b == -1 {
        return Ok(0);
    }
    Ok(int_div_mod(a, b)?.1)
}

/// `divmod(a, b)` for Python ints.
pub fn int_divmod(a: i64, b: i64) -> Result<(i64, i64)> {
    if b == 0 {
        return Err(Error::ZeroDivision(
            "integer division or modulo by zero".to_owned(),
        ));
    }
    int_div_mod(a, b)
}

// ---------------------------------------------------------------------------
// round, int, floor, ceil
// ---------------------------------------------------------------------------

/// The conversion of a float to a Python int: `ValueError` for NaN,
/// `OverflowError` for infinity (and, unlike Python, for results beyond `i64`).
fn to_int(x: f64) -> Result<i64> {
    if x.is_nan() {
        return Err(Error::Value(
            "cannot convert float NaN to integer".to_owned(),
        ));
    }
    if x.is_infinite() {
        return Err(Error::Overflow(
            "cannot convert float infinity to integer".to_owned(),
        ));
    }
    if x >= 9223372036854775808.0 || x < -9223372036854775808.0 {
        return Err(Error::Overflow(
            "float does not fit in a 64-bit integer (Python would return a big int)".to_owned(),
        ));
    }
    Ok(x as i64)
}

/// `int(x)` of a Python float: truncation toward zero.
pub fn int_from_float(x: f64) -> Result<i64> {
    to_int(x.trunc())
}

/// `math.floor(x)` of a Python float, as an int.
pub fn math_floor(x: f64) -> Result<i64> {
    to_int(x.floor())
}

/// `math.ceil(x)` of a Python float, as an int.
pub fn math_ceil(x: f64) -> Result<i64> {
    to_int(x.ceil())
}

/// `round(x)` of a Python float: rounds half to even, returns an int.
pub fn round(x: f64) -> Result<i64> {
    if x.is_finite() {
        let mut r = x.round(); // half away from zero, like C `round`
        if (x - r).abs() == 0.5 {
            r = 2.0 * (x / 2.0).round();
        }
        to_int(r)
    } else {
        to_int(x)
    }
}

/// `round(x, ndigits)` of a Python float: the correctly rounded decimal value
/// (ties to even on the exact binary value), read back as a double. NaN and
/// infinity return themselves; `OverflowError` when the rounded value is too
/// large.
pub fn round_ndigits(x: f64, ndigits: i64) -> Result<f64> {
    // CPython's NDIGITS_MAX and NDIGITS_MIN.
    const NDIGITS_MAX: i64 = 323;
    const NDIGITS_MIN: i64 = -308;
    if !x.is_finite() || x == 0.0 {
        return Ok(x);
    }
    if ndigits > NDIGITS_MAX {
        return Ok(x);
    }
    if ndigits < NDIGITS_MIN {
        return Ok(0.0 * x);
    }
    let y = if ndigits >= 0 {
        // Rust formats with the exact decimal value and rounds ties to even.
        format!("{x:.prec$}", prec = ndigits as usize)
            .parse::<f64>()
            .expect("a formatted float parses")
    } else {
        round_to_tens(x, (-ndigits) as usize)
    };
    if y.is_infinite() {
        return Err(Error::Overflow(
            "rounded value too large to represent".to_owned(),
        ));
    }
    Ok(y)
}

/// `x` rounded to a multiple of `10**k` (`k >= 1`), half to even, from the
/// exact decimal expansion of `x`.
fn round_to_tens(x: f64, k: usize) -> f64 {
    // A double has at most 1074 fractional digits, so this is exact.
    let exact = format!("{:.1100}", x.abs());
    let (int_part, frac_part) = exact.split_once('.').expect("a precision was given");
    let digits: Vec<u8> = int_part.bytes().map(|b| b - b'0').collect();
    let mut kept: Vec<u8>;
    let up;
    if digits.len() < k {
        // Every digit is dropped: the leading dropped digit is a zero one
        // position above the integer part, so x < 10**k / 2... unless exactly
        // the integer part has k digits (handled below), so this is zero.
        kept = Vec::new();
        up = false;
    } else {
        let cut = digits.len() - k;
        kept = digits[..cut].to_vec();
        let first = digits[cut];
        let rest_nonzero =
            digits[cut + 1..].iter().any(|&d| d != 0) || frac_part.bytes().any(|b| b != b'0');
        let last_kept_odd = kept.last().is_some_and(|&d| d % 2 == 1);
        up = first > 5 || (first == 5 && (rest_nonzero || last_kept_odd));
    }
    if up {
        // Add one to the kept digits.
        let mut i = kept.len();
        loop {
            if i == 0 {
                kept.insert(0, 1);
                break;
            }
            i -= 1;
            if kept[i] == 9 {
                kept[i] = 0;
            } else {
                kept[i] += 1;
                break;
            }
        }
    }
    let mut s: String = kept.iter().map(|&d| (b'0' + d) as char).collect();
    if s.is_empty() {
        s.push('0');
    }
    if s != "0" {
        for _ in 0..k {
            s.push('0');
        }
    }
    let y: f64 = s.parse().expect("a digit string parses");
    if x < 0.0 { -y } else { y }
}

// ---------------------------------------------------------------------------
// textwrap
// ---------------------------------------------------------------------------

/// `textwrap.TextWrapper` of CPython 3.13: the same options, the same defaults
/// and the same chunking (`wordsep_re`) and filling (`_wrap_chunks`,
/// `_handle_long_word`). Lengths count code points, as in Python.
#[derive(Debug, Clone, PartialEq)]
pub struct TextWrapper {
    /// Maximum line length (default 70).
    pub width: i64,
    /// Prepended to the first line.
    pub initial_indent: String,
    /// Prepended to every other line.
    pub subsequent_indent: String,
    /// Expand tabs before wrapping (default true).
    pub expand_tabs: bool,
    /// Replace every whitespace character by a space (default true).
    pub replace_whitespace: bool,
    /// Put two spaces after a sentence end (default false).
    pub fix_sentence_endings: bool,
    /// Break words longer than `width` (default true).
    pub break_long_words: bool,
    /// Drop whitespace at the start and end of lines (default true).
    pub drop_whitespace: bool,
    /// Break after hyphens of compound words (default true).
    pub break_on_hyphens: bool,
    /// Tab stops of `expand_tabs` (default 8).
    pub tabsize: i64,
    /// Truncate the output to this many lines.
    pub max_lines: Option<i64>,
    /// Appended to the last line of truncated output (default `" [...]"`).
    pub placeholder: String,
}

impl Default for TextWrapper {
    fn default() -> Self {
        TextWrapper {
            width: 70,
            initial_indent: String::new(),
            subsequent_indent: String::new(),
            expand_tabs: true,
            replace_whitespace: true,
            fix_sentence_endings: false,
            break_long_words: true,
            drop_whitespace: true,
            break_on_hyphens: true,
            tabsize: 8,
            max_lines: None,
            placeholder: " [...]".to_owned(),
        }
    }
}

type Chunk = Vec<char>;

fn is_wrap_space(c: char) -> bool {
    // `_whitespace = '\t\n\x0b\x0c\r '`
    matches!(c, '\t' | '\n' | '\x0b' | '\x0c' | '\r' | ' ')
}

/// `word_punct = [\w!"'&.,?]`
fn is_word_punct(c: char) -> bool {
    is_word_char(c) || matches!(c, '!' | '"' | '\'' | '&' | '.' | ',' | '?')
}

/// `letter = [^\d\W]`
fn is_letter(c: char) -> bool {
    is_word_char(c) && !is_decimal(c)
}

/// `-{2,}` at `i` followed by `\w`; returns the end of the hyphens.
fn dash_run_before_word(t: &[char], i: usize) -> Option<usize> {
    let mut j = i;
    while j < t.len() && t[j] == '-' {
        j += 1;
    }
    (j - i >= 2 && j < t.len() && is_word_char(t[j])).then_some(j)
}

/// `TextWrapper.wordsep_re.split(text)` without the empty strings: whitespace
/// runs, em-dashes between words, and words that end at a space, at the end of
/// the text, after a hyphen of a compound word, or before an em-dash. The
/// regular expression is matched by hand (it only has lookarounds of fixed
/// width), position by position, in the order of its alternatives.
fn wordsep_split(t: &[char]) -> Vec<Chunk> {
    let n = t.len();
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        // Any whitespace.
        if is_wrap_space(t[i]) {
            let mut j = i;
            while j < n && is_wrap_space(t[j]) {
                j += 1;
            }
            out.push(t[i..j].to_vec());
            i = j;
            continue;
        }
        // Em-dash between words: (?<=word_punct) -{2,} (?=\w)
        if i > 0
            && is_word_punct(t[i - 1])
            && t[i] == '-'
            && let Some(j) = dash_run_before_word(t, i)
        {
            out.push(t[i..j].to_vec());
            i = j;
            continue;
        }
        // Word, possibly hyphenated: non-whitespace (lazy), then one of three endings.
        let mut j = i + 1;
        let end = loop {
            // Hyphenated word.
            if j < n && t[j] == '-' {
                let behind = (j >= 2 && is_letter(t[j - 2]) && is_letter(t[j - 1]))
                    || (j >= 3 && is_letter(t[j - 3]) && t[j - 2] == '-' && is_letter(t[j - 1]));
                let k = j + 1;
                let ahead = k < n
                    && is_letter(t[k])
                    && ((k + 2 < n && t[k + 1] == '-' && is_letter(t[k + 2]))
                        || (k + 1 < n && is_letter(t[k + 1])));
                if behind && ahead {
                    break j + 1;
                }
            }
            // End of word.
            if j == n || is_wrap_space(t[j]) {
                break j;
            }
            // Em-dash.
            if is_word_punct(t[j - 1]) && dash_run_before_word(t, j).is_some() {
                break j;
            }
            j += 1;
        };
        out.push(t[i..end].to_vec());
        i = end;
    }
    out
}

/// `TextWrapper.wordsep_simple_re.split(text)` without the empty strings.
fn wordsep_simple_split(t: &[char]) -> Vec<Chunk> {
    let mut out: Vec<Chunk> = Vec::new();
    let mut i = 0;
    while i < t.len() {
        let space = is_wrap_space(t[i]);
        let mut j = i;
        while j < t.len() && is_wrap_space(t[j]) == space {
            j += 1;
        }
        out.push(t[i..j].to_vec());
        i = j;
    }
    out
}

impl TextWrapper {
    /// `TextWrapper(width=width)`.
    pub fn with_width(width: i64) -> Self {
        TextWrapper {
            width,
            ..Default::default()
        }
    }

    fn munge_whitespace(&self, text: &str) -> String {
        let mut text = if self.expand_tabs {
            expandtabs(text, self.tabsize)
        } else {
            text.to_owned()
        };
        if self.replace_whitespace {
            text = text
                .chars()
                .map(|c| if is_wrap_space(c) { ' ' } else { c })
                .collect();
        }
        text
    }

    fn split(&self, text: &str) -> Vec<Chunk> {
        let t: Vec<char> = text.chars().collect();
        if self.break_on_hyphens {
            wordsep_split(&t)
        } else {
            wordsep_simple_split(&t)
        }
    }

    /// `sentence_end_re.search(chunk)`: a lowercase letter, `.`, `!` or `?`, and
    /// an optional quote, at the end of the chunk.
    fn ends_sentence(chunk: &[char]) -> bool {
        let mut end = chunk.len();
        if end > 0 && matches!(chunk[end - 1], '"' | '\'') {
            end -= 1;
        }
        end >= 2 && matches!(chunk[end - 1], '.' | '!' | '?') && chunk[end - 2].is_ascii_lowercase()
    }

    fn fix_sentence_endings(chunks: &mut [Chunk]) {
        let mut i = 0;
        while i + 1 < chunks.len() {
            if chunks[i + 1] == [' '] && Self::ends_sentence(&chunks[i]) {
                chunks[i + 1] = vec![' ', ' '];
                i += 2;
            } else {
                i += 1;
            }
        }
    }

    fn handle_long_word(
        &self,
        reversed_chunks: &mut Vec<Chunk>,
        cur_line: &mut Vec<Chunk>,
        cur_len: i64,
        width: i64,
    ) {
        // Make sure at least one character is stripped off on every pass.
        let space_left = if width < 1 { 1 } else { width - cur_len };
        if self.break_long_words {
            // Put as much of the next chunk onto the current line as will fit.
            let mut end = space_left;
            let chunk = reversed_chunks
                .last_mut()
                .expect("called with a chunk left");
            let len = chunk.len() as i64;
            if self.break_on_hyphens && len > space_left {
                // Break after the last hyphen, but only if there are non-hyphens before it.
                let limit = space_left.clamp(0, len) as usize;
                if let Some(h) = chunk[..limit].iter().rposition(|&c| c == '-')
                    && h > 0
                    && chunk[..h].iter().any(|&c| c != '-')
                {
                    end = h as i64 + 1;
                }
            }
            let end = end.clamp(0, len) as usize;
            cur_line.push(chunk[..end].to_vec());
            *chunk = chunk[end..].to_vec();
        } else if cur_line.is_empty() {
            // Keep the long word intact; only if nothing is on the line yet.
            cur_line.push(reversed_chunks.pop().expect("called with a chunk left"));
        }
    }

    fn wrap_chunks(&self, mut chunks: Vec<Chunk>) -> Result<Vec<String>> {
        let mut lines: Vec<String> = Vec::new();
        if self.width <= 0 {
            return Err(Error::Value(format!(
                "invalid width {} (must be > 0)",
                self.width
            )));
        }
        if let Some(max_lines) = self.max_lines {
            let indent = if max_lines > 1 {
                &self.subsequent_indent
            } else {
                &self.initial_indent
            };
            let placeholder_len = self
                .placeholder
                .trim_start_matches(is_space)
                .chars()
                .count();
            if (indent.chars().count() + placeholder_len) as i64 > self.width {
                return Err(Error::Value(
                    "placeholder too large for max width".to_owned(),
                ));
            }
        }
        // `chunks` is a stack: the next chunk is the last element.
        chunks.reverse();
        // CPython loops forever (and grows `lines`) for a few option combinations in
        // which a pass takes nothing off the stack; the port reports it instead.
        let mut stalled = 0;
        let mut last_remaining = usize::MAX;
        while !chunks.is_empty() {
            let remaining: usize = chunks.iter().map(Vec::len).sum();
            if remaining == last_remaining {
                stalled += 1;
                if stalled >= 3 {
                    return Err(Error::Runtime(
                        "textwrap makes no progress with these options (CPython never returns)"
                            .to_owned(),
                    ));
                }
            } else {
                stalled = 0;
            }
            last_remaining = remaining;
            let mut cur_line: Vec<Chunk> = Vec::new();
            let mut cur_len: i64 = 0;
            let indent = if lines.is_empty() {
                &self.initial_indent
            } else {
                &self.subsequent_indent
            };
            let width = self.width - indent.chars().count() as i64;

            // First chunk on the line is whitespace: drop it, unless this is the very
            // beginning of the text.
            if self.drop_whitespace
                && is_blank(chunks.last().expect("not empty"))
                && !lines.is_empty()
            {
                chunks.pop();
            }
            while let Some(last) = chunks.last() {
                let l = last.len() as i64;
                if cur_len + l <= width {
                    cur_line.push(chunks.pop().expect("not empty"));
                    cur_len += l;
                } else {
                    break;
                }
            }
            // The next chunk is too big to fit on any line.
            if chunks.last().is_some_and(|c| c.len() as i64 > width) {
                self.handle_long_word(&mut chunks, &mut cur_line, cur_len, width);
                cur_len = cur_line.iter().map(|c| c.len() as i64).sum();
            }
            // If the last chunk on this line is all whitespace, drop it.
            if self.drop_whitespace && cur_line.last().is_some_and(|c| is_blank(c)) {
                cur_len -= cur_line.last().expect("checked").len() as i64;
                cur_line.pop();
            }
            if !cur_line.is_empty() {
                let rest_is_blank_tail = chunks.is_empty()
                    || (self.drop_whitespace && chunks.len() == 1 && is_blank(&chunks[0]));
                if self.max_lines.is_none()
                    || (lines.len() as i64) + 1 < self.max_lines.unwrap_or(0)
                    || (rest_is_blank_tail && cur_len <= width)
                {
                    lines.push(join_line(indent, &cur_line));
                } else {
                    let mut finished = false;
                    while let Some(last) = cur_line.last() {
                        let last_blank = is_blank(last);
                        let last_len = last.len() as i64;
                        if !last_blank && cur_len + self.placeholder.chars().count() as i64 <= width
                        {
                            cur_line.push(self.placeholder.chars().collect());
                            lines.push(join_line(indent, &cur_line));
                            finished = true;
                            break;
                        }
                        cur_len -= last_len;
                        cur_line.pop();
                    }
                    if !finished {
                        if let Some(prev) = lines.last() {
                            let prev_line = prev.trim_end_matches(is_space).to_owned();
                            if (prev_line.chars().count() + self.placeholder.chars().count()) as i64
                                <= self.width
                            {
                                *lines.last_mut().expect("checked") =
                                    format!("{prev_line}{}", self.placeholder);
                                break;
                            }
                        }
                        lines.push(format!(
                            "{indent}{}",
                            self.placeholder.trim_start_matches(is_space)
                        ));
                    }
                    break;
                }
            }
        }
        Ok(lines)
    }

    /// `TextWrapper.wrap(text)`: the lines. `ValueError` for a width below 1 or
    /// a placeholder that does not fit.
    pub fn wrap(&self, text: &str) -> Result<Vec<String>> {
        let text = self.munge_whitespace(text);
        let mut chunks = self.split(&text);
        if self.fix_sentence_endings {
            Self::fix_sentence_endings(&mut chunks);
        }
        self.wrap_chunks(chunks)
    }

    /// `TextWrapper.fill(text)`: the lines joined by `"\n"`.
    pub fn fill(&self, text: &str) -> Result<String> {
        Ok(self.wrap(text)?.join("\n"))
    }
}

fn join_line(indent: &str, cur_line: &[Chunk]) -> String {
    let mut s = String::from(indent);
    for chunk in cur_line {
        s.extend(chunk.iter());
    }
    s
}

/// `textwrap.wrap(text, width)`.
pub fn textwrap_wrap(text: &str, width: i64) -> Result<Vec<String>> {
    TextWrapper::with_width(width).wrap(text)
}

/// `textwrap.fill(text, width)`.
pub fn textwrap_fill(text: &str, width: i64) -> Result<String> {
    TextWrapper::with_width(width).fill(text)
}

// ---------------------------------------------------------------------------
// collections.Counter
// ---------------------------------------------------------------------------

/// `collections.Counter` with string keys (the score of a game, the fouls of
/// a player): an insertion-ordered map from key to count with Python's
/// semantics.
///
/// * Reading a missing key gives 0 and does not insert it ([`Counter::get`],
///   `counter["key"]`).
/// * `c[k] += n` inserts the key, also when the result is 0
///   ([`Counter::add_count`]).
/// * `c + other` ([`Counter::add`], the `+` operator) keeps only positive
///   counts (quirk Q-N1: a score that drops to 0 or below disappears); likewise
///   `-`, unary `+` and unary `-`.
/// * `==` treats a missing key as 0 (`Counter(a=0) == Counter()`).
#[derive(Debug, Clone, Default)]
pub struct Counter {
    map: IndexMap<String, i64>,
}

static ZERO: i64 = 0;

impl Counter {
    /// `Counter()`.
    pub fn new() -> Self {
        Counter::default()
    }

    /// `Counter({k: v, ...})`: later pairs overwrite earlier ones.
    pub fn from_pairs<K: Into<String>>(pairs: impl IntoIterator<Item = (K, i64)>) -> Self {
        let mut c = Counter::new();
        for (k, v) in pairs {
            c.set(k, v);
        }
        c
    }

    /// `Counter(iterable)`: counts how often each element occurs.
    pub fn from_elements<K: Into<String>>(elements: impl IntoIterator<Item = K>) -> Self {
        let mut c = Counter::new();
        for e in elements {
            c.add_count(e, 1);
        }
        c
    }

    /// `counter[key]`: the count, 0 for a missing key.
    pub fn get(&self, key: &str) -> i64 {
        self.map.get(key).copied().unwrap_or(0)
    }

    /// `counter[key] = value`.
    pub fn set(&mut self, key: impl Into<String>, value: i64) {
        self.map.insert(key.into(), value);
    }

    /// `counter[key] += n`: the key exists afterwards, even if the count is 0.
    pub fn add_count(&mut self, key: impl Into<String>, n: i64) {
        *self.map.entry(key.into()).or_insert(0) += n;
    }

    /// `del counter[key]` (no error for a missing key, like `Counter.__delitem__`).
    pub fn remove(&mut self, key: &str) {
        self.map.shift_remove(key);
    }

    /// `key in counter`: the key is stored (with any count, also 0).
    pub fn contains_key(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }

    /// `len(counter)`: the number of stored keys.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// `len(counter) == 0`.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// `counter.items()` in insertion order.
    pub fn items(&self) -> impl Iterator<Item = (&str, i64)> {
        self.map.iter().map(|(k, v)| (k.as_str(), *v))
    }

    /// `counter.keys()` in insertion order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.map.keys().map(String::as_str)
    }

    /// `counter.values()` in insertion order.
    pub fn values(&self) -> impl Iterator<Item = i64> + '_ {
        self.map.values().copied()
    }

    /// `counter.total()`: the sum of the counts.
    pub fn total(&self) -> i64 {
        self.map.values().sum()
    }

    /// `counter + other`: sums, keeping the positive ones; keys of `self` first, then new keys of `other`.
    pub fn add(&self, other: &Counter) -> Counter {
        let mut result = Counter::new();
        for (k, &count) in &self.map {
            let newcount = count + other.get(k);
            if newcount > 0 {
                result.set(k.as_str(), newcount);
            }
        }
        for (k, &count) in &other.map {
            if !self.map.contains_key(k) && count > 0 {
                result.set(k.as_str(), count);
            }
        }
        result
    }

    /// `counter - other`: differences, keeping the positive ones (a key that only `other` has with a negative count comes in with the opposite sign).
    pub fn sub(&self, other: &Counter) -> Counter {
        let mut result = Counter::new();
        for (k, &count) in &self.map {
            let newcount = count - other.get(k);
            if newcount > 0 {
                result.set(k.as_str(), newcount);
            }
        }
        for (k, &count) in &other.map {
            if !self.map.contains_key(k) && count < 0 {
                result.set(k.as_str(), 0 - count);
            }
        }
        result
    }

    /// `+counter`: only the positive counts.
    pub fn pos(&self) -> Counter {
        let mut result = Counter::new();
        for (k, &count) in &self.map {
            if count > 0 {
                result.set(k.as_str(), count);
            }
        }
        result
    }

    /// `-counter`: the negative counts with the opposite sign.
    pub fn neg(&self) -> Counter {
        let mut result = Counter::new();
        for (k, &count) in &self.map {
            if count < 0 {
                result.set(k.as_str(), 0 - count);
            }
        }
        result
    }

    /// `counter.update(other)` for a mapping: adds the counts, keeping zeros and negatives.
    pub fn update(&mut self, other: &Counter) {
        for (k, &count) in &other.map {
            let old = self.get(k);
            self.set(k.as_str(), count + old);
        }
    }

    /// `counter.subtract(other)` for a mapping.
    pub fn subtract(&mut self, other: &Counter) {
        for (k, &count) in &other.map {
            let old = self.get(k);
            self.set(k.as_str(), old - count);
        }
    }
}

impl PartialEq for Counter {
    /// `Counter.__eq__`: every key of either side has the same count in both
    /// (a missing key counts as 0).
    fn eq(&self, other: &Self) -> bool {
        self.map
            .keys()
            .chain(other.map.keys())
            .all(|k| self.get(k) == other.get(k))
    }
}

impl Eq for Counter {}

impl std::ops::Index<&str> for Counter {
    type Output = i64;

    /// `counter[key]`: 0 for a missing key.
    fn index(&self, key: &str) -> &i64 {
        self.map.get(key).unwrap_or(&ZERO)
    }
}

impl std::ops::Add for &Counter {
    type Output = Counter;

    fn add(self, other: &Counter) -> Counter {
        Counter::add(self, other)
    }
}

impl std::ops::Sub for &Counter {
    type Output = Counter;

    fn sub(self, other: &Counter) -> Counter {
        Counter::sub(self, other)
    }
}

impl<K: Into<String>> FromIterator<(K, i64)> for Counter {
    fn from_iter<I: IntoIterator<Item = (K, i64)>>(iter: I) -> Self {
        Counter::from_pairs(iter)
    }
}

// ---------------------------------------------------------------------------
// Unicode tables (generated from CPython 3.13.7, Unicode 15.1.0)
// ---------------------------------------------------------------------------

mod unicode {
    /// `str.isalnum()` of one character (Python `\w` is this or `_`).
    pub(super) const ALNUM: &[(u32, u32)] = &[
        (0x30, 0x39),
        (0x41, 0x5A),
        (0x61, 0x7A),
        (0xAA, 0xAA),
        (0xB2, 0xB3),
        (0xB5, 0xB5),
        (0xB9, 0xBA),
        (0xBC, 0xBE),
        (0xC0, 0xD6),
        (0xD8, 0xF6),
        (0xF8, 0x2C1),
        (0x2C6, 0x2D1),
        (0x2E0, 0x2E4),
        (0x2EC, 0x2EC),
        (0x2EE, 0x2EE),
        (0x370, 0x374),
        (0x376, 0x377),
        (0x37A, 0x37D),
        (0x37F, 0x37F),
        (0x386, 0x386),
        (0x388, 0x38A),
        (0x38C, 0x38C),
        (0x38E, 0x3A1),
        (0x3A3, 0x3F5),
        (0x3F7, 0x481),
        (0x48A, 0x52F),
        (0x531, 0x556),
        (0x559, 0x559),
        (0x560, 0x588),
        (0x5D0, 0x5EA),
        (0x5EF, 0x5F2),
        (0x620, 0x64A),
        (0x660, 0x669),
        (0x66E, 0x66F),
        (0x671, 0x6D3),
        (0x6D5, 0x6D5),
        (0x6E5, 0x6E6),
        (0x6EE, 0x6FC),
        (0x6FF, 0x6FF),
        (0x710, 0x710),
        (0x712, 0x72F),
        (0x74D, 0x7A5),
        (0x7B1, 0x7B1),
        (0x7C0, 0x7EA),
        (0x7F4, 0x7F5),
        (0x7FA, 0x7FA),
        (0x800, 0x815),
        (0x81A, 0x81A),
        (0x824, 0x824),
        (0x828, 0x828),
        (0x840, 0x858),
        (0x860, 0x86A),
        (0x870, 0x887),
        (0x889, 0x88E),
        (0x8A0, 0x8C9),
        (0x904, 0x939),
        (0x93D, 0x93D),
        (0x950, 0x950),
        (0x958, 0x961),
        (0x966, 0x96F),
        (0x971, 0x980),
        (0x985, 0x98C),
        (0x98F, 0x990),
        (0x993, 0x9A8),
        (0x9AA, 0x9B0),
        (0x9B2, 0x9B2),
        (0x9B6, 0x9B9),
        (0x9BD, 0x9BD),
        (0x9CE, 0x9CE),
        (0x9DC, 0x9DD),
        (0x9DF, 0x9E1),
        (0x9E6, 0x9F1),
        (0x9F4, 0x9F9),
        (0x9FC, 0x9FC),
        (0xA05, 0xA0A),
        (0xA0F, 0xA10),
        (0xA13, 0xA28),
        (0xA2A, 0xA30),
        (0xA32, 0xA33),
        (0xA35, 0xA36),
        (0xA38, 0xA39),
        (0xA59, 0xA5C),
        (0xA5E, 0xA5E),
        (0xA66, 0xA6F),
        (0xA72, 0xA74),
        (0xA85, 0xA8D),
        (0xA8F, 0xA91),
        (0xA93, 0xAA8),
        (0xAAA, 0xAB0),
        (0xAB2, 0xAB3),
        (0xAB5, 0xAB9),
        (0xABD, 0xABD),
        (0xAD0, 0xAD0),
        (0xAE0, 0xAE1),
        (0xAE6, 0xAEF),
        (0xAF9, 0xAF9),
        (0xB05, 0xB0C),
        (0xB0F, 0xB10),
        (0xB13, 0xB28),
        (0xB2A, 0xB30),
        (0xB32, 0xB33),
        (0xB35, 0xB39),
        (0xB3D, 0xB3D),
        (0xB5C, 0xB5D),
        (0xB5F, 0xB61),
        (0xB66, 0xB6F),
        (0xB71, 0xB77),
        (0xB83, 0xB83),
        (0xB85, 0xB8A),
        (0xB8E, 0xB90),
        (0xB92, 0xB95),
        (0xB99, 0xB9A),
        (0xB9C, 0xB9C),
        (0xB9E, 0xB9F),
        (0xBA3, 0xBA4),
        (0xBA8, 0xBAA),
        (0xBAE, 0xBB9),
        (0xBD0, 0xBD0),
        (0xBE6, 0xBF2),
        (0xC05, 0xC0C),
        (0xC0E, 0xC10),
        (0xC12, 0xC28),
        (0xC2A, 0xC39),
        (0xC3D, 0xC3D),
        (0xC58, 0xC5A),
        (0xC5D, 0xC5D),
        (0xC60, 0xC61),
        (0xC66, 0xC6F),
        (0xC78, 0xC7E),
        (0xC80, 0xC80),
        (0xC85, 0xC8C),
        (0xC8E, 0xC90),
        (0xC92, 0xCA8),
        (0xCAA, 0xCB3),
        (0xCB5, 0xCB9),
        (0xCBD, 0xCBD),
        (0xCDD, 0xCDE),
        (0xCE0, 0xCE1),
        (0xCE6, 0xCEF),
        (0xCF1, 0xCF2),
        (0xD04, 0xD0C),
        (0xD0E, 0xD10),
        (0xD12, 0xD3A),
        (0xD3D, 0xD3D),
        (0xD4E, 0xD4E),
        (0xD54, 0xD56),
        (0xD58, 0xD61),
        (0xD66, 0xD78),
        (0xD7A, 0xD7F),
        (0xD85, 0xD96),
        (0xD9A, 0xDB1),
        (0xDB3, 0xDBB),
        (0xDBD, 0xDBD),
        (0xDC0, 0xDC6),
        (0xDE6, 0xDEF),
        (0xE01, 0xE30),
        (0xE32, 0xE33),
        (0xE40, 0xE46),
        (0xE50, 0xE59),
        (0xE81, 0xE82),
        (0xE84, 0xE84),
        (0xE86, 0xE8A),
        (0xE8C, 0xEA3),
        (0xEA5, 0xEA5),
        (0xEA7, 0xEB0),
        (0xEB2, 0xEB3),
        (0xEBD, 0xEBD),
        (0xEC0, 0xEC4),
        (0xEC6, 0xEC6),
        (0xED0, 0xED9),
        (0xEDC, 0xEDF),
        (0xF00, 0xF00),
        (0xF20, 0xF33),
        (0xF40, 0xF47),
        (0xF49, 0xF6C),
        (0xF88, 0xF8C),
        (0x1000, 0x102A),
        (0x103F, 0x1049),
        (0x1050, 0x1055),
        (0x105A, 0x105D),
        (0x1061, 0x1061),
        (0x1065, 0x1066),
        (0x106E, 0x1070),
        (0x1075, 0x1081),
        (0x108E, 0x108E),
        (0x1090, 0x1099),
        (0x10A0, 0x10C5),
        (0x10C7, 0x10C7),
        (0x10CD, 0x10CD),
        (0x10D0, 0x10FA),
        (0x10FC, 0x1248),
        (0x124A, 0x124D),
        (0x1250, 0x1256),
        (0x1258, 0x1258),
        (0x125A, 0x125D),
        (0x1260, 0x1288),
        (0x128A, 0x128D),
        (0x1290, 0x12B0),
        (0x12B2, 0x12B5),
        (0x12B8, 0x12BE),
        (0x12C0, 0x12C0),
        (0x12C2, 0x12C5),
        (0x12C8, 0x12D6),
        (0x12D8, 0x1310),
        (0x1312, 0x1315),
        (0x1318, 0x135A),
        (0x1369, 0x137C),
        (0x1380, 0x138F),
        (0x13A0, 0x13F5),
        (0x13F8, 0x13FD),
        (0x1401, 0x166C),
        (0x166F, 0x167F),
        (0x1681, 0x169A),
        (0x16A0, 0x16EA),
        (0x16EE, 0x16F8),
        (0x1700, 0x1711),
        (0x171F, 0x1731),
        (0x1740, 0x1751),
        (0x1760, 0x176C),
        (0x176E, 0x1770),
        (0x1780, 0x17B3),
        (0x17D7, 0x17D7),
        (0x17DC, 0x17DC),
        (0x17E0, 0x17E9),
        (0x17F0, 0x17F9),
        (0x1810, 0x1819),
        (0x1820, 0x1878),
        (0x1880, 0x1884),
        (0x1887, 0x18A8),
        (0x18AA, 0x18AA),
        (0x18B0, 0x18F5),
        (0x1900, 0x191E),
        (0x1946, 0x196D),
        (0x1970, 0x1974),
        (0x1980, 0x19AB),
        (0x19B0, 0x19C9),
        (0x19D0, 0x19DA),
        (0x1A00, 0x1A16),
        (0x1A20, 0x1A54),
        (0x1A80, 0x1A89),
        (0x1A90, 0x1A99),
        (0x1AA7, 0x1AA7),
        (0x1B05, 0x1B33),
        (0x1B45, 0x1B4C),
        (0x1B50, 0x1B59),
        (0x1B83, 0x1BA0),
        (0x1BAE, 0x1BE5),
        (0x1C00, 0x1C23),
        (0x1C40, 0x1C49),
        (0x1C4D, 0x1C7D),
        (0x1C80, 0x1C88),
        (0x1C90, 0x1CBA),
        (0x1CBD, 0x1CBF),
        (0x1CE9, 0x1CEC),
        (0x1CEE, 0x1CF3),
        (0x1CF5, 0x1CF6),
        (0x1CFA, 0x1CFA),
        (0x1D00, 0x1DBF),
        (0x1E00, 0x1F15),
        (0x1F18, 0x1F1D),
        (0x1F20, 0x1F45),
        (0x1F48, 0x1F4D),
        (0x1F50, 0x1F57),
        (0x1F59, 0x1F59),
        (0x1F5B, 0x1F5B),
        (0x1F5D, 0x1F5D),
        (0x1F5F, 0x1F7D),
        (0x1F80, 0x1FB4),
        (0x1FB6, 0x1FBC),
        (0x1FBE, 0x1FBE),
        (0x1FC2, 0x1FC4),
        (0x1FC6, 0x1FCC),
        (0x1FD0, 0x1FD3),
        (0x1FD6, 0x1FDB),
        (0x1FE0, 0x1FEC),
        (0x1FF2, 0x1FF4),
        (0x1FF6, 0x1FFC),
        (0x2070, 0x2071),
        (0x2074, 0x2079),
        (0x207F, 0x2089),
        (0x2090, 0x209C),
        (0x2102, 0x2102),
        (0x2107, 0x2107),
        (0x210A, 0x2113),
        (0x2115, 0x2115),
        (0x2119, 0x211D),
        (0x2124, 0x2124),
        (0x2126, 0x2126),
        (0x2128, 0x2128),
        (0x212A, 0x212D),
        (0x212F, 0x2139),
        (0x213C, 0x213F),
        (0x2145, 0x2149),
        (0x214E, 0x214E),
        (0x2150, 0x2189),
        (0x2460, 0x249B),
        (0x24EA, 0x24FF),
        (0x2776, 0x2793),
        (0x2C00, 0x2CE4),
        (0x2CEB, 0x2CEE),
        (0x2CF2, 0x2CF3),
        (0x2CFD, 0x2CFD),
        (0x2D00, 0x2D25),
        (0x2D27, 0x2D27),
        (0x2D2D, 0x2D2D),
        (0x2D30, 0x2D67),
        (0x2D6F, 0x2D6F),
        (0x2D80, 0x2D96),
        (0x2DA0, 0x2DA6),
        (0x2DA8, 0x2DAE),
        (0x2DB0, 0x2DB6),
        (0x2DB8, 0x2DBE),
        (0x2DC0, 0x2DC6),
        (0x2DC8, 0x2DCE),
        (0x2DD0, 0x2DD6),
        (0x2DD8, 0x2DDE),
        (0x2E2F, 0x2E2F),
        (0x3005, 0x3007),
        (0x3021, 0x3029),
        (0x3031, 0x3035),
        (0x3038, 0x303C),
        (0x3041, 0x3096),
        (0x309D, 0x309F),
        (0x30A1, 0x30FA),
        (0x30FC, 0x30FF),
        (0x3105, 0x312F),
        (0x3131, 0x318E),
        (0x3192, 0x3195),
        (0x31A0, 0x31BF),
        (0x31F0, 0x31FF),
        (0x3220, 0x3229),
        (0x3248, 0x324F),
        (0x3251, 0x325F),
        (0x3280, 0x3289),
        (0x32B1, 0x32BF),
        (0x3400, 0x4DBF),
        (0x4E00, 0xA48C),
        (0xA4D0, 0xA4FD),
        (0xA500, 0xA60C),
        (0xA610, 0xA62B),
        (0xA640, 0xA66E),
        (0xA67F, 0xA69D),
        (0xA6A0, 0xA6EF),
        (0xA717, 0xA71F),
        (0xA722, 0xA788),
        (0xA78B, 0xA7CA),
        (0xA7D0, 0xA7D1),
        (0xA7D3, 0xA7D3),
        (0xA7D5, 0xA7D9),
        (0xA7F2, 0xA801),
        (0xA803, 0xA805),
        (0xA807, 0xA80A),
        (0xA80C, 0xA822),
        (0xA830, 0xA835),
        (0xA840, 0xA873),
        (0xA882, 0xA8B3),
        (0xA8D0, 0xA8D9),
        (0xA8F2, 0xA8F7),
        (0xA8FB, 0xA8FB),
        (0xA8FD, 0xA8FE),
        (0xA900, 0xA925),
        (0xA930, 0xA946),
        (0xA960, 0xA97C),
        (0xA984, 0xA9B2),
        (0xA9CF, 0xA9D9),
        (0xA9E0, 0xA9E4),
        (0xA9E6, 0xA9FE),
        (0xAA00, 0xAA28),
        (0xAA40, 0xAA42),
        (0xAA44, 0xAA4B),
        (0xAA50, 0xAA59),
        (0xAA60, 0xAA76),
        (0xAA7A, 0xAA7A),
        (0xAA7E, 0xAAAF),
        (0xAAB1, 0xAAB1),
        (0xAAB5, 0xAAB6),
        (0xAAB9, 0xAABD),
        (0xAAC0, 0xAAC0),
        (0xAAC2, 0xAAC2),
        (0xAADB, 0xAADD),
        (0xAAE0, 0xAAEA),
        (0xAAF2, 0xAAF4),
        (0xAB01, 0xAB06),
        (0xAB09, 0xAB0E),
        (0xAB11, 0xAB16),
        (0xAB20, 0xAB26),
        (0xAB28, 0xAB2E),
        (0xAB30, 0xAB5A),
        (0xAB5C, 0xAB69),
        (0xAB70, 0xABE2),
        (0xABF0, 0xABF9),
        (0xAC00, 0xD7A3),
        (0xD7B0, 0xD7C6),
        (0xD7CB, 0xD7FB),
        (0xF900, 0xFA6D),
        (0xFA70, 0xFAD9),
        (0xFB00, 0xFB06),
        (0xFB13, 0xFB17),
        (0xFB1D, 0xFB1D),
        (0xFB1F, 0xFB28),
        (0xFB2A, 0xFB36),
        (0xFB38, 0xFB3C),
        (0xFB3E, 0xFB3E),
        (0xFB40, 0xFB41),
        (0xFB43, 0xFB44),
        (0xFB46, 0xFBB1),
        (0xFBD3, 0xFD3D),
        (0xFD50, 0xFD8F),
        (0xFD92, 0xFDC7),
        (0xFDF0, 0xFDFB),
        (0xFE70, 0xFE74),
        (0xFE76, 0xFEFC),
        (0xFF10, 0xFF19),
        (0xFF21, 0xFF3A),
        (0xFF41, 0xFF5A),
        (0xFF66, 0xFFBE),
        (0xFFC2, 0xFFC7),
        (0xFFCA, 0xFFCF),
        (0xFFD2, 0xFFD7),
        (0xFFDA, 0xFFDC),
        (0x10000, 0x1000B),
        (0x1000D, 0x10026),
        (0x10028, 0x1003A),
        (0x1003C, 0x1003D),
        (0x1003F, 0x1004D),
        (0x10050, 0x1005D),
        (0x10080, 0x100FA),
        (0x10107, 0x10133),
        (0x10140, 0x10178),
        (0x1018A, 0x1018B),
        (0x10280, 0x1029C),
        (0x102A0, 0x102D0),
        (0x102E1, 0x102FB),
        (0x10300, 0x10323),
        (0x1032D, 0x1034A),
        (0x10350, 0x10375),
        (0x10380, 0x1039D),
        (0x103A0, 0x103C3),
        (0x103C8, 0x103CF),
        (0x103D1, 0x103D5),
        (0x10400, 0x1049D),
        (0x104A0, 0x104A9),
        (0x104B0, 0x104D3),
        (0x104D8, 0x104FB),
        (0x10500, 0x10527),
        (0x10530, 0x10563),
        (0x10570, 0x1057A),
        (0x1057C, 0x1058A),
        (0x1058C, 0x10592),
        (0x10594, 0x10595),
        (0x10597, 0x105A1),
        (0x105A3, 0x105B1),
        (0x105B3, 0x105B9),
        (0x105BB, 0x105BC),
        (0x10600, 0x10736),
        (0x10740, 0x10755),
        (0x10760, 0x10767),
        (0x10780, 0x10785),
        (0x10787, 0x107B0),
        (0x107B2, 0x107BA),
        (0x10800, 0x10805),
        (0x10808, 0x10808),
        (0x1080A, 0x10835),
        (0x10837, 0x10838),
        (0x1083C, 0x1083C),
        (0x1083F, 0x10855),
        (0x10858, 0x10876),
        (0x10879, 0x1089E),
        (0x108A7, 0x108AF),
        (0x108E0, 0x108F2),
        (0x108F4, 0x108F5),
        (0x108FB, 0x1091B),
        (0x10920, 0x10939),
        (0x10980, 0x109B7),
        (0x109BC, 0x109CF),
        (0x109D2, 0x10A00),
        (0x10A10, 0x10A13),
        (0x10A15, 0x10A17),
        (0x10A19, 0x10A35),
        (0x10A40, 0x10A48),
        (0x10A60, 0x10A7E),
        (0x10A80, 0x10A9F),
        (0x10AC0, 0x10AC7),
        (0x10AC9, 0x10AE4),
        (0x10AEB, 0x10AEF),
        (0x10B00, 0x10B35),
        (0x10B40, 0x10B55),
        (0x10B58, 0x10B72),
        (0x10B78, 0x10B91),
        (0x10BA9, 0x10BAF),
        (0x10C00, 0x10C48),
        (0x10C80, 0x10CB2),
        (0x10CC0, 0x10CF2),
        (0x10CFA, 0x10D23),
        (0x10D30, 0x10D39),
        (0x10E60, 0x10E7E),
        (0x10E80, 0x10EA9),
        (0x10EB0, 0x10EB1),
        (0x10F00, 0x10F27),
        (0x10F30, 0x10F45),
        (0x10F51, 0x10F54),
        (0x10F70, 0x10F81),
        (0x10FB0, 0x10FCB),
        (0x10FE0, 0x10FF6),
        (0x11003, 0x11037),
        (0x11052, 0x1106F),
        (0x11071, 0x11072),
        (0x11075, 0x11075),
        (0x11083, 0x110AF),
        (0x110D0, 0x110E8),
        (0x110F0, 0x110F9),
        (0x11103, 0x11126),
        (0x11136, 0x1113F),
        (0x11144, 0x11144),
        (0x11147, 0x11147),
        (0x11150, 0x11172),
        (0x11176, 0x11176),
        (0x11183, 0x111B2),
        (0x111C1, 0x111C4),
        (0x111D0, 0x111DA),
        (0x111DC, 0x111DC),
        (0x111E1, 0x111F4),
        (0x11200, 0x11211),
        (0x11213, 0x1122B),
        (0x1123F, 0x11240),
        (0x11280, 0x11286),
        (0x11288, 0x11288),
        (0x1128A, 0x1128D),
        (0x1128F, 0x1129D),
        (0x1129F, 0x112A8),
        (0x112B0, 0x112DE),
        (0x112F0, 0x112F9),
        (0x11305, 0x1130C),
        (0x1130F, 0x11310),
        (0x11313, 0x11328),
        (0x1132A, 0x11330),
        (0x11332, 0x11333),
        (0x11335, 0x11339),
        (0x1133D, 0x1133D),
        (0x11350, 0x11350),
        (0x1135D, 0x11361),
        (0x11400, 0x11434),
        (0x11447, 0x1144A),
        (0x11450, 0x11459),
        (0x1145F, 0x11461),
        (0x11480, 0x114AF),
        (0x114C4, 0x114C5),
        (0x114C7, 0x114C7),
        (0x114D0, 0x114D9),
        (0x11580, 0x115AE),
        (0x115D8, 0x115DB),
        (0x11600, 0x1162F),
        (0x11644, 0x11644),
        (0x11650, 0x11659),
        (0x11680, 0x116AA),
        (0x116B8, 0x116B8),
        (0x116C0, 0x116C9),
        (0x11700, 0x1171A),
        (0x11730, 0x1173B),
        (0x11740, 0x11746),
        (0x11800, 0x1182B),
        (0x118A0, 0x118F2),
        (0x118FF, 0x11906),
        (0x11909, 0x11909),
        (0x1190C, 0x11913),
        (0x11915, 0x11916),
        (0x11918, 0x1192F),
        (0x1193F, 0x1193F),
        (0x11941, 0x11941),
        (0x11950, 0x11959),
        (0x119A0, 0x119A7),
        (0x119AA, 0x119D0),
        (0x119E1, 0x119E1),
        (0x119E3, 0x119E3),
        (0x11A00, 0x11A00),
        (0x11A0B, 0x11A32),
        (0x11A3A, 0x11A3A),
        (0x11A50, 0x11A50),
        (0x11A5C, 0x11A89),
        (0x11A9D, 0x11A9D),
        (0x11AB0, 0x11AF8),
        (0x11C00, 0x11C08),
        (0x11C0A, 0x11C2E),
        (0x11C40, 0x11C40),
        (0x11C50, 0x11C6C),
        (0x11C72, 0x11C8F),
        (0x11D00, 0x11D06),
        (0x11D08, 0x11D09),
        (0x11D0B, 0x11D30),
        (0x11D46, 0x11D46),
        (0x11D50, 0x11D59),
        (0x11D60, 0x11D65),
        (0x11D67, 0x11D68),
        (0x11D6A, 0x11D89),
        (0x11D98, 0x11D98),
        (0x11DA0, 0x11DA9),
        (0x11EE0, 0x11EF2),
        (0x11F02, 0x11F02),
        (0x11F04, 0x11F10),
        (0x11F12, 0x11F33),
        (0x11F50, 0x11F59),
        (0x11FB0, 0x11FB0),
        (0x11FC0, 0x11FD4),
        (0x12000, 0x12399),
        (0x12400, 0x1246E),
        (0x12480, 0x12543),
        (0x12F90, 0x12FF0),
        (0x13000, 0x1342F),
        (0x13441, 0x13446),
        (0x14400, 0x14646),
        (0x16800, 0x16A38),
        (0x16A40, 0x16A5E),
        (0x16A60, 0x16A69),
        (0x16A70, 0x16ABE),
        (0x16AC0, 0x16AC9),
        (0x16AD0, 0x16AED),
        (0x16B00, 0x16B2F),
        (0x16B40, 0x16B43),
        (0x16B50, 0x16B59),
        (0x16B5B, 0x16B61),
        (0x16B63, 0x16B77),
        (0x16B7D, 0x16B8F),
        (0x16E40, 0x16E96),
        (0x16F00, 0x16F4A),
        (0x16F50, 0x16F50),
        (0x16F93, 0x16F9F),
        (0x16FE0, 0x16FE1),
        (0x16FE3, 0x16FE3),
        (0x17000, 0x187F7),
        (0x18800, 0x18CD5),
        (0x18D00, 0x18D08),
        (0x1AFF0, 0x1AFF3),
        (0x1AFF5, 0x1AFFB),
        (0x1AFFD, 0x1AFFE),
        (0x1B000, 0x1B122),
        (0x1B132, 0x1B132),
        (0x1B150, 0x1B152),
        (0x1B155, 0x1B155),
        (0x1B164, 0x1B167),
        (0x1B170, 0x1B2FB),
        (0x1BC00, 0x1BC6A),
        (0x1BC70, 0x1BC7C),
        (0x1BC80, 0x1BC88),
        (0x1BC90, 0x1BC99),
        (0x1D2C0, 0x1D2D3),
        (0x1D2E0, 0x1D2F3),
        (0x1D360, 0x1D378),
        (0x1D400, 0x1D454),
        (0x1D456, 0x1D49C),
        (0x1D49E, 0x1D49F),
        (0x1D4A2, 0x1D4A2),
        (0x1D4A5, 0x1D4A6),
        (0x1D4A9, 0x1D4AC),
        (0x1D4AE, 0x1D4B9),
        (0x1D4BB, 0x1D4BB),
        (0x1D4BD, 0x1D4C3),
        (0x1D4C5, 0x1D505),
        (0x1D507, 0x1D50A),
        (0x1D50D, 0x1D514),
        (0x1D516, 0x1D51C),
        (0x1D51E, 0x1D539),
        (0x1D53B, 0x1D53E),
        (0x1D540, 0x1D544),
        (0x1D546, 0x1D546),
        (0x1D54A, 0x1D550),
        (0x1D552, 0x1D6A5),
        (0x1D6A8, 0x1D6C0),
        (0x1D6C2, 0x1D6DA),
        (0x1D6DC, 0x1D6FA),
        (0x1D6FC, 0x1D714),
        (0x1D716, 0x1D734),
        (0x1D736, 0x1D74E),
        (0x1D750, 0x1D76E),
        (0x1D770, 0x1D788),
        (0x1D78A, 0x1D7A8),
        (0x1D7AA, 0x1D7C2),
        (0x1D7C4, 0x1D7CB),
        (0x1D7CE, 0x1D7FF),
        (0x1DF00, 0x1DF1E),
        (0x1DF25, 0x1DF2A),
        (0x1E030, 0x1E06D),
        (0x1E100, 0x1E12C),
        (0x1E137, 0x1E13D),
        (0x1E140, 0x1E149),
        (0x1E14E, 0x1E14E),
        (0x1E290, 0x1E2AD),
        (0x1E2C0, 0x1E2EB),
        (0x1E2F0, 0x1E2F9),
        (0x1E4D0, 0x1E4EB),
        (0x1E4F0, 0x1E4F9),
        (0x1E7E0, 0x1E7E6),
        (0x1E7E8, 0x1E7EB),
        (0x1E7ED, 0x1E7EE),
        (0x1E7F0, 0x1E7FE),
        (0x1E800, 0x1E8C4),
        (0x1E8C7, 0x1E8CF),
        (0x1E900, 0x1E943),
        (0x1E94B, 0x1E94B),
        (0x1E950, 0x1E959),
        (0x1EC71, 0x1ECAB),
        (0x1ECAD, 0x1ECAF),
        (0x1ECB1, 0x1ECB4),
        (0x1ED01, 0x1ED2D),
        (0x1ED2F, 0x1ED3D),
        (0x1EE00, 0x1EE03),
        (0x1EE05, 0x1EE1F),
        (0x1EE21, 0x1EE22),
        (0x1EE24, 0x1EE24),
        (0x1EE27, 0x1EE27),
        (0x1EE29, 0x1EE32),
        (0x1EE34, 0x1EE37),
        (0x1EE39, 0x1EE39),
        (0x1EE3B, 0x1EE3B),
        (0x1EE42, 0x1EE42),
        (0x1EE47, 0x1EE47),
        (0x1EE49, 0x1EE49),
        (0x1EE4B, 0x1EE4B),
        (0x1EE4D, 0x1EE4F),
        (0x1EE51, 0x1EE52),
        (0x1EE54, 0x1EE54),
        (0x1EE57, 0x1EE57),
        (0x1EE59, 0x1EE59),
        (0x1EE5B, 0x1EE5B),
        (0x1EE5D, 0x1EE5D),
        (0x1EE5F, 0x1EE5F),
        (0x1EE61, 0x1EE62),
        (0x1EE64, 0x1EE64),
        (0x1EE67, 0x1EE6A),
        (0x1EE6C, 0x1EE72),
        (0x1EE74, 0x1EE77),
        (0x1EE79, 0x1EE7C),
        (0x1EE7E, 0x1EE7E),
        (0x1EE80, 0x1EE89),
        (0x1EE8B, 0x1EE9B),
        (0x1EEA1, 0x1EEA3),
        (0x1EEA5, 0x1EEA9),
        (0x1EEAB, 0x1EEBB),
        (0x1F100, 0x1F10C),
        (0x1FBF0, 0x1FBF9),
        (0x20000, 0x2A6DF),
        (0x2A700, 0x2B739),
        (0x2B740, 0x2B81D),
        (0x2B820, 0x2CEA1),
        (0x2CEB0, 0x2EBE0),
        (0x2EBF0, 0x2EE5D),
        (0x2F800, 0x2FA1D),
        (0x30000, 0x3134A),
        (0x31350, 0x323AF),
    ];
    /// `str.isdecimal()` of one character (Python `\d`).
    pub(super) const DECIMAL: &[(u32, u32)] = &[
        (0x30, 0x39),
        (0x660, 0x669),
        (0x6F0, 0x6F9),
        (0x7C0, 0x7C9),
        (0x966, 0x96F),
        (0x9E6, 0x9EF),
        (0xA66, 0xA6F),
        (0xAE6, 0xAEF),
        (0xB66, 0xB6F),
        (0xBE6, 0xBEF),
        (0xC66, 0xC6F),
        (0xCE6, 0xCEF),
        (0xD66, 0xD6F),
        (0xDE6, 0xDEF),
        (0xE50, 0xE59),
        (0xED0, 0xED9),
        (0xF20, 0xF29),
        (0x1040, 0x1049),
        (0x1090, 0x1099),
        (0x17E0, 0x17E9),
        (0x1810, 0x1819),
        (0x1946, 0x194F),
        (0x19D0, 0x19D9),
        (0x1A80, 0x1A89),
        (0x1A90, 0x1A99),
        (0x1B50, 0x1B59),
        (0x1BB0, 0x1BB9),
        (0x1C40, 0x1C49),
        (0x1C50, 0x1C59),
        (0xA620, 0xA629),
        (0xA8D0, 0xA8D9),
        (0xA900, 0xA909),
        (0xA9D0, 0xA9D9),
        (0xA9F0, 0xA9F9),
        (0xAA50, 0xAA59),
        (0xABF0, 0xABF9),
        (0xFF10, 0xFF19),
        (0x104A0, 0x104A9),
        (0x10D30, 0x10D39),
        (0x11066, 0x1106F),
        (0x110F0, 0x110F9),
        (0x11136, 0x1113F),
        (0x111D0, 0x111D9),
        (0x112F0, 0x112F9),
        (0x11450, 0x11459),
        (0x114D0, 0x114D9),
        (0x11650, 0x11659),
        (0x116C0, 0x116C9),
        (0x11730, 0x11739),
        (0x118E0, 0x118E9),
        (0x11950, 0x11959),
        (0x11C50, 0x11C59),
        (0x11D50, 0x11D59),
        (0x11DA0, 0x11DA9),
        (0x11F50, 0x11F59),
        (0x16A60, 0x16A69),
        (0x16AC0, 0x16AC9),
        (0x16B50, 0x16B59),
        (0x1D7CE, 0x1D7FF),
        (0x1E140, 0x1E149),
        (0x1E2F0, 0x1E2F9),
        (0x1E4F0, 0x1E4F9),
        (0x1E950, 0x1E959),
        (0x1FBF0, 0x1FBF9),
    ];
}
