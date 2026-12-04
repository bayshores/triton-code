//! What the engine's lines do to the session.

use serde_json::Value;

use super::{Sent, Session, Skill};
use crate::args::Mode;
use crate::feed::feed;
use crate::panel::{PanelKind, SkillEntry};
use crate::protocol::{FOLDERS_NOTE, Incoming, Link, engine_version};
use crate::report::engine_note;

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

impl Session {
    /// One line from the engine.
    pub fn incoming(&mut self, link: &mut dyn Link, incoming: Incoming) {
        let asked = !self.asks.is_empty();
        match incoming {
            Incoming::Answer { id, outcome } => self.answered(link, id, outcome),
            Incoming::Ask { id, method, params } => self.asked(link, id, &method, &params),
            Incoming::Notice { method, params } => self.noticed(link, &method, &params),
            Incoming::Closed => self.engine_gone(),
        }
        // A question can leave with the agent that asked it: what waited for the answer goes now.
        if asked && !self.done {
            self.release(link);
        }
        self.team_pump(link);
    }

    fn engine_gone(&mut self) {
        self.busy = false;
        self.asks.clear();
        self.forget_runs();
        self.forget_agents();
        self.log.stop();
        self.fail("The engine", "It stopped. Start triton-code again; --continue picks this conversation up.");
        let message = self.engine_stopped_message();
        self.quit_failed(&message);
    }

    /// What to print after leaving the terminal when the engine stopped unexpectedly.
    fn engine_stopped_message(&self) -> String {
        let log_path = self.setup.config.home.join("engine.log");
        let shown_log = crate::paths::display_path(&log_path.to_string_lossy(), None, &self.setup.home);
        let mut lines = vec!["The engine stopped unexpectedly.".to_string()];
        if let Some(detail) = crate::engine::last_engine_error(&self.setup.config.home) {
            lines.push(detail);
        }
        lines.push(format!("See {shown_log} for details."));
        if let Some(id) = &self.thread {
            lines.push(format!("Resume this conversation with:\ntriton-code --resume {id}"));
        }
        format!("{}\n", lines.join("\n"))
    }

    /// The answer to a request Triton sent.
    fn answered(&mut self, link: &mut dyn Link, id: u64, outcome: Result<Value, String>) {
        let Some(sent) = self.sent.remove(&id) else { return self.greeted(outcome.as_ref().ok()) };
        match (sent, outcome) {
            (Sent::Extend(step), outcome) => self.extended(link, step, outcome),
            (Sent::Helper { step, turn }, outcome) => self.helper_answered(link, &step, turn, outcome),
            (Sent::Mate { id }, outcome) => self.mate_opened(link, id, outcome),
            (Sent::Turn { id, words, starts }, outcome) => self.turn_answered(link, id, (words, starts), outcome),
            (Sent::Job { number, stop }, outcome) => self.job_answered(number, stop, outcome),
            (sent, Ok(result)) => self.succeeded(link, sent, &result),
            (sent, Err(reason)) => self.refused_request(link, sent, &reason),
        }
    }

    /// An answer to a request the session did not send: the engine's answer to the greeting names its version.
    /// One that is not the tested version is said, once.
    fn greeted(&mut self, answer: Option<&Value>) {
        let Some(version) = answer.and_then(engine_version) else { return };
        if self.engine.as_deref() != Some(version.as_str()) {
            if let Some(note) = engine_note(&version) {
                self.note(&note);
            }
        }
        self.engine = Some(version);
    }

    /// The engine did what was asked.
    fn succeeded(&mut self, link: &mut dyn Link, sent: Sent, result: &Value) {
        match sent {
            Sent::Open { resumed } => self.opened(link, result, resumed),
            Sent::Newest => match result["data"][0]["id"].as_str() {
                Some(id) => self.resume(link, id),
                None => self.fresh(link),
            },
            Sent::Threads => {
                self.threads_listed(result);
                self.release(link);
            }
            Sent::Skills => {
                self.skills = skills_from(result);
                self.sync_skills_panel(all_skills_from(result));
            }
            Sent::Rewind { index, code } => self.reverted(link, index, code),
            Sent::Unpictured { index } => self.unpictured(link, index, result),
            Sent::Named(name) => self.name_taken(name),
            Sent::Fork { from } => self.forked(link, &from, result),
            Sent::Extend(_)
            | Sent::Helper { .. }
            | Sent::Mate { .. }
            | Sent::Turn { .. }
            | Sent::Job { .. }
            | Sent::Team(_)
            | Sent::Notice(_)
            | Sent::Reports
            | Sent::Other(_) => {}
        }
    }

