//! A conversation's name (/rename) and a copy of it to go on in (/fork).
//! Measured on codex 0.169.0: `thread/name/set` answers `{}` and sends
//! `thread/name/updated`; the name then comes in `thread/list` and with a resumed
//! conversation. `thread/fork` answers with the copy, which keeps the name and the
//! ids of the turns, so the checkpoints of /rewind stay good in it.

use serde_json::{Value, json};

use super::{Sent, Session};
use crate::protocol::Link;

/// What /resume, /rename and /add-dir keep about the conversation.
#[derive(Clone, Debug, Default)]
pub(crate) struct Threads {
    /// The conversations /resume listed last: id and what is shown for it.
    pub(crate) listed: Vec<(String, String)>,
    /// The conversation's name, once it has one.
    pub(crate) name: Option<String>,
    /// More folders the agent may work in, in their real form.
    pub(crate) folders: Vec<String>,
    /// The model of this conversation was told about the folders.
    pub(crate) told: bool,
}

impl Session {
    /// /rename: give the conversation a name, or say the one it has.
    pub(super) fn rename_command(&mut self, link: &mut dyn Link, arg: &str) {
        let Some(thread) = self.thread.clone() else { return self.say("No conversation is open yet.") };
        if !arg.is_empty() {
            let asked = link.request("thread/name/set", json!({ "threadId": thread, "name": arg }));
            self.sent.insert(asked, Sent::Named(arg.to_string()));
            return;
        }
        match self.threads.name.clone() {
            Some(name) => self.say(&format!("name: {name}\nChange it with /rename <name>.")),
            None => self.say("This conversation has no name yet. Give it one with /rename <name>."),
        }
    }

    /// The engine took the name.
    pub(super) fn name_taken(&mut self, name: String) {
        self.say(&format!("Named this conversation: {name}"));
        self.threads.name = Some(name);
    }

    /// The engine says the conversation's name changed.
    pub(super) fn name_noticed(&mut self, params: &Value) {
        self.threads.name = params["threadName"].as_str().filter(|name| !name.is_empty()).map(str::to_string);
    }

    /// /fork: ask for a copy of the conversation to go on in.
    pub(super) fn fork_command(&mut self, link: &mut dyn Link) {
        let Some(thread) = self.thread.clone() else { return };
        let mut params = json!({ "threadId": thread, "excludeTurns": true });
        if let Some(config) = self.picture_config() {
            params["config"] = config;
        }
        let asked = link.request("thread/fork", params);
        self.sent.insert(asked, Sent::Fork { from: thread });
    }

    /// The copy is open: the conversation on screen goes on in it; the original stays as it was.
    pub(super) fn forked(&mut self, link: &mut dyn Link, from: &str, result: &Value) {
        let Some(copy) = result["thread"]["id"].as_str() else { return self.release(link) };
        self.thread = Some(copy.to_string());
        self.threads.name = result["thread"]["name"].as_str().filter(|name| !name.is_empty()).map(str::to_string);
        self.note(&format!("Forked. This conversation is now a copy ({copy}). The original stays as it was; /resume {from} goes back to it."));
        self.release(link);
    }
}
