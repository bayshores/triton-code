//! What Triton Code's own commands say about the session: /status, /usage,
//! /config, /memory, /permissions, and the text for /export and /copy.

use std::path::{Path, PathBuf};

use crate::args::{MODES, Mode};
use crate::clock::civil_time;
use crate::config::Settings;
use crate::outcome::format_tokens;
use crate::protocol::TESTED_ENGINE;
use crate::rows::{Ctx, layout_rows};
use crate::theme::PLAIN;
use crate::transcript::{Entry, Item};

/// Rows of "label: value" with the values in one column.
fn table(rows: &[(&str, String)]) -> String {
    let wide = rows.iter().map(|(label, _)| label.len()).max().unwrap_or(0) + 2;
    rows.iter().map(|(label, value)| format!("{:<wide$}{value}", format!("{label}:"))).collect::<Vec<_>>().join("\n")
}

/// What /status shows.
#[derive(Clone, Debug, Default)]
pub struct Status<'a> {
    /// The gateway model.
    pub model: &'a str,
    /// The chosen effort level, in words.
    pub effort: &'a str,
    /// The mode's word.
    pub mode: &'a str,
    /// The gateway's address.
    pub base_url: &'a str,
    /// The working folder.
    pub cwd: &'a str,
    /// Triton Code's home folder.
    pub home: &'a str,
    /// The engine's id for the conversation, once it has one.
    pub thread: Option<&'a str>,
    /// The engine's version, once it has said it.
    pub engine: Option<&'a str>,
    /// The conversation's name, once it has one (/rename).
    pub name: Option<&'a str>,
    /// More folders the agent may work in (/add-dir).
    pub folders: &'a [String],
    /// The running version, what the last look for a newer one found, and how updates come; empty for none.
    pub update: &'a str,
}

/// The command that installs Triton Code with the engine it is tested with. The README gives the same one.
pub const INSTALL: &str = "npm install -g https://github.com/bayshores/triton-code/releases/latest/download/triton-code.tgz";

/// The engine's version, and the tested one when it is another.
fn engine_text(engine: Option<&str>) -> String {
    match engine {
        None => "not known yet".to_string(),
        Some(version) if version == TESTED_ENGINE => format!("Codex {version}"),
        Some(version) => format!("Codex {version} (tested with {TESTED_ENGINE})"),
    }
}

/// What is said at the start when the engine is not the tested version; nothing when it is.
pub fn engine_note(version: &str) -> Option<String> {
    let how = "Install Triton Code with npm to get its own tested engine:";
    (version != TESTED_ENGINE).then(|| format!("This is Codex {version}. Triton Code was tested with {TESTED_ENGINE}. {how}\n{INSTALL}"))
}

/// /status: what this session runs with.
pub fn status_text(status: &Status) -> String {
    let mut rows = vec![
        ("model", status.model.to_string()),
        ("effort", status.effort.to_string()),
        ("mode", status.mode.to_string()),
        ("gateway", status.base_url.to_string()),
        ("folder", status.cwd.to_string()),
        ("home", status.home.to_string()),
        ("conversation", status.thread.unwrap_or("not started yet").to_string()),
        ("engine", engine_text(status.engine)),
    ];
    if !status.update.is_empty() {
        rows.push(("update", status.update.to_string()));
    }
    if let Some(name) = status.name {
        rows.insert(6, ("name", name.to_string()));
    }
    if !status.folders.is_empty() {
        rows.insert(5, ("more folders", status.folders.join(", ")));
    }
    table(&rows)
}

/// /usage: the tokens used so far, and how full the conversation is.
/// `context` is what the last request filled and how much the model can hold.
pub fn usage_text(tokens: u64, context: Option<(u64, u64)>, helpers: u64, teammates: u64) -> String {
    let full = match context {
        Some((filled, holds)) if holds > 0 => format!("{}% full ({} of {} tokens)", filled * 100 / holds, format_tokens(filled), format_tokens(holds)),
        _ => "not known yet".to_string(),
    };
    let mut rows = vec![("tokens used", format_tokens(tokens)), ("conversation", full), ("cost", "the gateway does not report one".to_string())];
    for (name, tokens) in [("teammates", teammates), ("helper agents", helpers)] {
        if tokens > 0 {
            rows.insert(1, (name, format!("{} more, in conversations of their own", format_tokens(tokens))));
        }
    }
    table(&rows)
}

