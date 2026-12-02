//! `run-pooltool`: starts the interactive game, like `run-pooltool` of the
//! Python package (`pooltool/main.py`).
//!
//! For now it starts the rendering spike scene (`pooltool_gui::scene`); the
//! game itself is not ported yet. The spike's options are accepted:
//! `--screenshot <path>`, `--window-screenshot <path>`, `--camera <name>`,
//! `--size <w>x<h>`.

use pooltool_gui::scene::{SpikeArgs, run_spike};

fn main() {
    let args = match SpikeArgs::from_args(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("run-pooltool: {message}");
            std::process::exit(2);
        }
    };
    if let Err(message) = run_spike(args) {
        eprintln!("run-pooltool: {message}");
        std::process::exit(2);
    }
}
