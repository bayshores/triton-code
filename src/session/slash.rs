//! The slash commands, carried out.

use std::io::Write;
use std::path::Path;

use serde_json::json;

use super::{Effect, Sent, Session};
use crate::args::Mode;
use crate::commands::{Command, mode_from_name, parse_command, prompt_for};
use crate::config::read_settings;
use crate::engine::engine_home;
use crate::env::Env;
use crate::keys::enhanced_keys;
use crate::levels;
use crate::outcome::count;
use crate::protocol::Link;
use crate::report::{Status, config_text, export_name, export_text, instruction_files, last_answer, memory_text, permissions_text, status_text};
use crate::terminal_setup::setup_terminal;

/// Commands that need the engine between turns.
const BETWEEN_TURNS: [&str; 7] = ["compact", "init", "resume", "clear", "rewind", "fork", "review"];

impl Session {
    /// Run a slash command. It is answered at once, even during a turn.
    pub(crate) fn slash(&mut self, link: &mut dyn Link, line: &str) {
        let Some(command) = parse_command(line) else { return };
        self.log.user(line);
        if BETWEEN_TURNS.contains(&command.name.as_str()) && self.must_wait() {
            return self.say(&format!("/{} works between turns. Press esc to stop this one first.", command.name));
        }
        match command.name.as_str() {
            "help" => self.help_command(),
            "status" | "usage" | "config" | "memory" | "permissions" => self.report(&command.name),
            "release-notes" => self.say(&crate::update::release_notes_text(&self.setup.config.home, env!("CARGO_PKG_VERSION"))),
            "mode" => self.mode_command(&command.arg),
            "model" => self.model_command(&command.arg),
            "effort" => self.effort_command(&command.arg),
            "plan" => self.plan_command(),
            "skills" => self.skills_command(link),
            "mcp" => self.mcp_command(link, &command.arg),
            "plugins" | "plugin" => self.plugins_command(link, &command.arg),
            "hooks" => self.hooks_command(link, &command.arg),
            "agents" => self.agents_command(),
            "agent" => self.agent_usage(),
            "team" => self.team_command(link, &command.arg),
            "tell" => self.tell_command(&command.arg),
            "copy" => self.copy_command(None),
            "export" => self.export_command(None, &command.arg),
            "tui" => self.tui_command(&command.arg),
            "update" => self.update_command(),
            "notify" | "statusline" => self.toggle_command(&command.name, &command.arg),
            "terminal-setup" => self.say(&setup_terminal(&Env::real(), enhanced_keys())),
            "quit" => self.quit(),
            _ => self.engine_command(link, &command),
        }
    }

    /// The commands that talk to the engine.
    fn engine_command(&mut self, link: &mut dyn Link, command: &Command) {
        let thread = self.thread.clone().unwrap_or_default();
        match command.name.as_str() {
            "compact" => {
                let asked = link.request("thread/compact/start", json!({ "threadId": thread }));
                self.sent.insert(asked, Sent::Other("Compacting"));
                (self.busy, self.team.compacting) = (true, true);
            }
            "init" => {
                let prompt = prompt_for(command).unwrap_or_default();
                self.send_shown(link, &prompt);
            }
            "resume" => self.resume_command(link, &command.arg),
            "clear" => self.clear_command(link),
            "rewind" => self.rewind(),
            "rename" => self.rename_command(link, &command.arg),
            "fork" => self.fork_command(link),
            "review" => self.review_command(link, &command.arg),
            "add-dir" => self.add_dir_command(&command.arg),
            "bg" => self.bg_command(link, &command.arg),
            // The live interface answers /vim itself; it never gets here.
            "vim" => self.say("/vim works in the live interface only (not with --plain or piped input)"),
            name => self.unknown_command(name),
        }
    }

    fn report(&mut self, name: &str) {
        let (config, cwd) = (self.setup.config.clone(), self.setup.cwd.clone());
        let home = config.home.to_string_lossy().into_owned();
        let effort = levels::shown(&self.model, self.effort.as_deref());
        let text = match name {
            "status" => status_text(&Status {
                update: &self.update_row(),
                model: &self.model,
                effort: &effort,
                mode: self.mode.word(),
                base_url: &config.base_url,
                cwd: &cwd,
                home: &home,
                thread: self.thread.as_deref(),
                engine: self.engine.as_deref(),
                name: self.threads.name.as_deref(),
                folders: &self.threads.folders,
            }),
            "usage" => self.usage(),
            "config" => config_text(&config.home, &read_settings(&config.home)),
            "memory" => memory_text(&instruction_files(&engine_home(&config), Path::new(&cwd)), Path::new(&cwd)),
            _ => permissions_text(self.mode),
        };
        self.say(&text);
    }

