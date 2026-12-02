//! Port of pooltool/main.py
//!
//! `run-pooltool`: starts the interactive game. The command line is the one of
//! the Python `click` command: the flag `--monitor` ("Spit out per-frame info
//! about game") and `--help`.
//!
//! The rendering spike of wave 0 stays reachable until the scene of G11 replaces
//! it: `run-pooltool --spike [spike options]` (`--screenshot <path>`,
//! `--window-screenshot <path>`, `--camera <name>`, `--size <w>x<h>`, `--pbr`,
//! `--no-shader`, `--cue`).
//!
//! PREWORK(G16): needs G07, G11, G12 to G15: the game opens its window and
//! listens for events, but the menu and the modes are placeholders until those
//! packages are merged; the G16 agent removes the notice printed at the start and
//! the `--spike` option.

use pooltool_gui::animate::{ShowBaseConfig, run_game};
use pooltool_gui::scene::{SpikeArgs, run_spike};

/// The name `click` shows in its messages (the console script).
const PROG: &str = "run-pooltool";

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Cli {
    /// `run-pooltool [--monitor]`.
    Run { monitor: bool },
    /// `run-pooltool --help`.
    Help,
    /// `run-pooltool --spike ...`: the arguments after `--spike`.
    Spike(Vec<String>),
}

/// The text of `run-pooltool --help`, as `click` prints it.
fn help_text() -> String {
    format!(
        "Usage: {PROG} [OPTIONS]\n\nOptions:\n  --monitor  Spit out per-frame info about game\n  \
         --help     Show this message and exit.\n"
    )
}

/// `click`'s message for a bad command line (exit code 2).
fn usage_error(message: &str) -> String {
    format!("Usage: {PROG} [OPTIONS]\nTry '{PROG} --help' for help.\n\nError: {message}\n")
}

/// Parses the arguments after the program name. `--help` wins over everything
/// that follows it, like `click`'s eager option; an unknown option or an argument
/// is an error.
fn parse_cli(args: &[String]) -> Result<Cli, String> {
    if args.first().map(String::as_str) == Some("--spike") {
        return Ok(Cli::Spike(args[1..].to_vec()));
    }
    let mut monitor = false;
    for arg in args {
        match arg.as_str() {
            "--help" => return Ok(Cli::Help),
            "--monitor" => monitor = true,
            other if other.starts_with('-') => {
                return Err(usage_error(&format!("No such option: {other}")));
            }
            other => {
                return Err(usage_error(&format!(
                    "Got unexpected extra argument ({other})"
                )));
            }
        }
    }
    Ok(Cli::Run { monitor })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_cli(&args) {
        Ok(Cli::Help) => print!("{}", help_text()),
        Ok(Cli::Run { monitor }) => {
            eprintln!(
                "run-pooltool: the menu and the game modes are not ported yet (package G16 is \
                 waiting for G07, G11 and G12 to G15); use --spike for the rendering spike."
            );
            // `config = attrs.evolve(ShowBaseConfig.default(), monitor=monitor)`
            run_game(ShowBaseConfig::default().with_monitor(monitor));
        }
        Ok(Cli::Spike(spike_args)) => {
            let spike = match SpikeArgs::from_args(spike_args) {
                Ok(args) => args,
                Err(message) => {
                    eprintln!("{PROG}: {message}");
                    std::process::exit(2);
                }
            };
            if let Err(message) = run_spike(spike) {
                eprintln!("{PROG}: {message}");
                std::process::exit(2);
            }
        }
        Err(message) => {
            eprint!("{message}");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn no_arguments_run_without_monitor() {
        assert_eq!(parse_cli(&[]), Ok(Cli::Run { monitor: false }));
    }

    #[test]
    fn monitor_flag() {
        assert_eq!(
            parse_cli(&args(&["--monitor"])),
            Ok(Cli::Run { monitor: true })
        );
    }

    #[test]
    fn help_wins() {
        assert_eq!(parse_cli(&args(&["--monitor", "--help"])), Ok(Cli::Help));
        assert!(help_text().contains("--monitor  Spit out per-frame info about game"));
        assert!(help_text().starts_with("Usage: run-pooltool [OPTIONS]"));
    }

    #[test]
    fn unknown_options_are_usage_errors() {
        let error = parse_cli(&args(&["--bogus"])).unwrap_err();
        assert!(error.contains("Error: No such option: --bogus"));
        assert!(error.contains("Try 'run-pooltool --help' for help."));
        let error = parse_cli(&args(&["extra"])).unwrap_err();
        assert!(error.contains("Got unexpected extra argument (extra)"));
    }

    #[test]
    fn spike_takes_the_rest() {
        assert_eq!(
            parse_cli(&args(&["--spike", "--cue", "--camera", "offcenter"])),
            Ok(Cli::Spike(args(&["--cue", "--camera", "offcenter"])))
        );
    }
}
