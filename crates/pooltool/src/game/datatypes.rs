//! Port of pooltool/game/datatypes.py
//!
//! Written by the contract (CONTRACT.md section 3.1).

crate::str_enum! {
    /// An Enum for different game types. The values are what
    /// `general.yaml` and the menus show.
    pub enum GameType {
        EIGHTBALL = "Eight Ball",
        NINEBALL = "Nine Ball",
        THREECUSHION = "Three Cushion",
        SNOOKER = "Snooker",
        SUMTOTHREE = "Sum to Three",
    }
}
