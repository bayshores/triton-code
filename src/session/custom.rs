//! What plugins bring that Triton Code runs itself: their slash commands are
//! read from the engine's plugin folders and sent to the agent as messages.

use std::path::PathBuf;

use super::Session;
use crate::commands::{Command, MenuItem, help_text, parse_command};
use crate::custom::{fill, load_customs};
use crate::engine::engine_home;
use crate::protocol::Link;

/// Said with new helper agents. Measured: a conversation keeps the tools it was started with.
const NEXT_TIME: &str = "The agent can start them itself in conversations started from now on; /clear starts one.";

impl Session {
    /// The folder the engine keeps its own files in.
    pub fn engine_folder(&self) -> PathBuf {
        engine_home(&self.setup.config)
    }

    /// Read the commands and the helper agents of the installed plugins.
    pub(crate) fn load_customs(&mut self) {
        self.customs = load_customs(&self.engine_folder());
    }

    /// The plugins changed: read their commands and helper agents again, and name the new ones.
    pub(crate) fn customs_changed(&mut self) {
        let before = std::mem::take(&mut self.customs);
        self.load_customs();
        let had = |name: &String| before.menu().iter().any(|item| item.name == *name);
        let commands: Vec<String> = self.customs.menu().into_iter().map(|item| item.name).filter(|name| !had(name)).collect();
        let helpers: Vec<String> = self.customs.call_names().into_iter().filter(|name| !before.call_names().contains(name)).collect();
        let mut news = Vec::new();
        if !commands.is_empty() {
            news.push(format!("New commands: {}", commands.join(", ")));
        }
        if !helpers.is_empty() {
            news.push(format!("New helper agents: {} (run one with /agent <name> <task>)", helpers.join(", ")));
            news.push(NEXT_TIME.to_string());
        }
        if !news.is_empty() {
            self.say(&news.join("\n"));
        }
    }

    /// The plugins' commands, for the list that opens when a slash is typed.
    pub fn plugin_commands(&self) -> Vec<MenuItem> {
        self.customs.menu()
    }

    /// True when the line is a plugin's command or runs a helper agent: like a message, it waits for the turn in progress.
    pub(crate) fn sends(&self, line: &str) -> bool {
        let runs_helper = |command: &Command| command.name == "agent" && !command.arg.is_empty();
        parse_command(line).is_some_and(|command| runs_helper(&command) || self.customs.command(&command.name).is_some())
    }

    /// Send a message: the line itself, or for a plugin's command its filled-in text. `/agent` runs a helper agent.
    pub(crate) fn message(&mut self, link: &mut dyn Link, line: &str) {
        if let Some(command) = parse_command(line).filter(|command| command.name == "agent") {
            return self.agent_line(link, line, &command.arg);
        }
        let filled = parse_command(line).and_then(|command| self.customs.command(&command.name).map(|found| fill(found, &command.arg)));
        self.send(link, line, filled.as_deref().unwrap_or(line));
    }

    /// /help: Triton Code's commands and keys, then the plugins' commands.
    pub(crate) fn help_command(&mut self) {
        let plugins = self.customs.help();
        let help = if plugins.is_empty() { help_text() } else { format!("{}\n\n{plugins}", help_text()) };
        self.say(&help);
    }

    /// A slash command nobody has. When plugins have it under longer names, those are named.
    pub(crate) fn unknown_command(&mut self, name: &str) {
        let longs: Vec<String> =
            self.customs.commands.iter().filter(|command| command.name.eq_ignore_ascii_case(name)).map(|command| command.typed()).collect();
        let hint = if longs.is_empty() { String::new() } else { format!("\nPlugins have it as: {}", longs.join(", ")) };
        self.say(&format!("unknown command: /{name} (try /help){hint}"));
    }
}
