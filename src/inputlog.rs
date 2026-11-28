//! What was typed in earlier sessions, kept per working folder in Triton's home,
//! so the up arrow and Tab reach back past the current session.

use std::io::Write;
use std::path::Path;

use serde_json::{Value, json};

const FILE: &str = "inputs.jsonl";

/// The newest `limit` lines typed in this folder, oldest first; repeats in a row count once.
pub fn load_inputs(home: &Path, cwd: &str, limit: usize) -> Vec<String> {
    let raw = std::fs::read_to_string(home.join(FILE)).unwrap_or_default();
    let mut texts: Vec<String> = Vec::new();
    for text in raw.lines().filter_map(|row| text_for(row, cwd)) {
        if texts.last() != Some(&text) {
            texts.push(text);
        }
    }
    texts.split_off(texts.len().saturating_sub(limit))
}

/// The text of one saved row when it belongs to this folder; a damaged row is skipped.
fn text_for(row: &str, cwd: &str) -> Option<String> {
    let entry: Value = serde_json::from_str(row).ok()?;
    (entry["cwd"] == cwd).then(|| entry["text"].as_str().map(str::to_string))?
}

/// Remember a sent line. The file is readable by the user only; failing to save is not an error.
pub fn save_input(home: &Path, cwd: &str, text: &str) {
    let mut options = std::fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    if let Ok(mut file) = options.open(home.join(FILE)) {
        let _ = writeln!(file, "{}", json!({ "cwd": cwd, "text": text }));
    }
}
