//! Port of pooltool/objects/cue/datatypes.py
//!
//! Work package C09 (see `port/packages.md`).
//!
//! Differences from the Python original, all forced by Rust and documented in
//! the handoff:
//! * `CueSpecs.default(game_type)` is [`CueSpecs::default_for`]; `CueSpecs::default()`
//!   (the `Default` trait, used for the `specs` field default) is the pool cue.
//! * `Cue.default()` is the `Default` trait; `copy()` is an inherent method.
//! * `Cue.__repr__` is [`fmt::Display`] without the first line (the object
//!   address), which Rust cannot reproduce and no file contains.
//! * The `reset_state` and `set_state` keyword arguments are [`CueState`].

use std::fmt;
use std::sync::LazyLock;

use crate::compat::IndexMap;
use crate::compat::python::float_str;
use crate::error::{Error, Result};
use crate::game::datatypes::GameType;
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value};

crate::str_enum! {
    /// An Enum specifying prebuilt cue specs.
    pub enum PrebuiltCueSpecs {
        POOL_GENERIC = "pool_generic",
        SNOOKER_GENERIC = "snooker_generic",
        BILLIARD_GENERIC = "billiard_generic",
    }
}

/// Cue stick specifications. All units are SI.
#[derive(Debug, Clone, PartialEq)]
pub struct CueSpecs {
    /// The brand.
    pub brand: String,
    /// The mass.
    pub M: f64,
    /// The cue length.
    pub length: f64,
    /// The cue tip radius.
    pub tip_radius: f64,
    /// The cue shaft radius near the tip of the cue.
    pub shaft_radius_at_tip: f64,
    /// The cue shaft radius near the butt of the cue.
    pub shaft_radius_at_butt: f64,
    /// The mass of the cue's end (controls squirt; see `drdavepoolinfo` TP_A-31).
    pub end_mass: f64,
}

/// `CUE_MODELS`: the cue model directory of each prebuilt cue.
pub static CUE_MODELS: LazyLock<IndexMap<PrebuiltCueSpecs, &'static str>> = LazyLock::new(|| {
    IndexMap::from([
        (PrebuiltCueSpecs::POOL_GENERIC, "cue"),
        (PrebuiltCueSpecs::SNOOKER_GENERIC, "cue_snooker"),
        (PrebuiltCueSpecs::BILLIARD_GENERIC, "cue"),
    ])
});

/// `CUE_SPECS`: the prebuilt cue specs. The `BILLIARD_GENERIC` values are
/// copied from the pool cue upstream (a TODO there; kept, see CONTRACT.md 12).
pub static CUE_SPECS: LazyLock<IndexMap<PrebuiltCueSpecs, CueSpecs>> = LazyLock::new(|| {
    IndexMap::from([
        (
            PrebuiltCueSpecs::POOL_GENERIC,
            CueSpecs {
                brand: "Pooltool".to_string(),
                M: 0.567,
                length: 1.4732,
                tip_radius: 0.0106045,
                shaft_radius_at_tip: 0.0065,
                shaft_radius_at_butt: 0.02,
                end_mass: 0.170097 / 30.0,
            },
        ),
        (
            PrebuiltCueSpecs::SNOOKER_GENERIC,
            CueSpecs {
                brand: "Pooltool".to_string(),
                M: 0.478,
                length: 1.475,
                tip_radius: 0.0106045,
                shaft_radius_at_tip: 0.0049,
                shaft_radius_at_butt: 0.0124,
                end_mass: 0.140 / 30.0,
            },
        ),
        (
            PrebuiltCueSpecs::BILLIARD_GENERIC,
            CueSpecs {
                brand: "Pooltool".to_string(),
                M: 0.567,
                length: 1.4732,
                tip_radius: 0.0106045,
                shaft_radius_at_tip: 0.0065,
                shaft_radius_at_butt: 0.02,
                end_mass: 0.210 / 30.0,
            },
        ),
    ])
});