    /// The engine refused what was asked.
    fn refused_request(&mut self, link: &mut dyn Link, sent: Sent, reason: &str) {
        match sent {
            Sent::Skills | Sent::Extend(_) | Sent::Helper { .. } | Sent::Mate { .. } | Sent::Turn { .. } | Sent::Job { .. } => {}
            Sent::Team(what) | Sent::Notice(what) => self.fail(what, reason),
            // The message that follows them still runs.
            Sent::Reports => self.fail("Adding the helper agent's report", reason),
            Sent::Open { resumed: true } => {
                self.fail("Resuming the conversation", reason);
                self.note("A fresh conversation is started instead.");
                self.fresh(link);
            }
            Sent::Open { resumed: false } if self.help.tool => self.without_tool(link),
            Sent::Newest | Sent::Open { .. } => {
                self.fail("Opening the conversation", reason);
                self.quit_failed(&format!("Opening the conversation failed: {reason}\n"));
            }
            Sent::Threads => self.threads_failed(link, reason),
            Sent::Rewind { .. } | Sent::Unpictured { .. } => {
                self.fail("Going back", reason);
                self.release(link);
            }
            Sent::Named(_) => self.fail("Naming the conversation", reason),
            Sent::Fork { .. } => {
                self.fail("Forking the conversation", reason);
                self.release(link);
            }
            Sent::Other(what) => self.request_failed(link, what, reason),
        }
    }

    fn threads_failed(&mut self, link: &mut dyn Link, reason: &str) {
        if matches!(self.panels.open.as_ref().map(|panel| &panel.kind), Some(PanelKind::Resume { .. })) {
            self.panel_status(format!("Listing conversations failed: {reason}"), crate::theme::Tone::Bad);
        } else {
            self.fail("Listing the conversations", reason);
        }
        self.release(link);
    }

    /// A message, a shell command or a stop the engine did not take: the turn it was to start never runs.
    fn request_failed(&mut self, link: &mut dyn Link, what: &str, reason: &str) {
        self.fail(what, reason);
        if self.feed.turn.is_none() {
            (self.busy, self.shell, self.team.compacting) = (false, false, false);
            self.release(link);
        }
    }

    /// A conversation is open. An earlier one is shown again first.
    fn opened(&mut self, link: &mut dyn Link, result: &Value, resumed: bool) {
        self.thread = result["thread"]["id"].as_str().map(str::to_string);
        self.threads.name = result["thread"]["name"].as_str().filter(|name| !name.is_empty()).map(str::to_string);
        if resumed {
            self.replay(&result["thread"]["turns"]);
            self.note("Conversation resumed.");
        }
        self.release(link);
    }

    /// Put the turns of an earlier conversation into this one.
    fn replay(&mut self, turns: &Value) {
        for turn in turns.as_array().into_iter().flatten() {
            for item in turn["items"].as_array().into_iter().flatten() {
                if item["type"] == "imageView" {
                    self.log.points.pictured(text(turn, "id"));
                }
                if item["type"] != "userMessage" {
                    feed("item/completed", &serde_json::json!({ "item": item }), &mut self.log, &mut self.feed);
                    continue;
                }
                let typed = |part: &&str| !part.starts_with(FOLDERS_NOTE);
                let said: Vec<&str> = item["content"].as_array().into_iter().flatten().filter_map(|part| part["text"].as_str()).filter(typed).collect();
                self.log.user(&said.join("\n"));
                self.log.points.open_unknown(text(turn, "id"), &said.join("\n"), self.log.entries.len() - 1);
            }
        }
        self.log.stop();
    }

    fn threads_listed(&mut self, result: &Value) {
        let shown = |thread: &Value| if text(thread, "name").is_empty() { text(thread, "preview") } else { text(thread, "name") }.to_string();
        let row = |thread: &Value| (text(thread, "id").to_string(), shown(thread));
        self.threads.listed = result["data"].as_array().into_iter().flatten().map(row).collect();
        if matches!(self.panels.open.as_ref().map(|panel| &panel.kind), Some(PanelKind::Resume { .. })) {
            if let Some(panel) = self.panels.open.as_mut() {
                panel.set_threads(self.threads.listed.clone());
            }
            return;
        }
        if self.threads.listed.is_empty() {
            return self.say("No conversations saved for this folder yet.");
        }
        let line = |(index, (id, preview)): (usize, &(String, String))| {
            format!("{}. {}  ({id})", index + 1, crate::paths::clip_end(preview.lines().next().unwrap_or_default(), 32))
        };
        let rows: Vec<String> = self.threads.listed.iter().enumerate().map(line).collect();
        self.say(&format!("{}\nRun: /resume <number>", rows.join("\n")));
    }