/// /config: the settings file, what it holds, and the command that changes each value.
pub fn config_text(home: &Path, settings: &Settings) -> String {
    let saved = |name: &str, unset: &str| settings.get(name).and_then(|value| value.as_str()).map_or(format!("(not saved; {unset})"), str::to_string);
    let words: Vec<&str> =
        settings.get("workingWords").and_then(|words| words.as_array()).into_iter().flatten().filter_map(|word| word.as_str().or(word[0].as_str())).collect();
    let words = if words.is_empty() { "(not saved; the sea words are used)".to_string() } else { words.join(", ") };
    let rows = [
        ("model", format!("{}   change: /model <name>", saved("model", "the start-up default is used"))),
        ("effort", format!("{}   change: /effort low | high | default", saved("effort", "none is sent"))),
        ("mode", format!("{}   change: /mode <mode>", saved("mode", "auto is used"))),
        ("tui", format!("{}   change: /tui fullscreen | default", saved("tui", "fullscreen is used"))),
        ("notify", format!("{}   change: /notify on | bell | off", saved("notify", "on is used"))),
        ("statusLine", format!("{}   change: edit the file (/statusline)", saved("statusLine", "none is shown"))),
        ("workingWords", format!("{words}   change: edit the file")),
        ("autoUpdates", format!("{}   change: edit the file", auto_updates(settings))),
    ];
    format!("settings file: {}\n{}", home.join("triton.json").display(), table(&rows))
}

/// Whether newer versions install themselves, as /config says it.
fn auto_updates(settings: &Settings) -> &'static str {
    match settings.get("autoUpdates").and_then(serde_json::Value::as_bool) {
        Some(false) => "false (a newer version is only told)",
        Some(true) => "true",
        None => "(not saved; newer versions install themselves)",
    }
}

/// Nearest folder at or above `cwd` holding a `.git` entry, else `cwd` itself.
pub fn find_project_root(cwd: &Path) -> PathBuf {
    cwd.ancestors().find(|folder| folder.join(".git").exists()).unwrap_or(cwd).to_path_buf()
}

/// The instruction files the engine reads: its global one, then one AGENTS.md
/// per folder from the project's root down to the working folder.
pub fn instruction_files(engine_home: &Path, cwd: &Path) -> Vec<PathBuf> {
    let root = find_project_root(cwd);
    let mut folders: Vec<&Path> = cwd.ancestors().take_while(|folder| folder.starts_with(&root)).collect();
    folders.reverse();
    let global = ["AGENTS.override.md", "AGENTS.md"].map(|name| engine_home.join(name)).into_iter().find(|file| file.exists());
    global.into_iter().chain(folders.iter().map(|folder| folder.join("AGENTS.md")).filter(|file| file.exists())).collect()
}

/// /memory: the instruction files the agent is given.
pub fn memory_text(files: &[PathBuf], cwd: &Path) -> String {
    if files.is_empty() {
        return "No AGENTS.md was found for this folder. /init asks the agent to write one.".to_string();
    }
    let shown = |file: &PathBuf| format!("  {}", file.strip_prefix(cwd).unwrap_or(file).display());
    let rows: Vec<String> = files.iter().map(shown).collect();
    format!("Instruction files the agent reads:\n{}\nEdit them in your editor; a change counts from the next conversation.", rows.join("\n"))
}

fn asks(mode: Mode) -> &'static str {
    match mode {
        Mode::Supervised => "the agent may read; a change, or a command that changes something, asks first",
        Mode::Edits => "changes and commands inside this folder run without a question; the network and other folders ask",
        Mode::Auto => "like edits, but a reviewer model answers the questions instead of you",
        Mode::Plan => "the agent reads and writes a plan; nothing is changed until you approve it",
        Mode::Full => "nothing asks, and nothing is fenced in",
    }
}

/// /permissions: what the mode asks about, with the other modes for comparison.
pub fn permissions_text(mode: Mode) -> String {
    let row = |each: Mode| format!("  {} {:<11}{}", if each == mode { "▸" } else { " " }, each.word(), asks(each));
    let rows: Vec<String> = MODES.into_iter().map(row).collect();
    format!("mode: {}\n{}\nSwitch with shift+tab or /mode <mode>.", mode.word(), rows.join("\n"))
}

/// The whole conversation as plain text, every step written out.
pub fn export_text(entries: &[Entry], cwd: &str, home: &str, utc_offset: i64) -> String {
    let ctx = Ctx { theme: PLAIN, width: 100, cwd: Some(cwd), home, verbose: true, now: 0, utc_offset };
    format!("{}\n", layout_rows(entries, &ctx).join("\n").trim_start_matches('\n'))
}

/// The text of the last answer, as the model wrote it; `None` before there is one.
pub fn last_answer(entries: &[Entry]) -> Option<String> {
    let answer = |entry: &Entry| match &entry.item {
        Item::Answer(answer) if !answer.text.trim().is_empty() => Some(answer.text.trim().to_string()),
        _ => None,
    };
    entries.iter().rev().find_map(answer)
}

/// The file /export writes when none is named: "triton-code-2026-11-27-090507.txt".
pub fn export_name(now_ms: u64, utc_offset: i64) -> String {
    let (year, month, day, hour, minute, second) = civil_time(now_ms, utc_offset);
    format!("triton-code-{year}-{month:02}-{day:02}-{hour:02}{minute:02}{second:02}.txt")
}
