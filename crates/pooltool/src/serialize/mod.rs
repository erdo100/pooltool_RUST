//! Port of pooltool/serialize/__init__.py
//!
//! Work package C03 (see `port/packages.md`).
//!
//! pooltool turns objects into files with `cattrs`: `converter.unstructure(obj)`
//! builds a tree of dicts, lists and scalars (hooks decide how arrays, enums
//! and special classes look), a serializer writes the tree (`json`, `msgpack`,
//! `yaml`), and the way back is `structure(tree, cls)`. The port has the same
//! three layers:
//!
//! * [`Value`] is the tree (Python's `dict`/`list`/`str`/`int`/`float`/`bool`/
//!   `None`/`bytes` plus the numpy array that `msgpack_numpy` writes);
//! * [`Structure`] is implemented by every type that has a file layout: it
//!   plays the role of cattrs' default structure/unstructure functions and of
//!   every hook that upstream registers (`conversion.register_*_hook`). The
//!   `fmt` argument carries what upstream registers per format, e.g. `BallHistory`
//!   is `{"states": ...}` in JSON and three arrays in msgpack. The hooks of this
//!   file, one for numpy arrays (lists in JSON, [`NdArray`] otherwise) and one
//!   for `StrEnum` (the string value, see [`str_enum_structure!`]), live in
//!   [`NdArray`]'s and the macro's implementations;
//! * [`convert::Convert`] reads and writes files (`conversion` below).
//!
//! The text formats are in `crate::compat::{json, yaml}`, the binary one in
//! `crate::compat::msgpack`.

pub mod convert;
pub mod serializers;

use crate::compat::IndexMap;
use crate::error::{Error, Result};

pub use convert::Convert;
pub use serializers::{
    Pathish, SerializeFormat, from_json, from_msgpack, from_yaml, to_json, to_msgpack, to_yaml,
};

/// The global converter of `pooltool.serialize.conversion`.
pub fn conversion() -> &'static Convert {
    static CONVERSION: Convert = Convert;
    &CONVERSION
}

// ---------------------------------------------------------------------------
// Value
// ---------------------------------------------------------------------------

/// The tree between objects and files: what `cattrs` returns from
/// `unstructure` and what the serializers write.
///
/// Floats compare by bit pattern in `==` (NaN equals NaN, `0.0` differs from
/// `-0.0`), maps compare with their key order: two values are equal exactly
/// when they produce the same file.
#[derive(Debug, Clone)]
pub enum Value {
    /// `None`.
    Null,
    /// `bool`.
    Bool(bool),
    /// `int` (the port has no big integers).
    Int(i64),
    /// `float`.
    Float(f64),
    /// `str`.
    Str(String),
    /// `bytes` (msgpack `bin`).
    Bytes(Vec<u8>),
    /// `list`/`tuple`.
    List(Vec<Value>),
    /// `dict` with `str` keys, in insertion order.
    Map(IndexMap<String, Value>),
    /// A numpy array of float64 as `msgpack_numpy` writes it. Text formats
    /// never see one: JSON turns arrays into nested lists when unstructuring.
    Array(NdArray),
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Value::Null, Value::Null) => true,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Float(a), Value::Float(b)) => a.to_bits() == b.to_bits(),
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Bytes(a), Value::Bytes(b)) => a == b,
            (Value::List(a), Value::List(b)) => a == b,
            (Value::Map(a), Value::Map(b)) => {
                a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x == y)
            }
            (Value::Array(a), Value::Array(b)) => a == b,
            _ => false,
        }
    }
}