    /// The engine reports something and does not wait.
    fn noticed(&mut self, link: &mut dyn Link, method: &str, params: &Value) {
        if method == "command/exec/outputDelta" {
            return self.job_output(params);
        }
        if let Some(index) = self.run_of(params) {
            return self.helper_noticed(link, index, method, params);
        }
        if let Some(index) = self.agent_of(params) {
            return self.agent_noticed(link, index, method, params);
        }
        if self.is_gone(params) {
            return self.gone_noticed(link, method, params);
        }
        self.watch_files(method, params);
        feed(method, params, &mut self.log, &mut self.feed);
        let item = &params["item"];
        match method {
            "turn/started" => {
                self.busy = true;
                self.turn_opened(params);
            }
            "item/completed" if item["type"] == "plan" => (self.plan.text, self.plan.fresh) = (text(item, "text").to_string(), true),
            "turn/completed" => self.turn_done(link, params),
            "mcpServer/startupStatus/updated" if params["status"] == "failed" => self.server_failed(params),
            "mcpServer/oauthLogin/completed" => self.login_ended(link, params),
            "hook/completed" => self.hook_ended(params),
            "thread/name/updated" => self.name_noticed(params),
            _ => {}
        }
    }

    /// A conversation that is done says something. A turn that starts in it now is stopped.
    fn gone_noticed(&mut self, link: &mut dyn Link, method: &str, params: &Value) {
        if method == "turn/started" {
            self.interrupt_left(link, text(params, "threadId"), text(&params["turn"], "id"));
        }
    }

    /// A turn is over: clean up turn state and put a fresh plan to the user.
    pub(super) fn turn_ended(&mut self, link: &mut dyn Link) {
        // A stopped shell command says so itself; a stopped turn would end without a word.
        if std::mem::take(&mut self.stopping) && !self.shell {
            self.note(&format!("{} Stopped", crate::look::WAVE));
        }
        (self.busy, self.shell, self.team.compacting) = (false, false, false);
        // An agent's question stays: its turn goes on.
        self.asks.retain(|ask| ask.owner.is_some());
        self.halt_runs(link, false);
        if self.feed.failed {
            let reason = self.last_note();
            let config = &self.setup.config;
            let hints = crate::hints::failure_hints(&reason, &self.model, &config.base_url);
            if !hints.is_empty() {
                self.say(&hints.join("\n"));
            }
        }
        if std::mem::take(&mut self.plan.fresh) && self.mode == Mode::Plan && !self.feed.failed {
            self.plan_arrived(link);
        }
    }

    /// The text of the newest note, where a failed turn's reason was put.
    fn last_note(&self) -> String {
        let note = |entry: &crate::transcript::Entry| match &entry.item {
            crate::transcript::Item::Note(note) => Some(note.text.clone()),
            _ => None,
        };
        self.log.entries.iter().rev().find_map(note).unwrap_or_default()
    }
}

/// The skills that are switched on, by name.
fn skills_from(result: &Value) -> Vec<Skill> {
    let skill =
        |skill: &Value| Skill { name: text(skill, "name").to_string(), about: text(skill, "description").to_string(), path: text(skill, "path").to_string() };
    let groups = result["data"].as_array().into_iter().flatten();
    let mut skills: Vec<Skill> =
        groups.flat_map(|group| group["skills"].as_array().into_iter().flatten()).filter(|skill| skill["enabled"] != false).map(skill).collect();
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    skills.dedup_by(|a, b| a.name == b.name);
    skills
}

/// Every skill reported by `skills/list` (both enabled and disabled), for `/skills`.
fn all_skills_from(result: &Value) -> Vec<SkillEntry> {
    let entry = |skill: &Value| SkillEntry {
        name: text(skill, "name").to_string(),
        about: text(skill, "description").to_string(),
        path: text(skill, "path").to_string(),
        enabled: skill["enabled"] != false,
        scope: text(skill, "scope").to_string(),
        plugin: skill["pluginId"].as_str().map(str::to_string),
    };
    let groups = result["data"].as_array().into_iter().flatten();
    let mut skills: Vec<SkillEntry> = groups.flat_map(|group| group["skills"].as_array().into_iter().flatten()).map(entry).collect();
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    skills.dedup_by(|a, b| a.path == b.path && a.name == b.name);
    skills
}
