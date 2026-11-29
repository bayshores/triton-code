//! What is shown for a step: its name, its main argument and a short outcome,
//! and the numbers on a turn's closing line.

use crate::paths::{clip_end, clip_start, display_path};
use crate::transcript::{Act, ChangeKind, FileChange, Step};
use crate::width::wrap_words;

/// Where paths are shown from, and how much room a line has.
#[derive(Clone, Copy, Debug)]
pub struct Shown<'a> {
    /// The working folder; paths inside it lose it.
    pub cwd: Option<&'a str>,
    /// The home folder, shown as `~`.
    pub home: &'a str,
    /// The columns one line may take.
    pub room: usize,
    /// Every row instead of the first few.
    pub all: bool,
}

const SHOWN_ROWS: usize = 3;
/// The most rows shown even when a result is opened.
const MAX_ROWS: usize = 400;

/// "1 line", "2 lines".
pub fn count(number: usize, noun: &str) -> String {
    format!("{number} {noun}{}", if number == 1 { "" } else { "s" })
}

/// "… 2 more lines": what stands where rows were left out.
pub fn more_lines(number: usize) -> String {
    format!("… {number} more line{}", if number == 1 { "" } else { "s" })
}

/// The word a step starts with.
pub fn step_name(act: &Act) -> &'static str {
    match act {
        Act::Run => "Run",
        Act::Read { .. } => "Read",
        Act::Search { .. } => "Search",
        Act::List { .. } => "List",
        Act::Change(files) => change_name(files),
        Act::Tool { .. } => "Tool",
        Act::Web { .. } => "Web",
        Act::Agent { .. } => "Agent",
        Act::Ask => "Question",
    }
}

fn change_name(files: &[FileChange]) -> &'static str {
    match files {
        [only] if only.kind == ChangeKind::Add => "Create",
        [only] if only.kind == ChangeKind::Delete => "Delete",
        [_] => "Edit",
        _ => "Change",
    }
}

/// The main argument of a step on one line: its file, what it searches for, or its command.
pub fn step_argument(step: &Step, shown: &Shown) -> String {
    let place = |path: &str| clip_start(&display_path(path, shown.cwd, shown.home), shown.room);
    let line = |text: &str| clip_end(&text.split_whitespace().collect::<Vec<_>>().join(" "), shown.room);
    match &step.act {
        Act::Read { path } | Act::List { path } if !path.is_empty() => place(path),
        Act::Search { query, path } if !query.is_empty() => line(&search_argument(query, path, shown)),
        Act::Change(files) => match files.as_slice() {
            [only] => place(&only.path),
            _ => count(files.len(), "file"),
        },
        Act::Tool { name } => line(name),
        Act::Web { query } => line(query),
        Act::Agent { name } => line(&format!("{name}: {}", step.command)),
        _ => line(&step.command),
    }
}

fn search_argument(query: &str, path: &str, shown: &Shown) -> String {
    let place = display_path(path, shown.cwd, shown.home);
    if place.is_empty() || place == "." { format!("\"{query}\"") } else { format!("\"{query}\" in {place}") }
}

/// The lines to show under a step that has a result; empty when it has none yet.
pub fn outcome_lines(step: &Step, shown: &Shown) -> Vec<String> {
    let Some(outcome) = &step.outcome else { return Vec::new() };
    let mut lines: Vec<&str> = if outcome.text.trim().is_empty() { Vec::new() } else { outcome.text.trim_end().lines().collect() };
    if let [only] = lines.as_mut_slice() {
        *only = only.trim_start();
    }
    if outcome.failed {
        return if lines.is_empty() { vec!["failed".to_string()] } else { first_rows(&lines, shown) };
    }
    match known_outcome(&step.act, lines.len()) {
        Some(known) => vec![known],
        None if lines.is_empty() => vec!["no output".to_string()],
        // Every answer the user gave stays readable.
        None if step.act == Act::Ask => lines.iter().flat_map(|line| wrapped(line, shown.room)).collect(),
        None => first_rows(&lines, shown),
    }
}

/// A row of an answered question, wrapped; what runs over continues further in.
fn wrapped(line: &str, room: usize) -> Vec<String> {
    let words = line.trim_start();
    let indent = line.len() - words.len();
    let rows = wrap_words(words, room.saturating_sub(indent + 2).max(10), 0);
    rows.split('\n').enumerate().map(|(row, text)| format!("{}{text}", " ".repeat(indent + if row == 0 { 0 } else { 2 }))).collect()
}

/// Steps whose raw result is noise: say what happened instead.
fn known_outcome(act: &Act, lines: usize) -> Option<String> {
    match act {
        Act::Read { .. } if lines == 0 => Some("empty file".to_string()),
        Act::Read { .. } => Some(count(lines, "line")),
        Act::List { .. } => Some(count(lines, "entry").replace("entrys", "entries")),
        Act::Search { .. } if lines == 0 => Some("no matches".to_string()),
        Act::Search { .. } => Some(count(lines, "match").replace("matchs", "matches")),
        Act::Change(files) => Some(change_outcome(files)),
        _ => None,
    }
}