impl Value {
    /// The Python type name, for error messages.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Null => "NoneType",
            Value::Bool(_) => "bool",
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Str(_) => "str",
            Value::Bytes(_) => "bytes",
            Value::List(_) => "list",
            Value::Map(_) => "dict",
            Value::Array(_) => "ndarray",
        }
    }

    /// An empty map.
    pub fn map() -> Value {
        Value::Map(IndexMap::new())
    }

    /// `v is None`.
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    /// Number as `f64` (`float(v)` of an `int` or `float`).
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Float(f) => Some(*f),
            Value::Int(i) => Some(*i as f64),
            _ => None,
        }
    }

    /// The integer of an `Int`.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            _ => None,
        }
    }

    /// The text of a `Str`.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    /// The items of a `List`.
    pub fn as_list(&self) -> Option<&[Value]> {
        match self {
            Value::List(l) => Some(l),
            _ => None,
        }
    }

    /// The entries of a `Map`.
    pub fn as_map(&self) -> Option<&IndexMap<String, Value>> {
        match self {
            Value::Map(m) => Some(m),
            _ => None,
        }
    }

    /// `d.get(key)` of a `Map`.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.as_map().and_then(|m| m.get(key))
    }
}

impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Float(v)
    }
}
impl From<i64> for Value {
    fn from(v: i64) -> Self {
        Value::Int(v)
    }
}
impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Str(v.to_string())
    }
}
impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::Str(v)
    }
}
impl From<Vec<Value>> for Value {
    fn from(v: Vec<Value>) -> Self {
        Value::List(v)
    }
}
impl From<IndexMap<String, Value>> for Value {
    fn from(v: IndexMap<String, Value>) -> Self {
        Value::Map(v)
    }
}

// ---------------------------------------------------------------------------
// NdArray
// ---------------------------------------------------------------------------

/// A C-contiguous numpy array of `float64` (`dtype '<f8'`): the only array
/// type that appears in pooltool's files (`rvw`, `p1`, `p2`, `center`, the
/// history arrays).
#[derive(Debug, Clone)]
pub struct NdArray {
    /// `ndarray.shape`.
    pub shape: Vec<usize>,
    /// The elements in C order.
    pub data: Vec<f64>,
}

impl PartialEq for NdArray {
    /// Bitwise on the elements (NaN equals NaN, `0.0` differs from `-0.0`).
    fn eq(&self, other: &Self) -> bool {
        self.shape == other.shape
            && self.data.len() == other.data.len()
            && self
                .data
                .iter()
                .zip(other.data.iter())
                .all(|(a, b)| a.to_bits() == b.to_bits())
    }
}

impl NdArray {
    /// `np.array(data).reshape(shape)`; panics when the sizes disagree (a bug
    /// of the caller, numpy would raise `ValueError`).
    pub fn new(shape: Vec<usize>, data: Vec<f64>) -> NdArray {
        assert_eq!(
            shape.iter().product::<usize>(),
            data.len(),
            "shape {shape:?} does not match {} elements",
            data.len()
        );
        NdArray { shape, data }
    }

    /// A 1-D array.
    pub fn from_1d(data: &[f64]) -> NdArray {
        NdArray {
            shape: vec![data.len()],
            data: data.to_vec(),
        }
    }

    /// A 3x3 array (`rvw`).
    pub fn from_rvw(rvw: &[[f64; 3]; 3]) -> NdArray {
        NdArray {
            shape: vec![3, 3],
            data: rvw.iter().flatten().copied().collect(),
        }
    }

    /// `ndarray.tolist()`: nested lists of floats (a 0-d array gives a float).
    pub fn tolist(&self) -> Value {
        fn build(shape: &[usize], data: &[f64]) -> Value {
            match shape.split_first() {
                None => Value::Float(data[0]),
                Some((&n, rest)) => {
                    let stride: usize = rest.iter().product();
                    Value::List(
                        (0..n)
                            .map(|i| build(rest, &data[i * stride..(i + 1) * stride]))
                            .collect(),
                    )
                }
            }
        }
        build(&self.shape, &self.data)
    }

