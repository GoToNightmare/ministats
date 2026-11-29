//! MiniStats: CPU, GPU, memory, disk and network as text in the macOS menu bar.
//!
//! Each section is its own menu bar item. Clicking one opens a list of the processes using the
//! most of it, which is only collected while that list is open. Nothing runs while the Mac is
//! locked or asleep.
//!
//! The code is in three layers:
//! - [`metrics`] measures: one module per section, with no knowledge of how anything is shown.
//! - [`view`] shows: the text of each section, the menu bar, and the terminal.
//! - [`ffi`] holds the bindings to macOS that the other two build on.

mod ffi;
mod metrics;
mod view;

use std::process::ExitCode;
use std::time::Duration;

use metrics::Kind;

const USAGE: &str = "\
usage: ministats [--print]
       ministats --once
       ministats --list cpu|gpu|memory|disk|network

  (no option)   show the menu bar items
  --print       the same, and print every refresh and popup event
  --once        print one reading and exit
  --list KIND   print the top processes for one section and exit

MINISTATS_INTERVAL sets the seconds between refreshes (default 5).";

const DEFAULT_INTERVAL: Duration = Duration::from_secs(5);
const MIN_INTERVAL_SECONDS: f64 = 0.01;
const MAX_INTERVAL_SECONDS: f64 = 3600.0;

#[derive(Debug, PartialEq, Eq)]
enum Command {
    MenuBar { log: bool },
    Once,
    List(Kind),
}

impl Command {
    fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut arguments = arguments.into_iter();
        let mut command = Command::MenuBar { log: false };
        while let Some(argument) = arguments.next() {
            command = match argument.as_str() {
                "--print" => Command::MenuBar { log: true },
                "--once" => Command::Once,
                "--list" => {
                    let kind = arguments.next().ok_or("--list needs a section")?;
                    Command::List(
                        kind.parse()
                            .map_err(|_| format!("unknown section: {kind}"))?,
                    )
                }
                unknown => return Err(format!("unknown option: {unknown}")),
            };
        }
        Ok(command)
    }
}

/// The refresh interval from `MINISTATS_INTERVAL`, or the default if it is unset or not a
/// sensible number of seconds.
fn refresh_interval(setting: Option<&str>) -> Duration {
    setting
        .and_then(|seconds| seconds.trim().parse::<f64>().ok())
        .filter(|seconds| (MIN_INTERVAL_SECONDS..=MAX_INTERVAL_SECONDS).contains(seconds))
        .map_or(DEFAULT_INTERVAL, Duration::from_secs_f64)
}

fn main() -> ExitCode {
    let command = match Command::parse(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(problem) => {
            eprintln!("ministats: {problem}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match command {
        Command::MenuBar { log } => {
            let setting = std::env::var("MINISTATS_INTERVAL").ok();
            view::menu_bar::run(view::menu_bar::Options {
                interval: refresh_interval(setting.as_deref()),
                log,
            });
        }
        Command::Once => view::cli::print_reading(),
        Command::List(kind) => view::cli::print_details(kind),
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Command, String> {
        Command::parse(arguments.iter().map(|&argument| argument.to_owned()))
    }

    #[test]
    fn no_arguments_runs_the_menu_bar() {
        assert_eq!(parse(&[]), Ok(Command::MenuBar { log: false }));
        assert_eq!(parse(&["--print"]), Ok(Command::MenuBar { log: true }));
    }

    #[test]
    fn parses_the_terminal_commands() {
        assert_eq!(parse(&["--once"]), Ok(Command::Once));
        assert_eq!(parse(&["--list", "gpu"]), Ok(Command::List(Kind::Gpu)));
    }

    #[test]
    fn rejects_what_it_does_not_know() {
        assert!(parse(&["--list"]).is_err());
        assert!(parse(&["--list", "fans"]).is_err());
        assert!(parse(&["--verbose"]).is_err());
    }

    #[test]
    fn interval_falls_back_to_the_default() {
        assert_eq!(refresh_interval(None), DEFAULT_INTERVAL);
        assert_eq!(refresh_interval(Some("soon")), DEFAULT_INTERVAL);
        assert_eq!(refresh_interval(Some("0")), DEFAULT_INTERVAL);
        assert_eq!(refresh_interval(Some("-3")), DEFAULT_INTERVAL);
        assert_eq!(refresh_interval(Some("NaN")), DEFAULT_INTERVAL);
        assert_eq!(refresh_interval(Some("1e12")), DEFAULT_INTERVAL);
    }

    #[test]
    fn interval_accepts_seconds_and_fractions() {
        assert_eq!(refresh_interval(Some("2")), Duration::from_secs(2));
        assert_eq!(refresh_interval(Some(" 0.5 ")), Duration::from_millis(500));
    }
}