    fn mode_command(&mut self, arg: &str) {
        if arg.is_empty() && self.setup.live {
            return self.open_mode_panel();
        }
        match mode_from_name(arg) {
            Some(mode) => self.set_mode(mode),
            None if !arg.is_empty() => return self.say(&format!("unknown mode: {arg} (use supervised, edits, auto, full, or plan)")),
            None => {}
        }
        let when = if self.busy && !arg.is_empty() { " (from the next message)" } else { "" };
        self.say(&format!("mode: {}{when}", self.mode.word()));
    }

    /// /model: switch, or show the model and ask the gateway which ones it has.
    fn model_command(&mut self, arg: &str) {
        if arg.is_empty() {
            if self.setup.live {
                return self.open_model_panel();
            }
            self.effects.push(Effect::ListModels);
            return self.say(&format!("model: {}", self.model));
        }
        self.model = arg.to_string();
        self.log.model = self.model.clone();
        self.remember("model", json!(arg));
        // A saved effort the new model does not take is said at once.
        let unsent = self.effort.as_deref().filter(|level| !levels::takes(&self.model, level));
        let effort = unsent.map(|level| format!("\neffort: {}", levels::shown(&self.model, Some(level))));
        self.say(&format!("model: {arg}{}", effort.unwrap_or_default()));
    }

    /// /effort: say how long the model thinks and what it takes, or change it. The choice is kept for the next start.
    fn effort_command(&mut self, arg: &str) {
        if arg.is_empty() && self.setup.live {
            return self.open_effort_panel();
        }
        let wanted = arg.to_ascii_lowercase();
        let effort = match wanted.as_str() {
            "" => return self.say(&format!("effort: {}\n{}", levels::shown(&self.model, self.effort.as_deref()), levels::choices(&self.model))),
            "default" => None,
            level if levels::takes(&self.model, level) => Some(wanted.clone()),
            _ => return self.say(&levels::choices(&self.model)),
        };
        self.remember("effort", json!(effort));
        self.effort = effort;
        let when = if self.busy { " (from the next message)" } else { "" };
        self.say(&format!("effort: {}{when}", levels::shown(&self.model, self.effort.as_deref())));
    }

    /// What the gateway answered to `Effect::ListModels`: its chat models, or why it could not say.
    pub fn models_listed(&mut self, models: Result<Vec<String>, String>) {
        if matches!(self.panels.open.as_ref().map(|panel| &panel.kind), Some(crate::panel::PanelKind::Model { .. })) {
            return match models {
                Ok(names) if names.is_empty() => self.panel_status("The gateway listed no chat models for this key.", crate::theme::Tone::Warn),
                Ok(names) => {
                    if let Some(panel) = self.panels.open.as_mut() {
                        panel.set_models(names);
                    }
                }
                Err(reason) => self.panel_status(format!("Could not load models: {reason}"), crate::theme::Tone::Bad),
            };
        }
        match models {
            Ok(names) if names.is_empty() => self.say("The gateway listed no chat models for this key."),
            Ok(names) => {
                self.say(&format!("The gateway lists these chat models (it may accept others):\n  {}\nSwitch with /model <name>.", names.join("\n  ")))
            }
            Err(reason) => self.say(&format!("The gateway's model list could not be read: {reason}")),
        }
    }

    /// /plan: the plan the agent handed over; before there is one, switch to plan mode.
    fn plan_command(&mut self) {
        if !self.plan.text.is_empty() {
            let plan = self.plan.text.clone();
            return self.log.plan(&plan);
        }
        if self.mode == Mode::Plan {
            return self.say("No plan yet. Ask for one; the agent shows it for your approval before it changes anything.");
        }
        self.set_mode(Mode::Plan);
        self.say("Plan mode is on. Ask for a plan; the agent only reads until you approve it.");
    }

    fn skills_command(&mut self, link: &mut dyn Link) {
        if self.setup.live {
            return self.open_skills_panel(link);
        }
        if self.skills.is_empty() {
            return self.say("No skills found. A skill is a folder with a SKILL.md in the skills folder of Triton Code's engine home.");
        }
        let row = |skill: &super::Skill| crate::paths::clip_end(&format!("${}  {}", skill.name, skill.about.replace('\n', " ")), 74);
        let rows: Vec<String> = self.skills.iter().map(row).collect();
        self.say(&format!("{}\nStart a message with $name to use one.", rows.join("\n")));
    }

