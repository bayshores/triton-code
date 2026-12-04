//! Going back to an earlier message: which message, what goes back, the
//! engine's revert, and the files put back. Each message the user sends is a
//! checkpoint; before the agent changes a file, what it held is kept with it.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::asks::{Ask, Wanted};
use super::{Effect, Sent, Session};
use crate::approval::{Answer, CardKind, card};
use crate::outcome::count;
use crate::paths::clip_end;
use crate::protocol::Link;
use crate::rewind::Change;
use crate::transcript::Item;

/// What going back puts back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Restore {
    /// The conversation and the files.
    Both,
    /// The conversation only.
    Chat,
    /// The files only.
    Code,
}

/// Which of the two dialogs is open: the checkpoint each answer of the first
/// stands for, or what each answer of the second does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Rewinding {
    /// Which message to go back to.
    Message(Vec<usize>),
    /// What goes back, to just before the checkpoint at `index`.
    Restore { index: usize, ways: Vec<Restore> },
    /// Whether to go on without the picture the model could not read, before the checkpoint at `index`.
    Picture { index: usize },
}

/// The most messages the first dialog offers, newest first.
const MOST: usize = 30;
/// The longest a message is shown in a dialog.
const SHOWN: usize = 60;
const NOT_UNDONE: &str = "What goes back? What shell commands changed, and edits made outside Triton Code, stay as they are.";
const UNKNOWN: &str = "What goes back? Files changed before this conversation was resumed cannot be put back.";

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

/// The first line of a message, cut to fit a dialog row.
fn first_line(said: &str) -> String {
    clip_end(said.lines().next().unwrap_or_default(), SHOWN)
}

/// The file changes of a `fileChange` item, a moved file's new place as a file that is added.
fn changes(item: &Value, cwd: &str) -> Vec<(Change, Option<PathBuf>)> {
    let path = |name: &str| Path::new(cwd).join(name);
    let mut found = Vec::new();
    for change in item["changes"].as_array().into_iter().flatten() {
        let kind = text(&change["kind"], "type").to_string();
        let moved = change["kind"]["move_path"].as_str().map(path);
        found.push((Change { path: path(text(change, "path")), kind, diff: text(change, "diff").to_string() }, moved.clone()));
        if let Some(moved) = moved {
            found.push((Change { path: moved, kind: "add".to_string(), diff: String::new() }, None));
        }
    }
    found
}

impl Session {
    /// The message just shown starts the next turn: it becomes a checkpoint when the turn starts.
    pub(crate) fn mark_message(&mut self) {
        let said = |(row, entry): (usize, &crate::transcript::Entry)| if let Item::User(said) = &entry.item { Some((said.clone(), row)) } else { None };
        self.log.points.marked = self.log.entries.iter().enumerate().rev().find_map(said);
    }

    /// The conversation's own turn started: the message that started it is a checkpoint.
    pub(super) fn turn_opened(&mut self, params: &Value) {
        if let Some((said, row)) = self.log.points.marked.take() {
            self.log.points.open(text(&params["turn"], "id"), &said, row);
        }
    }

    /// The agent is about to change files, or did: keep what they held before.
    pub(super) fn watch_files(&mut self, method: &str, params: &Value) {
        let item = &params["item"];
        if method == "item/completed" && item["type"] == "imageView" {
            self.log.points.pictured(text(params, "turnId"));
        }
        if item["type"] != "fileChange" {
            return;
        }
        let turn = text(params, "turnId");
        for (change, moved) in changes(item, &self.setup.cwd) {
            match method {
                "item/started" => self.log.points.before(turn, &change.path),
                "item/completed" if item["status"] == "completed" => self.log.points.settle_moved(turn, &change, moved.as_deref()),
                _ => {}
            }
        }
    }

    /// Esc twice on an empty input, or /rewind: ask which message to go back to.
    pub fn rewind(&mut self) {
        if self.must_wait() {
            return self.say("/rewind works between turns. Press esc to stop this one first.");
        }
        if self.log.points.list.is_empty() {
            return self.say("No message to go back to yet.");
        }
        let indexes: Vec<usize> = (0..self.log.points.list.len()).rev().take(MOST).collect();
        let mut made = card(CardKind::Rewind, "Rewind", "Go back to just before which message?");
        made.summary = "Rewind".to_string();
        made.note = "What came after it is taken out of the conversation.".to_string();
        made.options = indexes.iter().map(|&index| first_line(&self.log.points.list[index].said)).chain(["Cancel".to_string()]).collect();
        made.details = indexes.iter().map(|&index| self.changed_since(index)).chain([String::new()]).collect();
        made.answers = indexes.iter().map(|_| Answer::Pick).chain([Answer::No]).collect();
        self.asks.push_back(Ask::new(made, Wanted::Rewind(Rewinding::Message(indexes))));
    }