/// `_default_map`: the prebuilt cue of each game type.
pub static DEFAULT_MAP: LazyLock<IndexMap<GameType, PrebuiltCueSpecs>> = LazyLock::new(|| {
    IndexMap::from([
        (GameType::EIGHTBALL, PrebuiltCueSpecs::POOL_GENERIC),
        (GameType::NINEBALL, PrebuiltCueSpecs::POOL_GENERIC),
        (GameType::THREECUSHION, PrebuiltCueSpecs::BILLIARD_GENERIC),
        (GameType::SNOOKER, PrebuiltCueSpecs::SNOOKER_GENERIC),
        (GameType::SUMTOTHREE, PrebuiltCueSpecs::BILLIARD_GENERIC),
    ])
});

impl CueSpecs {
    /// `CueSpecs.default(game_type)`: the prebuilt specs of a game type.
    /// Every `GameType` has an entry in `DEFAULT_MAP`, so the Python `KeyError`
    /// cannot occur.
    pub fn default_for(game_type: GameType) -> CueSpecs {
        CueSpecs::prebuilt(DEFAULT_MAP[&game_type])
    }

    /// `CueSpecs.prebuilt(name)`.
    pub fn prebuilt(name: PrebuiltCueSpecs) -> CueSpecs {
        CUE_SPECS[&name].clone()
    }
}

impl Default for CueSpecs {
    /// `CueSpecs.default()` of Python: the pool cue (`GameType.EIGHTBALL`).
    fn default() -> CueSpecs {
        CueSpecs::default_for(GameType::EIGHTBALL)
    }
}

impl Structure for CueSpecs {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("brand", &self.brand)
            .field("M", &self.M)
            .field("length", &self.length)
            .field("tip_radius", &self.tip_radius)
            .field("shaft_radius_at_tip", &self.shaft_radius_at_tip)
            .field("shaft_radius_at_butt", &self.shaft_radius_at_butt)
            .field("end_mass", &self.end_mass)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("CueSpecs", v, fmt)?;
        Ok(CueSpecs {
            brand: f.req("brand")?,
            M: f.req("M")?,
            length: f.req("length")?,
            tip_radius: f.req("tip_radius")?,
            shaft_radius_at_tip: f.req("shaft_radius_at_tip")?,
            shaft_radius_at_butt: f.req("shaft_radius_at_butt")?,
            end_mass: f.req("end_mass")?,
        })
    }
}

/// A cue stick. Fields are in Python's declaration order.
#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    /// An ID for the cue.
    pub id: String,
    /// The impact speed of the cue stick (m/s).
    pub V0: f64,
    /// The directional strike angle, degrees.
    pub phi: f64,
    /// The cue inclination angle, degrees.
    pub theta: f64,
    /// The side spin, -1 (right) to +1 (left).
    pub a: f64,
    /// The top/bottom spin, -1 (bottom) to +1 (top).
    pub b: f64,
    /// The ball ID of the ball being cued.
    pub cue_ball_id: String,
    /// The cue specs.
    pub specs: CueSpecs,
    /// The name of the cue model directory under `models/cue/`.
    pub model_name: Option<String>,
}

/// Keyword arguments of `Cue.set_state`: `None` leaves the field untouched.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CueState {
    /// See [`Cue::V0`].
    pub V0: Option<f64>,
    /// See [`Cue::phi`].
    pub phi: Option<f64>,
    /// See [`Cue::theta`].
    pub theta: Option<f64>,
    /// See [`Cue::a`].
    pub a: Option<f64>,
    /// See [`Cue::b`].
    pub b: Option<f64>,
    /// See [`Cue::cue_ball_id`].
    pub cue_ball_id: Option<String>,
}