    /// `np.array(nested_lists_of_numbers)` (float64). A ragged list raises
    /// `ValueError` as numpy does.
    pub fn from_nested(v: &Value) -> Result<NdArray> {
        fn walk(
            v: &Value,
            depth: usize,
            shape: &mut Vec<usize>,
            data: &mut Vec<f64>,
        ) -> Result<()> {
            match v {
                Value::List(items) => {
                    if depth == shape.len() {
                        shape.push(items.len());
                    } else if shape[depth] != items.len() {
                        return Err(inhomogeneous(depth));
                    }
                    for item in items {
                        walk(item, depth + 1, shape, data)?;
                    }
                    Ok(())
                }
                other => {
                    if depth != shape.len() {
                        return Err(inhomogeneous(depth));
                    }
                    data.push(f64_of(other)?);
                    Ok(())
                }
            }
        }
        fn inhomogeneous(depth: usize) -> Error {
            Error::Value(format!(
                "setting an array element with a sequence. The requested array has an \
                 inhomogeneous shape after {depth} dimensions."
            ))
        }
        let mut shape = Vec::new();
        let mut data = Vec::new();
        walk(v, 0, &mut shape, &mut data)?;
        // A list of empty lists has shape (n, 0, ...) with no elements: the
        // walk saw no leaf, so the deeper dimensions are unknown; numpy gives
        // (n, 0) for `[[], []]`, which the walk produces too (shape grows on
        // the first empty list it meets).
        Ok(NdArray { shape, data })
    }

    /// Number of dimensions.
    pub fn ndim(&self) -> usize {
        self.shape.len()
    }
}

/// `float(v)` of a scalar (cattrs' structure function of `float`): ints,
/// floats and bools convert, strings are parsed the way Python's `float()`
/// does (`"nan"`, `"inf"`, `" 1.5 "`, `"1_0"`).
pub fn f64_of(v: &Value) -> Result<f64> {
    match v {
        Value::Float(f) => Ok(*f),
        Value::Int(i) => Ok(*i as f64),
        Value::Bool(b) => Ok(f64::from(u8::from(*b))),
        Value::Str(s) => python_float_from_str(s),
        other => Err(Error::Type(format!(
            "float() argument must be a string or a real number, not '{}'",
            other.type_name()
        ))),
    }
}

fn python_float_from_str(s: &str) -> Result<f64> {
    let bad = || Error::Value(format!("could not convert string to float: '{s}'"));
    let t = s.trim();
    let lower = t.to_ascii_lowercase();
    let (neg, body) = match lower.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, lower.strip_prefix('+').unwrap_or(&lower)),
    };
    let magnitude = match body {
        "inf" | "infinity" => f64::INFINITY,
        "nan" => f64::NAN,
        _ => {
            // Underscores are allowed between digits only.
            let bytes = body.as_bytes();
            let ok_us = !body.starts_with('_')
                && !body.ends_with('_')
                && !body.contains("__")
                && bytes.windows(2).all(|w| {
                    !(w[0] == b'_' && !w[1].is_ascii_digit())
                        && !(w[1] == b'_' && !w[0].is_ascii_digit())
                });
            if !ok_us || body.is_empty() {
                return Err(bad());
            }
            let cleaned: String = body.chars().filter(|c| *c != '_').collect();
            let valid = cleaned
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | '+' | '-'));
            if !valid {
                return Err(bad());
            }
            cleaned.parse::<f64>().map_err(|_| bad())?
        }
    };
    Ok(if neg { -magnitude } else { magnitude })
}

/// `int(v)` of a scalar (cattrs' structure function of `int`): floats
/// truncate, bools and numeric strings convert.
pub fn i64_of(v: &Value) -> Result<i64> {
    match v {
        Value::Int(i) => Ok(*i),
        Value::Bool(b) => Ok(i64::from(*b)),
        Value::Float(f) => {
            if f.is_nan() {
                Err(Error::Value("cannot convert float NaN to integer".into()))
            } else if f.is_infinite() {
                Err(Error::Value(
                    "cannot convert float infinity to integer".into(),
                ))
            } else if f.abs() >= 9.223_372_036_854_775e18 {
                Err(Error::Value(format!(
                    "integer {f} does not fit into 64 bits (the port has no big integers)"
                )))
            } else {
                Ok(f.trunc() as i64)
            }
        }
        Value::Str(s) => s
            .trim()
            .replace('_', "")
            .parse::<i64>()
            .map_err(|_| Error::Value(format!("invalid literal for int() with base 10: '{s}'"))),
        other => Err(Error::Type(format!(
            "int() argument must be a string, a bytes-like object or a real number, not '{}'",
            other.type_name()
        ))),
    }
}