    /// "2 files changed since", or nothing.
    fn changed_since(&self, index: usize) -> String {
        let files = self.log.points.files_from(index);
        if files == 0 { String::new() } else { format!("{} changed since", count(files, "file")) }
    }

    /// An answer to one of the two dialogs.
    pub(super) fn rewind_answer(&mut self, link: &mut dyn Link, step: Rewinding, answer: Answer, choice: usize) {
        if answer == Answer::No {
            return;
        }
        match step {
            Rewinding::Message(indexes) => {
                if let Some(&index) = indexes.get(choice) {
                    self.ask_restore(index);
                }
            }
            Rewinding::Restore { index, ways } => {
                if let Some(&way) = ways.get(choice) {
                    self.go_back(link, index, way);
                }
            }
            Rewinding::Picture { index } => self.without_picture(link, index),
        }
    }

    /// Ask what goes back. The files are offered only when the agent changed some and they were watched.
    fn ask_restore(&mut self, index: usize) {
        let known = self.log.points.code_known(index);
        let files = if known { self.log.points.files_from(index) } else { 0 };
        let mut ways = vec![(Restore::Both, "Conversation and code", format!("{} put back", count(files, "file")))];
        ways.push((Restore::Chat, "Conversation only", "The files stay as they are now".to_string()));
        ways.push((Restore::Code, "Code only", "The conversation stays as it is".to_string()));
        ways.retain(|(way, _, _)| files > 0 || *way == Restore::Chat);
        let mut made = card(CardKind::Rewind, "Rewind", if known { NOT_UNDONE } else { UNKNOWN });
        made.summary = "Rewind".to_string();
        made.note = first_line(&self.log.points.list[index].said);
        made.options = ways.iter().map(|(_, label, _)| label.to_string()).chain(["Cancel".to_string()]).collect();
        made.details = ways.iter().map(|(_, _, detail)| detail.clone()).chain([String::new()]).collect();
        made.answers = ways.iter().map(|_| Answer::Pick).chain([Answer::No]).collect();
        let ways = ways.into_iter().map(|(way, _, _)| way).collect();
        self.asks.push_back(Ask::new(made, Wanted::Rewind(Rewinding::Restore { index, ways })));
    }

    /// Put the files back at once; the conversation goes back once the engine has forgotten the later turns.
    fn go_back(&mut self, link: &mut dyn Link, index: usize, way: Restore) {
        if way == Restore::Code {
            let restored = self.log.points.restore(index);
            return self.restored(restored);
        }
        let (Some(thread), Some(point)) = (self.thread.clone(), self.log.points.list.get(index)) else { return };
        let asked = link.request("thread/revert", json!({ "threadId": thread, "beforeTurnId": point.turn }));
        self.sent.insert(asked, Sent::Rewind { index, code: way == Restore::Both });
    }

    /// The engine forgot the turns from the checkpoint at `index` on: the conversation is cut back to
    /// before its message, which goes back into the input, and with `code` the files are put back.
    pub(super) fn reverted(&mut self, link: &mut dyn Link, index: usize, code: bool) {
        let Some(point) = self.log.points.list.get(index).cloned() else { return };
        let restored = code.then(|| self.log.points.restore(index));
        self.log.cut(point.row);
        self.log.points.cut(index);
        self.threads.told = false;
        self.effects.push(Effect::Fill(point.said));
        self.note("Went back to before your message. It is in the input, to change and send again.");
        if let Some(restored) = restored {
            self.restored(restored);
        }
        self.release(link);
    }

    /// Say how putting the files back went.
    fn restored(&mut self, restored: Result<usize, String>) {
        match restored {
            Ok(files) => self.note(&format!("Put back {}.", count(files, "file"))),
            Err(failed) => self.fail("Putting the files back", &failed),
        }
    }
}
