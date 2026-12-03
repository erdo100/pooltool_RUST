//! Port of pooltool/main.py
//!
//! `run-pooltool`: starts the interactive game. The command line is the one of
//! the Python `click` command: the flag `--monitor` ("Spit out per-frame info
//! about game") and `--help`.
//!

use pooltool_gui::animate::{ShowBaseConfig, run_game};

/// The name `click` shows in its messages (the console script).
const PROG: &str = "run-pooltool";

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Cli {
    /// `run-pooltool [--monitor]`.
    Run { monitor: bool },
    /// `run-pooltool --help`.
    Help,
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
            // `config = attrs.evolve(ShowBaseConfig.default(), monitor=monitor)`
            // `play = Game(config); play.start()`
            run_game(ShowBaseConfig::default().with_monitor(monitor));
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
}
