//! The status line: a shell command of the user's, set as `"statusLine"` in
//! triton.json. It gets the session's facts as JSON on its input, and the first
//! line it prints is shown in the row under the input, colors kept. It runs on
//! its own thread, so a slow command never holds up drawing.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::config::read_settings;

/// What `/statusline` says about how it works.
pub const ABOUT: &str = "The command runs in the working folder after each turn, and at most once every few seconds. \
It reads a JSON object on its input (model, mode, cwd, context_percent, turn_tokens, git_branch, thread_id, version) \
and the first line it prints is shown under the input, colors kept. When it fails or takes longer than 2 seconds, nothing is shown.";

/// How long the command may take.
pub const TIMEOUT: Duration = Duration::from_secs(2);

/// The least time between two runs.
const GAP_MS: u64 = 3_000;

/// Without a change, it runs again after this long.
const REFRESH_MS: u64 = 30_000;

/// The most bytes read from a status line command's output.
const MAX_BYTES: u64 = 8_192;

/// The facts the command is given.
#[derive(Clone, Copy, Debug)]
pub struct StatusFacts<'a> {
    /// The gateway model.
    pub model: &'a str,
    /// The mode's word.
    pub mode: &'a str,
    /// The working folder.
    pub cwd: &'a str,
    /// How full the conversation is, in percent, once known.
    pub context: Option<u64>,
    /// The tokens of the turn in progress, or of the last one.
    pub tokens: u64,
    /// The git branch, "" when there is none.
    pub branch: &'a str,
    /// The conversation's id, once it is open.
    pub thread: Option<&'a str>,
    /// Triton Code's version.
    pub version: &'a str,
}

/// The facts as one line of JSON; what is not known is null.
pub fn status_input(facts: &StatusFacts) -> String {
    let branch = Some(facts.branch).filter(|branch| !branch.is_empty());
    json!({
        "model": facts.model,
        "mode": facts.mode,
        "cwd": facts.cwd,
        "context_percent": facts.context,
        "turn_tokens": facts.tokens,
        "git_branch": branch,
        "thread_id": facts.thread,
        "version": facts.version,
    })
    .to_string()
}

/// The command set in triton.json in Triton's `home`, when there is one.
pub fn status_command(home: &Path) -> Option<String> {
    let settings = read_settings(home);
    settings.get("statusLine").and_then(|value| value.as_str()).filter(|command| !command.trim().is_empty()).map(str::to_string)
}

/// Length in bytes of a CSI SGR code (`\x1b[0-9;]*m`) at the start of `text`, or 0.
fn sgr_len(text: &str) -> usize {
    let Some(after) = text.strip_prefix("\u{1b}[") else { return 0 };
    let numbers = after.bytes().take_while(|byte| byte.is_ascii_digit() || *byte == b';').count();
    if after[numbers..].starts_with('m') { numbers + 3 } else { 0 }
}

/// Bytes to skip after `\x1b` for a non-SGR escape sequence (CSI, OSC, or 2-byte ESC).
fn skip_escape(after: &str) -> usize {
    if let Some(csi) = after.strip_prefix('[') {
        let params = csi.bytes().take_while(|byte| (0x20..=0x3f).contains(byte)).count();
        let end = usize::from(csi.as_bytes().get(params).is_some_and(|byte| (0x40..=0x7e).contains(byte)));
        return 1 + params + end;
    }
    if let Some(osc) = after.strip_prefix(']') {
        let bel = osc.find('\x07').map(|at| at + 1);
        let st = osc.find("\u{1b}\\").map(|at| at + 2);
        let end = match (bel, st) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => osc.len(),
        };
        return 1 + end;
    }
    after.chars().next().map_or(0, char::len_utf8)
}

/// Keep printable characters and CSI SGR color codes; strip other escapes and control chars.
fn sanitize_sgr(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(character) = rest.chars().next() {
        if character == '\u{1b}' {
            let sgr = sgr_len(rest);
            if sgr > 0 {
                out.push_str(&rest[..sgr]);
                rest = &rest[sgr..];
            } else {
                rest = &rest[1 + skip_escape(&rest[1..])..];
            }
            continue;
        }
        if character == '\t' {
            out.push(' ');
        } else if !character.is_control() {
            out.push(character);
        }
        rest = &rest[character.len_utf8()..];
    }
    out
}

/// The first line of what the command printed; none when it is empty.
pub fn first_line(text: &str) -> Option<String> {
    let raw = text.lines().next()?;
    let clean = sanitize_sgr(raw.trim_end_matches('\r'));
    (!crate::theme::strip_ansi(&clean).trim().is_empty()).then_some(clean)
}

/// Run `command` in `cwd` with `input` on its input: the first line it printed,
/// or none when it failed, printed nothing or took longer than `timeout`.
pub fn run_status_line(command: &str, cwd: &str, input: &str, timeout: Duration) -> Option<String> {
    let (shell, flag) = if cfg!(windows) { ("cmd", "/C") } else { ("sh", "-c") };
    let mut child =
        Command::new(shell).arg(flag).arg(command).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        // A command that does not read its input may end first; that is no failure.
        let _ = stdin.write_all(input.as_bytes());
    }
    let stdout = child.stdout.take()?;
    let (sender, printed) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut buf = Vec::new();
        let _ = reader.by_ref().take(MAX_BYTES).read_until(b'\n', &mut buf);
        let _ = sender.send(String::from_utf8_lossy(&buf).into_owned());
        let _ = std::io::copy(&mut reader, &mut std::io::sink());
    });
    let deadline = Instant::now() + timeout;
    let status = wait_until(&mut child, deadline)?;
    // A program the command left running may hold the output open: it is not waited for.
    let text = printed.recv_timeout(deadline.saturating_duration_since(Instant::now()).max(Duration::from_millis(100))).ok()?;
    if status.success() { first_line(&text) } else { None }
}

/// Wait for the child until `deadline`; past it the child is ended and none is returned.
fn wait_until(child: &mut Child, deadline: Instant) -> Option<ExitStatus> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// When the status line runs, and what it showed last.
#[derive(Clone, Debug, Default)]
pub struct StatusLine {
    /// The line shown; empty when there is none.
    pub text: String,
    running: bool,
    last_at: Option<u64>,
    last_input: String,
    was_busy: bool,
    wanted: bool,
}

impl StatusLine {
    /// Whether to run the command now (at `now`, in milliseconds) with `input`, while a turn is `busy` or not.
    /// It runs the first time, when the facts changed, after a turn, and every half minute;
    /// never while it runs, and never twice within a few seconds. A true answer counts as a run.
    pub fn due(&mut self, now: u64, input: &str, busy: bool) -> bool {
        self.wanted |= self.was_busy && !busy;
        self.was_busy = busy;
        if self.running {
            return false;
        }
        let due = match self.last_at {
            None => true,
            Some(at) => {
                let since = now.saturating_sub(at);
                since >= GAP_MS && (self.wanted || input != self.last_input || since >= REFRESH_MS)
            }
        };
        if due {
            (self.running, self.last_at, self.wanted) = (true, Some(now), false);
            self.last_input = input.to_string();
        }
        due
    }

    /// The run ended: what it printed, or none when it failed.
    pub fn finished(&mut self, text: Option<String>) {
        self.running = false;
        self.text = text.unwrap_or_default();
    }
}
