//! Port of pooltool/error.py
//!
//! Python raises exceptions; the port returns [`Result`] with an [`Error`]
//! whose variant names the Python exception class (CONTRACT.md section 2.4).
//! The variants `PoolTool`, `Config`, `Stroke` and `Simulate` are the classes of
//! `pooltool/error.py`; the others stand for Python built-in exceptions that
//! pooltool raises or lets through.
//!
//! The contract wrote the type. Work package C01 implemented the boxed message
//! format of `PoolToolError.__str__` (red text on a terminal, `textwrap.fill`
//! at 80 columns, padded lines) in [`Error::pooltool_str`] and the `From`
//! conversions from `crate::ptmath::error`. It also added the variant
//! [`Error::Overflow`] (`OverflowError`), which `compat::python` needs for
//! `round(inf)` and `int(inf)`.

use std::fmt;
use std::io::IsTerminal;

use crate::compat::python;

/// An exception of the Python original. The `String` is the message the
/// Python code passes to the exception (`str(e)` of a built-in exception).
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// `pooltool.error.PoolToolError` ("General Error").
    PoolTool(String),
    /// `pooltool.error.ConfigError` ("Config Error").
    Config(String),
    /// `pooltool.error.StrokeError` ("Stroke Error").
    Stroke(String),
    /// `pooltool.error.SimulateError` ("Simulate Error").
    Simulate(String),
    /// `ValueError`.
    Value(String),
    /// `KeyError`.
    Key(String),
    /// `TypeError`.
    Type(String),
    /// `IndexError`.
    Index(String),
    /// `AttributeError`.
    Attribute(String),
    /// `NotImplementedError`.
    NotImplemented(String),
    /// `RuntimeError`.
    Runtime(String),
    /// `ZeroDivisionError` (Python-float or numba scalar division by zero).
    ZeroDivision(String),
    /// `OverflowError` (`int(float("inf"))`, `round(float("inf"))`). Added by C01.
    Overflow(String),
    /// `AssertionError` (a Python `assert` that the input can trigger).
    Assertion(String),
    /// `FileNotFoundError` / `OSError` from file access.
    Io(String),
    /// `cattrs.errors.ClassValidationError` and the other structuring errors
    /// raised while reading a file into a type.
    Structure(String),
}

/// Result type of the crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    /// The Python class name, as the oracle fixtures record it
    /// (`{"error": "ValueError"}`).
    pub fn python_name(&self) -> &'static str {
        match self {
            Error::PoolTool(_) => "PoolToolError",
            Error::Config(_) => "ConfigError",
            Error::Stroke(_) => "StrokeError",
            Error::Simulate(_) => "SimulateError",
            Error::Value(_) => "ValueError",
            Error::Key(_) => "KeyError",
            Error::Type(_) => "TypeError",
            Error::Index(_) => "IndexError",
            Error::Attribute(_) => "AttributeError",
            Error::NotImplemented(_) => "NotImplementedError",
            Error::Runtime(_) => "RuntimeError",
            Error::ZeroDivision(_) => "ZeroDivisionError",
            Error::Overflow(_) => "OverflowError",
            Error::Assertion(_) => "AssertionError",
            Error::Io(_) => "OSError",
            Error::Structure(_) => "ClassValidationError",
        }
    }

    /// `error_type` of the `pooltool.error` classes; `None` for built-ins.
    pub fn error_type(&self) -> Option<&'static str> {
        match self {
            Error::PoolTool(_) => Some("General Error"),
            Error::Config(_) => Some("Config Error"),
            Error::Stroke(_) => Some("Stroke Error"),
            Error::Simulate(_) => Some("Simulate Error"),
            _ => None,
        }
    }

    /// The message passed to the exception.
    pub fn message(&self) -> &str {
        match self {
            Error::PoolTool(m)
            | Error::Config(m)
            | Error::Stroke(m)
            | Error::Simulate(m)
            | Error::Value(m)
            | Error::Key(m)
            | Error::Type(m)
            | Error::Index(m)
            | Error::Attribute(m)
            | Error::NotImplemented(m)
            | Error::Runtime(m)
            | Error::ZeroDivision(m)
            | Error::Overflow(m)
            | Error::Assertion(m)
            | Error::Io(m)
            | Error::Structure(m) => m,
        }
    }
}

impl Error {
    /// `str(exception)` of a `pooltool.error` class (`PoolToolError.__str__`):
    /// the message with its whitespace normalised, wrapped at 80 columns by
    /// `textwrap.fill`, every line padded with spaces to the longest one, the
    /// first line prefixed by `"<error type>: "` and the others indented by the
    /// same width, all between a blank line before and after.
    ///
    /// `red` is `sys.stdout.isatty()` of the Python original: the error type is
    /// wrapped in the red escape codes. For the other variants (Python
    /// built-ins) the result is the message itself.
    pub fn pooltool_str_with(&self, red: bool) -> String {
        let Some(error_type) = self.error_type() else {
            return self.message().to_owned();
        };
        let message = python::normalize_whitespace(self.message());
        let filled = python::textwrap_fill(&message, 80)
            .expect("a width of 80 is valid, so textwrap.fill cannot fail");
        let wrapped_lines: Vec<&str> = filled.split('\n').collect();
        let max_length = wrapped_lines
            .iter()
            .map(|line| line.chars().count())
            .max()
            .unwrap_or(0);
        let padded_lines: Vec<String> = wrapped_lines
            .iter()
            .map(|line| python::ljust(line, max_length))
            .collect();

        // `_format_error_lines`
        let mut error_lines: Vec<String> = Vec::with_capacity(padded_lines.len());
        error_lines.push(format!(
            "{}: {}",
            if red {
                format!("\x1b[0;31m{error_type}\x1b[0m")
            } else {
                error_type.to_owned()
            },
            padded_lines[0]
        ));
        let indent = " ".repeat(error_type.chars().count() + 2);
        for line in &padded_lines[1..] {
            error_lines.push(format!("{indent}{line}"));
        }
        format!("\n\n{}\n\n", error_lines.join("\n"))
    }

    /// [`Error::pooltool_str_with`] with the colour decided as Python does:
    /// red if standard output is a terminal.
    pub fn pooltool_str(&self) -> String {
        self.pooltool_str_with(std::io::stdout().is_terminal())
    }
}

impl fmt::Display for Error {
    /// `str(exception)`: the boxed format of `PoolToolError.__str__` for the
    /// `pooltool.error` classes, the message for everything else.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.pooltool_str())
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e.to_string())
    }
}

impl From<crate::ptmath::error::ZeroDivisionError> for Error {
    fn from(e: crate::ptmath::error::ZeroDivisionError) -> Self {
        Error::ZeroDivision(e.to_string())
    }
}

impl From<crate::ptmath::error::ParallelLinesError> for Error {
    fn from(e: crate::ptmath::error::ParallelLinesError) -> Self {
        Error::Value(e.to_string())
    }
}

impl From<crate::ptmath::error::NoSignChangeError> for Error {
    fn from(e: crate::ptmath::error::NoSignChangeError) -> Self {
        Error::Value(e.to_string())
    }
}

impl From<crate::ptmath::error::NotAQuarticError> for Error {
    fn from(e: crate::ptmath::error::NotAQuarticError) -> Self {
        Error::Value(e.to_string())
    }
}
