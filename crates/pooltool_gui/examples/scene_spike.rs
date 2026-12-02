//! The rendering spike: pooltool's default game view in Bevy.
//!
//! ```text
//! cargo run -p pooltool_gui --example scene_spike --release
//! cargo run -p pooltool_gui --example scene_spike --release -- \
//!     --screenshot out.png --camera offcenter --size 1400x875
//! ```

use pooltool_gui::scene::{SpikeArgs, run_spike};

fn main() {
    let args = match SpikeArgs::from_args(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("scene_spike: {message}");
            std::process::exit(2);
        }
    };
    if let Err(message) = run_spike(args) {
        eprintln!("scene_spike: {message}");
        std::process::exit(2);
    }
}
