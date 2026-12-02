//! No Python original: `yaml.dump(sort_keys=False)` / `yaml.safe_load` for the settings and resolver files.
//!
//! Work package C03 (see `port/packages.md`, CONTRACT.md 6.4).
//!
//! # Writer
//!
//! [`dump`] is `yaml.dump(data, sort_keys=False)` of PyYAML 6.0 with the default
//! `Dumper`: block style for every non-empty collection, empty ones as `[]` and
//! `{}`, two-space indentation with *indentless* sequences inside mappings,
//! width 80, `allow_unicode=False`. The emitter is ported function by function
//! from `yaml/emitter.py`: `analyze_scalar`, `choose_scalar_style`,
//! `write_plain`, `write_single_quoted`, `write_double_quoted` and the
//! column/whitespace bookkeeping that decides where line breaks and spaces go.
//! A string is quoted (single quotes) exactly when PyYAML's implicit resolvers
//! (`bool`, `float`, `int`, `null`, `timestamp`, ...) would read the plain text
//! as something else. Floats are `repr(x).lower()` with `.0` inserted before an
//! exponent that has no dot (`1.0e-05`), `.inf`, `-.inf`, `.nan`.
//!
//! Not representable (PyYAML writes tags that `safe_load` cannot read):
//! [`Value::Array`] and [`Value::Bytes`] give a `TypeError`.
//!
//! # Reader
//!
//! [`safe_load`] is `yaml.safe_load` for the subset that configuration files
//! use: block mappings and sequences (including indentless sequences and the
//! compact `- key: value` form), flow collections, plain, single- and
//! double-quoted scalars with line folding, literal and folded block scalars,
//! comments, `---`/`...` markers, and PyYAML's YAML 1.1 implicit typing
//! (`yes/no/on/off`, `~`, `0x1f`, `0o`-less octal `017`, `1_000`, sexagesimal
//! `1:30`, `.inf`, `.nan`; `1e3` stays a string as in PyYAML).
//!
//! Differences from `safe_load`, all outside what pooltool writes: anchors,
//! aliases, tags and complex `? ` keys are rejected; timestamps stay strings
//! (there is no date type); the keys of mappings are the text as written (a key
//! `1:` is `"1"`, not an int); integers beyond 64 bits are an error. Syntax
//! errors are `ValueError` (PyYAML's `YAMLError` has no counterpart).

use crate::compat::IndexMap;
use crate::error::{Error, Result};
use crate::serialize::Value;

// ---------------------------------------------------------------------------
// Implicit resolvers (yaml/resolver.py)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tag {
    Bool,
    Float,
    Int,
    Merge,
    Null,
    Timestamp,
    Value,
    Yaml,
    Str,
}

fn all(s: &[char], f: impl Fn(char) -> bool) -> bool {
    s.iter().all(|c| f(*c))
}

fn is_dec(c: char) -> bool {
    c.is_ascii_digit()
}

/// `[0-9][0-9_]*`
fn dec_us(s: &[char]) -> bool {
    !s.is_empty() && is_dec(s[0]) && all(s, |c| is_dec(c) || c == '_')
}

