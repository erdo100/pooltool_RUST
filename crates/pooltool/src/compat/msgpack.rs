//! No Python original: `msgpack.packb/unpackb` (use_bin_type=True) with msgpack_numpy arrays.
//!
//! Work package C03 (see `port/packages.md`, CONTRACT.md 6.2).
//!
//! [`packb`] writes what `msgpack.packb(obj, default=msgpack_numpy.encode)`
//! writes (msgpack 1.2, `use_bin_type=True`): `str` as `fixstr`/`str 8`/`str 16`/
//! `str 32`, `bytes` as `bin`, floats always as float64, integers in the
//! smallest unsigned or signed form, lists as arrays, dicts as maps in
//! insertion order. A [`Value::Array`] becomes the `msgpack_numpy` map
//! `{b"nd": True, b"type": "<f8", b"kind": b"", b"shape": [..], b"data": <raw bytes>}`
//! (keys are `bin`, `type` is a `str`, `kind` is an empty `bin`).
//!
//! [`unpackb`] is `msgpack.unpackb(raw, object_hook=msgpack_numpy.decode)`:
//! strings are UTF-8, maps with the `b"nd"` key become arrays (`float64` only;
//! scalars of `<f8` and `<i8` become floats and ints), trailing bytes are an
//! error (`ExtraData`, a `ValueError`).

use crate::compat::IndexMap;
use crate::error::{Error, Result};
use crate::serialize::{NdArray, Value};

const MAX_DEPTH: usize = 1000;

// ---------------------------------------------------------------------------
// Writer
// ---------------------------------------------------------------------------

/// `msgpack.packb(obj, default=msgpack_numpy.encode)`.
pub fn packb(value: &Value) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    pack(&mut out, value, 0)?;
    Ok(out)
}

fn pack_int(out: &mut Vec<u8>, n: i64) {
    if n >= 0 {
        let u = n as u64;
        if u < 0x80 {
            out.push(u as u8);
        } else if u < 0x100 {
            out.extend([0xcc, u as u8]);
        } else if u < 0x1_0000 {
            out.push(0xcd);
            out.extend((u as u16).to_be_bytes());
        } else if u < 0x1_0000_0000 {
            out.push(0xce);
            out.extend((u as u32).to_be_bytes());
        } else {
            out.push(0xcf);
            out.extend(u.to_be_bytes());
        }
    } else if n >= -0x20 {
        out.push(n as i8 as u8);
    } else if n >= -0x80 {
        out.extend([0xd0, n as i8 as u8]);
    } else if n >= -0x8000 {
        out.push(0xd1);
        out.extend((n as i16).to_be_bytes());
    } else if n >= -0x8000_0000 {
        out.push(0xd2);
        out.extend((n as i32).to_be_bytes());
    } else {
        out.push(0xd3);
        out.extend(n.to_be_bytes());
    }
}

fn pack_str(out: &mut Vec<u8>, s: &str) {
    let n = s.len();
    if n < 32 {
        out.push(0xa0 | n as u8);
    } else if n < 0x100 {
        out.extend([0xd9, n as u8]);
    } else if n < 0x1_0000 {
        out.push(0xda);
        out.extend((n as u16).to_be_bytes());
    } else {
        out.push(0xdb);
        out.extend((n as u32).to_be_bytes());
    }
    out.extend(s.as_bytes());
}

fn pack_bin(out: &mut Vec<u8>, b: &[u8]) {
    let n = b.len();
    if n < 0x100 {
        out.extend([0xc4, n as u8]);
    } else if n < 0x1_0000 {
        out.push(0xc5);
        out.extend((n as u16).to_be_bytes());
    } else {
        out.push(0xc6);
        out.extend((n as u32).to_be_bytes());
    }
    out.extend(b);
}

fn pack_array_header(out: &mut Vec<u8>, n: usize) {
    if n < 16 {
        out.push(0x90 | n as u8);
    } else if n < 0x1_0000 {
        out.push(0xdc);
        out.extend((n as u16).to_be_bytes());
    } else {
        out.push(0xdd);
        out.extend((n as u32).to_be_bytes());
    }
}