/// "added 2 lines, removed 1 line", counted over every file of the change.
fn change_outcome(files: &[FileChange]) -> String {
    let (added, removed) = files.iter().map(count_diff).fold((0, 0), |sum, one| (sum.0 + one.0, sum.1 + one.1));
    let parts = [(added, "added"), (removed, "removed")];
    let said: Vec<String> = parts.iter().filter(|(lines, _)| *lines > 0).map(|(lines, verb)| format!("{verb} {}", count(*lines, "line"))).collect();
    if said.is_empty() { "no change".to_string() } else { said.join(", ") }
}

/// How many lines a change puts in and takes out.
pub fn count_diff(change: &FileChange) -> (usize, usize) {
    let lines = diff_lines(change);
    let with = |sign: char| lines.iter().filter(|line| line.sign == sign).count();
    (with('+'), with('-'))
}

/// One row of a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    /// '+' for a line put in, '-' for one taken out, ' ' for one kept, '…' for a gap.
    pub sign: char,
    /// The line's number in the file: the old file for a line taken out.
    pub number: Option<usize>,
    /// The line itself.
    pub text: String,
}

/// A change as numbered rows. A new file is all put in, a removed one all taken out.
pub fn diff_lines(change: &FileChange) -> Vec<DiffLine> {
    let whole = |sign: char| {
        let row = move |(index, line): (usize, &str)| DiffLine { sign, number: Some(index + 1), text: line.to_string() };
        change.diff.lines().enumerate().map(row).collect()
    };
    match change.kind {
        ChangeKind::Add => whole('+'),
        ChangeKind::Delete => whole('-'),
        ChangeKind::Update => hunk_lines(&change.diff),
    }
}

/// The rows of a diff in the usual format: `@@ -1,3 +1,3 @@` starts a stretch.
fn hunk_lines(diff: &str) -> Vec<DiffLine> {
    let mut rows = Vec::new();
    let (mut old, mut new) = (1, 1);
    for line in diff.lines() {
        if let Some(start) = hunk_start(line) {
            if !rows.is_empty() {
                rows.push(DiffLine { sign: '…', number: None, text: String::new() });
            }
            (old, new) = start;
            continue;
        }
        let sign = line.chars().next().filter(|sign| "+-".contains(*sign)).unwrap_or(' ');
        let number = Some(if sign == '-' { old } else { new });
        rows.push(DiffLine { sign, number, text: line.chars().skip(1).collect() });
        old += usize::from(sign != '+');
        new += usize::from(sign != '-');
    }
    rows
}

/// The first line numbers named by `@@ -old,count +new,count @@`.
fn hunk_start(line: &str) -> Option<(usize, usize)> {
    let mut parts = line.strip_prefix("@@ -")?.split(' ');
    let number = |part: &str| part.split(',').next()?.parse::<usize>().ok();
    let old = number(parts.next()?)?;
    let new = number(parts.next()?.strip_prefix('+')?)?;
    Some((old, new))
}

/// The first rows, each cut to the width, and how many more there are.
fn first_rows(lines: &[&str], shown: &Shown) -> Vec<String> {
    let limit = if shown.all { MAX_ROWS } else { SHOWN_ROWS };
    let mut rows: Vec<String> = lines.iter().take(limit).map(|line| clip_end(line.trim_end(), shown.room)).collect();
    if lines.len() > rows.len() {
        rows.push(more_lines(lines.len() - rows.len()));
    }
    rows
}

/// "651", "1.2k", "3.4M".
pub fn format_tokens(tokens: u64) -> String {
    match tokens {
        0..1_000 => tokens.to_string(),
        1_000..1_000_000 => format!("{:.1}k", tokens as f64 / 1_000.0),
        _ => format!("{:.1}M", tokens as f64 / 1_000_000.0),
    }
}

/// "12s", "2m 5s", "1h 2m".
pub fn format_span(ms: u64) -> String {
    let seconds = ms / 1_000;
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3_600 => format!("{}m {}s", seconds / 60, seconds % 60),
        _ => format!("{}h {}m", seconds / 3_600, seconds % 3_600 / 60),
    }
}

/// The time of day as "4:32 PM"; `utc_offset` is how many seconds local time is ahead of UTC.
pub fn clock(ms: u64, utc_offset: i64) -> String {
    let second = ((ms / 1_000) as i64 + utc_offset).rem_euclid(86_400);
    let (hour, minute) = (second / 3_600, second % 3_600 / 60);
    let shown = if hour % 12 == 0 { 12 } else { hour % 12 };
    format!("{shown}:{minute:02} {}", if hour < 12 { "AM" } else { "PM" })
}
