//! More folders the agent may work in: /add-dir and --add-dir.
//! Measured on codex 0.169.0: a folder in the `writableRoots` of a `workspaceWrite`
//! sandbox can be written by a command that runs without a question.

use serde_json::{Value, json};

use super::Session;
use crate::paths::real_folder;
use crate::protocol::{add_folders, sandbox_policy};

impl Session {
    /// Let the agent also work in this folder, given in its real form, from the next message on.
    /// A folder that is there already is not added twice.
    pub fn add_folder(&mut self, folder: String) {
        if !self.threads.folders.contains(&folder) {
            self.threads.folders.push(folder);
            self.threads.told = false;
        }
    }

    /// /add-dir: add a folder, or list the ones there are.
    pub(super) fn add_dir_command(&mut self, arg: &str) {
        if arg.is_empty() {
            let list = format!("The agent may also work in:\n  {}", self.threads.folders.join("\n  "));
            return self.say(if self.threads.folders.is_empty() { "No more folders yet. Add one with /add-dir <folder>." } else { &list });
        }
        match real_folder(arg, &self.setup.cwd, &self.setup.home) {
            Ok(folder) => {
                self.say(&format!("The agent may now also work in {folder}"));
                self.add_folder(folder);
            }
            Err(reason) => self.say(&reason),
        }
    }

    /// A turn of the conversation may write in the folders; the model is told about them once.
    pub(super) fn with_folders(&mut self, params: &mut Value) {
        add_folders(params, &self.threads.folders, !self.threads.told);
        self.threads.told = true;
    }

    /// A sandbox policy for `mode` that also lets commands write in the added folders.
    pub(super) fn job_sandbox(&self) -> Value {
        let mut policy = sandbox_policy(self.mode);
        if !self.threads.folders.is_empty() && policy["type"] == "workspaceWrite" {
            policy["writableRoots"] = json!(self.threads.folders);
        }
        policy
    }
}