fn pack_map_header(out: &mut Vec<u8>, n: usize) {
    if n < 16 {
        out.push(0x80 | n as u8);
    } else if n < 0x1_0000 {
        out.push(0xde);
        out.extend((n as u16).to_be_bytes());
    } else {
        out.push(0xdf);
        out.extend((n as u32).to_be_bytes());
    }
}

fn pack(out: &mut Vec<u8>, v: &Value, depth: usize) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(Error::Value("recursion limit exceeded".into()));
    }
    match v {
        Value::Null => out.push(0xc0),
        Value::Bool(false) => out.push(0xc2),
        Value::Bool(true) => out.push(0xc3),
        Value::Int(i) => pack_int(out, *i),
        Value::Float(f) => {
            out.push(0xcb);
            out.extend(f.to_bits().to_be_bytes());
        }
        Value::Str(s) => pack_str(out, s),
        Value::Bytes(b) => pack_bin(out, b),
        Value::List(items) => {
            pack_array_header(out, items.len());
            for item in items {
                pack(out, item, depth + 1)?;
            }
        }
        Value::Map(map) => {
            pack_map_header(out, map.len());
            for (k, item) in map {
                pack_str(out, k);
                pack(out, item, depth + 1)?;
            }
        }
        Value::Array(a) => {
            // msgpack_numpy.encode: dict with insertion order nd, type, kind,
            // shape, data. Keys are bytes, `type` is `dtype.str` (a str).
            pack_map_header(out, 5);
            pack_bin(out, b"nd");
            out.push(0xc3);
            pack_bin(out, b"type");
            pack_str(out, "<f8");
            pack_bin(out, b"kind");
            pack_bin(out, b"");
            pack_bin(out, b"shape");
            pack_array_header(out, a.shape.len());
            for dim in &a.shape {
                pack_int(out, *dim as i64);
            }
            pack_bin(out, b"data");
            let mut raw = Vec::with_capacity(a.data.len() * 8);
            for x in &a.data {
                raw.extend(x.to_le_bytes());
            }
            pack_bin(out, &raw);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Reader
// ---------------------------------------------------------------------------

/// `msgpack.unpackb(raw, object_hook=msgpack_numpy.decode)`.
pub fn unpackb(raw: &[u8]) -> Result<Value> {
    let mut r = Reader { b: raw, i: 0 };
    let v = r.value(0)?;
    if r.i != raw.len() {
        return Err(Error::Value("unpack(b) received extra data.".into()));
    }
    match v {
        Node::Value(v) => Ok(v),
        Node::Bin(b) => Ok(Value::Bytes(b)),
    }
}

/// A decoded item. Binary keys of the numpy maps need their own variant: a
/// `bin` is only a legal map key, it is a `Value::Bytes` everywhere else.
enum Node {
    Value(Value),
    Bin(Vec<u8>),
}

impl Node {
    fn into_value(self) -> Value {
        match self {
            Node::Value(v) => v,
            Node::Bin(b) => Value::Bytes(b),
        }
    }
}

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}

fn incomplete() -> Error {
    Error::Value("Unpack failed: incomplete input".into())
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8]> {
        let end = self.i.checked_add(n).ok_or_else(incomplete)?;
        let s = self.b.get(self.i..end).ok_or_else(incomplete)?;
        self.i = end;
        Ok(s)
    }

    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn be<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into().expect("length checked"))
    }

    fn str_of(&mut self, n: usize) -> Result<String> {
        let bytes = self.take(n)?;
        String::from_utf8(bytes.to_vec())
            .map_err(|e| Error::Value(format!("'utf-8' codec can't decode bytes: {e}")))
    }

    fn array(&mut self, n: usize, depth: usize) -> Result<Node> {
        let mut items = Vec::with_capacity(n.min(1 << 16));
        for _ in 0..n {
            items.push(self.value(depth + 1)?.into_value());
        }
        Ok(Node::Value(Value::List(items)))
    }

    /// A map. Keys are `str`, or `bin` (msgpack's `strict_map_key=True` allows
    /// both); a map that has the `bin` key `nd` is a numpy array.
    fn map(&mut self, n: usize, depth: usize) -> Result<Node> {
        let mut str_map: IndexMap<String, Value> = IndexMap::new();
        let mut bin_map: Vec<(Vec<u8>, Value)> = Vec::new();
        let mut has_str = false;
        for _ in 0..n {
            let key = self.value(depth + 1)?;
            let val = self.value(depth + 1)?.into_value();
            match key {
                Node::Value(Value::Str(s)) => {
                    has_str = true;
                    str_map.insert(s, val);
                }
                Node::Bin(b) => {
                    if let Some(slot) = bin_map.iter_mut().find(|(k, _)| *k == b) {
                        slot.1 = val;
                    } else {
                        bin_map.push((b, val));
                    }
                }
                Node::Value(other) => {
                    return Err(Error::Value(format!(
                        "{} is not allowed for map key when strict_map_key=True",
                        other.type_name()
                    )));
                }
            }
        }
        if has_str && !bin_map.is_empty() {
            return Err(Error::Type(
                "maps mixing str and bin keys are not supported".into(),
            ));
        }
        if bin_map.is_empty() {
            return Ok(Node::Value(Value::Map(str_map)));
        }
        decode_numpy(bin_map).map(Node::Value)
    }

    fn value(&mut self, depth: usize) -> Result<Node> {
        if depth > MAX_DEPTH {
            return Err(Error::Value(
                "Unpack failed: recursion limit exceeded".into(),
            ));
        }
        let b = self.byte()?;
        let v = match b {
            0x00..=0x7f => Value::Int(i64::from(b)),
            0x80..=0x8f => return self.map(usize::from(b & 0x0f), depth),
            0x90..=0x9f => return self.array(usize::from(b & 0x0f), depth),
            0xa0..=0xbf => Value::Str(self.str_of(usize::from(b & 0x1f))?),
            0xc0 => Value::Null,
            0xc2 => Value::Bool(false),
            0xc3 => Value::Bool(true),
            0xc4 => {
                let n = usize::from(self.byte()?);
                return Ok(Node::Bin(self.take(n)?.to_vec()));
            }
            0xc5 => {
                let n = usize::from(u16::from_be_bytes(self.be()?));
                return Ok(Node::Bin(self.take(n)?.to_vec()));
            }
            0xc6 => {
                let n = u32::from_be_bytes(self.be()?) as usize;
                return Ok(Node::Bin(self.take(n)?.to_vec()));
            }
            0xca => Value::Float(f64::from(f32::from_be_bytes(self.be()?))),
            0xcb => Value::Float(f64::from_bits(u64::from_be_bytes(self.be()?))),
            0xcc => Value::Int(i64::from(self.byte()?)),
            0xcd => Value::Int(i64::from(u16::from_be_bytes(self.be()?))),
            0xce => Value::Int(i64::from(u32::from_be_bytes(self.be()?))),
            0xcf => {
                let u = u64::from_be_bytes(self.be()?);
                match i64::try_from(u) {
                    Ok(n) => Value::Int(n),
                    Err(_) => {
                        return Err(Error::Value(format!(
                            "integer {u} does not fit into 64 bits (the port has no big integers)"
                        )));
                    }
                }
            }
            0xd0 => Value::Int(i64::from(self.byte()? as i8)),
            0xd1 => Value::Int(i64::from(i16::from_be_bytes(self.be()?))),
            0xd2 => Value::Int(i64::from(i32::from_be_bytes(self.be()?))),
            0xd3 => Value::Int(i64::from_be_bytes(self.be()?)),
            0xd9 => {
                let n = usize::from(self.byte()?);
                Value::Str(self.str_of(n)?)
            }
            0xda => {
                let n = usize::from(u16::from_be_bytes(self.be()?));
                Value::Str(self.str_of(n)?)
            }
            0xdb => {
                let n = u32::from_be_bytes(self.be()?) as usize;
                Value::Str(self.str_of(n)?)
            }
            0xdc => {
                let n = usize::from(u16::from_be_bytes(self.be()?));
                return self.array(n, depth);
            }
            0xdd => {
                let n = u32::from_be_bytes(self.be()?) as usize;
                return self.array(n, depth);
            }
            0xde => {
                let n = usize::from(u16::from_be_bytes(self.be()?));
                return self.map(n, depth);
            }
            0xdf => {
                let n = u32::from_be_bytes(self.be()?) as usize;
                return self.map(n, depth);
            }
            0xe0..=0xff => Value::Int(i64::from(b as i8)),
            0xc1 => {
                return Err(Error::Value(
                    "Unpack failed: invalid format byte 0xc1".into(),
                ));
            }
            0xc7..=0xc9 | 0xd4..=0xd8 => {
                return Err(Error::Type(
                    "msgpack extension types are not supported".into(),
                ));
            }
        };
        Ok(Node::Value(v))
    }
}

