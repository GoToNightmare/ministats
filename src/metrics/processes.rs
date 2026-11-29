//! The list of running processes, and running the system tools that can see all of them.
//!
//! macOS only lets an app query its own user's processes directly. `ps`, `top` and `nettop`
//! may read every process, including the system's own, so the lists use them.

use std::process::{Command, Stdio};

pub(super) struct Process {
    pub pid: i32,
    /// Percent of one core, as `ps` reports it.
    pub cpu_percent: f64,
    pub name: String,
}

/// Every running process, busiest first.
pub(super) struct ProcessTable {
    processes: Vec<Process>,
}

impl ProcessTable {
    pub fn read() -> Self {
        let output = run_tool("/bin/ps", &["-Aceo", "pid=,pcpu=,comm=", "-r"]);
        ProcessTable {
            processes: output.lines().filter_map(parse_process_line).collect(),
        }
    }

    /// Sorted by CPU use, busiest first.
    pub fn by_cpu(&self) -> &[Process] {
        &self.processes
    }

    /// The process's name, or `pid 123` if it is no longer running.
    pub fn name_of(&self, pid: i32) -> String {
        self.processes
            .iter()
            .find(|process| process.pid == pid)
            .map_or_else(|| format!("pid {pid}"), |process| process.name.clone())
    }
}

/// One line of `ps -o pid=,pcpu=,comm=`: the pid, the CPU percent, then the name, which may
/// contain spaces.
fn parse_process_line(line: &str) -> Option<Process> {
    let (pid, rest) = line.trim_start().split_once(char::is_whitespace)?;
    let (cpu_percent, name) = rest.trim_start().split_once(char::is_whitespace)?;
    Some(Process {
        pid: pid.parse().ok()?,
        cpu_percent: cpu_percent.parse().ok()?,
        name: name.trim().to_owned(),
    })
}

/// Runs a system tool and returns what it printed; empty if it could not be run. Waits for the
/// tool to exit, so no child process is left behind.
pub(super) fn run_tool(path: &str, arguments: &[&str]) -> String {
    let output = Command::new(path)
        .args(arguments)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match output {
        Ok(output) => String::from_utf8_lossy(&output.stdout).into_owned(),
        Err(_) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_process_line_with_spaces_in_the_name() {
        let process = parse_process_line("35358   3.7 Example Helper (Renderer)").unwrap();
        assert_eq!(process.pid, 35358);
        assert_eq!(process.cpu_percent, 3.7);
        assert_eq!(process.name, "Example Helper (Renderer)");
    }

    #[test]
    fn parses_a_right_aligned_pid() {
        let process = parse_process_line("  418  15.6 WindowServer").unwrap();
        assert_eq!((process.pid, process.name.as_str()), (418, "WindowServer"));
    }

    #[test]
    fn rejects_lines_that_are_not_processes() {
        assert!(parse_process_line("").is_none());
        assert!(parse_process_line("PID %CPU COMM").is_none());
        assert!(parse_process_line("  418").is_none());
    }

    #[test]
    fn name_of_falls_back_to_the_pid() {
        let table = ProcessTable {
            processes: vec![Process {
                pid: 7,
                cpu_percent: 0.0,
                name: "launchd".to_owned(),
            }],
        };
        assert_eq!(table.name_of(7), "launchd");
        assert_eq!(table.name_of(8), "pid 8");
    }
}
