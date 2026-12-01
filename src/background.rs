//! Background commands (`/bg`): shell commands the engine runs with its
//! `command/exec` request while the conversation goes on. The output arrives in
//! pieces, base64-encoded; the end of it is kept here.

use serde_json::{Value, json};

use crate::theme::strip_ansi;

/// How many lines `/bg show` prints.
pub const SHOW_LINES: usize = 200;

/// How many lines of an ended command's output go along with the next message.
pub const REPORT_LINES: usize = 50;

/// The most output kept of one command; older output is dropped.
const KEEP_BYTES: usize = 256 * 1024;

/// The engine's name for the background command with this number.
pub fn process_id(number: u64) -> String {
    format!("bg-{number}")
}

/// The number of the background command the engine names; none for another name.
pub fn number_of(process_id: &str) -> Option<u64> {
    process_id.strip_prefix("bg-")?.parse().ok()
}

/// The program, and its arguments, that run `command` in the system's shell.
pub fn shell_argv(command: &str, windows: bool) -> Vec<String> {
    let (shell, flag) = if windows { ("cmd", "/C") } else { ("sh", "-c") };
    vec![shell.to_string(), flag.to_string(), command.to_string()]
}

/// The details of the `command/exec` request: the output comes as it is written,
/// with no time limit and no cap, in `cwd` under `sandbox`.
pub fn exec_params(command: &str, process_id: &str, cwd: &str, sandbox: Value) -> Value {
    json!({
        "command": shell_argv(command, cfg!(windows)),
        "processId": process_id,
        "streamStdoutStderr": true,
        "disableTimeout": true,
        "disableOutputCap": true,
        "cwd": cwd,
        "sandboxPolicy": sandbox,
    })
}

/// The value of one base64 character; none for one that is not.
fn sextet(byte: u8) -> Option<u32> {
    let value = match byte {
        b'A'..=b'Z' => byte - b'A',
        b'a'..=b'z' => byte - b'a' + 26,
        b'0'..=b'9' => byte - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    };
    Some(u32::from(value))
}

/// The bytes base64 `text` stands for; characters that are not base64 are skipped.
pub fn decode_base64(text: &str) -> Vec<u8> {
    let values: Vec<u32> = text.bytes().filter_map(sextet).collect();
    let mut bytes = Vec::with_capacity(values.len() * 3 / 4);
    for group in values.chunks(4) {
        let joined = group.iter().enumerate().fold(0, |sum, (index, value)| sum | value << (18 - 6 * index));
        let count = group.len().saturating_sub(1);
        bytes.extend(joined.to_be_bytes()[1..=count.min(3)].iter());
    }
    bytes
}

/// How a background command is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobState {
    /// It runs.
    Running,
    /// It ended with this exit code.
    Ended(i64),
    /// The engine could not run it, for this reason.
    Failed(String),
}

/// One background command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    /// Its number in `/bg`.
    pub number: u64,
    /// The command as typed.
    pub command: String,
    /// How it is doing.
    pub state: JobState,
    /// It was asked to stop.
    pub stopping: bool,
    /// Its output went along with a message.
    pub reported: bool,
    output: Vec<u8>,
}

impl Job {
    /// A command that has just started.
    pub fn new(number: u64, command: &str) -> Job {
        Job { number, command: command.to_string(), state: JobState::Running, stopping: false, reported: false, output: Vec::new() }
    }

    /// More output; only the end of a long output is kept.
    pub fn add_output(&mut self, bytes: &[u8]) {
        self.output.extend_from_slice(bytes);
        if self.output.len() > KEEP_BYTES {
            let cut = self.output.len() - KEEP_BYTES;
            let start = self.output[cut..].iter().position(|byte| *byte == b'\n').map_or(cut, |at| cut + at + 1);
            self.output.drain(..start);
        }
    }

    /// How many bytes of output are kept.
    pub fn kept(&self) -> usize {
        self.output.len()
    }

    /// The last `count` lines of output, without colors; of a line written over
    /// with carriage returns, what was written last. Empty lines at the end are left out.
    pub fn last_lines(&self, count: usize) -> Vec<String> {
        let text = strip_ansi(&String::from_utf8_lossy(&self.output));
        let shown = |line: &str| -> String {
            let last = line.trim_end_matches('\r').rsplit('\r').next().unwrap_or_default();
            last.chars().filter(|character| !character.is_control() || *character == '\t').collect()
        };
        let mut lines: Vec<String> = text.split('\n').map(shown).collect();
        while lines.last().is_some_and(|line| line.trim().is_empty()) {
            lines.pop();
        }
        lines.split_off(lines.len().saturating_sub(count))
    }

    /// True while it runs.
    pub fn running(&self) -> bool {
        self.state == JobState::Running
    }

    /// Its state in a few words: "running", "exit 2", "stopped" or why it failed.
    pub fn state_words(&self) -> String {
        match &self.state {
            JobState::Running => "running".to_string(),
            JobState::Ended(_) if self.stopping => "stopped".to_string(),
            JobState::Ended(code) => format!("exit {code}"),
            JobState::Failed(reason) => format!("failed: {reason}"),
        }
    }

    /// Its row in the `/bg` list: number, command, state and last line of output.
    pub fn row(&self) -> String {
        let last = self.last_lines(1).pop().map(|line| format!(" · {line}")).unwrap_or_default();
        format!("{}. {} · {}{last}", self.number, self.command, self.state_words())
    }

    /// What the model is told about it once it ended: the command, how it ended and the last lines.
    pub fn report(&self) -> String {
        let ended = match &self.state {
            JobState::Ended(code) if self.stopping => format!("Stopped by the user (exit code {code})"),
            JobState::Ended(code) => format!("Exit code: {code}"),
            JobState::Failed(reason) => format!("It could not run: {reason}"),
            JobState::Running => "Still running".to_string(),
        };
        let lines = self.last_lines(REPORT_LINES);
        let output = if lines.is_empty() { "No output.".to_string() } else { format!("Last {REPORT_LINES} lines of output:\n{}", lines.join("\n")) };
        format!("Background command {}: {}\n{ended}\n{output}", self.number, self.command)
    }
}
