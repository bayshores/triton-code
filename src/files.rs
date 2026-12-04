//! Mentioning a file with "@": the word being typed, the folder's files, the best matches.

use std::collections::VecDeque;
use std::path::Path;

/// Folders whose contents are never offered: dependencies, version control, build output.
const SKIPPED: [&str; 9] = [".git", "node_modules", ".venv", "venv", "__pycache__", "dist", "build", ".next", "target"];

/// Files under `root` as relative paths, nearest folders first, at most `limit` of them.
pub fn list_files(root: &Path, limit: usize) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = VecDeque::from([String::new()]);
    while let Some(folder) = folders.pop_front().filter(|_| found.len() < limit) {
        for (name, is_folder) in entries_of(&root.join(&folder)) {
            let path = if folder.is_empty() { name.clone() } else { format!("{folder}/{name}") };
            if !is_folder && found.len() < limit {
                found.push(path);
            } else if is_folder && !SKIPPED.contains(&name.as_str()) {
                folders.push_back(path);
            }
        }
    }
    found
}

/// The names in a folder, A to Z, and whether each is a folder. A folder that
/// cannot be read (missing, no permission) has nothing to offer.
fn entries_of(folder: &Path) -> Vec<(String, bool)> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let named = |entry: std::fs::DirEntry| (entry.file_name().to_string_lossy().into_owned(), entry.file_type().is_ok_and(|kind| kind.is_dir()));
    let mut names: Vec<(String, bool)> = entries.filter_map(Result::ok).map(named).collect();
    names.sort();
    names
}

/// A mention being typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    /// Where its "@" is.
    pub start: usize,
    /// What was typed of the path.
    pub query: String,
}

/// The mention being typed at the cursor. It is a word that starts with "@", or
/// `@"` and what follows, spaces included, until the closing quote.
pub fn mention_at(chars: &[char], cursor: usize) -> Option<Mention> {
    let cursor = cursor.min(chars.len());
    if let Some(quoted) = quoted_start(chars, cursor) {
        return Some(Mention { start: quoted, query: chars[quoted + 2..cursor].iter().collect() });
    }
    let mut start = cursor;
    while start > 0 && !chars[start - 1].is_whitespace() {
        start -= 1;
    }
    if start >= cursor || chars[start] != '@' {
        return None;
    }
    Some(Mention { start, query: chars[start + 1..cursor].iter().collect() })
}

/// Where an unclosed `@"` before the cursor starts, or `None` when the nearest quote is not one.
fn quoted_start(chars: &[char], cursor: usize) -> Option<usize> {
    let index = (1..cursor).rev().find(|index| chars[*index] == '"')?;
    let opens = chars[index - 1] == '@' && (index == 1 || chars[index - 2].is_whitespace());
    opens.then_some(index - 1)
}

/// Files that fit what was typed, best first: the name starts with it, the name
/// contains it, the path contains it. Ties go to the path nearer the top, then A to Z.
pub fn file_matches(files: &[String], query: &str) -> Vec<String> {
    let text = query.to_lowercase();
    let rank = |path: &str| {
        let lower = path.to_lowercase();
        let name = lower.rsplit('/').next().unwrap_or_default();
        match () {
            () if name.starts_with(&text) => 0,
            () if name.contains(&text) => 1,
            () if lower.contains(&text) => 2,
            () => 3,
        }
    };
    let mut fitting: Vec<&String> = files.iter().filter(|path| rank(path) < 3).collect();
    fitting.sort_by_key(|path| (rank(path), path.split('/').count(), path.to_lowercase(), path.to_string()));
    fitting.into_iter().cloned().collect()
}

/// Put the chosen path in place of the mention being typed, with a space after
/// it. A path with a space in it goes between quotes. Returns the text and the cursor.
pub fn fill_mention(chars: &[char], cursor: usize, path: &str) -> (Vec<char>, usize) {
    let cursor = cursor.min(chars.len());
    let start = mention_at(chars, cursor).map_or(cursor, |mention| mention.start);
    let filled: Vec<char> = if path.contains(char::is_whitespace) { format!("@\"{path}\" ") } else { format!("@{path} ") }.chars().collect();
    let at = start + filled.len();
    (chars[..start].iter().copied().chain(filled).chain(chars[cursor..].iter().copied()).collect(), at)
}
