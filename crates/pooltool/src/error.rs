//! Port of pooltool/error.py
//!
//! Python raises exceptions; the port returns [`Result`] with an [`Error`]
//! whose variant names the Python exception class (CONTRACT.md section 2.4).
//! The variants `PoolTool`, `Config`, `Stroke` and `Simulate` are the classes of
//! `pooltool/error.py`; the others stand for Python built-in exceptions that
//! pooltool raises or lets through.
//!
//! The contract wrote the type. Work package C01 implements the boxed message
//! format of `PoolToolError.__str__` (red text on a terminal, `textwrap.fill`
//! at 80 columns, padded lines) in [`Error::pooltool_str`] and the `From`
//! conversions from `crate::ptmath::error`.

use std::fmt;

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
            | Error::Assertion(m)
            | Error::Io(m)
            | Error::Structure(m) => m,
        }
    }
}

impl fmt::Display for Error {
    /// `str(exception)`. For the `pooltool.error` classes C01 replaces this
    /// with the boxed format of `PoolToolError.__str__`; until then it writes
    /// `"{error_type}: {message}"`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.error_type() {
            Some(t) => write!(f, "{t}: {}", self.message()),
            None => f.write_str(self.message()),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e.to_string())
    }
}