// ---------------------------------------------------------------------------
// Structure
// ---------------------------------------------------------------------------

/// Turning a type into a [`Value`] tree and back, for one [`SerializeFormat`].
///
/// This replaces both cattrs' generated functions for `@define` classes and
/// the hooks upstream registers on `conversion`. Rules every implementation
/// follows:
///
/// * `unstructure` writes the attrs fields in declaration order, skipping
///   `init=False` fields (cattrs does too), enums as their value string,
///   numpy arrays through [`NdArray::unstructure`] (a list in JSON, an
///   [`NdArray`] in msgpack and YAML), `None` as [`Value::Null`];
/// * `structure` is `converter.structure(value, cls)`: missing keys fall back
///   to the attrs default where upstream has one, any failure inside a class is
///   an [`Error::Structure`] (`ClassValidationError`), built with [`Fields`].
pub trait Structure: Sized {
    /// `converter.unstructure(self)` of the converter for `fmt`.
    fn unstructure(&self, fmt: SerializeFormat) -> Value;

    /// `converter.structure(v, cls)` of the converter for `fmt`.
    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self>;
}

impl Structure for Value {
    fn unstructure(&self, _fmt: SerializeFormat) -> Value {
        self.clone()
    }
    fn structure(v: &Value, _fmt: SerializeFormat) -> Result<Self> {
        Ok(v.clone())
    }
}

impl Structure for f64 {
    fn unstructure(&self, _fmt: SerializeFormat) -> Value {
        Value::Float(*self)
    }
    fn structure(v: &Value, _fmt: SerializeFormat) -> Result<Self> {
        f64_of(v)
    }
}

impl Structure for i64 {
    fn unstructure(&self, _fmt: SerializeFormat) -> Value {
        Value::Int(*self)
    }
    fn structure(v: &Value, _fmt: SerializeFormat) -> Result<Self> {
        i64_of(v)
    }
}

impl Structure for bool {
    fn unstructure(&self, _fmt: SerializeFormat) -> Value {
        Value::Bool(*self)
    }
    /// `bool(v)`: cattrs structures `bool` by calling it, so `"false"` is
    /// `True` and `0` is `False`.
    fn structure(v: &Value, _fmt: SerializeFormat) -> Result<Self> {
        Ok(match v {
            Value::Bool(b) => *b,
            Value::Null => false,
            Value::Int(i) => *i != 0,
            Value::Float(f) => *f != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::Bytes(b) => !b.is_empty(),
            Value::List(l) => !l.is_empty(),
            Value::Map(m) => !m.is_empty(),
            Value::Array(a) => !a.data.is_empty(),
        })
    }
}

impl Structure for String {
    fn unstructure(&self, _fmt: SerializeFormat) -> Value {
        Value::Str(self.clone())
    }
    fn structure(v: &Value, _fmt: SerializeFormat) -> Result<Self> {
        match v {
            Value::Str(s) => Ok(s.clone()),
            other => Err(Error::Type(format!(
                "expected str, got {}",
                other.type_name()
            ))),
        }
    }
}

impl<T: Structure> Structure for Option<T> {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        match self {
            None => Value::Null,
            Some(v) => v.unstructure(fmt),
        }
    }
    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        match v {
            Value::Null => Ok(None),
            other => Ok(Some(T::structure(other, fmt)?)),
        }
    }
}

impl<T: Structure> Structure for Box<T> {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        (**self).unstructure(fmt)
    }
    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        Ok(Box::new(T::structure(v, fmt)?))
    }
}

impl<T: Structure> Structure for Vec<T> {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        Value::List(self.iter().map(|x| x.unstructure(fmt)).collect())
    }
    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        match v {
            Value::List(items) => items.iter().map(|x| T::structure(x, fmt)).collect(),
            other => Err(Error::Type(format!(
                "'{}' object is not iterable as a list",
                other.type_name()
            ))),
        }
    }
}