/// `msgpack_numpy.decode` of a map with `bin` keys.
fn decode_numpy(map: Vec<(Vec<u8>, Value)>) -> Result<Value> {
    let get = |key: &[u8]| map.iter().find(|(k, _)| k == key).map(|(_, v)| v);
    let Some(nd) = get(b"nd") else {
        return Err(Error::Type(
            "maps with bin keys other than msgpack_numpy arrays are not supported".into(),
        ));
    };
    let missing = |what: &str| Error::Key(format!("b'{what}'"));
    let dtype = match get(b"type") {
        Some(Value::Str(s)) => s.clone(),
        Some(Value::Bytes(b)) => String::from_utf8_lossy(b).into_owned(),
        Some(_) => return Err(Error::Type("data type is not understood".into())),
        None => return Err(missing("type")),
    };
    let data = match get(b"data") {
        Some(Value::Bytes(b)) => b,
        Some(_) => return Err(Error::Type("a bytes-like object is required".into())),
        None => return Err(missing("data")),
    };
    if let Some(Value::Bytes(kind)) = get(b"kind")
        && !kind.is_empty()
    {
        return Err(Error::Type(format!(
            "numpy arrays of kind {:?} are not supported",
            String::from_utf8_lossy(kind)
        )));
    }
    if !matches!(nd, Value::Bool(true)) {
        // numpy scalar: `np.frombuffer(data, dtype)[0]`.
        return match dtype.as_str() {
            "<f8" if data.len() >= 8 => Ok(Value::Float(f64::from_le_bytes(
                data[..8].try_into().expect("8 bytes"),
            ))),
            ">f8" if data.len() >= 8 => Ok(Value::Float(f64::from_be_bytes(
                data[..8].try_into().expect("8 bytes"),
            ))),
            "<i8" if data.len() >= 8 => Ok(Value::Int(i64::from_le_bytes(
                data[..8].try_into().expect("8 bytes"),
            ))),
            _ => Err(Error::Type(format!(
                "numpy scalar of dtype {dtype} is not supported"
            ))),
        };
    }
    let big = match dtype.as_str() {
        "<f8" | "=f8" => false,
        ">f8" => true,
        other => {
            return Err(Error::Type(format!(
                "numpy arrays of dtype {other} are not supported (pooltool writes float64 only)"
            )));
        }
    };
    let shape: Vec<usize> = match get(b"shape") {
        Some(Value::List(dims)) => dims
            .iter()
            .map(|d| match d {
                Value::Int(n) if *n >= 0 => Ok(*n as usize),
                _ => Err(Error::Type("invalid array shape".into())),
            })
            .collect::<Result<_>>()?,
        Some(_) => return Err(Error::Type("shape must be a list".into())),
        None => return Err(missing("shape")),
    };
    let count: usize = shape.iter().product();
    if data.len() < count * 8 {
        return Err(Error::Type(
            "buffer is too small for requested array".into(),
        ));
    }
    if data.len() != count * 8 {
        // numpy accepts a larger buffer (offset 0) and ignores the rest.
    }
    let elems = data[..count * 8]
        .as_chunks::<8>()
        .0
        .iter()
        .map(|a| {
            if big {
                f64::from_be_bytes(*a)
            } else {
                f64::from_le_bytes(*a)
            }
        })
        .collect();
    Ok(Value::Array(NdArray { shape, data: elems }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rt(v: Value) -> Value {
        unpackb(&packb(&v).unwrap()).unwrap()
    }

    #[test]
    fn integer_forms() {
        let cases: &[(i64, &[u8])] = &[
            (0, &[0x00]),
            (127, &[0x7f]),
            (128, &[0xcc, 0x80]),
            (255, &[0xcc, 0xff]),
            (256, &[0xcd, 0x01, 0x00]),
            (65536, &[0xce, 0, 1, 0, 0]),
            (1 << 32, &[0xcf, 0, 0, 0, 1, 0, 0, 0, 0]),
            (-1, &[0xff]),
            (-32, &[0xe0]),
            (-33, &[0xd0, 0xdf]),
            (-128, &[0xd0, 0x80]),
            (-129, &[0xd1, 0xff, 0x7f]),
            (-32769, &[0xd2, 0xff, 0xff, 0x7f, 0xff]),
            (i64::MIN, &[0xd3, 0x80, 0, 0, 0, 0, 0, 0, 0]),
        ];
        for (n, want) in cases {
            assert_eq!(packb(&Value::Int(*n)).unwrap(), *want, "{n}");
            assert_eq!(rt(Value::Int(*n)), Value::Int(*n));
        }
    }

    #[test]
    fn strings_and_floats() {
        assert_eq!(packb(&Value::Str("a".into())).unwrap(), [0xa1, b'a']);
        let s31 = "x".repeat(31);
        assert_eq!(packb(&Value::Str(s31)).unwrap()[0], 0xbf);
        let s32 = "x".repeat(32);
        assert_eq!(&packb(&Value::Str(s32)).unwrap()[..2], [0xd9, 32]);
        assert_eq!(
            &packb(&Value::Str("x".repeat(256))).unwrap()[..3],
            [0xda, 1, 0]
        );
        let f = packb(&Value::Float(1.0)).unwrap();
        assert_eq!(f, [0xcb, 0x3f, 0xf0, 0, 0, 0, 0, 0, 0]);
        let nan = rt(Value::Float(f64::NAN));
        assert!(matches!(nan, Value::Float(x) if x.is_nan()));
        assert_eq!(rt(Value::Float(-0.0)), Value::Float(-0.0));
    }

    #[test]
    fn array_layout_and_round_trip() {
        let a = Value::Array(NdArray::new(vec![2, 1], vec![1.0, -2.5]));
        let bytes = packb(&a).unwrap();
        // fixmap(5), bin8 "nd", true, bin8 "type", str "<f8", ...
        assert_eq!(&bytes[..6], [0x85, 0xc4, 2, b'n', b'd', 0xc3]);
        assert_eq!(&bytes[6..13], [0xc4, 4, b't', b'y', b'p', b'e', 0xa3]);
        assert_eq!(unpackb(&bytes).unwrap(), a);
        let empty = Value::Array(NdArray::new(vec![0], vec![]));
        assert_eq!(rt(empty.clone()), empty);
    }

    #[test]
    fn errors() {
        assert!(unpackb(&[0x92, 0x01]).is_err());
        assert!(unpackb(&[0x01, 0x02]).is_err());
        assert!(unpackb(&[0xc1]).is_err());
        assert!(unpackb(&[0x81, 0x01, 0x02]).is_err()); // int map key
        assert!(unpackb(&[]).is_err());
    }

    #[test]
    fn nested_containers_keep_order() {
        let mut m = IndexMap::new();
        m.insert(
            "z".to_string(),
            Value::List(vec![Value::Null, Value::Bool(true)]),
        );
        m.insert("a".to_string(), Value::Bytes(vec![1, 2, 3]));
        let v = Value::Map(m);
        assert_eq!(rt(v.clone()), v);
    }
}
