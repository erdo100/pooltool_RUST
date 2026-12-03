//! Tests of work package X04 (CI extension): the program `run-pooltool` starts and ends without a
//! window, a display or a GPU, on every OS the CI uses. Only the command line is exercised here
//! (the game itself is tested headless in `crates/pooltool_gui/tests/g16.rs`).

use std::process::Command;

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_run-pooltool"))
        .args(args)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .output()
        .expect("run-pooltool starts")
}

#[test]
fn gui_headless_startup_smoke_help_exits_zero_without_display() {
    let out = run(&["--help"]);
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("--monitor  Spit out per-frame info about game"),
        "{stdout}"
    );
}

#[test]
fn gui_headless_startup_smoke_unknown_option_exits_two() {
    let out = run(&["--bogus"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("No such option: --bogus"));
}