impl<T: Structure> Structure for IndexMap<String, T> {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        Value::Map(
            self.iter()
                .map(|(k, v)| (k.clone(), v.unstructure(fmt)))
                .collect(),
        )
    }
    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        match v {
            Value::Map(m) => m
                .iter()
                .map(|(k, x)| Ok((k.clone(), T::structure(x, fmt)?)))
                .collect(),
            other => Err(Error::Type(format!(
                "'{}' object has no attribute 'items'",
                other.type_name()
            ))),
        }
    }
}

impl NdArray {
    /// The numpy hook of `serialize/__init__.py`: nested lists in JSON
    /// (`array.tolist()`), the array itself otherwise.
    pub fn unstructure(&self, fmt: SerializeFormat) -> Value {
        match fmt {
            SerializeFormat::JSON => self.tolist(),
            _ => Value::Array(self.clone()),
        }
    }

    /// The structure hooks for numpy arrays: JSON builds an array from the
    /// list (`np.array([np.float64(e) for e in v])`), msgpack copies the
    /// `msgpack_numpy` array (`np.array(v)`). Both accept either form.
    pub fn structure(v: &Value, _fmt: SerializeFormat) -> Result<NdArray> {
        match v {
            Value::Array(a) => Ok(a.clone()),
            other => NdArray::from_nested(other),
        }
    }
}

impl Structure for NdArray {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        NdArray::unstructure(self, fmt)
    }
    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        NdArray::structure(v, fmt)
    }
}

/// A 1-D numpy array of fixed length (`p1`, `center`, `r`, `v`, `w`).
impl<const N: usize> Structure for [f64; N] {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        NdArray::from_1d(self).unstructure(fmt)
    }
    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let a = NdArray::structure(v, fmt)?;
        if a.shape.len() != 1 || a.shape[0] != N {
            return Err(Error::Value(format!(
                "expected an array of shape ({N},), got {:?}",
                a.shape
            )));
        }
        let mut out = [0.0; N];
        out.copy_from_slice(&a.data);
        Ok(out)
    }
}

/// The 3x3 numpy array `rvw`.
impl Structure for [[f64; 3]; 3] {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        NdArray::from_rvw(self).unstructure(fmt)
    }
    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let a = NdArray::structure(v, fmt)?;
        if a.shape != [3, 3] {
            return Err(Error::Value(format!(
                "expected an array of shape (3, 3), got {:?}",
                a.shape
            )));
        }
        let mut out = [[0.0; 3]; 3];
        for (i, row) in out.iter_mut().enumerate() {
            row.copy_from_slice(&a.data[i * 3..i * 3 + 3]);
        }
        Ok(out)
    }
}

/// Implement [`Structure`] for a `str_enum!` type: the value string both
/// ways (`StrEnum` hook `lambda v: v.value`; structuring calls `Cls(v)`).
///
/// ```
/// pooltool::str_enum! {
///     pub enum Fruit { APPLE = "apple" }
/// }
/// pooltool::str_enum_structure!(Fruit);
/// use pooltool::serialize::{SerializeFormat, Structure, Value};
/// let v = Fruit::APPLE.unstructure(SerializeFormat::JSON);
/// assert_eq!(v, Value::Str("apple".into()));
/// assert_eq!(Fruit::structure(&v, SerializeFormat::JSON).unwrap(), Fruit::APPLE);
/// ```
#[macro_export]
macro_rules! str_enum_structure {
    ($name:ident) => {
        impl $crate::serialize::Structure for $name {
            fn unstructure(
                &self,
                _fmt: $crate::serialize::SerializeFormat,
            ) -> $crate::serialize::Value {
                $crate::serialize::Value::Str(self.value().to_string())
            }
            fn structure(
                v: &$crate::serialize::Value,
                _fmt: $crate::serialize::SerializeFormat,
            ) -> $crate::error::Result<Self> {
                match v {
                    $crate::serialize::Value::Str(s) => $name::from_value(s),
                    other => Err($crate::error::Error::Value(format!(
                        "'{}' is not a valid {}",
                        $crate::serialize::describe(other),
                        stringify!($name)
                    ))),
                }
            }
        }
    };
}

