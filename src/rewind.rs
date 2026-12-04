//! Going back to an earlier message. The engine forgets the later turns
//! itself (`thread/revert`), but it does not put files back: before the agent
//! changes a file, its content is kept here, per turn, so it can be put back.
//! Only changes the engine reports as file changes are kept; what a shell
//! command changed is not.

use std::fs;
use std::path::{Path, PathBuf};

/// One file's pre-turn snapshot, and whether a completed change already settled it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Saved {
    path: PathBuf,
    content: Option<Vec<u8>>,
    settled: bool,
}

/// One message the user sent, and the files its turn changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checkpoint {
    /// The engine's id of the turn the message started.
    pub turn: String,
    /// The message as the conversation shows it.
    pub said: String,
    /// Where the message is in the conversation's entries.
    pub row: usize,
    /// The files of this turn were watched; false for a turn from before a resume.
    pub known: bool,
    /// A tool showed the model a picture in this turn.
    pub pictured: bool,
    /// Each file the turn changed, with its content before the change; `None` when it did not exist.
    saved: Vec<Saved>,
}

/// A file change as the engine reports it once it is done.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// The file.
    pub path: PathBuf,
    /// "add", "delete" or "update".
    pub kind: String,
    /// For "update" the unified diff; for "add" and "delete" the whole content.
    pub diff: String,
}

/// The messages of the conversation, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checkpoints {
    /// The checkpoints, oldest first.
    pub list: Vec<Checkpoint>,
    /// The message whose turn starts next, and its row; it becomes a checkpoint when the turn starts.
    pub marked: Option<(String, usize)>,
}

impl Checkpoints {
    /// A message started the turn `turn`; its files are watched from now on.
    pub fn open(&mut self, turn: &str, said: &str, row: usize) {
        self.list.push(Checkpoint { turn: turn.to_string(), said: said.to_string(), row, known: true, pictured: false, saved: Vec::new() });
    }

    /// A message from before a resume: the conversation can go back to it, its files cannot.
    pub fn open_unknown(&mut self, turn: &str, said: &str, row: usize) {
        self.open(turn, said, row);
        if let Some(last) = self.list.last_mut() {
            last.known = false;
        }
    }

    /// The position of the turn with this id.
    pub fn index_of(&self, turn: &str) -> Option<usize> {
        self.list.iter().position(|point| point.turn == turn)
    }

    /// A tool showed the model a picture in the turn `turn`.
    pub fn pictured(&mut self, turn: &str) {
        if let Some(point) = self.list.iter_mut().find(|point| point.turn == turn) {
            point.pictured = true;
        }
    }

    /// The first checkpoint whose turn showed the model a picture.
    pub fn first_pictured(&self) -> Option<usize> {
        self.list.iter().position(|point| point.pictured)
    }

    /// Forget the checkpoint at `index` and every later one.
    pub fn cut(&mut self, index: usize) {
        self.list.truncate(index);
    }

    /// True when every turn from `index` on had its files watched.
    pub fn code_known(&self, index: usize) -> bool {
        self.list.iter().skip(index).all(|point| point.known)
    }

    /// The file `path` is about to change in the turn `turn`: keep what it holds now, the first time only.
    pub fn before(&mut self, turn: &str, path: &Path) {
        let Some(point) = self.list.iter_mut().find(|point| point.turn == turn) else { return };
        if point.saved.iter().all(|saved| saved.path != path) {
            point.saved.push(Saved { path: path.to_path_buf(), content: fs::read(path).ok(), settled: false });
        }
    }

    /// The change to `path` is done. A copy that was taken after the file was
    /// already written equals the file now; it is replaced by what the change
    /// itself says the file held.
    pub fn settle(&mut self, turn: &str, change: &Change) {
        self.settle_moved(turn, change, None);
    }

    /// The change to `path` is done, optionally moved to `moved_to`. A late copy
    /// (taken after the write) is replaced once from what the change says the file held.
    pub fn settle_moved(&mut self, turn: &str, change: &Change, moved_to: Option<&Path>) {
        let Some(point) = self.list.iter_mut().find(|point| point.turn == turn) else { return };
        let now = fs::read(&change.path).ok();
        let at = match point.saved.iter().position(|saved| saved.path == change.path) {
            Some(at) if point.saved[at].settled => return,
            Some(at) if point.saved[at].content == now => at,
            Some(at) => {
                point.saved[at].settled = true;
                return;
            }
            None => {
                point.saved.push(Saved { path: change.path.clone(), content: now.clone(), settled: false });
                point.saved.len() - 1
            }
        };
        let after = now.or_else(|| moved_to.and_then(|dest| fs::read(dest).ok()));
        if let Some(before) = earlier(change, after.as_deref(), moved_to.is_some()) {
            point.saved[at].content = before;
        }
        point.saved[at].settled = true;
    }