/// `(?::[0-5]?[0-9])+` over the whole of `s` (which starts with `:`).
fn sexagesimal_tail(s: &[char]) -> bool {
    if s.is_empty() {
        return false;
    }
    for part in split_colons(s) {
        let ok = match part.len() {
            1 => is_dec(part[0]),
            2 => ('0'..='5').contains(&part[0]) && is_dec(part[1]),
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    true
}

/// Split `":a:b"` into `[a, b]`.
fn split_colons(s: &[char]) -> Vec<&[char]> {
    debug_assert_eq!(s[0], ':');
    s[1..].split(|c| *c == ':').collect()
}

/// `[eE][-+][0-9]+` or nothing, over the whole of `s`.
fn exponent_opt(s: &[char]) -> bool {
    s.is_empty()
        || (s.len() >= 3
            && matches!(s[0], 'e' | 'E')
            && matches!(s[1], '-' | '+')
            && all(&s[2..], is_dec))
}

fn is_float(s: &[char]) -> bool {
    let signed = matches!(s.first(), Some('-' | '+'));
    let body = if signed { &s[1..] } else { s };
    // 4. [-+]?\.(?:inf|Inf|INF)
    let text: String = body.iter().collect();
    if matches!(text.as_str(), ".inf" | ".Inf" | ".INF") {
        return true;
    }
    // 5. \.(?:nan|NaN|NAN)
    if !signed && matches!(text.as_str(), ".nan" | ".NaN" | ".NAN") {
        return true;
    }
    // 2. \.[0-9][0-9_]*(?:[eE][-+][0-9]+)?   (no sign)
    if !signed && body.first() == Some(&'.') {
        let rest = &body[1..];
        let digits_end = rest
            .iter()
            .position(|c| !(is_dec(*c) || *c == '_'))
            .unwrap_or(rest.len());
        if digits_end >= 1 && is_dec(rest[0]) && exponent_opt(&rest[digits_end..]) {
            return true;
        }
    }
    // 1. [-+]?[0-9][0-9_]*\.[0-9_]*(?:[eE][-+][0-9]+)?
    if let Some(dot) = body.iter().position(|c| *c == '.') {
        let (int_part, rest) = (&body[..dot], &body[dot + 1..]);
        if dec_us(int_part) {
            let frac_end = rest
                .iter()
                .position(|c| !(is_dec(*c) || *c == '_'))
                .unwrap_or(rest.len());
            if exponent_opt(&rest[frac_end..]) {
                return true;
            }
        }
    }
    // 3. [-+]?[0-9][0-9_]*(?::[0-5]?[0-9])+\.[0-9_]*
    if let Some(dot) = body.iter().position(|c| *c == '.') {
        let (head, frac) = (&body[..dot], &body[dot + 1..]);
        if all(frac, |c| is_dec(c) || c == '_')
            && let Some(colon) = head.iter().position(|c| *c == ':')
            && dec_us(&head[..colon])
            && sexagesimal_tail(&head[colon..])
        {
            return true;
        }
    }
    false
}

fn is_int(s: &[char]) -> bool {
    let body = if matches!(s.first(), Some('-' | '+')) {
        &s[1..]
    } else {
        s
    };
    if body.is_empty() {
        return false;
    }
    let text: String = body.iter().collect();
    // [-+]?0b[0-1_]+
    if let Some(rest) = text.strip_prefix("0b")
        && !rest.is_empty()
        && rest.chars().all(|c| matches!(c, '0' | '1' | '_'))
    {
        return true;
    }
    // [-+]?0x[0-9a-fA-F_]+
    if let Some(rest) = text.strip_prefix("0x")
        && !rest.is_empty()
        && rest.chars().all(|c| c.is_ascii_hexdigit() || c == '_')
    {
        return true;
    }
    // [-+]?0[0-7_]+
    if let Some(rest) = text.strip_prefix('0')
        && !rest.is_empty()
        && rest.chars().all(|c| matches!(c, '0'..='7' | '_'))
    {
        return true;
    }
    // [-+]?(?:0|[1-9][0-9_]*)
    if text == "0" {
        return true;
    }
    if body[0] != '0' && dec_us(body) {
        return true;
    }
    // [-+]?[1-9][0-9_]*(?::[0-5]?[0-9])+
    if let Some(colon) = body.iter().position(|c| *c == ':') {
        let head = &body[..colon];
        if !head.is_empty() && head[0] != '0' && dec_us(head) && sexagesimal_tail(&body[colon..]) {
            return true;
        }
    }
    false
}

fn is_timestamp(s: &[char]) -> bool {
    let d = |i: usize| s.get(i).is_some_and(|c| is_dec(*c));
    let at = |i: usize, c: char| s.get(i) == Some(&c);
    // [0-9]{4}-[0-9]{2}-[0-9]{2}
    if s.len() == 10 && (0..4).all(d) && at(4, '-') && d(5) && d(6) && at(7, '-') && d(8) && d(9) {
        return true;
    }
    // [0-9]{4}-[0-9][0-9]?-[0-9][0-9]?(?:[Tt]|[ \t]+)[0-9][0-9]?:[0-9][0-9]:[0-9][0-9]
    //   (?:\.[0-9]*)?(?:[ \t]*(?:Z|[-+][0-9][0-9]?(?::[0-9][0-9])?))?
    if !((0..4).all(d) && at(4, '-')) {
        return false;
    }
    let mut i = 5;
    let take_digits = |i: &mut usize, min: usize, max: usize| -> bool {
        let start = *i;
        while *i < s.len() && is_dec(s[*i]) && *i - start < max {
            *i += 1;
        }
        *i - start >= min
    };
    if !take_digits(&mut i, 1, 2) || s.get(i) != Some(&'-') {
        return false;
    }
    i += 1;
    if !take_digits(&mut i, 1, 2) {
        return false;
    }
    match s.get(i) {
        Some('T' | 't') => i += 1,
        Some(' ' | '\t') => {
            while matches!(s.get(i), Some(' ' | '\t')) {
                i += 1;
            }
        }
        _ => return false,
    }
    if !take_digits(&mut i, 1, 2) || s.get(i) != Some(&':') {
        return false;
    }
    i += 1;
    if !take_digits(&mut i, 2, 2) || s.get(i) != Some(&':') {
        return false;
    }
    i += 1;
    if !take_digits(&mut i, 2, 2) {
        return false;
    }
    if s.get(i) == Some(&'.') {
        i += 1;
        while i < s.len() && is_dec(s[i]) {
            i += 1;
        }
    }
    if i == s.len() {
        return true;
    }
    while matches!(s.get(i), Some(' ' | '\t')) {
        i += 1;
    }
    match s.get(i) {
        Some('Z') => i += 1,
        Some('-' | '+') => {
            i += 1;
            if !take_digits(&mut i, 1, 2) {
                return false;
            }
            if s.get(i) == Some(&':') {
                i += 1;
                if !take_digits(&mut i, 2, 2) {
                    return false;
                }
            }
        }
        _ => return false,
    }
    i == s.len()
}

/// `Resolver.resolve(ScalarNode, value, (True, False))`.
fn resolve_plain(text: &str) -> Tag {
    let s: Vec<char> = text.chars().collect();
    match text {
        "" | "~" | "null" | "Null" | "NULL" => return Tag::Null,
        "yes" | "Yes" | "YES" | "no" | "No" | "NO" | "true" | "True" | "TRUE" | "false"
        | "False" | "FALSE" | "on" | "On" | "ON" | "off" | "Off" | "OFF" => return Tag::Bool,
        "<<" => return Tag::Merge,
        "=" => return Tag::Value,
        "!" | "&" | "*" => return Tag::Yaml,
        _ => {}
    }
    // Resolvers are tried in registration order: bool, float, int, merge,
    // null, timestamp, value, yaml.
    if is_float(&s) {
        Tag::Float
    } else if is_int(&s) {
        Tag::Int
    } else if is_timestamp(&s) {
        Tag::Timestamp
    } else {
        Tag::Str
    }
}

/// `SafeConstructor` for a plain scalar.
fn construct_plain(text: &str) -> Result<Value> {
    Ok(match resolve_plain(text) {
        Tag::Null => Value::Null,
        Tag::Bool => Value::Bool(matches!(
            text,
            "yes" | "Yes" | "YES" | "true" | "True" | "TRUE" | "on" | "On" | "ON"
        )),
        Tag::Int => Value::Int(construct_int(text)?),
        Tag::Float => Value::Float(construct_float(text)),
        Tag::Timestamp | Tag::Merge | Tag::Value | Tag::Yaml | Tag::Str => {
            Value::Str(text.to_string())
        }
    })
}

fn too_big(text: &str) -> Error {
    Error::Value(format!(
        "integer {text} does not fit into 64 bits (the port has no big integers)"
    ))
}

fn construct_int(text: &str) -> Result<i64> {
    let cleaned: String = text.chars().filter(|c| *c != '_').collect();
    let (sign, value) = match cleaned.strip_prefix('-') {
        Some(rest) => (-1i128, rest.to_string()),
        None => (
            1i128,
            cleaned.strip_prefix('+').unwrap_or(&cleaned).to_string(),
        ),
    };
    let magnitude: i128 = if value == "0" {
        0
    } else if let Some(r) = value.strip_prefix("0b") {
        i128::from_str_radix(r, 2).map_err(|_| too_big(text))?
    } else if let Some(r) = value.strip_prefix("0x") {
        i128::from_str_radix(r, 16).map_err(|_| too_big(text))?
    } else if value.starts_with('0') {
        i128::from_str_radix(&value, 8).map_err(|_| too_big(text))?
    } else if value.contains(':') {
        let mut total: i128 = 0;
        let mut base: i128 = 1;
        for part in value.split(':').rev() {
            let digit: i128 = part.parse().map_err(|_| too_big(text))?;
            total = total
                .checked_add(digit.checked_mul(base).ok_or_else(|| too_big(text))?)
                .ok_or_else(|| too_big(text))?;
            base *= 60;
        }
        total
    } else {
        value.parse::<i128>().map_err(|_| too_big(text))?
    };
    i64::try_from(sign * magnitude).map_err(|_| too_big(text))
}

fn construct_float(text: &str) -> f64 {
    let value: String = text
        .chars()
        .filter(|c| *c != '_')
        .collect::<String>()
        .to_lowercase();
    let (sign, value) = match value.strip_prefix('-') {
        Some(rest) => (-1.0, rest.to_string()),
        None => (1.0, value.strip_prefix('+').unwrap_or(&value).to_string()),
    };
    if value == ".inf" {
        sign * f64::INFINITY
    } else if value == ".nan" {
        // PyYAML: `nan_value = -inf_value/inf_value`, which is the x86 default NaN
        // with the sign bit set.
        f64::from_bits(0xfff8_0000_0000_0000)
    } else if value.contains(':') {
        let mut total = 0.0;
        let mut base = 1.0;
        for part in value.split(':').rev() {
            total += part.parse::<f64>().unwrap_or(0.0) * base;
            base *= 60.0;
        }
        sign * total
    } else {
        sign * value.parse::<f64>().unwrap_or(f64::NAN)
    }
}

// ---------------------------------------------------------------------------
// Writer (yaml/emitter.py, yaml/representer.py, yaml/serializer.py)
// ---------------------------------------------------------------------------

/// `yaml.dump(data, sort_keys=False)`.
pub fn dump(value: &Value) -> Result<String> {
    let mut e = Emitter::new();
    e.node(value, true, false, false)?;
    // DocumentEndEvent: write_indent(); StreamEndEvent: `...` after an open
    // ended root scalar.
    e.write_indent();
    if e.open_ended {
        e.write_indicator("...", true, false, false);
        e.write_indent();
    }
    Ok(e.out)
}

struct Analysis {
    scalar: Vec<char>,
    empty: bool,
    multiline: bool,
    allow_flow_plain: bool,
    allow_block_plain: bool,
    allow_single_quoted: bool,
}

fn is_break(c: char) -> bool {
    matches!(c, '\n' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

fn is_space_like(c: char) -> bool {
    matches!(
        c,
        '\0' | ' ' | '\t' | '\r' | '\n' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// `Emitter.analyze_scalar`.
fn analyze_scalar(text: &str) -> Analysis {
    let scalar: Vec<char> = text.chars().collect();
    if scalar.is_empty() {
        return Analysis {
            scalar,
            empty: true,
            multiline: false,
            allow_flow_plain: false,
            allow_block_plain: true,
            allow_single_quoted: true,
        };
    }
    let mut block_indicators = false;
    let mut flow_indicators = false;
    let mut line_breaks = false;
    let mut special_characters = false;
    let mut leading_space = false;
    let mut leading_break = false;
    let mut trailing_space = false;
    let mut trailing_break = false;
    let mut break_space = false;
    let mut space_break = false;

    if text.starts_with("---") || text.starts_with("...") {
        block_indicators = true;
        flow_indicators = true;
    }
    let mut preceded_by_whitespace = true;
    let mut followed_by_whitespace = scalar.len() == 1 || is_space_like(scalar[1]);
    let mut previous_space = false;
    let mut previous_break = false;
    let len = scalar.len();
    let mut index = 0;
    while index < len {
        let ch = scalar[index];
        if index == 0 {
            if "#,[]{}&*!|>'\"%@`".contains(ch) {
                flow_indicators = true;
                block_indicators = true;
            }
            if ch == '?' || ch == ':' {
                flow_indicators = true;
                if followed_by_whitespace {
                    block_indicators = true;
                }
            }
            if ch == '-' && followed_by_whitespace {
                flow_indicators = true;
                block_indicators = true;
            }
        } else {
            if ",?[]{}".contains(ch) {
                flow_indicators = true;
            }
            if ch == ':' {
                flow_indicators = true;
                if followed_by_whitespace {
                    block_indicators = true;
                }
            }
            if ch == '#' && preceded_by_whitespace {
                flow_indicators = true;
                block_indicators = true;
            }
        }
        if is_break(ch) {
            line_breaks = true;
        }
        if !(ch == '\n' || ('\x20'..='\x7e').contains(&ch)) {
            // `allow_unicode=False`: every non-ASCII character is special.
            special_characters = true;
        }
        if ch == ' ' {
            if index == 0 {
                leading_space = true;
            }
            if index == len - 1 {
                trailing_space = true;
            }
            if previous_break {
                break_space = true;
            }
            previous_space = true;
            previous_break = false;
        } else if is_break(ch) {
            if index == 0 {
                leading_break = true;
            }
            if index == len - 1 {
                trailing_break = true;
            }
            if previous_space {
                space_break = true;
            }
            previous_space = false;
            previous_break = true;
        } else {
            previous_space = false;
            previous_break = false;
        }
        index += 1;
        preceded_by_whitespace = is_space_like(ch);
        // PyYAML reads `scalar[index+1]` here, one character further than the
        // name suggests; reproduced as is.
        followed_by_whitespace = index + 1 >= len || is_space_like(scalar[index + 1]);
    }

    let mut allow_flow_plain = true;
    let mut allow_block_plain = true;
    let mut allow_single_quoted = true;
    if leading_space || leading_break || trailing_space || trailing_break {
        allow_flow_plain = false;
        allow_block_plain = false;
    }
    if break_space {
        allow_flow_plain = false;
        allow_block_plain = false;
        allow_single_quoted = false;
    }
    if space_break || special_characters {
        allow_flow_plain = false;
        allow_block_plain = false;
        allow_single_quoted = false;
    }
    if line_breaks {
        allow_flow_plain = false;
        allow_block_plain = false;
    }
    if flow_indicators {
        allow_flow_plain = false;
    }
    if block_indicators {
        allow_block_plain = false;
    }
    Analysis {
        scalar,
        empty: false,
        multiline: line_breaks,
        allow_flow_plain,
        allow_block_plain,
        allow_single_quoted,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Plain,
    Single,
    Double,
}

struct Emitter {
    out: String,
    column: usize,
    whitespace: bool,
    indention: bool,
    indent: Option<usize>,
    indents: Vec<Option<usize>>,
    open_ended: bool,
    flow_level: usize,
    root_context: bool,
    mapping_context: bool,
    simple_key_context: bool,
    best_indent: usize,
    best_width: usize,
}

impl Emitter {
    fn new() -> Self {
        Emitter {
            out: String::new(),
            column: 0,
            whitespace: true,
            indention: true,
            indent: None,
            indents: Vec::new(),
            open_ended: false,
            flow_level: 0,
            root_context: false,
            mapping_context: false,
            simple_key_context: false,
            best_indent: 2,
            best_width: 80,
        }
    }

    fn increase_indent(&mut self, flow: bool, indentless: bool) {
        self.indents.push(self.indent);
        match self.indent {
            None => self.indent = Some(if flow { self.best_indent } else { 0 }),
            Some(i) if !indentless => self.indent = Some(i + self.best_indent),
            Some(_) => {}
        }
    }

    fn pop_indent(&mut self) {
        self.indent = self.indents.pop().expect("indent stack");
    }

    fn write_str(&mut self, data: &str) {
        self.column += data.chars().count();
        self.out.push_str(data);
    }

    fn write_indicator(
        &mut self,
        indicator: &str,
        need_whitespace: bool,
        whitespace: bool,
        indention: bool,
    ) {
        let data = if self.whitespace || !need_whitespace {
            indicator.to_string()
        } else {
            format!(" {indicator}")
        };
        self.whitespace = whitespace;
        self.indention = self.indention && indention;
        self.column += data.chars().count();
        self.open_ended = false;
        self.out.push_str(&data);
    }

    fn write_indent(&mut self) {
        let indent = self.indent.unwrap_or(0);
        if !self.indention || self.column > indent || (self.column == indent && !self.whitespace) {
            self.write_line_break();
        }
        if self.column < indent {
            self.whitespace = true;
            let data = " ".repeat(indent - self.column);
            self.column = indent;
            self.out.push_str(&data);
        }
    }

    fn write_line_break(&mut self) {
        self.whitespace = true;
        self.indention = true;
        self.column = 0;
        self.out.push('\n');
    }

    fn write_line_break_char(&mut self, br: char) {
        if br == '\n' {
            self.write_line_break();
        } else {
            self.whitespace = true;
            self.indention = true;
            self.column = 0;
            self.out.push(br);
        }
    }

    /// `expect_node` for one value.
    fn node(&mut self, v: &Value, root: bool, mapping: bool, simple_key: bool) -> Result<()> {
        self.root_context = root;
        self.mapping_context = mapping;
        self.simple_key_context = simple_key;
        match v {
            Value::List(items) => {
                if items.is_empty() {
                    self.write_indicator("[", true, true, false);
                    self.flow_level += 1;
                    self.increase_indent(true, false);
                    self.pop_indent();
                    self.flow_level -= 1;
                    self.write_indicator("]", false, false, false);
                } else {
                    // expect_block_sequence
                    let indentless = self.mapping_context && !self.indention;
                    self.increase_indent(false, indentless);
                    for item in items {
                        self.write_indent();
                        self.write_indicator("-", true, false, true);
                        self.node(item, false, false, false)?;
                    }
                    self.pop_indent();
                }
            }
            Value::Map(map) => {
                if map.is_empty() {
                    self.write_indicator("{", true, true, false);
                    self.flow_level += 1;
                    self.increase_indent(true, false);
                    self.pop_indent();
                    self.flow_level -= 1;
                    self.write_indicator("}", false, false, false);
                } else {
                    self.increase_indent(false, false);
                    for (k, item) in map {
                        self.write_indent();
                        let analysis = analyze_scalar(k);
                        // `check_simple_key`: the length counts the prepared tag
                        // `!!str` (5 characters) of the key scalar.
                        let simple = 5 + analysis.scalar.len() < 128
                            && !analysis.empty
                            && !analysis.multiline;
                        let key_implicit = resolve_plain(k) == Tag::Str;
                        if simple {
                            self.root_context = false;
                            self.mapping_context = true;
                            self.simple_key_context = true;
                            self.scalar(analysis, key_implicit);
                            self.write_indicator(":", false, false, false);
                            self.node(item, false, true, false)?;
                        } else {
                            self.write_indicator("?", true, false, true);
                            self.root_context = false;
                            self.mapping_context = true;
                            self.simple_key_context = false;
                            self.scalar(analysis, key_implicit);
                            self.write_indent();
                            self.write_indicator(":", true, false, true);
                            self.node(item, false, true, false)?;
                        }
                    }
                    self.pop_indent();
                }
            }
            Value::Null => self.plain_typed("null", true),
            Value::Bool(b) => self.plain_typed(if *b { "true" } else { "false" }, true),
            Value::Int(i) => self.plain_typed(&i.to_string(), true),
            Value::Float(f) => {
                let text = represent_float(*f);
                let implicit = resolve_plain(&text) == Tag::Float;
                self.plain_typed(&text, implicit)
            }
            Value::Str(s) => {
                let implicit = resolve_plain(s) == Tag::Str;
                self.scalar(analyze_scalar(s), implicit);
            }
            Value::Bytes(_) => {
                return Err(Error::Type(
                    "bytes cannot be written to YAML (PyYAML writes a !!binary tag)".into(),
                ));
            }
            Value::Array(_) => {
                return Err(Error::Type(
                    "numpy arrays cannot be written to YAML (PyYAML writes a python/object \
                     tag that safe_load rejects)"
                        .into(),
                ));
            }
        }
        Ok(())
    }

    /// A scalar whose tag is not `str` (null, bool, int, float): `implicit[0]`
    /// is true when the resolver reads the text back as that tag.
    fn plain_typed(&mut self, text: &str, implicit: bool) {
        self.scalar(analyze_scalar(text), implicit);
    }

    /// `expect_scalar` + `process_scalar`. `implicit0` is
    /// `event.implicit[0]`: the plain text resolves to the node's own tag.
    fn scalar(&mut self, analysis: Analysis, implicit0: bool) {
        self.increase_indent(true, false);
        let style = self.choose_scalar_style(&analysis, implicit0);
        let split = !self.simple_key_context;
        match style {
            Style::Double => self.write_double_quoted(&analysis.scalar, split),
            Style::Single => self.write_single_quoted(&analysis.scalar, split),
            Style::Plain => self.write_plain(&analysis.scalar, split),
        }
        self.pop_indent();
    }

    fn choose_scalar_style(&self, a: &Analysis, implicit0: bool) -> Style {
        if implicit0
            && !(self.simple_key_context && (a.empty || a.multiline))
            && ((self.flow_level > 0 && a.allow_flow_plain)
                || (self.flow_level == 0 && a.allow_block_plain))
        {
            return Style::Plain;
        }
        if a.allow_single_quoted && !(self.simple_key_context && a.multiline) {
            return Style::Single;
        }
        Style::Double
    }

    fn write_plain(&mut self, text: &[char], split: bool) {
        if self.root_context {
            self.open_ended = true;
        }
        if text.is_empty() {
            return;
        }
        if !self.whitespace {
            self.write_str(" ");
        }
        self.whitespace = false;
        self.indention = false;
        let mut spaces = false;
        let (mut start, mut end) = (0, 0);
        while end <= text.len() {
            let ch = text.get(end).copied();
            if spaces {
                if ch != Some(' ') {
                    if start + 1 == end && self.column > self.best_width && split {
                        self.write_indent();
                        self.whitespace = false;
                        self.indention = false;
                    } else {
                        let data: String = text[start..end].iter().collect();
                        self.write_str(&data);
                    }
                    start = end;
                }
            } else if ch.is_none_or(|c| c == ' ' || is_break(c)) {
                // Plain scalars never contain line breaks (analysis forbids
                // them), so PyYAML's `breaks` branch cannot run here.
                let data: String = text[start..end].iter().collect();
                self.write_str(&data);
                start = end;
            }
            if let Some(c) = ch {
                spaces = c == ' ';
            }
            end += 1;
        }
    }

    fn write_single_quoted(&mut self, text: &[char], split: bool) {
        self.write_indicator("'", true, false, false);
        let mut spaces = false;
        let mut breaks = false;
        let (mut start, mut end) = (0, 0);
        while end <= text.len() {
            let ch = text.get(end).copied();
            if spaces {
                if ch != Some(' ') {
                    if start + 1 == end
                        && self.column > self.best_width
                        && split
                        && start != 0
                        && end != text.len()
                    {
                        self.write_indent();
                    } else {
                        let data: String = text[start..end].iter().collect();
                        self.write_str(&data);
                    }
                    start = end;
                }
            } else if breaks {
                if ch.is_none_or(|c| !is_break(c)) {
                    if text[start] == '\n' {
                        self.write_line_break();
                    }
                    for br in &text[start..end] {
                        self.write_line_break_char(*br);
                    }
                    self.write_indent();
                    start = end;
                }
            } else if ch.is_none_or(|c| c == ' ' || is_break(c) || c == '\'') && start < end {
                let data: String = text[start..end].iter().collect();
                self.write_str(&data);
                start = end;
            }
            if ch == Some('\'') {
                self.write_str("''");
                start = end + 1;
            }
            if let Some(c) = ch {
                spaces = c == ' ';
                breaks = is_break(c);
            }
            end += 1;
        }
        self.write_indicator("'", false, false, false);
    }

    fn write_double_quoted(&mut self, text: &[char], split: bool) {
        self.write_indicator("\"", true, false, false);
        let (mut start, mut end) = (0, 0);
        while end <= text.len() {
            let ch = text.get(end).copied();
            let must_escape = match ch {
                None => true,
                Some(c) => {
                    matches!(
                        c,
                        '"' | '\\' | '\u{85}' | '\u{2028}' | '\u{2029}' | '\u{feff}'
                    ) || !('\x20'..='\x7e').contains(&c)
                }
            };
            if must_escape {
                if start < end {
                    let data: String = text[start..end].iter().collect();
                    self.write_str(&data);
                    start = end;
                }
                if let Some(c) = ch {
                    let data = match c {
                        '\0' => "\\0".to_string(),
                        '\x07' => "\\a".to_string(),
                        '\x08' => "\\b".to_string(),
                        '\x09' => "\\t".to_string(),
                        '\x0a' => "\\n".to_string(),
                        '\x0b' => "\\v".to_string(),
                        '\x0c' => "\\f".to_string(),
                        '\x0d' => "\\r".to_string(),
                        '\x1b' => "\\e".to_string(),
                        '"' => "\\\"".to_string(),
                        '\\' => "\\\\".to_string(),
                        '\u{85}' => "\\N".to_string(),
                        '\u{a0}' => "\\_".to_string(),
                        '\u{2028}' => "\\L".to_string(),
                        '\u{2029}' => "\\P".to_string(),
                        c if (c as u32) <= 0xff => format!("\\x{:02X}", c as u32),
                        c if (c as u32) <= 0xffff => format!("\\u{:04X}", c as u32),
                        c => format!("\\U{:08X}", c as u32),
                    };
                    self.write_str(&data);
                    start = end + 1;
                }
            }
            if 0 < end
                && end + 1 < text.len()
                && (ch == Some(' ') || start >= end)
                && self.column as isize + (end as isize - start as isize) > self.best_width as isize
                && split
            {
                let mut data: String = text[start.min(end)..end].iter().collect();
                data.push('\\');
                if start < end {
                    start = end;
                }
                self.write_str(&data);
                self.write_indent();
                self.whitespace = false;
                self.indention = false;
                if text[start] == ' ' {
                    self.write_str("\\");
                }
            }
            end += 1;
        }
        self.write_indicator("\"", false, false, false);
    }
}

/// `Representer.represent_float`.
fn represent_float(f: f64) -> String {
    if f.is_nan() {
        ".nan".to_string()
    } else if f == f64::INFINITY {
        ".inf".to_string()
    } else if f == f64::NEG_INFINITY {
        "-.inf".to_string()
    } else {
        let mut value = crate::compat::json::float_repr(f).to_lowercase();
        if !value.contains('.') && value.contains('e') {
            value = value.replacen('e', ".0e", 1);
        }
        value
    }
}

// ---------------------------------------------------------------------------
// Reader
// ---------------------------------------------------------------------------

/// `yaml.safe_load(text)`. An empty stream is `None`; more than one document
/// is an error, as in PyYAML.
pub fn safe_load(text: &str) -> Result<Value> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut p = Parser {
        s: normalized.chars().collect(),
        i: 0,
        key_explicit: false,
    };
    p.load()
}

struct Parser {
    /// The key just read was written as `? key` (its value may be compact).
    key_explicit: bool,
    s: Vec<char>,
    i: usize,
}

#[derive(PartialEq, Clone, Copy, Debug)]
enum Stop {
    Colon,
    Comment,
    Eol,
    FlowEnd,
}

impl Parser {
    fn err(&self, msg: &str) -> Error {
        let before = &self.s[..self.i.min(self.s.len())];
        let line = before.iter().filter(|c| **c == '\n').count() + 1;
        let col = self.col() + 1;
        Error::Value(format!("{msg}: line {line}, column {col}"))
    }

    fn cur(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn at(&self, off: usize) -> Option<char> {
        self.s.get(self.i + off).copied()
    }

    /// Column of the current position (characters since the last line break).
    fn col(&self) -> usize {
        let mut j = self.i.min(self.s.len());
        let mut n = 0;
        while j > 0 && self.s[j - 1] != '\n' {
            j -= 1;
            n += 1;
        }
        n
    }

    /// The character at `off` is whitespace, a line break or the end.
    fn ws_or_end(&self, off: usize) -> bool {
        match self.at(off) {
            None => true,
            Some(c) => matches!(c, ' ' | '\t' | '\n'),
        }
    }

    /// PyYAML skips spaces only between tokens; a tab where a token starts is
    /// an error (`found character '\t' that cannot start any token`).
    fn skip_inline_ws(&mut self) {
        while self.cur() == Some(' ') {
            self.i += 1;
        }
    }

    /// At column 0: `---` or `...` followed by whitespace or the end.
    fn at_doc_marker(&self) -> bool {
        self.col() == 0
            && (self.s[self.i..].starts_with(&['-', '-', '-'])
                || self.s[self.i..].starts_with(&['.', '.', '.']))
            && self.ws_or_end(3)
    }

    /// Skip blanks, comments and line breaks; position the cursor at the next
    /// content character and return its column. `None` at the end of the
    /// stream or of the document (`---` or `...` at column 0).
    fn peek_content(&mut self) -> Result<Option<usize>> {
        loop {
            while self.cur() == Some(' ') {
                self.i += 1;
            }
            match self.cur() {
                None => return Ok(None),
                Some('\n') => self.i += 1,
                Some('#') => {
                    while !matches!(self.cur(), None | Some('\n')) {
                        self.i += 1;
                    }
                }
                Some('\t') => {
                    return Err(self.err("found character '\\t' that cannot start any token"));
                }
                Some(_) => {
                    if self.at_doc_marker() {
                        return Ok(None);
                    }
                    return Ok(Some(self.col()));
                }
            }
        }
    }

    fn load(&mut self) -> Result<Value> {
        // Directives.
        loop {
            if self.col() == 0 && self.cur() == Some('%') {
                while !matches!(self.cur(), None | Some('\n')) {
                    self.i += 1;
                }
                if self.cur() == Some('\n') {
                    self.i += 1;
                }
            } else {
                break;
            }
        }
        let mut explicit_start = false;
        if self.peek_content()?.is_none() {
            if self.cur().is_none() {
                return Ok(Value::Null);
            }
            if self.s[self.i..].starts_with(&['-', '-', '-']) {
                explicit_start = true;
                self.i += 3;
            } else {
                // `...` without a document.
                return self.finish_documents(Value::Null);
            }
        }
        let value = if explicit_start {
            // Content may follow on the same line (`--- text`).
            self.skip_inline_ws();
            match self.cur() {
                None | Some('\n') | Some('#') => match self.peek_content()? {
                    Some(_) => self.parse_block_node(-1)?,
                    None => Value::Null,
                },
                Some(_) => self.parse_block_node(-1)?,
            }
        } else {
            self.parse_block_node(-1)?
        };
        self.finish_documents(value)
    }

    fn finish_documents(&mut self, value: Value) -> Result<Value> {
        // Optional `...`, then nothing else may follow.
        if let Some(_col) = self.peek_content()? {
            return Err(self.err("expected <block end>, but found extra content"));
        }
        if self.cur().is_some() {
            if self.s[self.i..].starts_with(&['.', '.', '.']) {
                self.i += 3;
                if self.peek_content()?.is_none() && self.cur().is_none() {
                    return Ok(value);
                }
                if self.cur().is_some() {
                    return Err(Error::Value(
                        "expected a single document in the stream".into(),
                    ));
                }
            } else {
                return Err(Error::Value(
                    "expected a single document in the stream".into(),
                ));
            }
        }
        Ok(value)
    }

    fn unsupported(&self, what: &str) -> Error {
        self.err(&format!(
            "{what} are not supported by the port's YAML reader (PyYAML would read them)"
        ))
    }

    /// The rest of the line must be blank or a comment.
    fn expect_line_end(&mut self) -> Result<()> {
        self.skip_inline_ws();
        match self.cur() {
            None | Some('\n') | Some('#') => Ok(()),
            Some(_) => Err(self.err("expected <block end>, but found something else")),
        }
    }

    /// A node that starts at the cursor (a content character). `parent` is the
    /// indentation of the enclosing block collection (-1 at the top).
    fn parse_block_node(&mut self, parent: i64) -> Result<Value> {
        let n = self.col();
        let Some(c) = self.cur() else {
            return Ok(Value::Null);
        };
        match c {
            '-' if self.ws_or_end(1) => self.parse_block_sequence(n),
            '?' if self.ws_or_end(1) => {
                let key = self.parse_complex_key(n)?;
                self.parse_block_mapping(n, key)
            }
            '[' | '{' => {
                let v = self.parse_flow()?;
                self.skip_inline_ws();
                if self.cur() == Some(':') && self.ws_or_end(1) {
                    return Err(self.unsupported("flow collections as mapping keys"));
                }
                self.expect_line_end()?;
                Ok(v)
            }
            '|' | '>' => self.parse_block_scalar(parent),
            '&' | '*' | '!' => Err(self.unsupported("anchors, aliases and tags")),
            '%' | '@' | '`' | ',' | ']' | '}' => Err(self.err(&format!(
                "found character '{c}' that cannot start any token"
            ))),
            '"' | '\'' => {
                let (text, multiline) = self.parse_quoted()?;
                let save = self.i;
                self.skip_inline_ws();
                if !multiline && self.cur() == Some(':') && self.ws_or_end(1) {
                    self.i += 1;
                    return self.parse_block_mapping(n, text);
                }
                self.i = save;
                self.expect_line_end()?;
                Ok(Value::Str(text))
            }
            _ => {
                let (text, stop) = self.scan_plain_line(false, true)?;
                if stop == Stop::Colon {
                    if text.is_empty() {
                        return Err(self.unsupported("empty mapping keys"));
                    }
                    self.i += 1;
                    return self.parse_block_mapping(n, text);
                }
                let text = self.continue_plain(text, parent)?;
                construct_plain(&text)
            }
        }
    }

    /// A plain scalar on one line: up to `: `, ` #`, the end of the line, or in
    /// a flow context a flow indicator. The cursor stays on the stop character.
    fn scan_plain_line(&mut self, in_flow: bool, first: bool) -> Result<(String, Stop)> {
        let mut out = String::new();
        if first {
            // PyYAML's `check_plain`: these cannot start a plain scalar.
            if let Some(c) = self.cur()
                && (matches!(c, '%' | '@' | '`') || (!in_flow && matches!(c, ',' | ']' | '}')))
            {
                return Err(self.err(&format!(
                    "found character '{c}' that cannot start any token"
                )));
            }
        }
        let stop = loop {
            match self.cur() {
                None | Some('\n') => break Stop::Eol,
                Some('\t') => {
                    return Err(self.err("found character '\\t' that cannot start any token"));
                }
                Some(':') => {
                    let next = self.at(1);
                    let ends = match next {
                        None | Some(' ' | '\t' | '\n') => true,
                        Some(',' | '[' | ']' | '{' | '}') => in_flow,
                        _ => false,
                    };
                    if ends {
                        break Stop::Colon;
                    }
                    out.push(':');
                    self.i += 1;
                }
                Some('#') if matches!(out.chars().last(), Some(' ' | '\t')) => {
                    break Stop::Comment;
                }
                Some(c @ (',' | '[' | ']' | '{' | '}')) if in_flow => {
                    let _ = c;
                    break Stop::FlowEnd;
                }
                Some(c) => {
                    out.push(c);
                    self.i += 1;
                }
            }
        };
        let trimmed = out.trim_end_matches([' ', '\t']).to_string();
        Ok((trimmed, stop))
    }

    /// Continuation lines of a multi-line plain scalar (block context): lines
    /// indented deeper than `parent`, joined by PyYAML's folding.
    fn continue_plain(&mut self, mut text: String, parent: i64) -> Result<String> {
        loop {
            if self.cur() != Some('\n') {
                break;
            }
            let save = self.i;
            let mut j = self.i;
            let mut breaks = 0usize;
            let mut line_start = j;
            loop {
                if self.s.get(j) == Some(&'\n') {
                    breaks += 1;
                    j += 1;
                    line_start = j;
                    while self.s.get(j) == Some(&' ') {
                        j += 1;
                    }
                } else {
                    break;
                }
            }
            let Some(&first) = self.s.get(j) else {
                break;
            };
            if first == '\n' {
                // unreachable: the loop above consumed blank lines
                break;
            }
            let col = j - line_start;
            self.i = j;
            let marker = self.at_doc_marker();
            if (col as i64) <= parent || first == '#' || marker {
                self.i = save;
                break;
            }
            let (line, stop) = self.scan_plain_line(false, false)?;
            if stop == Stop::Colon {
                return Err(self.err("mapping values are not allowed here"));
            }
            if breaks == 1 {
                text.push(' ');
            } else {
                for _ in 0..breaks - 1 {
                    text.push('\n');
                }
            }
            text.push_str(&line);
        }
        Ok(text)
    }

    fn parse_block_mapping(&mut self, n: usize, first_key: String) -> Result<Value> {
        let mut map: IndexMap<String, Value> = IndexMap::new();
        let mut key = first_key;
        loop {
            let explicit = std::mem::take(&mut self.key_explicit);
            let value = self.parse_map_value(n, explicit)?;
            map.insert(key, value);
            match self.peek_content()? {
                None => break,
                Some(col) if col < n => break,
                Some(col) if col > n => {
                    return Err(self.err("bad indentation of a mapping entry"));
                }
                Some(_) => {
                    // A key at the same indentation.
                    let c = self.cur().expect("content");
                    if c == '-' && self.ws_or_end(1) {
                        return Err(self.err("expected <block end>, but found '-'"));
                    }
                    key = self.parse_key()?;
                }
            }
        }
        Ok(Value::Map(map))
    }

    /// A key of a block mapping (single line, followed by `:`); the colon is
    /// consumed.
    fn parse_key(&mut self) -> Result<String> {
        match self.cur() {
            Some('?') if self.ws_or_end(1) => {
                let n = self.col();
                self.parse_complex_key(n)
            }
            Some('&' | '*' | '!') => Err(self.unsupported("anchors, aliases and tags")),
            Some('"' | '\'') => {
                let (text, multiline) = self.parse_quoted()?;
                self.skip_inline_ws();
                if multiline || self.cur() != Some(':') || !self.ws_or_end(1) {
                    return Err(self.err("could not find expected ':'"));
                }
                self.i += 1;
                Ok(text)
            }
            _ => {
                let (text, stop) = self.scan_plain_line(false, true)?;
                if stop != Stop::Colon || text.is_empty() {
                    return Err(self.err("could not find expected ':'"));
                }
                self.i += 1;
                Ok(text)
            }
        }
    }

    /// `? key` followed by `: value` on a line of its own (PyYAML writes this
    /// for keys it cannot write as simple keys: empty, multi-line or longer
    /// than 128 characters). Only a scalar key on the `?` line is supported.
    /// The cursor is on the `?`; the colon is consumed.
    fn parse_complex_key(&mut self, n: usize) -> Result<String> {
        self.i += 1;
        self.skip_inline_ws();
        let text = match self.cur() {
            Some('"' | '\'') => self.parse_quoted()?.0,
            Some('[' | '{' | '&' | '*' | '!' | '|' | '>') | None | Some('\n' | '#') => {
                return Err(self.unsupported("complex mapping keys other than a scalar"));
            }
            Some(_) => {
                let (text, stop) = self.scan_plain_line(false, true)?;
                if stop == Stop::Colon {
                    return Err(self.unsupported("mappings as mapping keys"));
                }
                self.continue_plain(text, n as i64)?
            }
        };
        self.expect_line_end()?;
        match self.peek_content()? {
            Some(col) if col == n && self.cur() == Some(':') && self.ws_or_end(1) => {
                self.i += 1;
                self.key_explicit = true;
                Ok(text)
            }
            _ => Err(self.err("could not find expected ':'")),
        }
    }

    /// The value after `key:` of a mapping at indentation `n`. After the `:`
    /// of an explicit (`? `) key a compact block collection may start on the
    /// same line (`: - a` or `: k: v`).
    fn parse_map_value(&mut self, n: usize, explicit: bool) -> Result<Value> {
        self.skip_inline_ws();
        if explicit
            && let Some(c) = self.cur()
            && !matches!(c, '\n' | '#' | '|' | '>' | '[' | '{' | '&' | '*' | '!')
        {
            return self.parse_block_node(n as i64);
        }
        match self.cur() {
            None | Some('\n') | Some('#') => {
                let save = self.i;
                match self.peek_content()? {
                    Some(col) if col > n => self.parse_block_node(n as i64),
                    Some(col) if col == n && self.cur() == Some('-') && self.ws_or_end(1) => {
                        // An indentless sequence: `key:` and `- item` lines at
                        // the same indentation.
                        self.parse_block_sequence(n)
                    }
                    _ => {
                        // Null value; leave the cursor where the next entry
                        // can be found.
                        let _ = save;
                        Ok(Value::Null)
                    }
                }
            }
            Some('-') if self.ws_or_end(1) => {
                Err(self.err("sequence entries are not allowed here"))
            }
            Some('|' | '>') => self.parse_block_scalar(n as i64),
            Some('&' | '*' | '!') => Err(self.unsupported("anchors, aliases and tags")),
            Some('[' | '{') => {
                let v = self.parse_flow()?;
                self.expect_line_end()?;
                Ok(v)
            }
            Some('"' | '\'') => {
                let (text, _) = self.parse_quoted()?;
                self.skip_inline_ws();
                if self.cur() == Some(':') && self.ws_or_end(1) {
                    return Err(self.err("mapping values are not allowed here"));
                }
                self.expect_line_end()?;
                Ok(Value::Str(text))
            }
            Some(_) => {
                let (text, stop) = self.scan_plain_line(false, true)?;
                if stop == Stop::Colon {
                    return Err(self.err("mapping values are not allowed here"));
                }
                let text = self.continue_plain(text, n as i64)?;
                construct_plain(&text)
            }
        }
    }

    fn parse_block_sequence(&mut self, n: usize) -> Result<Value> {
        let mut items = Vec::new();
        loop {
            // At '-' in column n.
            self.i += 1;
            self.skip_inline_ws();
            let item = match self.cur() {
                None | Some('\n') | Some('#') => match self.peek_content()? {
                    Some(col) if col > n => self.parse_block_node(n as i64)?,
                    _ => Value::Null,
                },
                Some(_) => self.parse_block_node(n as i64)?,
            };
            items.push(item);
            match self.peek_content()? {
                None => break,
                Some(col) if col < n => break,
                Some(col) if col > n => {
                    return Err(self.err("bad indentation of a sequence entry"));
                }
                Some(_) => {
                    if self.cur() == Some('-') && self.ws_or_end(1) {
                        continue;
                    }
                    break;
                }
            }
        }
        Ok(Value::List(items))
    }

    /// A single- or double-quoted scalar; the flag says whether it spans
    /// several lines.
    fn parse_quoted(&mut self) -> Result<(String, bool)> {
        let quote = self.cur().expect("quote");
        let start = self.i;
        self.i += 1;
        let mut out = String::new();
        let mut multiline = false;
        loop {
            let Some(c) = self.cur() else {
                self.i = start;
                return Err(
                    self.err("found unexpected end of stream while scanning a quoted scalar")
                );
            };
            match c {
                '\'' if quote == '\'' => {
                    if self.at(1) == Some('\'') {
                        out.push('\'');
                        self.i += 2;
                    } else {
                        self.i += 1;
                        return Ok((out, multiline));
                    }
                }
                '"' if quote == '"' => {
                    self.i += 1;
                    return Ok((out, multiline));
                }
                '\\' if quote == '"' => {
                    self.i += 1;
                    let Some(e) = self.cur() else {
                        return Err(self.err("found unexpected end of stream"));
                    };
                    let simple = match e {
                        '0' => Some('\0'),
                        'a' => Some('\x07'),
                        'b' => Some('\x08'),
                        't' | '\t' => Some('\t'),
                        'n' => Some('\n'),
                        'v' => Some('\x0b'),
                        'f' => Some('\x0c'),
                        'r' => Some('\r'),
                        'e' => Some('\x1b'),
                        ' ' => Some(' '),
                        '"' => Some('"'),
                        '/' => Some('/'),
                        '\\' => Some('\\'),
                        'N' => Some('\u{85}'),
                        '_' => Some('\u{a0}'),
                        'L' => Some('\u{2028}'),
                        'P' => Some('\u{2029}'),
                        _ => None,
                    };
                    if let Some(ch) = simple {
                        out.push(ch);
                        self.i += 1;
                    } else if matches!(e, 'x' | 'u' | 'U') {
                        let len = match e {
                            'x' => 2,
                            'u' => 4,
                            _ => 8,
                        };
                        let mut code = 0u32;
                        for k in 1..=len {
                            let Some(d) = self.at(k).and_then(|c| c.to_digit(16)) else {
                                return Err(
                                    self.err("expected escape sequence of hexadecimal numbers")
                                );
                            };
                            code = code * 16 + d;
                        }
                        let Some(ch) = char::from_u32(code) else {
                            return Err(self.err("found invalid Unicode character escape code"));
                        };
                        out.push(ch);
                        self.i += len + 1;
                    } else if e == '\n' {
                        // Escaped line break: join without a space.
                        multiline = true;
                        self.i += 1;
                        let extra = self.skip_fold_breaks();
                        for _ in 0..extra {
                            out.push('\n');
                        }
                    } else {
                        return Err(self.err("found unknown escape character"));
                    }
                }
                ' ' | '\t' => {
                    // Whitespace before a line break is dropped (folding).
                    let begin = self.i;
                    while matches!(self.cur(), Some(' ' | '\t')) {
                        self.i += 1;
                    }
                    if self.cur() == Some('\n') {
                        multiline = true;
                        self.i += 1;
                        let extra = self.skip_fold_breaks();
                        if extra == 0 {
                            out.push(' ');
                        } else {
                            for _ in 0..extra {
                                out.push('\n');
                            }
                        }
                    } else {
                        out.extend(&self.s[begin..self.i]);
                    }
                }
                '\n' => {
                    multiline = true;
                    self.i += 1;
                    let extra = self.skip_fold_breaks();
                    if extra == 0 {
                        out.push(' ');
                    } else {
                        for _ in 0..extra {
                            out.push('\n');
                        }
                    }
                }
                c => {
                    out.push(c);
                    self.i += 1;
                }
            }
        }
    }

    /// After a line break inside a quoted scalar: skip the indentation of the
    /// next line and count the blank lines that follow.
    fn skip_fold_breaks(&mut self) -> usize {
        let mut extra = 0;
        loop {
            while matches!(self.cur(), Some(' ' | '\t')) {
                self.i += 1;
            }
            if self.cur() == Some('\n') {
                extra += 1;
                self.i += 1;
            } else {
                return extra;
            }
        }
    }

    /// A literal (`|`) or folded (`>`) block scalar; the cursor is on the
    /// indicator. `parent` is the indentation of the enclosing collection.
    fn parse_block_scalar(&mut self, parent: i64) -> Result<Value> {
        let folded = self.cur() == Some('>');
        self.i += 1;
        let mut chomping: Option<bool> = None;
        let mut increment: Option<usize> = None;
        for _ in 0..2 {
            match self.cur() {
                Some(c @ ('+' | '-')) if chomping.is_none() => {
                    chomping = Some(c == '+');
                    self.i += 1;
                }
                Some(c @ '1'..='9') if increment.is_none() => {
                    increment = Some(c.to_digit(10).expect("digit") as usize);
                    self.i += 1;
                }
                _ => {}
            }
        }
        self.skip_inline_ws();
        if self.cur() == Some('#') {
            while !matches!(self.cur(), None | Some('\n')) {
                self.i += 1;
            }
        }
        match self.cur() {
            None => {}
            Some('\n') => self.i += 1,
            Some(_) => return Err(self.err("expected a comment or a line break")),
        }
        // Lines: (indent spaces, text after the spaces).
        let min_indent = (parent + 1).max(1) as usize;
        let mut lines: Vec<(usize, String)> = Vec::new();
        let mut j = self.i;
        while j < self.s.len() {
            let mut k = j;
            while self.s.get(k) == Some(&' ') {
                k += 1;
            }
            let spaces = k - j;
            let mut e = k;
            while e < self.s.len() && self.s[e] != '\n' {
                e += 1;
            }
            let text: String = self.s[k..e].iter().collect();
            lines.push((spaces, text));
            j = e + 1;
        }
        let indent = match increment {
            Some(inc) => min_indent + inc - 1,
            None => {
                let mut max_indent = 0;
                for l in &lines {
                    max_indent = max_indent.max(l.0);
                    if !l.1.is_empty() {
                        break;
                    }
                }
                min_indent.max(max_indent)
            }
        };
        enum Kind {
            Blank,
            Content(String),
            End,
        }
        let classify = |l: &(usize, String)| -> Kind {
            if l.1.is_empty() && l.0 <= indent {
                Kind::Blank
            } else if l.0 >= indent {
                Kind::Content(format!("{}{}", " ".repeat(l.0 - indent), l.1))
            } else {
                Kind::End
            }
        };
        let mut idx = 0;
        let mut chunks = String::new();
        let mut breaks = String::new();
        let mut line_break = String::new();
        while idx < lines.len() && matches!(classify(&lines[idx]), Kind::Blank) {
            breaks.push('\n');
            idx += 1;
        }
        while idx < lines.len() {
            let Kind::Content(text) = classify(&lines[idx]) else {
                break;
            };
            chunks.push_str(&breaks);
            let leading_non_space = !text.starts_with([' ', '\t']);
            chunks.push_str(&text);
            idx += 1;
            line_break = "
"
            .to_string();
            breaks.clear();
            while idx < lines.len() && matches!(classify(&lines[idx]), Kind::Blank) {
                breaks.push('\n');
                idx += 1;
            }
            if idx < lines.len()
                && let Kind::Content(next) = classify(&lines[idx])
            {
                if folded && leading_non_space && !next.starts_with([' ', '\t']) {
                    if breaks.is_empty() {
                        chunks.push(' ');
                    }
                } else {
                    chunks.push_str(&line_break);
                }
            }
        }
        if chomping != Some(false) {
            chunks.push_str(&line_break);
        }
        if chomping == Some(true) {
            chunks.push_str(&breaks);
        }
        // Move the cursor to the start of the first line after the scalar.
        let mut pos = self.i;
        for _ in 0..idx {
            while pos < self.s.len() && self.s[pos] != '\n' {
                pos += 1;
            }
            pos += 1;
        }
        self.i = pos.min(self.s.len());
        Ok(Value::Str(chunks))
    }

    // -- flow collections ---------------------------------------------------

    fn skip_flow_ws(&mut self) {
        loop {
            match self.cur() {
                Some(' ' | '\n') => self.i += 1,
                Some('#') if self.i == 0 || matches!(self.s[self.i - 1], ' ' | '\n') => {
                    while !matches!(self.cur(), None | Some('\n')) {
                        self.i += 1;
                    }
                }
                _ => return,
            }
        }
    }

    fn parse_flow(&mut self) -> Result<Value> {
        let open = self.cur().expect("flow start");
        self.i += 1;
        if open == '[' {
            let mut items = Vec::new();
            loop {
                self.skip_flow_ws();
                match self.cur() {
                    None => {
                        return Err(self.err("found unexpected end of stream in a flow sequence"));
                    }
                    Some(']') => {
                        self.i += 1;
                        return Ok(Value::List(items));
                    }
                    Some(',') => return Err(self.err("expected a node, but found ','")),
                    _ => {}
                }
                let node = self.parse_flow_node()?;
                self.skip_flow_ws();
                if self.cur() == Some(':') && (node.quoted || self.ws_or_end(1)) {
                    // A single-pair mapping inside a sequence.
                    self.i += 1;
                    let value = self.parse_flow_value()?;
                    let mut m = IndexMap::new();
                    m.insert(node.key_text()?, value);
                    items.push(Value::Map(m));
                } else {
                    items.push(node.into_value()?);
                }
                self.skip_flow_ws();
                match self.cur() {
                    Some(',') => self.i += 1,
                    Some(']') => {}
                    _ => return Err(self.err("expected ',' or ']'")),
                }
            }
        } else {
            let mut map: IndexMap<String, Value> = IndexMap::new();
            loop {
                self.skip_flow_ws();
                match self.cur() {
                    None => {
                        return Err(self.err("found unexpected end of stream in a flow mapping"));
                    }
                    Some('}') => {
                        self.i += 1;
                        return Ok(Value::Map(map));
                    }
                    Some(',') => return Err(self.err("expected a key, but found ','")),
                    Some('?') if self.ws_or_end(1) => {
                        return Err(self.unsupported("complex mapping keys"));
                    }
                    _ => {}
                }
                let node = self.parse_flow_node()?;
                let key = node.key_text()?;
                self.skip_flow_ws();
                let value = if self.cur() == Some(':') {
                    self.i += 1;
                    self.parse_flow_value()?
                } else {
                    Value::Null
                };
                map.insert(key, value);
                self.skip_flow_ws();
                match self.cur() {
                    Some(',') => self.i += 1,
                    Some('}') => {}
                    _ => return Err(self.err("expected ',' or '}'")),
                }
            }
        }
    }

    /// The value after `:` in a flow collection (empty means null).
    fn parse_flow_value(&mut self) -> Result<Value> {
        self.skip_flow_ws();
        match self.cur() {
            Some(',' | '}' | ']') | None => Ok(Value::Null),
            _ => self.parse_flow_node()?.into_value(),
        }
    }

    fn parse_flow_node(&mut self) -> Result<FlowNode> {
        match self.cur() {
            Some('[' | '{') => Ok(FlowNode {
                value: Some(self.parse_flow()?),
                text: None,
                quoted: true,
            }),
            Some('"' | '\'') => {
                let (text, _) = self.parse_quoted()?;
                Ok(FlowNode {
                    value: Some(Value::Str(text.clone())),
                    text: Some(text),
                    quoted: true,
                })
            }
            Some('&' | '*' | '!') => Err(self.unsupported("anchors, aliases and tags")),
            _ => {
                let (mut text, mut stop) = self.scan_plain_line(true, true)?;
                // Multi-line plain scalars in flow context.
                while stop == Stop::Eol && self.cur() == Some('\n') {
                    let save = self.i;
                    let mut breaks = 0;
                    loop {
                        match self.cur() {
                            Some('\n') => {
                                breaks += 1;
                                self.i += 1;
                            }
                            Some(' ') => self.i += 1,
                            _ => break,
                        }
                    }
                    match self.cur() {
                        None | Some('#' | ',' | ']' | '}' | '[' | '{') => {
                            self.i = save;
                            break;
                        }
                        Some(':') if self.ws_or_end(1) => {
                            self.i = save;
                            break;
                        }
                        _ => {}
                    }
                    let (line, s2) = self.scan_plain_line(true, false)?;
                    if breaks == 1 {
                        text.push(' ');
                    } else {
                        for _ in 0..breaks - 1 {
                            text.push('\n');
                        }
                    }
                    text.push_str(&line);
                    stop = s2;
                }
                Ok(FlowNode {
                    value: None,
                    text: Some(text),
                    quoted: false,
                })
            }
        }
    }
}

struct FlowNode {
    value: Option<Value>,
    text: Option<String>,
    quoted: bool,
}

impl FlowNode {
    fn into_value(self) -> Result<Value> {
        match (self.value, self.text) {
            (Some(v), _) => Ok(v),
            (None, Some(t)) => construct_plain(&t),
            (None, None) => Ok(Value::Null),
        }
    }

    fn key_text(&self) -> Result<String> {
        match (&self.text, &self.value) {
            (Some(t), _) => Ok(t.clone()),
            (None, Some(_)) => Err(Error::Value(
                "collections as mapping keys are not supported by the port's YAML reader".into(),
            )),
            _ => Ok(String::new()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(s: &str) -> Value {
        safe_load(s).unwrap_or_else(|e| panic!("{s:?}: {e}"))
    }

    fn map(entries: Vec<(&str, Value)>) -> Value {
        Value::Map(
            entries
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        )
    }

    #[test]
    fn resolver_classes() {
        let cases: &[(&str, Tag)] = &[
            ("true", Tag::Bool),
            ("Yes", Tag::Bool),
            ("off", Tag::Bool),
            ("y", Tag::Str),
            ("", Tag::Null),
            ("~", Tag::Null),
            ("null", Tag::Null),
            ("12", Tag::Int),
            ("-12", Tag::Int),
            ("+0", Tag::Int),
            ("0x1F", Tag::Int),
            ("0b101", Tag::Int),
            ("017", Tag::Int),
            ("018", Tag::Str),
            ("1_000", Tag::Int),
            ("1:30", Tag::Int),
            ("1.5", Tag::Float),
            ("1.", Tag::Float),
            (".5", Tag::Float),
            ("-.5", Tag::Str),
            ("1e3", Tag::Str),
            ("1.0e-05", Tag::Float),
            ("1.0e+16", Tag::Float),
            ("1.5e3", Tag::Str),
            (".inf", Tag::Float),
            ("-.inf", Tag::Float),
            (".nan", Tag::Float),
            ("-.nan", Tag::Str),
            ("1:30.5", Tag::Float),
            ("2020-01-02", Tag::Timestamp),
            ("2020-1-2 3:04:05", Tag::Timestamp),
            ("2020-01-02T03:04:05Z", Tag::Timestamp),
            ("7 Ft Showood", Tag::Str),
            ("Nine Ball", Tag::Str),
            ("<<", Tag::Merge),
            ("=", Tag::Value),
            ("!", Tag::Yaml),
        ];
        for (s, want) in cases {
            assert_eq!(resolve_plain(s), *want, "{s:?}");
        }
    }

    #[test]
    fn writes_scalars_like_pyyaml() {
        let cases: &[(&str, &str)] = &[
            ("plain", "plain"),
            ("Nine Ball", "Nine Ball"),
            ("true", "'true'"),
            ("12", "'12'"),
            ("", "''"),
            ("null", "'null'"),
            ("1e3", "1e3"),
            ("it's", "it's"),
            ("a: b", "'a: b'"),
            ("a:b", "a:b"),
            ("a #b", "'a #b'"),
            ("#a", "'#a'"),
            ("- a", "'- a'"),
            ("-a", "-a"),
            ("[a]", "'[a]'"),
            ("a, b", "a, b"),
            (" lead", "' lead'"),
            ("trail ", "'trail '"),
            ("two\nlines", "'two\n\n  lines'"),
            ("tab\there", "\"tab\\there\""),
            ("é", "\"\\xE9\""),
            ("\u{1f600}", "\"\\U0001F600\""),
            ("'quoted'", "'''quoted'''"),
        ];
        for (s, want) in cases {
            let got = dump(&map(vec![("k", Value::Str((*s).to_string()))])).unwrap();
            assert_eq!(
                got,
                format!(
                    "k: {want}
"
                ),
                "{s:?}"
            );
        }
    }

    #[test]
    fn writes_floats_and_collections() {
        let v = map(vec![
            ("a", Value::Float(1e-5)),
            ("b", Value::Float(1e16)),
            ("c", Value::Float(f64::NEG_INFINITY)),
            ("d", Value::Float(f64::NAN)),
            ("e", Value::Float(0.4444444444444444)),
            ("f", Value::List(vec![])),
            ("g", Value::Map(IndexMap::new())),
            (
                "h",
                Value::List(vec![Value::Int(1), Value::List(vec![Value::Null])]),
            ),
            (
                "i",
                Value::List(vec![map(vec![
                    ("x", Value::Bool(true)),
                    ("y", Value::Int(2)),
                ])]),
            ),
            ("j", Value::Float(-0.0)),
        ]);
        let want = "a: 1.0e-05\nb: 1.0e+16\nc: -.inf\nd: .nan\ne: 0.4444444444444444\nf: []\ng: {}\nh:\n- 1\n- - null\ni:\n- x: true\n  y: 2\nj: -0.0\n";
        assert_eq!(dump(&v).unwrap(), want);
        assert_eq!(load(want), {
            // Reading gives the same tree except for NaN (not equal as map entries).
            let Value::Map(mut m) = v.clone() else {
                unreachable!()
            };
            m.insert("d".into(), load("d: .nan").get("d").unwrap().clone());
            Value::Map(m)
        });
    }

    #[test]
    fn long_strings_wrap_at_80() {
        let words: Vec<String> = (0..40).map(|i| format!("word{i}")).collect();
        let s = words.join(" ");
        let v = map(vec![("text", Value::Str(s.clone()))]);
        let text = dump(&v).unwrap();
        assert!(text.lines().count() > 2, "{text}");
        assert_eq!(load(&text).get("text"), Some(&Value::Str(s)));
    }

    #[test]
    fn reads_block_structures() {
        let text = "# comment\ngraphics:\n  room: true  # trailing\n  fps: 45\n  name: Nine Ball\n\nlist:\n- 1\n- two\n-\n  - nested\n- key: v\n  other: [1, 2, {a: b}]\nempty:\nflow: {x: 1, y: [a, 'b c']}\nquoted: \"a\\tb\\u00e9\"\nsingle: 'it''s'\nnum: 1_000\nfl: 1.5\nnull_: ~\n";
        let v = load(text);
        let g = v.get("graphics").unwrap();
        assert_eq!(g.get("room"), Some(&Value::Bool(true)));
        assert_eq!(g.get("fps"), Some(&Value::Int(45)));
        assert_eq!(g.get("name"), Some(&Value::Str("Nine Ball".into())));
        let l = v.get("list").unwrap().as_list().unwrap();
        assert_eq!(l[0], Value::Int(1));
        assert_eq!(l[1], Value::Str("two".into()));
        assert_eq!(l[2], Value::List(vec![Value::Str("nested".into())]));
        assert_eq!(l[3].get("key"), Some(&Value::Str("v".into())));
        assert_eq!(
            l[3].get("other"),
            Some(&Value::List(vec![
                Value::Int(1),
                Value::Int(2),
                map(vec![("a", Value::Str("b".into()))])
            ]))
        );
        assert_eq!(v.get("empty"), Some(&Value::Null));
        assert_eq!(v.get("quoted"), Some(&Value::Str("a\tbé".into())));
        assert_eq!(v.get("single"), Some(&Value::Str("it's".into())));
        assert_eq!(v.get("num"), Some(&Value::Int(1000)));
        assert_eq!(v.get("null_"), Some(&Value::Null));
    }

    #[test]
    fn multiline_scalars_and_block_scalars() {
        let text = "a: first\n  second\n\n  third\nb: |\n  line1\n  line2\nc: >\n  folded\n  text\n\n  para\nd: 'x\n  y'\ne: |-\n  keep\nf: end\n";
        let v = load(text);
        assert_eq!(v.get("a"), Some(&Value::Str("first second\nthird".into())));
        assert_eq!(v.get("b"), Some(&Value::Str("line1\nline2\n".into())));
        assert_eq!(v.get("c"), Some(&Value::Str("folded text\npara\n".into())));
        assert_eq!(v.get("d"), Some(&Value::Str("x y".into())));
        assert_eq!(v.get("e"), Some(&Value::Str("keep".into())));
        assert_eq!(v.get("f"), Some(&Value::Str("end".into())));
    }

    #[test]
    fn documents_and_errors() {
        assert_eq!(load(""), Value::Null);
        assert_eq!(load("# only a comment\n"), Value::Null);
        assert_eq!(load("--- a\n"), Value::Str("a".into()));
        assert_eq!(load("---\na: 1\n...\n"), map(vec![("a", Value::Int(1))]));
        assert_eq!(load("5\n...\n"), Value::Int(5));
        assert_eq!(
            load("- a\n- b\n"),
            Value::List(vec!["a".into(), "b".into()])
        );
        for bad in [
            "a: [1, 2\n",
            "a: b: c\n",
            "a: 1\n b: 2\n",
            "a: &x 1\n",
            "--- a\n--- b\n",
            "a: 'unterminated\n",
            "\tkey: 1\n",
            "a: 1\n- b\n",
        ] {
            assert!(safe_load(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn crlf_and_bom() {
        let v = load("\u{feff}a: 1\r\nb:\r\n- x\r\n");
        assert_eq!(v.get("a"), Some(&Value::Int(1)));
        assert_eq!(v.get("b"), Some(&Value::List(vec!["x".into()])));
    }

    #[test]
    fn dump_load_round_trip_of_awkward_strings() {
        let strings = [
            "",
            "true",
            "null",
            "12",
            "1.5",
            "a: b",
            "- x",
            "#c",
            " lead",
            "trail ",
            "two\nlines",
            "ends\n",
            "\nstarts",
            "x  \n  y",
            "tab\t",
            "é",
            "\u{1f600} smile",
            "'",
            "\"",
            "\\",
            "a'b",
            "{x}",
            "[y]",
            "@at",
            "`tick",
            "%pct",
            "!bang",
            "&amp",
            "*star",
            "|pipe",
            ">gt",
            "?q",
            "a ? b",
            "2020-01-02",
            "~",
            "=",
            "<<",
            "yes",
            "off",
            ".inf",
            "0x10",
            "1:30",
            "foo:",
            ":foo",
            "a\u{85}b",
            "--- doc",
            "... end",
            "-",
            "- ",
        ];
        for s in strings {
            for wrap in [false, true] {
                let v = if wrap {
                    map(vec![("k", Value::List(vec![Value::Str(s.to_string())]))])
                } else {
                    map(vec![(s, Value::Str(s.to_string()))])
                };
                let text = dump(&v).unwrap();
                let back = safe_load(&text).unwrap_or_else(|e| panic!("{s:?}: {e}\n{text}"));
                if !wrap && s.is_empty() {
                    // An empty key is written as `'': ''` and reads back as such.
                }
                assert_eq!(back, v, "{s:?}\n{text}");
            }
        }
    }
}
