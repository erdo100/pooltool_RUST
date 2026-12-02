//! Port of pooltool/ruleset/snooker/balls.py
//!
//! Work package C26 (see `port/packages.md`).
//!
//! The module-level dicts of the Python file (`_group_to_balls_dict`,
//! `ball_infos_dict`) are built once and kept behind a `OnceLock`.
//!
//! Quirk Q-SN1 (`BallGroup.get`): the first test of `BallGroup.get`,
//! `if balls in _group_to_balls_dict`, asks whether a tuple of ball ids is a key
//! of a dict whose keys are the two `BallGroup` members. It never is, so the
//! branch (and with it `_balls_to_group_dict`) is dead code. Only the two `all(...)`
//! tests decide, which makes the empty tuple a `COLORS` group. The port has no
//! counterpart of the dead branch.

use std::sync::OnceLock;

use crate::compat::IndexMap;
use crate::error::{Error, Result};
use crate::layouts::{RelativeTo, snooker_color_locs};
use crate::str_enum;

str_enum! {
    /// The two groups of balls a snooker player can be on (`auto()` values).
    pub enum BallGroup {
        REDS = "reds",
        COLORS = "colors",
    }
}

/// The ids of the fifteen reds, `red_01` to `red_15`.
const REDS: [&str; 15] = [
    "red_01", "red_02", "red_03", "red_04", "red_05", "red_06", "red_07", "red_08", "red_09",
    "red_10", "red_11", "red_12", "red_13", "red_14", "red_15",
];

/// The ids of the six colours, in order of value.
const COLORS: [&str; 6] = ["yellow", "green", "brown", "blue", "pink", "black"];

impl BallGroup {
    /// `BallGroup.balls`: the ball ids associated to a `BallGroup`.
    pub fn balls(self) -> &'static [&'static str] {
        match self {
            BallGroup::REDS => &REDS,
            BallGroup::COLORS => &COLORS,
        }
    }

    /// `BallGroup.balls` as owned ids (a `ShotConstraints.hittable` tuple).
    pub fn balls_vec(self) -> Vec<String> {
        self.balls().iter().map(|id| (*id).to_owned()).collect()
    }

    /// `BallGroup.get(balls)`: the group a tuple of ball ids belongs to.
    ///
    /// All colours (also the empty tuple, quirk Q-SN1) is `COLORS`; all reds is
    /// `REDS`; `ValueError` otherwise.
    pub fn get<S: AsRef<str>>(balls: &[S]) -> Result<BallGroup> {
        let colors = BallGroup::COLORS.balls();
        if balls.iter().all(|ball| colors.contains(&ball.as_ref())) {
            return Ok(BallGroup::COLORS);
        }

        let reds = BallGroup::REDS.balls();
        if balls.iter().all(|ball| reds.contains(&ball.as_ref())) {
            return Ok(BallGroup::REDS);
        }

        let shown: Vec<String> = balls.iter().map(|b| format!("'{}'", b.as_ref())).collect();
        let tuple = match shown.len() {
            1 => format!("({},)", shown[0]),
            _ => format!("({})", shown.join(", ")),
        };
        Err(Error::Value(format!("Cannot match {tuple} to a BallGroup")))
    }
}

/// What the rules need to know about a kind of ball (`BallInfo`).
///
/// Attributes:
/// - `id`: the key of the kind (`"red"` for all reds).
/// - `color`: whether it is one of the six colours.
/// - `order`: the order the colours are potted in at the end of the frame
///   (`-1` for the others).
/// - `points`: its value.
/// - `respot`: its spot as fractions of the table width and length; `None` for
///   the reds (`init=False` in Python).
#[derive(Debug, Clone, PartialEq)]
pub struct BallInfo {
    /// See the struct docs.
    pub id: String,
    /// See the struct docs.
    pub color: bool,
    /// See the struct docs.
    pub order: i64,
    /// See the struct docs.
    pub points: i64,
    /// See the struct docs.
    pub respot: Option<(f64, f64)>,
}

impl BallInfo {
    /// `BallInfo(id, color, order, points)` with `__attrs_post_init__`: every
    /// kind but `"red"` takes its spot from `snooker_color_locs`.
    pub fn new(id: &str, color: bool, order: i64, points: i64) -> BallInfo {
        let mut info = BallInfo {
            id: id.to_owned(),
            color,
            order,
            points,
            respot: None,
        };

        if id == "red" {
            return info;
        }

        let loc = snooker_color_locs()
            .get(id)
            .unwrap_or_else(|| panic!("'{id}' has no entry in snooker_color_locs"))
            .relative_to
            .clone();
        let RelativeTo::Anchor(anchor) = loc else {
            panic!("the spot of '{id}' is not a tuple");
        };
        info.respot = Some(anchor);
        info
    }
}

/// `ball_infos_dict`: the eight kinds of ball in upstream's order.
pub fn ball_infos_dict() -> &'static IndexMap<String, BallInfo> {
    static DICT: OnceLock<IndexMap<String, BallInfo>> = OnceLock::new();
    DICT.get_or_init(|| {
        [
            ("white", false, -1, 4),
            ("red", false, -1, 1),
            ("yellow", true, 0, 2),
            ("green", true, 1, 3),
            ("brown", true, 2, 4),
            ("blue", true, 3, 5),
            ("pink", true, 4, 6),
            ("black", true, 5, 7),
        ]
        .into_iter()
        .map(|(id, color, order, points)| (id.to_owned(), BallInfo::new(id, color, order, points)))
        .collect()
    })
}

/// `_match_ball_id_to_key(ball_id)`: `"red"` for every id that starts with
/// `red_`.
fn _match_ball_id_to_key(ball_id: &str) -> &str {
    if ball_id.starts_with("red_") {
        "red"
    } else {
        ball_id
    }
}

/// `ball_info(ball_id)`: `KeyError` for an unknown id.
pub fn ball_info(ball_id: &str) -> Result<&'static BallInfo> {
    let key = _match_ball_id_to_key(ball_id);
    ball_infos_dict()
        .get(key)
        .ok_or_else(|| Error::Key(format!("'{key}'")))
}

/// `ball_infos(ball_ids)`: the info of every given id (a dict keyed by the id as
/// passed, later duplicates overwrite); without ids a copy of
/// [`ball_infos_dict`].
pub fn ball_infos<S: AsRef<str>>(ball_ids: Option<&[S]>) -> Result<IndexMap<String, BallInfo>> {
    match ball_ids {
        None => Ok(ball_infos_dict().clone()),
        Some(ids) => {
            let mut infos = IndexMap::new();
            for ball_id in ids {
                let ball_id = ball_id.as_ref();
                infos.insert(ball_id.to_owned(), ball_info(ball_id)?.clone());
            }
            Ok(infos)
        }
    }
}