    /// How many files going back to the checkpoint at `index` would put back.
    pub fn files_from(&self, index: usize) -> usize {
        let mut paths: Vec<&PathBuf> = self.list.iter().skip(index).flat_map(|point| point.saved.iter().map(|saved| &saved.path)).collect();
        paths.sort();
        paths.dedup();
        paths.len()
    }

    /// Put every file the turns from `index` on changed back as it was before
    /// that turn. Gives how many files were put back, or the ones that could not be.
    pub fn restore(&self, index: usize) -> Result<usize, String> {
        let mut failed = Vec::new();
        for saved in self.list.iter().skip(index).rev().flat_map(|point| point.saved.iter()) {
            if let Err(error) = put_back(&saved.path, saved.content.as_deref()) {
                failed.push(format!("{}: {error}", saved.path.display()));
            }
        }
        if failed.is_empty() { Ok(self.files_from(index)) } else { Err(failed.join("\n")) }
    }
}

/// What the file held before `change`, worked out from the change; `None` inside when it did not exist.
/// The outer `None` when the change does not say.
fn earlier(change: &Change, now: Option<&[u8]>, moved: bool) -> Option<Option<Vec<u8>>> {
    match change.kind.as_str() {
        "add" => Some(None),
        "delete" => Some(Some(change.diff.clone().into_bytes())),
        _ if moved && change.diff.trim().is_empty() => Some(Some(now?.to_vec())),
        _ => {
            let now = String::from_utf8(now?.to_vec()).ok()?;
            unapply(&now, &change.diff).map(|text| Some(text.into_bytes()))
        }
    }
}

/// Write `content` to `path`, or remove it when there is none.
fn put_back(path: &Path, content: Option<&[u8]>) -> std::io::Result<()> {
    match content {
        Some(bytes) => {
            if let Some(folder) = path.parent().filter(|folder| !folder.as_os_str().is_empty()) {
                fs::create_dir_all(folder)?;
            }
            fs::write(path, bytes)
        }
        None if path.exists() => fs::remove_file(path),
        None => Ok(()),
    }
}

/// One part of a unified diff: where it starts in the new text, and its lines before and after.
struct Hunk {
    start: usize,
    before: Vec<String>,
    after: Vec<String>,
}

/// The text before a unified diff was applied, from the text after it. `None` when they do not fit.
pub fn unapply(now: &str, diff: &str) -> Option<String> {
    let mut lines: Vec<String> = now.split_inclusive('\n').map(str::to_string).collect();
    for hunk in hunks(diff)?.iter().rev() {
        let end = hunk.start.checked_add(hunk.after.len())?;
        if lines.get(hunk.start..end)? != hunk.after.as_slice() {
            return None;
        }
        lines.splice(hunk.start..end, hunk.before.iter().cloned());
    }
    Some(lines.concat())
}

/// The parts of a unified diff, in order.
fn hunks(diff: &str) -> Option<Vec<Hunk>> {
    let rows: Vec<&str> = diff.split('\n').collect();
    let mut found: Vec<Hunk> = Vec::new();
    for (at, row) in rows.iter().enumerate() {
        if let Some(header) = row.strip_prefix("@@ ") {
            found.push(Hunk { start: new_start(header)?, before: Vec::new(), after: Vec::new() });
            continue;
        }
        let Some(hunk) = found.last_mut() else { continue };
        let ending = if rows.get(at + 1).is_some_and(|next| next.starts_with('\\')) { "" } else { "\n" };
        let line = format!("{}{ending}", row.get(1..).unwrap_or_default());
        match row.chars().next() {
            Some(' ') => {
                hunk.before.push(line.clone());
                hunk.after.push(line);
            }
            Some('-') => hunk.before.push(line),
            Some('+') => hunk.after.push(line),
            _ => {}
        }
    }
    (!found.is_empty()).then_some(found)
}

/// The index of the hunk's first line in the new text, from "-a,b +c,d @@".
fn new_start(header: &str) -> Option<usize> {
    let new = header.split_whitespace().find_map(|part| part.strip_prefix('+'))?;
    let mut numbers = new.split(',');
    let start: usize = numbers.next()?.parse().ok()?;
    let length: usize = numbers.next().map_or(Some(1), |count| count.parse().ok())?;
    Some(if length == 0 { start } else { start.saturating_sub(1) })
}
