//! Procedural 3D models of three-cushion (carom) tables for pooltool_RUST.
//!
//! pooltool has no 3D table for its billiard tables (`BILLIARD_WIP` and `SUMTOTHREE_WIP` use
//! the `null` model, a bare playing surface). This crate builds four styled carom tables and
//! writes each as a glTF binary file, `assets/models/table/carom_<style>/carom_<style>.glb`,
//! next to pooltool's own table models. It is a port of the procedural table builder of the
//! sibling project pooltool_unreal (`PtCaromTableBuilder.cpp`, `PtTableMesh.cpp`,
//! `PtCaromStyle.cpp`).
//!
//! * [`geometry`]: the table numbers from pooltool (playing surface, cushion profile, rail top,
//!   diamonds, heights).
//! * [`style`]: the four presets (`tournament` is the default) and the three cloths.
//! * [`mesh`]: the parametric shapes; [`builder`]: the table; [`textures`]: the baked wood and
//!   cloth textures; [`glb`]: the glTF writer.
//!
//! The generator is the binary `build-carom-tables`:
//! `cargo run -p carom_tables --bin build-carom-tables --release`.

pub mod builder;
pub mod geometry;
pub mod glb;
pub mod mesh;
pub mod read;
pub mod style;
pub mod textures;

use builder::{CaromBuild, build};
use geometry::TableGeometry;
use style::Style;
use textures::Sources;

/// Build a style on pooltool's carom table.
pub fn build_style(style: &Style) -> CaromBuild {
    build(&TableGeometry::billiard_wip(), style)
}

/// The `.glb` bytes of a style on pooltool's carom table.
pub fn generate_glb(style: &Style, sources: &Sources) -> Vec<u8> {
    glb::write_glb(&build_style(style), style, sources)
}

/// Where a style's model lives below `assets/models/`: `table/carom_<id>/carom_<id>.glb`, the
/// layout `TableModelDescr::get_path` of pooltool looks for (`table/{name}/{name}.glb`).
pub fn model_relative_path(style: &Style) -> String {
    let name = style.model_name();
    format!("table/{name}/{name}.glb")
}
