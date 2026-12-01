//! The slash commands Triton Code answers itself.

use crate::args::Mode;

/// A slash command as typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// Its name, in small letters, without the slash.
    pub name: String,
    /// What follows it.
    pub arg: String,
}

/// Split a slash command into a lowercased name and a trimmed argument.
pub fn parse_command(line: &str) -> Option<Command> {
    let body = line.trim().strip_prefix('/')?;
    let (name, arg) = body.split_once(' ').unwrap_or((body, ""));
    Some(Command { name: name.to_lowercase(), arg: arg.trim().to_string() })
}

/// Map a mode name or a short form of it to a mode.
pub fn mode_from_name(arg: &str) -> Option<Mode> {
    match arg.trim().to_lowercase().as_str() {
        "sup" => Some(Mode::Supervised),
        "full-access" => Some(Mode::Full),
        word => Mode::from_word(word),
    }
}

/// One row of the menu that opens when a slash is typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuItem {
    /// The name with its slash.
    pub name: String,
    /// What it does.
    pub about: String,
}

/// A command as listed: its name, what may follow it, and what it does.
type Entry = (&'static str, &'static str, &'static str);

const ENTRIES: [Entry; 38] = [
    ("help", "", "Show the commands and the keys"),
    ("model", "[name]", "Show or switch the model"),
    ("effort", "[level]", "Show or set how long the model thinks: low | high | default"),
    ("mode", "[mode]", "Switch: supervised | edits | auto | full | plan"),
    ("plan", "", "Switch to plan mode, or show the plan the agent wrote"),
    ("skills", "", "List the installed skills"),
    ("mcp", "", "List, add or remove MCP servers: more tools for the agent"),
    ("plugins", "", "List, install or remove plugins: packages of skills, MCP servers and hooks"),
    ("hooks", "", "List the hooks of your plugins, and trust one so it runs"),
    ("agents", "", "List the helper agents your plugins bring"),
    ("agent", "<name> <task>", "Run a helper agent on one task; its report comes back here"),
    ("team", "[name]", "List your teammates, or open one's chat; /team stop <name> ends it"),
    ("tell", "<name> <message>", "Write to a helper or a teammate"),
    ("resume", "[n]", "List saved conversations, or resume one"),
    ("rewind", "", "Go back to an earlier message: the conversation, the code, or both"),
    ("rename", "[name]", "Give this conversation a name, shown by /resume"),
    ("fork", "", "Go on in a copy of this conversation; the original stays as it was"),
    ("review", "[what]", "Ask the agent to review the uncommitted changes, or what you name"),
    ("compact", "", "Summarize the conversation to free up room"),
    ("status", "", "Show the model, the mode, the gateway and the folders"),
    ("usage", "", "Show the tokens used and how full the conversation is"),
    ("config", "", "Show Triton Code's settings file and how to change each value"),
    ("release-notes", "", "Show what is new in this version"),
    ("update", "", "Look for a newer version now and install it"),
    ("memory", "", "List the AGENTS.md files the agent reads"),
    ("permissions", "", "Show what the mode asks about"),
    ("init", "", "Ask the agent to write an AGENTS.md for this project"),
    ("add-dir", "[folder]", "Let the agent also work in another folder, or list the ones added"),
    ("copy", "", "Copy the last answer to the clipboard"),
    ("export", "[file]", "Save the conversation as a text file"),
    ("terminal-setup", "", "Make Shift+Return start a new line in this terminal"),
    ("tui", "[view]", "Switch the view: fullscreen | default (terminal scrollback)"),
    ("vim", "", "Switch vim keys for the input on or off"),
    ("bg", "[command]", "Run a shell command in the background; /bg lists them, /bg show|stop <n>"),
    ("notify", "[on|bell|off]", "Show or set how the terminal is told that a long turn ended or a question waits"),
    ("statusline", "", "Show the status line command and how to set it"),
    ("clear", "", "Start a fresh conversation"),
    ("quit", "", "Exit"),
];

const INIT_PROMPT: &str = "Look through this project and write an AGENTS.md file at its root, or improve the one that is there. \
It is read at the start of every session, so keep it short: what the project is, the commands that build, \
test and run it, how the code is laid out, and the conventions that cannot be seen from the code itself. \
Do not list every file and leave out general advice.";

const KEYS: [&str; 12] = [
    "shift+enter      new line; also \\ then enter, option+enter or ctrl+j (/terminal-setup)",
    "ctrl+v           attach the picture on the clipboard; a pasted image path is attached too",
    "ctrl+r           search earlier inputs; ctrl+r again goes older, enter takes it",
    "ctrl+g           write the message in your own editor ($VISUAL, $EDITOR or vi)",
    "!<command>       run a shell command here; the agent sees the output",
    "@<file>          name a file; Tab picks from the list",
    "esc esc          on an empty input: go back to an earlier message (/rewind)",
    "↓ then enter     open a helper's or teammate's chat; esc goes back",
    "ctrl+o           show everything in full: thinking, steps, results",
    "pgup / pgdn      scroll the conversation in full screen; the wheel works too",
    "click            open or close a step or a group (full screen)",
    "drag             select text and copy it (full screen)",
];

/// The commands, for the menu that opens when a slash is typed.
pub fn command_list() -> Vec<MenuItem> {
    ENTRIES.iter().map(|(name, _, about)| MenuItem { name: format!("/{name}"), about: about.to_string() }).collect()
}

/// Names a command answers to besides the one it is listed by.
const OTHER_NAMES: [&str; 1] = ["plugin"];

/// True when Triton Code has a command of this name (in small letters, without the slash).
pub fn is_builtin(name: &str) -> bool {
    ENTRIES.iter().any(|(entry, ..)| *entry == name) || OTHER_NAMES.contains(&name)
}

/// One line of `/help`: what is typed, then what it does, starting with a small letter.
pub fn help_line(head: &str, about: &str) -> String {
    let mut about = about.chars();
    let first = about.next().map(|first| first.to_lowercase().to_string()).unwrap_or_default();
    format!("{head:<16} {first}{}", about.as_str())
}

/// True when the line is one of the commands above.
pub fn is_command(line: &str) -> bool {
    parse_command(line).is_some_and(|command| ENTRIES.iter().any(|(name, ..)| *name == command.name))
}

/// True when a typed line is meant as a slash command: it starts with `/` and its
/// first word is a name, not a path such as `/Users/x/shot.png`.
pub fn is_slash_line(line: &str) -> bool {
    parse_command(line).is_some_and(|command| !command.name.contains(['/', '.']))
}

/// One line per command, then the keys.
pub fn help_text() -> String {
    let line = |(name, hint, about): &Entry| {
        let head = if hint.is_empty() { format!("/{name}") } else { format!("/{name} {hint}") };
        help_line(&head, about)
    };
    ENTRIES.iter().map(line).chain(KEYS.iter().map(|key| key.to_string())).collect::<Vec<_>>().join("\n")
}

/// The message sent to the agent for a command that is a request of our own
/// (`/init`); what was typed after the command is added to it.
pub fn prompt_for(command: &Command) -> Option<String> {
    if command.name != "init" {
        return None;
    }
    Some(if command.arg.is_empty() { INIT_PROMPT.to_string() } else { format!("{INIT_PROMPT}\n\n{}", command.arg) })
}
