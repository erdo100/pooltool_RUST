//! No Python original: `json.dump(indent=2)` / `json.load` with bare NaN/Infinity.
//!
//! Work package C03 (see `port/packages.md`, CONTRACT.md 6.1).
//!
//! The writer reproduces `json.dumps(obj, indent=2)` with Python's defaults
//! (`ensure_ascii=True`, `allow_nan=True`, separators `","` and `": "` after
//! the newline logic of `indent`): bare `NaN`, `Infinity` and `-Infinity`,
//! floats as `float.__repr__`, ints without `.0`, empty containers as `[]` and
//! `{}`, no trailing newline. The reader accepts standard JSON plus the three
//! bare constants, keeps the key order and, like Python's `dict`, keeps the
//! *first* position of a repeated key with the *last* value.
//!
//! [`Value::Array`] is written as nested lists (`ndarray.tolist()`, the JSON
//! unstructure hook of `serialize/__init__.py`); [`Value::Bytes`] cannot be
//! written (`TypeError: Object of type bytes is not JSON serializable`).

use crate::compat::IndexMap;
use crate::error::{Error, Result};
use crate::serialize::Value;

/// Python's recursion limit: deeper documents raise `RecursionError`.
const MAX_DEPTH: usize = 1000;

// ---------------------------------------------------------------------------
// Float formatting (`float.__repr__`)
// ---------------------------------------------------------------------------

/// `repr(x)` of a Python float for finite values, `nan`, `inf`, `-inf`
/// otherwise. This is the shortest string that reads back as the same double
/// (`repr` style `'r'`): fixed notation when the decimal exponent is in
/// `-4 < decpt <= 16`, else scientific with a signed exponent of at least two
/// digits (`1e-05`, `1e+16`, `1.5e+300`).
///
/// Work package C01 owns `compat::python::float_repr`; this private copy only
/// exists so that C03 does not depend on it. It is the same rule.
pub(crate) fn float_repr(x: f64) -> String {
    if x.is_nan() {
        return "nan".to_string();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf" } else { "-inf" }.to_string();
    }
    // Rust's `{:e}` prints the shortest digit string that round-trips,
    // like David Gay's mode 0 used by CPython.
    let sci = format!("{:e}", x.abs());
    let (mantissa, exp) = sci.split_once('e').expect("exponent form");
    let exp10: i32 = exp.parse().expect("exponent");
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let n = digits.len() as i32;
    let decpt = exp10 + 1;
    let mut out = String::new();
    if x.is_sign_negative() {
        out.push('-');
    }
    if -4 < decpt && decpt <= 16 {
        if decpt <= 0 {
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
    } else {
        out.push_str(&digits[..1]);
        if n > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        let e = decpt - 1;
        out.push('e');
        out.push(if e < 0 { '-' } else { '+' });
        out.push_str(&format!("{:02}", e.abs()));
    }
    out
}

// ---------------------------------------------------------------------------
// Writer
// ---------------------------------------------------------------------------

/// `json.dumps(obj, indent=2)`.
pub fn dumps(value: &Value) -> Result<String> {
    dumps_indent(value, Some(2))
}

/// `json.dumps(obj, indent=indent)`; `None` writes the compact one-line form
/// with the default separators `", "` and `": "`.
pub fn dumps_indent(value: &Value, indent: Option<usize>) -> Result<String> {
    let mut out = String::new();
    write_value(&mut out, value, indent, 0, 0)?;
    Ok(out)
}

fn newline_indent(out: &mut String, indent: usize, level: usize) {
    out.push('\n');
    for _ in 0..indent * level {
        out.push(' ');
    }
}

fn separator(out: &mut String, first: bool, indent: Option<usize>, level: usize) {
    match indent {
        Some(n) => {
            if !first {
                out.push(',');
            }
            newline_indent(out, n, level + 1);
        }
        None => {
            if !first {
                out.push_str(", ");
            }
        }
    }
}

fn write_value(
    out: &mut String,
    v: &Value,
    indent: Option<usize>,
    level: usize,
    depth: usize,
) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(Error::Runtime(
            "maximum recursion depth exceeded while encoding a JSON object".into(),
        ));
    }
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Int(i) => out.push_str(&i.to_string()),
        Value::Float(f) => write_float(out, *f),
        Value::Str(s) => write_string(out, s),
        Value::Bytes(_) => {
            return Err(Error::Type(
                "Object of type bytes is not JSON serializable".into(),
            ));
        }
        Value::List(items) => {
            if items.is_empty() {
                out.push_str("[]");
            } else {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    separator(out, i == 0, indent, level);
                    write_value(out, item, indent, level + 1, depth + 1)?;
                }
                if let Some(n) = indent {
                    newline_indent(out, n, level);
                }
                out.push(']');
            }
        }
        Value::Map(map) => {
            if map.is_empty() {
                out.push_str("{}");
            } else {
                out.push('{');
                for (i, (k, item)) in map.iter().enumerate() {
                    separator(out, i == 0, indent, level);
                    write_string(out, k);
                    out.push_str(": ");
                    write_value(out, item, indent, level + 1, depth + 1)?;
                }
                if let Some(n) = indent {
                    newline_indent(out, n, level);
                }
                out.push('}');
            }
        }
        Value::Array(a) => write_value(out, &a.tolist(), indent, level, depth)?,
    }
    Ok(())
}