/// `str(v)` of a value for messages (not Python's exact `repr` of containers).
#[doc(hidden)]
pub fn describe(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => crate::compat::json::float_repr(*f),
        Value::Str(s) => s.clone(),
        other => format!("<{}>", other.type_name()),
    }
}

// ---------------------------------------------------------------------------
// Helpers for classes
// ---------------------------------------------------------------------------

/// Reading the fields of an attrs class from a `Value::Map`, with cattrs'
/// error behavior: a missing key, a wrong type or a failing field turns into a
/// single [`Error::Structure`] (`ClassValidationError`) that names the class
/// and the field.
///
/// ```ignore
/// fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
///     let f = Fields::new("BallParams", v, fmt)?;
///     Ok(BallParams { m: f.req("m")?, g: f.opt("g", || 9.81)? })
/// }
/// ```
pub struct Fields<'a> {
    cls: &'a str,
    map: &'a IndexMap<String, Value>,
    fmt: SerializeFormat,
}

impl<'a> Fields<'a> {
    /// `v` must be a dict.
    pub fn new(cls: &'a str, v: &'a Value, fmt: SerializeFormat) -> Result<Self> {
        match v {
            Value::Map(map) => Ok(Fields { cls, map, fmt }),
            other => Err(Error::Structure(format!(
                "While structuring {cls} (1 sub-exception): expected a dict, got {}",
                other.type_name()
            ))),
        }
    }

    /// The format being read.
    pub fn fmt(&self) -> SerializeFormat {
        self.fmt
    }

    /// Whether the key is present (also with a `None` value).
    pub fn has(&self, name: &str) -> bool {
        self.map.contains_key(name)
    }

    /// The raw value of a key.
    pub fn raw(&self, name: &str) -> Option<&'a Value> {
        self.map.get(name)
    }

    fn wrap(&self, name: &str, e: Error) -> Error {
        Error::Structure(format!(
            "While structuring {} (1 sub-exception): Structuring class {} @ attribute {name}: {}: {}",
            self.cls,
            self.cls,
            e.python_name(),
            e.message()
        ))
    }

    /// A field without default: missing is `KeyError`.
    pub fn req<T: Structure>(&self, name: &str) -> Result<T> {
        match self.map.get(name) {
            None => Err(self.wrap(name, Error::Key(format!("'{name}'")))),
            Some(v) => T::structure(v, self.fmt).map_err(|e| self.wrap(name, e)),
        }
    }

    /// A field with an attrs default: missing gives `default()`.
    pub fn opt<T: Structure>(&self, name: &str, default: impl FnOnce() -> T) -> Result<T> {
        match self.map.get(name) {
            None => Ok(default()),
            Some(v) => T::structure(v, self.fmt).map_err(|e| self.wrap(name, e)),
        }
    }

    /// Wrap an error raised while assembling the class (a validator, a
    /// `__attrs_post_init__`): cattrs reports it as `ClassValidationError` too.
    pub fn validation_error(&self, e: Error) -> Error {
        Error::Structure(format!(
            "While structuring {} (1 sub-exception): {}: {}",
            self.cls,
            e.python_name(),
            e.message()
        ))
    }
}

/// Building the `Value::Map` of an attrs class field by field, in declaration
/// order.
pub struct MapBuilder {
    map: IndexMap<String, Value>,
    fmt: SerializeFormat,
}

impl MapBuilder {
    /// An empty map for format `fmt`.
    pub fn new(fmt: SerializeFormat) -> Self {
        MapBuilder {
            map: IndexMap::new(),
            fmt,
        }
    }

    /// Add a field.
    pub fn field<T: Structure>(mut self, name: &str, v: &T) -> Self {
        self.map.insert(name.to_string(), v.unstructure(self.fmt));
        self
    }

    /// Add an already unstructured field.
    pub fn raw(mut self, name: &str, v: Value) -> Self {
        self.map.insert(name.to_string(), v);
        self
    }

    /// The finished map.
    pub fn build(self) -> Value {
        Value::Map(self.map)
    }
}
