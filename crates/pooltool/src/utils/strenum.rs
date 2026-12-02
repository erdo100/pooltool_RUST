//! Port of pooltool/utils/strenum.py
//!
//! Python's `StrEnum` (a `str` + `Enum` whose `auto()` value is the lower-cased
//! member name) becomes a plain Rust enum declared with [`str_enum!`]. The
//! macro gives every enum the Python behavior the port relies on:
//!
//! | Python | Rust |
//! |---|---|
//! | `Cls.MEMBER.value`, `str(member)` | `member.value()`, `member.to_string()` |
//! | `Cls.MEMBER.name` | `member.name()` |
//! | `Cls("value")` | `Cls::from_value("value")?` (`ValueError: 'x' is not a valid Cls`) |
//! | `list(Cls)` | `Cls::ALL` (declaration order) |
//! | `a < b`, `sorted(...)` (str comparison) | `Ord` compares the values as strings |
//! | `hash(member)`, dict keys | `Hash`, `Eq` |
//!
//! `auto()` is not reproduced: every member states its value explicitly, as
//! it appears in files (`NINEBALL = "Nine Ball"`, `BALL_BALL = "ball_ball"`).
//! Written by the contract (CONTRACT.md section 2.3).

/// Declare a Python `StrEnum`.
///
/// ```
/// pooltool::str_enum! {
///     /// Doc of the enum.
///     pub enum Fruit {
///         APPLE = "apple",
///         BIG_PEAR = "big pear",
///     }
/// }
/// assert_eq!(Fruit::BIG_PEAR.value(), "big pear");
/// assert_eq!(Fruit::from_value("apple").unwrap(), Fruit::APPLE);
/// assert_eq!(Fruit::ALL.len(), 2);
/// ```
#[macro_export]
macro_rules! str_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $( $(#[$vmeta:meta])* $variant:ident = $value:literal ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[allow(non_camel_case_types)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        $vis enum $name {
            $( $(#[$vmeta])* $variant ),+
        }

        impl $name {
            /// All members in declaration order (Python `list(Cls)`).
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// Python `member.value` (also `str(member)`).
            pub fn value(self) -> &'static str {
                match self { $($name::$variant => $value),+ }
            }

            /// Python `member.name`.
            pub fn name(self) -> &'static str {
                match self { $($name::$variant => stringify!($variant)),+ }
            }

            /// Python `Cls(value)`.
            pub fn from_value(value: &str) -> $crate::error::Result<Self> {
                match value {
                    $($value => Ok($name::$variant),)+
                    _ => Err($crate::error::Error::Value(format!(
                        "'{}' is not a valid {}", value, stringify!($name)
                    ))),
                }
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str(self.value())
            }
        }

        impl ::std::str::FromStr for $name {
            type Err = $crate::error::Error;
            fn from_str(s: &str) -> $crate::error::Result<Self> {
                $name::from_value(s)
            }
        }

        impl ::std::cmp::PartialOrd for $name {
            fn partial_cmp(&self, other: &Self) -> Option<::std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }

        impl ::std::cmp::Ord for $name {
            /// Python compares `StrEnum` members as strings.
            fn cmp(&self, other: &Self) -> ::std::cmp::Ordering {
                self.value().cmp(other.value())
            }
        }
    };
}

#[cfg(test)]
mod tests {
    crate::str_enum! {
        enum Probe {
            B = "b",
            A_LONG = "a long",
        }
    }

    #[test]
    fn behaves_like_python_strenum() {
        assert_eq!(Probe::A_LONG.value(), "a long");
        assert_eq!(Probe::A_LONG.name(), "A_LONG");
        assert_eq!(Probe::B.to_string(), "b");
        assert_eq!(Probe::ALL, &[Probe::B, Probe::A_LONG]);
        assert!(Probe::A_LONG < Probe::B);
        let err = Probe::from_value("c").unwrap_err();
        assert_eq!(err.python_name(), "ValueError");
        assert_eq!(err.message(), "'c' is not a valid Probe");
        assert_eq!("b".parse::<Probe>().unwrap(), Probe::B);
    }
}