fn write_float(out: &mut String, f: f64) {
    if f.is_nan() {
        out.push_str("NaN");
    } else if f.is_infinite() {
        out.push_str(if f > 0.0 { "Infinity" } else { "-Infinity" });
    } else {
        out.push_str(&float_repr(f));
    }
}

/// `json.encoder.py_encode_basestring_ascii`.
fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ => {
                let n = c as u32;
                if n < 0x10000 {
                    out.push_str(&format!("\\u{n:04x}"));
                } else {
                    let m = n - 0x10000;
                    let hi = 0xd800 | ((m >> 10) & 0x3ff);
                    let lo = 0xdc00 | (m & 0x3ff);
                    out.push_str(&format!("\\u{hi:04x}\\u{lo:04x}"));
                }
            }
        }
    }
    out.push('"');
}

// ---------------------------------------------------------------------------
// Reader
// ---------------------------------------------------------------------------

/// `json.loads(text)`. Errors are `ValueError` (Python's `JSONDecodeError`
/// subclasses it) with the message format
/// `"<msg>: line <l> column <c> (char <pos>)"`.
pub fn loads(text: &str) -> Result<Value> {
    if text.starts_with('\u{feff}') {
        return Err(Error::Value(
            "Unexpected UTF-8 BOM (decode using utf-8-sig): line 1 column 1 (char 0)".into(),
        ));
    }
    let chars: Vec<char> = text.chars().collect();
    let mut p = Parser { s: &chars, i: 0 };
    p.skip_ws();
    let v = p.value(0)?;
    p.skip_ws();
    if p.i != chars.len() {
        return Err(p.err("Extra data", p.i));
    }
    Ok(v)
}

struct Parser<'a> {
    s: &'a [char],
    i: usize,
}