impl Default for Cue {
    /// `Cue()` with the attrs defaults.
    fn default() -> Cue {
        Cue {
            id: "cue_stick".to_string(),
            V0: 2.0,
            phi: 0.0,
            theta: 0.0,
            a: 0.0,
            b: 0.25,
            cue_ball_id: "cue".to_string(),
            specs: CueSpecs::default(),
            model_name: None,
        }
    }
}

impl Cue {
    /// `Cue.copy()`: `evolve(self)`. The specs are cloned (Python shares them,
    /// which is equivalent because they are frozen).
    pub fn copy(&self) -> Cue {
        self.clone()
    }

    /// `Cue.reset_state()`: `V0`, `phi`, `theta`, `a` and `b` to their attrs
    /// defaults (`cue_ball_id` is left alone).
    pub fn reset_state(&mut self) {
        self.set_state(CueState {
            V0: Some(2.0),
            phi: Some(0.0),
            theta: Some(0.0),
            a: Some(0.0),
            b: Some(0.25),
            cue_ball_id: None,
        });
    }

    /// `Cue.set_state(...)`: every `Some` field is set, every `None` is left as it is.
    pub fn set_state(&mut self, state: CueState) {
        if let Some(V0) = state.V0 {
            self.V0 = V0;
        }
        if let Some(phi) = state.phi {
            self.phi = phi;
        }
        if let Some(theta) = state.theta {
            self.theta = theta;
        }
        if let Some(a) = state.a {
            self.a = a;
        }
        if let Some(b) = state.b {
            self.b = b;
        }
        if let Some(cue_ball_id) = state.cue_ball_id {
            self.cue_ball_id = cue_ball_id;
        }
    }

    /// `Cue.from_game_type(game_type, id)`: `id` defaults to `"cue_stick"`.
    pub fn from_game_type(game_type: GameType, id: Option<&str>) -> Result<Cue> {
        // Every GameType is in DEFAULT_MAP, so this raise is unreachable for the
        // typed port; kept so that the function has the Python shape.
        let prebuilt = match DEFAULT_MAP.get(&game_type) {
            Some(p) => *p,
            None => {
                return Err(Error::NotImplemented(format!(
                    "There is no cue stick associated with '{}'",
                    game_type.value()
                )));
            }
        };
        let mut cue = Cue {
            id: id.unwrap_or("cue_stick").to_string(),
            ..Cue::default()
        };
        cue.specs = CueSpecs::prebuilt(prebuilt);
        cue.model_name = Some(CUE_MODELS[&prebuilt].to_string());
        Ok(cue)
    }
}

/// `Cue.__repr__` without the first line (`<Cue object at 0x...>`).
impl fmt::Display for Cue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, " ├── V0    : {}", float_str(self.V0))?;
        writeln!(f, " ├── phi   : {}", float_str(self.phi))?;
        writeln!(f, " ├── a     : {}", float_str(self.a))?;
        writeln!(f, " ├── b     : {}", float_str(self.b))?;
        writeln!(f, " └── theta : {}", float_str(self.theta))
    }
}

impl Structure for Cue {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("id", &self.id)
            .field("V0", &self.V0)
            .field("phi", &self.phi)
            .field("theta", &self.theta)
            .field("a", &self.a)
            .field("b", &self.b)
            .field("cue_ball_id", &self.cue_ball_id)
            .field("specs", &self.specs)
            .field("model_name", &self.model_name)
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("Cue", v, fmt)?;
        let d = Cue::default();
        Ok(Cue {
            id: f.opt("id", || d.id.clone())?,
            V0: f.opt("V0", || d.V0)?,
            phi: f.opt("phi", || d.phi)?,
            theta: f.opt("theta", || d.theta)?,
            a: f.opt("a", || d.a)?,
            b: f.opt("b", || d.b)?,
            cue_ball_id: f.opt("cue_ball_id", || d.cue_ball_id.clone())?,
            specs: f.opt("specs", CueSpecs::default)?,
            model_name: f.opt("model_name", || None)?,
        })
    }
}
