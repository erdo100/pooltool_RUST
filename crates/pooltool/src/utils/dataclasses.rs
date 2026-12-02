//! Port of pooltool/utils/dataclasses.py
//!
//! Work package C01 (see `port/packages.md`).
//!
//! `are_dataclasses_equal` compares two attrs classes field by field with
//! `attrs.astuple`, treating numpy arrays as equal when `np.array_equal(...,
//! equal_nan=True)` says so. A Rust type that wants this `__eq__` (`BallState`,
//! `LinearCushionSegment`, `CircularCushionSegment`, `Pocket`) implements
//! [`AsTuple`] and calls [`are_dataclasses_equal`] from its `PartialEq`.
//!
//! Python's `dc1.__class__ is not dc2.__class__` check (which returns
//! `NotImplemented`) is the type system here: both arguments have the same type.
//! The identity shortcuts (`dc1 is dc2`, `a is b`) are kept for the objects
//! themselves ([`std::ptr::eq`]); two equal-by-value floats never count as
//! identical, which only matters for NaN fields that Python shares by
//! reference (never produced by pooltool, which copies on `astuple`).

/// One element of the tuple `attrs.astuple` returns.
#[derive(Debug, Clone, PartialEq)]
pub enum DcField {
    /// A numpy array (of any shape; `data` in C order).
    Array {
        /// The shape.
        shape: Vec<usize>,
        /// The elements.
        data: Vec<f64>,
    },
    /// A Python `float`.
    Float(f64),
    /// A Python `int`.
    Int(i64),
    /// A Python `bool`.
    Bool(bool),
    /// A Python `str`.
    Str(String),
    /// `None`.
    None,
    /// A list or tuple (also what `astuple` turns a set or a nested attrs
    /// object into: nested objects become tuples, sets become lists in their
    /// iteration order).
    List(Vec<DcField>),
}

impl DcField {
    /// A 1-D numpy array.
    pub fn array1(data: &[f64]) -> DcField {
        DcField::Array {
            shape: vec![data.len()],
            data: data.to_vec(),
        }
    }

    /// A 2-D numpy array.
    pub fn array2<const C: usize>(rows: &[[f64; C]]) -> DcField {
        DcField::Array {
            shape: vec![rows.len(), C],
            data: rows.iter().flatten().copied().collect(),
        }
    }
}

/// `attrs.astuple(self)`: the fields in declaration order.
pub trait AsTuple {
    /// The tuple of field values.
    fn astuple(&self) -> Vec<DcField>;
}

fn python_eq_scalar(a: f64, b: f64) -> bool {
    a == b
}

/// `_array_safe_eq(a, b)`: arrays compare with `np.array_equal(equal_nan=True)`
/// (same shape, equal elements, NaN equal to NaN), everything else with `==`
/// (so a NaN float is not equal to itself, and `1 == 1.0 == True`). Values of
/// different kinds are unequal (Python would raise or return `NotImplemented`
/// for a few of those, which `all()` treats as true; pooltool never mixes kinds).
pub fn array_safe_eq(a: &DcField, b: &DcField) -> bool {
    use DcField::*;
    match (a, b) {
        (
            Array {
                shape: sa,
                data: da,
            },
            Array {
                shape: sb,
                data: db,
            },
        ) => {
            sa == sb
                && da
                    .iter()
                    .zip(db)
                    .all(|(x, y)| x == y || (x.is_nan() && y.is_nan()))
        }
        (Float(x), Float(y)) => python_eq_scalar(*x, *y),
        (Float(x), Int(y)) | (Int(y), Float(x)) => *x == *y as f64,
        (Float(x), Bool(y)) | (Bool(y), Float(x)) => *x == (*y as i64) as f64,
        (Int(x), Int(y)) => x == y,
        (Int(x), Bool(y)) | (Bool(y), Int(x)) => *x == *y as i64,
        (Bool(x), Bool(y)) => x == y,
        (Str(x), Str(y)) => x == y,
        (None, None) => true,
        // `list == list` compares element by element with `==` (arrays inside
        // would be ambiguous in Python); NaN floats inside are unequal.
        (List(x), List(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| array_safe_eq(p, q))
        }
        _ => false,
    }
}

/// `are_dataclasses_equal(dc1, dc2)`: the same object, or every field equal by
/// [`array_safe_eq`].
pub fn are_dataclasses_equal<T: AsTuple>(dc1: &T, dc2: &T) -> bool {
    if std::ptr::eq(dc1, dc2) {
        return true;
    }
    let t1 = dc1.astuple();
    let t2 = dc2.astuple();
    // Python's `zip` stops at the shorter tuple; both have one field per attribute.
    t1.iter()
        .zip(t2.iter())
        .all(|(a1, a2)| array_safe_eq(a1, a2))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Probe {
        rvw: Vec<f64>,
        s: i64,
        t: f64,
    }

    impl AsTuple for Probe {
        fn astuple(&self) -> Vec<DcField> {
            vec![
                DcField::array1(&self.rvw),
                DcField::Int(self.s),
                DcField::Float(self.t),
            ]
        }
    }

    #[test]
    fn nan_arrays_are_equal_but_nan_floats_are_not() {
        let a = Probe {
            rvw: vec![1.0, f64::NAN],
            s: 1,
            t: 0.0,
        };
        let b = Probe {
            rvw: vec![1.0, f64::NAN],
            s: 1,
            t: 0.0,
        };
        assert!(are_dataclasses_equal(&a, &b));
        assert!(are_dataclasses_equal(&a, &a));
        let c = Probe {
            rvw: vec![1.0, 2.0],
            s: 1,
            t: 0.0,
        };
        assert!(!are_dataclasses_equal(&a, &c));
        let d = Probe {
            rvw: vec![1.0, 2.0],
            s: 1,
            t: f64::NAN,
        };
        let e = Probe {
            rvw: vec![1.0, 2.0],
            s: 1,
            t: f64::NAN,
        };
        // identical object: True; two objects with a NaN float field: False.
        assert!(are_dataclasses_equal(&d, &d));
        assert!(!are_dataclasses_equal(&d, &e));
    }

    #[test]
    fn signed_zero_and_shapes() {
        assert!(array_safe_eq(
            &DcField::array1(&[0.0]),
            &DcField::array1(&[-0.0])
        ));
        assert!(!array_safe_eq(
            &DcField::array1(&[0.0, 0.0]),
            &DcField::array2(&[[0.0, 0.0]])
        ));
        assert!(array_safe_eq(&DcField::Int(1), &DcField::Float(1.0)));
        assert!(array_safe_eq(&DcField::Bool(true), &DcField::Int(1)));
    }
}