    /// /copy: the last answer, as the model wrote it, goes to the clipboard.
    fn copy_command(&mut self, chat: Option<u64>) {
        let Some(text) = last_answer(&self.log_of(chat).entries) else {
            return self.say_in(chat, "Nothing to copy yet: the agent has not answered.");
        };
        self.say_in(chat, &format!("Copied the last answer ({}).", count(text.chars().count(), "character")));
        self.effects.push(Effect::Copy(text));
    }

    /// /export: the conversation as a text file in the working folder; a file that is there is never written over.
    fn export_command(&mut self, chat: Option<u64>, arg: &str) {
        let name = if arg.is_empty() { export_name(self.log.now, self.setup.utc_offset) } else { arg.to_string() };
        let (cwd, home, offset) = (self.setup.cwd.clone(), self.setup.home.clone(), self.setup.utc_offset);
        let text = export_text(&self.log_of(chat).entries, &cwd, &home, offset);
        let file = Path::new(&cwd).join(&name);
        let written = std::fs::OpenOptions::new().write(true).create_new(true).open(file).and_then(|mut file| file.write_all(text.as_bytes()));
        let words = match written {
            Ok(()) => format!("Saved the conversation to {name}"),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => format!("{name} is already there; give another name"),
            Err(error) => format!("/export failed: {error}"),
        };
        self.say_in(chat, &words);
    }

    /// A line typed in an agent's chat that is about that chat: `/copy` or `/export`. False for any other.
    pub fn chat_command(&mut self, id: u64, line: &str) -> bool {
        let Some(command) = parse_command(line).filter(|_| self.agent_log(id).is_some()) else { return false };
        match command.name.as_str() {
            "copy" => self.copy_command(Some(id)),
            "export" => self.export_command(Some(id), &command.arg),
            _ => return false,
        }
        true
    }

    /// Triton Code's own words in a chat.
    fn say_in(&mut self, chat: Option<u64>, words: &str) {
        let now = self.log.now;
        let log = self.log_of(chat);
        log.now = now;
        log.note(words, None, true);
    }

    /// /tui: say or change how the conversation is drawn; the choice is kept for the next start.
    fn tui_command(&mut self, arg: &str) {
        if !self.setup.live {
            return self.say("/tui works in the live interface only (not with --plain or piped input)");
        }
        if arg.is_empty() {
            return self.open_tui_panel();
        }
        if arg != "fullscreen" && arg != "default" {
            let settings = read_settings(&self.setup.config.home);
            let now = if settings.get("tui").and_then(|view| view.as_str()) == Some("default") { "default" } else { "fullscreen" };
            return self.say(&format!("tui: {now}\nusage: /tui fullscreen   or   /tui default"));
        }
        self.remember("tui", json!(arg));
        self.effects.push(Effect::SetView(arg.to_string()));
        self.say(&format!("tui: {arg}"));
    }

    /// /resume: list this folder's conversations, or go back to one by its number or id.
    fn resume_command(&mut self, link: &mut dyn Link, arg: &str) {
        if arg.is_empty() {
            if self.setup.live {
                return self.open_resume_panel(link);
            }
            let asked = link.request("thread/list", json!({ "cwd": self.setup.cwd, "limit": 10 }));
            self.sent.insert(asked, Sent::Threads);
            return;
        }
        let id = match arg.parse::<usize>() {
            Ok(number) => self.threads.listed.get(number.wrapping_sub(1)).map(|(id, _)| id.clone()),
            Err(_) => Some(arg.to_string()),
        };
        let Some(id) = id else {
            return self.say(&format!("no conversation {arg}; run /resume to see the list"));
        };
        self.start_over(link);
        self.resume(link, &id);
    }

    /// /clear: a new conversation; the old one leaves the screen.
    fn clear_command(&mut self, link: &mut dyn Link) {
        self.start_over(link);
        self.fresh(link);
        self.note("Fresh conversation started.");
    }

    /// Stop and drop every agent and reset per-conversation state without clearing the log.
    pub(crate) fn reset_state(&mut self, link: &mut dyn Link) {
        self.halt_runs(link, true);
        self.forget_runs();
        self.end_agents(link);
        self.thread = None;
        (self.threads.name, self.threads.told) = (None, false);
        self.plan = super::planning::Plan::default();
        (self.feed.tokens, self.feed.context) = (0, None);
    }

    /// Leave the conversation: its agents end with it.
    pub(super) fn start_over(&mut self, link: &mut dyn Link) {
        self.reset_state(link);
        self.log.clear();
    }
}