impl Parser<'_> {
    /// `JSONDecodeError(msg, doc, pos)`.
    fn err(&self, msg: &str, pos: usize) -> Error {
        let before = &self.s[..pos.min(self.s.len())];
        let lineno = before.iter().filter(|c| **c == '\n').count() + 1;
        let colno = match before.iter().rposition(|c| *c == '\n') {
            Some(nl) => pos - nl,
            None => pos + 1,
        };
        Error::Value(format!("{msg}: line {lineno} column {colno} (char {pos})"))
    }

    fn skip_ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], ' ' | '\t' | '\n' | '\r') {
            self.i += 1;
        }
    }

    fn starts_with(&self, lit: &str) -> bool {
        lit.chars()
            .zip(self.i..)
            .all(|(c, j)| self.s.get(j) == Some(&c))
    }

    fn value(&mut self, depth: usize) -> Result<Value> {
        if depth > MAX_DEPTH {
            return Err(Error::Runtime(
                "maximum recursion depth exceeded while decoding a JSON document".into(),
            ));
        }
        let Some(&c) = self.s.get(self.i) else {
            return Err(self.err("Expecting value", self.i));
        };
        match c {
            '"' => Ok(Value::Str(self.string()?)),
            '{' => self.object(depth),
            '[' => self.array(depth),
            'n' if self.starts_with("null") => {
                self.i += 4;
                Ok(Value::Null)
            }
            't' if self.starts_with("true") => {
                self.i += 4;
                Ok(Value::Bool(true))
            }
            'f' if self.starts_with("false") => {
                self.i += 5;
                Ok(Value::Bool(false))
            }
            'N' if self.starts_with("NaN") => {
                self.i += 3;
                Ok(Value::Float(f64::NAN))
            }
            'I' if self.starts_with("Infinity") => {
                self.i += 8;
                Ok(Value::Float(f64::INFINITY))
            }
            '-' if self.starts_with("-Infinity") => {
                self.i += 9;
                Ok(Value::Float(f64::NEG_INFINITY))
            }
            '-' | '0'..='9' => self.number(),
            _ => Err(self.err("Expecting value", self.i)),
        }
    }

    /// `NUMBER_RE = (-?(?:0|[1-9]\d*))(\.\d+)?([eE][-+]?\d+)?`.
    fn number(&mut self) -> Result<Value> {
        let start = self.i;
        let mut j = self.i;
        if self.s.get(j) == Some(&'-') {
            j += 1;
        }
        match self.s.get(j) {
            Some('0') => j += 1,
            Some('1'..='9') => {
                while matches!(self.s.get(j), Some('0'..='9')) {
                    j += 1;
                }
            }
            _ => return Err(self.err("Expecting value", start)),
        }
        let mut is_float = false;
        if self.s.get(j) == Some(&'.') && matches!(self.s.get(j + 1), Some('0'..='9')) {
            is_float = true;
            j += 1;
            while matches!(self.s.get(j), Some('0'..='9')) {
                j += 1;
            }
        }
        if matches!(self.s.get(j), Some('e' | 'E')) {
            let mut k = j + 1;
            if matches!(self.s.get(k), Some('+' | '-')) {
                k += 1;
            }
            if matches!(self.s.get(k), Some('0'..='9')) {
                while matches!(self.s.get(k), Some('0'..='9')) {
                    k += 1;
                }
                is_float = true;
                j = k;
            }
        }
        let text: String = self.s[start..j].iter().collect();
        self.i = j;
        if is_float {
            Ok(Value::Float(text.parse::<f64>().expect("valid float text")))
        } else {
            match text.parse::<i64>() {
                Ok(n) => Ok(Value::Int(n)),
                Err(_) => Err(Error::Value(format!(
                    "integer {text} does not fit into 64 bits (the port has no big integers)"
                ))),
            }
        }
    }

    fn hex4(&self, at: usize) -> Option<u32> {
        let mut n = 0u32;
        for k in 0..4 {
            n = n * 16 + self.s.get(at + k)?.to_digit(16)?;
        }
        Some(n)
    }

    /// `py_scanstring` (strict mode).
    fn string(&mut self) -> Result<String> {
        let begin = self.i;
        self.i += 1;
        let mut out = String::new();
        loop {
            let Some(&c) = self.s.get(self.i) else {
                return Err(self.err("Unterminated string starting at", begin));
            };
            match c {
                '"' => {
                    self.i += 1;
                    return Ok(out);
                }
                '\\' => {
                    let Some(&e) = self.s.get(self.i + 1) else {
                        return Err(self.err("Unterminated string starting at", begin));
                    };
                    match e {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'b' => out.push('\u{8}'),
                        'f' => out.push('\u{c}'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'u' => {
                            let Some(mut n) = self.hex4(self.i + 2) else {
                                return Err(self.err("Invalid \\uXXXX escape", self.i + 1));
                            };
                            self.i += 4;
                            if (0xd800..0xdc00).contains(&n)
                                && self.s.get(self.i + 2) == Some(&'\\')
                                && self.s.get(self.i + 3) == Some(&'u')
                                && let Some(n2) = self.hex4(self.i + 4)
                                && (0xdc00..0xe000).contains(&n2)
                            {
                                n = 0x10000 + (((n - 0xd800) << 10) | (n2 - 0xdc00));
                                self.i += 6;
                            }
                            // A lone surrogate cannot live in a Rust string.
                            out.push(char::from_u32(n).unwrap_or('\u{fffd}'));
                        }
                        _ => return Err(self.err("Invalid \\escape", self.i)),
                    }
                    self.i += 2;
                }
                c if (c as u32) < 0x20 => {
                    return Err(self.err("Invalid control character at", self.i));
                }
                c => {
                    out.push(c);
                    self.i += 1;
                }
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value> {
        self.i += 1;
        let mut map: IndexMap<String, Value> = IndexMap::new();
        self.skip_ws();
        match self.s.get(self.i) {
            Some('}') => {
                self.i += 1;
                return Ok(Value::Map(map));
            }
            Some('"') => {}
            _ => {
                return Err(self.err("Expecting property name enclosed in double quotes", self.i));
            }
        }
        loop {
            let key = self.string()?;
            self.skip_ws();
            if self.s.get(self.i) != Some(&':') {
                return Err(self.err("Expecting ':' delimiter", self.i));
            }
            self.i += 1;
            self.skip_ws();
            let v = self.value(depth + 1)?;
            map.insert(key, v);
            self.skip_ws();
            match self.s.get(self.i) {
                Some('}') => {
                    self.i += 1;
                    return Ok(Value::Map(map));
                }
                Some(',') => {
                    self.i += 1;
                }
                _ => return Err(self.err("Expecting ',' delimiter", self.i)),
            }
            self.skip_ws();
            if self.s.get(self.i) != Some(&'"') {
                return Err(self.err("Expecting property name enclosed in double quotes", self.i));
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Value> {
        self.i += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.s.get(self.i) == Some(&']') {
            self.i += 1;
            return Ok(Value::List(items));
        }
        loop {
            self.skip_ws();
            items.push(self.value(depth + 1)?);
            self.skip_ws();
            match self.s.get(self.i) {
                Some(']') => {
                    self.i += 1;
                    return Ok(Value::List(items));
                }
                Some(',') => {
                    self.i += 1;
                }
                _ => return Err(self.err("Expecting ',' delimiter", self.i)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn float_repr_matches_python() {
        let cases: &[(f64, &str)] = &[
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (0.1, "0.1"),
            (1e-5, "1e-05"),
            (0.0001, "0.0001"),
            (0.00012345, "0.00012345"),
            (1e16, "1e+16"),
            (1e15, "1000000000000000.0"),
            (123456789012345680.0, "1.2345678901234568e+17"),
            (1.5e300, "1.5e+300"),
            (5e-324, "5e-324"),
            (f64::MAX, "1.7976931348623157e+308"),
            (0.4444444444444444, "0.4444444444444444"),
            (-2.5, "-2.5"),
            (100.0, "100.0"),
            (1234567.125, "1234567.125"),
        ];
        for (x, want) in cases {
            assert_eq!(float_repr(*x), *want, "{x:?}");
        }
        assert_eq!(float_repr(f64::NAN), "nan");
        assert_eq!(float_repr(f64::INFINITY), "inf");
        assert_eq!(float_repr(f64::NEG_INFINITY), "-inf");
    }

    #[test]
    fn writes_python_layout() {
        let mut m = IndexMap::new();
        m.insert("a".to_string(), Value::List(vec![]));
        m.insert("b".to_string(), Value::Map(IndexMap::new()));
        m.insert(
            "c".to_string(),
            Value::List(vec![Value::Int(1), Value::Float(2.0), Value::Null]),
        );
        m.insert("d".to_string(), Value::Float(f64::NAN));
        m.insert("e".to_string(), Value::Str("é\u{1f600}\"\\\n\u{7f}".into()));
        let text = dumps(&Value::Map(m)).unwrap();
        let want = "{\n  \"a\": [],\n  \"b\": {},\n  \"c\": [\n    1,\n    2.0,\n    null\n  ],\n  \"d\": NaN,\n  \"e\": \"\\u00e9\\ud83d\\ude00\\\"\\\\\\n\\u007f\"\n}";
        assert_eq!(text, want);
    }

    #[test]
    fn reads_bare_constants_and_keeps_order() {
        let v = loads("{\"z\": [NaN], \"a\": true, \"z\": 1}").unwrap();
        let Value::Map(m) = v else { panic!() };
        assert_eq!(m.keys().collect::<Vec<_>>(), ["z", "a"]);
        assert_eq!(m["z"], Value::Int(1));
        let v = loads("[NaN, Infinity, -Infinity, -0, 1e2, 3, -0.0]").unwrap();
        let Value::List(l) = v else { panic!() };
        assert!(matches!(l[0], Value::Float(f) if f.is_nan()));
        assert_eq!(l[1], Value::Float(f64::INFINITY));
        assert_eq!(l[2], Value::Float(f64::NEG_INFINITY));
        assert_eq!(l[3], Value::Int(0));
        assert_eq!(l[4], Value::Float(100.0));
        assert_eq!(l[5], Value::Int(3));
        assert_eq!(l[6], Value::Float(-0.0));
    }

    #[test]
    fn errors_are_value_errors() {
        for bad in [
            "",
            "[1,]",
            "{\"a\" 1}",
            "[1] 2",
            "\"abc",
            "{1: 2}",
            "01",
            "nul",
            "[\"\t\"]",
        ] {
            let e = loads(bad).unwrap_err();
            assert_eq!(e.python_name(), "ValueError", "{bad:?}");
        }
        let e = loads("[1,\n 2,\n x]").unwrap_err();
        assert_eq!(e.message(), "Expecting value: line 3 column 2 (char 9)");
    }

    #[test]
    fn unicode_escapes() {
        let v = loads("\"\\u00e9\\ud83d\\ude00\\/\"").unwrap();
        assert_eq!(v, Value::Str("é\u{1f600}/".into()));
    }
}
