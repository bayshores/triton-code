//! What a plugin brings that the engine does not load: slash commands
//! (`commands/**/*.md`) and helper agents (`agents/*.md`). Each is a text file
//! with an optional header. Triton Code reads them from the folders the engine
//! keeps its installed plugins in, and adds a helper agent of its own.

use std::path::{Path, PathBuf};

use crate::commands::{MenuItem, help_line, is_builtin};
use crate::levels::{Wish, unasked};
use crate::paths::clip_end;

/// Put before a command's text that has shell lines: they are never run
/// silently; the agent runs them under the rules of the mode.
const SHELL_FIRST: &str = "Where the text below has a shell command written as !`command`, run that command first and use what it prints in its place.";
/// Where everything typed after the command goes.
const ALL_SLOT: &str = "$ARGUMENTS";
/// Where the plugin's own folder goes.
const ROOT_SLOT: &str = "${CLAUDE_PLUGIN_ROOT}";
/// A larger file is not a command or an agent.
const FILE_LIMIT: u64 = 200_000;
/// The most characters of what a command or a helper is for.
const ABOUT_LIMIT: usize = 80;
/// What a helper agent is, in one sentence.
const WHAT: &str = "A helper agent does one task in a conversation of its own and reports back. The agent can start one itself, \
also on another model: ask for it in words.";
/// The instructions of the built-in helper agent.
const GENERAL: &str = "You are a general-purpose helper agent. Do the task completely with the tools you have, then reply with a report: \
what you did, what you found, and anything that remains.";

/// A slash command a plugin brings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginCommand {
    /// The plugin it comes from.
    pub plugin: String,
    /// Its name: the file's name, with its folders before it (`git:sync`).
    pub name: String,
    /// What it is for.
    pub about: String,
    /// What may follow it, as the plugin words it.
    pub hint: String,
    /// The text the agent gets, before it is filled in.
    pub text: String,
    /// The plugin's folder.
    pub root: String,
    /// `/name` reaches it; else only `/plugin:name` does.
    pub short: bool,
}

/// A helper agent: the built-in one, or one a plugin brings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Helper {
    /// The plugin it comes from; empty for the built-in one.
    pub plugin: String,
    /// Its name.
    pub name: String,
    /// What it is for.
    pub about: String,
    /// Its instructions.
    pub text: String,
    /// The model its file asks for.
    pub model: Option<String>,
    /// The effort level its file asks for.
    pub effort: Option<String>,
}

/// Everything the installed plugins bring that Triton Code runs itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Customs {
    /// The slash commands, plugin by plugin.
    pub commands: Vec<PluginCommand>,
    /// The helper agents: the built-in one, then plugin by plugin.
    pub helpers: Vec<Helper>,
}

/// Split a file into its header (the `name: value` lines between two `---`
/// lines at the top) and the text after it. A file without a header is all text.
pub fn split_header(file: &str) -> (Vec<(String, String)>, &str) {
    let mut lines = file.split_inclusive('\n');
    let first = lines.next().unwrap_or_default();
    if first.trim_start_matches('\u{feff}').trim_end() != "---" {
        return (Vec::new(), file.trim());
    }
    let (mut header, mut at) = (Vec::new(), first.len());
    for line in lines {
        at += line.len();
        if line.trim_end() == "---" {
            return (header, file[at..].trim());
        }
        header_line(&mut header, line);
    }
    (Vec::new(), file.trim())
}

/// One line of a header: a new value, or more of the value above when it is indented.
fn header_line(header: &mut Vec<(String, String)>, line: &str) {
    let text = line.trim();
    let goes_on = line.starts_with([' ', '\t']);
    match (header.last_mut().filter(|_| goes_on), text.split_once(':')) {
        _ if text.is_empty() || text.starts_with('#') => {}
        (Some((_, value)), _) => {
            if !value.is_empty() {
                value.push(' ');
            }
            value.push_str(text);
        }
        (None, Some((name, value))) => header.push((name.trim().to_string(), plain(value))),
        (None, None) => {}
    }
}

/// A header value without its quotes; the mark that the value follows on the next lines is no value.
fn plain(value: &str) -> String {
    let value = value.trim();
    if matches!(value, "|" | ">" | "|-" | ">-" | "|+" | ">+") {
        return String::new();
    }
    let quoted = |mark: char| value.strip_prefix(mark).and_then(|rest| rest.strip_suffix(mark));
    quoted('"').or_else(|| quoted('\'')).unwrap_or(value).to_string()
}

fn value<'a>(header: &'a [(String, String)], name: &str) -> Option<&'a str> {
    header.iter().find(|(key, value)| key == name && !value.is_empty()).map(|(_, value)| value.as_str())
}

/// What something is for, on one line: up to where a plugin's examples start, and not too long.
fn brief(about: &str) -> String {
    let about = about.replace("\\n", " ");
    let lead = about.split("<example").next().unwrap_or_default();
    let lead = lead.split("Examples:").next().unwrap_or_default();
    clip_end(&lead.split_whitespace().collect::<Vec<_>>().join(" "), ABOUT_LIMIT)
}

/// The command in a file of a plugin's `commands` folder.
pub fn read_command(plugin: &str, name: &str, root: &str, file: &str) -> PluginCommand {
    let (header, text) = split_header(file);
    let first = text.lines().next().unwrap_or_default().trim_start_matches('#');
    PluginCommand {
        plugin: plugin.to_string(),
        name: name.to_string(),
        about: brief(value(&header, "description").unwrap_or(first)),
        hint: value(&header, "argument-hint").unwrap_or_default().to_string(),
        text: text.to_string(),
        root: root.to_string(),
        short: false,
    }
}

/// The helper agent in a file of a plugin's `agents` folder. A file without instructions is none.
pub fn read_helper(plugin: &str, file_name: &str, file: &str) -> Option<Helper> {
    let (header, text) = split_header(file);
    if text.is_empty() {
        return None;
    }
    let name = value(&header, "name").filter(|name| !name.contains(char::is_whitespace)).unwrap_or(file_name);
    let first = text.lines().next().unwrap_or_default().trim_start_matches('#');
    let about = brief(value(&header, "description").unwrap_or(first));
    let wanted = |key: &str| value(&header, key).map(str::to_string);
    let (model, effort) = (wanted("model"), wanted("effort"));
    Some(Helper { plugin: plugin.to_string(), name: name.to_string(), about, text: text.to_string(), model, effort })
}

/// The helper agent that is there without any plugin.
fn general() -> Helper {
    let (name, about, text) = ("general".to_string(), "Does any task.".to_string(), GENERAL.to_string());
    Helper { plugin: String::new(), name, about, text, model: None, effort: None }
}

/// The text the agent gets for a command: `$ARGUMENTS` is everything typed
/// after it, `$1` to `$9` its words, `${CLAUDE_PLUGIN_ROOT}` the plugin's
/// folder. With no place for it, what was typed is added at the end.
pub fn fill(command: &PluginCommand, arg: &str) -> String {
    let words: Vec<&str> = arg.split_whitespace().collect();
    let (mut out, mut used, mut rest) = (String::new(), false, command.text.as_str());
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let (put, taken, typed) = slot(&rest[at..], arg, &words, &command.root).unwrap_or(("$", 1, false));
        out.push_str(put);
        used |= typed;
        rest = &rest[at + taken..];
    }
    out.push_str(rest);
    if !used && !arg.is_empty() {
        out = format!("{out}\n\n{arg}");
    }
    if command.text.contains("!`") { format!("{SHELL_FIRST}\n\n{out}") } else { out }
}

/// The place `rest` starts with: what goes there, how long the place is, and
/// whether it takes what was typed.
fn slot<'a>(rest: &str, arg: &'a str, words: &[&'a str], root: &'a str) -> Option<(&'a str, usize, bool)> {
    if rest.starts_with(ALL_SLOT) {
        return Some((arg, ALL_SLOT.len(), true));
    }
    if rest.starts_with(ROOT_SLOT) {
        return Some((root, ROOT_SLOT.len(), false));
    }
    let mut after = rest.chars().skip(1);
    let number = after.next().and_then(|digit| digit.to_digit(10)).filter(|number| *number > 0)?;
    if after.next().is_some_and(|next| next.is_ascii_digit()) {
        return None;
    }
    Some((words.get(number as usize - 1).copied().unwrap_or_default(), 2, true))
}

/// What is in a folder, A to Z: each path and whether it is a folder. Links are left out.
fn entries(folder: &Path) -> Vec<(PathBuf, bool)> {
    let Ok(read) = std::fs::read_dir(folder) else { return Vec::new() };
    let kind = |entry: std::fs::DirEntry| entry.file_type().ok().filter(|kind| kind.is_dir() || kind.is_file()).map(|kind| (entry.path(), kind.is_dir()));
    let mut found: Vec<(PathBuf, bool)> = read.flatten().filter_map(kind).collect();
    found.sort();
    found
}

fn folders(folder: &Path) -> Vec<PathBuf> {
    entries(folder).into_iter().filter(|(_, is_folder)| *is_folder).map(|(path, _)| path).collect()
}

/// A path's last part, without `.md`, as one word.
fn name_of(path: &Path, is_folder: bool) -> String {
    let name = if is_folder { path.file_name() } else { path.file_stem() };
    name.unwrap_or_default().to_string_lossy().split_whitespace().collect::<Vec<_>>().join("-")
}

/// The numbers of a version folder's name, so that 1.0.10 is newer than 1.0.9.
fn version_key(path: &Path) -> Vec<u64> {
    name_of(path, true).split('.').map(|part| part.parse().unwrap_or(0)).collect()
}

/// The text of a Markdown file that is not too large.
fn markdown(path: &Path) -> Option<String> {
    let named = path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("md"));
    let small = std::fs::metadata(path).is_ok_and(|file| file.len() <= FILE_LIMIT);
    (named && small).then(|| std::fs::read_to_string(path).ok()).flatten()
}

/// The built-in helper agent, and the commands and helper agents of every
/// installed plugin, read from the engine's home. Of a plugin kept in several
/// versions, the newest counts.
pub fn load_customs(engine_home: &Path) -> Customs {
    let mut customs = Customs { commands: Vec::new(), helpers: vec![general()] };
    for market in folders(&engine_home.join("plugins").join("cache")) {
        for plugin in folders(&market) {
            let Some(root) = folders(&plugin).into_iter().max_by_key(|version| version_key(version)) else { continue };
            let name = name_of(&plugin, true);
            add_commands(&mut customs.commands, &name, &root, &root.join("commands"), "");
            let helper = |(path, _): (PathBuf, bool)| read_helper(&name, &name_of(&path, false), &markdown(&path)?);
            customs.helpers.extend(entries(&root.join("agents")).into_iter().filter_map(helper));
        }
    }
    customs.settle();
    customs
}

/// The commands in a folder and, three folders deep at most, in the folders inside it.
fn add_commands(found: &mut Vec<PluginCommand>, plugin: &str, root: &Path, folder: &Path, before: &str) {
    for (path, is_folder) in entries(folder) {
        let name = format!("{before}{}", name_of(&path, is_folder));
        if is_folder && before.matches(':').count() < 3 {
            add_commands(found, plugin, root, &path, &format!("{name}:"));
        } else if let Some(file) = markdown(&path).filter(|_| !is_folder) {
            found.push(read_command(plugin, &name, &root.to_string_lossy(), &file));
        }
    }
}

impl PluginCommand {
    /// The name that always reaches it: `plugin:name`.
    pub fn long(&self) -> String {
        format!("{}:{}", self.plugin, self.name)
    }

    /// The shortest line that reaches it: `/name`, or `/plugin:name`.
    pub fn typed(&self) -> String {
        if self.short { format!("/{}", self.name) } else { format!("/{}", self.long()) }
    }

    fn marked(&self) -> String {
        format!("{} (plugin {})", self.about, self.plugin)
    }
}

impl Helper {
    /// The name that always reaches it: `plugin:name`, or its own name for the built-in one.
    pub fn long(&self) -> String {
        if self.plugin.is_empty() { self.name.clone() } else { format!("{}:{}", self.plugin, self.name) }
    }

    /// The model and effort its own file asks for.
    pub fn wish(&self) -> Wish<'_> {
        Wish { model: self.model.as_deref(), effort: self.effort.as_deref() }
    }

    fn origin(&self) -> String {
        if self.plugin.is_empty() { "built in".to_string() } else { format!("plugin {}", self.plugin) }
    }
}

impl Customs {
    /// Decide which commands the short name reaches: those no command of
    /// Triton Code and no other plugin's command is named like.
    fn settle(&mut self) {
        let names: Vec<String> = self.commands.iter().map(|command| command.name.to_lowercase()).collect();
        for (command, name) in self.commands.iter_mut().zip(&names) {
            command.short = !is_builtin(name) && names.iter().filter(|other| *other == name).count() == 1;
        }
    }

    /// The command a typed name (without its slash) reaches.
    pub fn command(&self, typed: &str) -> Option<&PluginCommand> {
        let typed = typed.to_lowercase();
        self.commands.iter().find(|command| command.long().to_lowercase() == typed || (command.short && command.name.to_lowercase() == typed))
    }

    /// The commands, for the list that opens when a slash is typed.
    pub fn menu(&self) -> Vec<MenuItem> {
        self.commands.iter().map(|command| MenuItem { name: command.typed(), about: command.marked() }).collect()
    }

    /// The commands, for `/help`: one line each. Nothing when there are none.
    pub fn help(&self) -> String {
        if self.commands.is_empty() {
            return String::new();
        }
        let line = |command: &PluginCommand| {
            // A hint in plain words gets brackets, so it is not read as part of what the command does.
            let marked = command.hint.starts_with(['[', '<']);
            let hint = if marked { command.hint.clone() } else { format!("[{}]", command.hint) };
            let head = if command.hint.is_empty() { command.typed() } else { format!("{} {hint}", command.typed()) };
            help_line(&head, &command.marked())
        };
        format!("Commands from your plugins:\n{}", self.commands.iter().map(line).collect::<Vec<_>>().join("\n"))
    }

    /// The helper agent a name reaches: its own name, or `plugin:name`. The error is the text shown to the user.
    pub fn helper(&self, name: &str) -> Result<&Helper, String> {
        let typed = name.to_lowercase();
        if let Some(helper) = self.helpers.iter().find(|helper| helper.long().to_lowercase() == typed) {
            return Ok(helper);
        }
        let named: Vec<&Helper> = self.helpers.iter().filter(|helper| helper.name.to_lowercase() == typed).collect();
        match named.as_slice() {
            [helper] => Ok(helper),
            [] => Err(format!("No helper agent is named {name}. /agents lists them.")),
            many => {
                let longs: Vec<String> = many.iter().map(|helper| helper.long()).collect();
                Err(format!("More than one plugin has a helper agent named {name}. Use {}.", longs.join(" or ")))
            }
        }
    }

    /// The name each helper is run by: its own when no other has it (the
    /// built-in one always keeps its own), else `plugin:name`.
    pub fn call_names(&self) -> Vec<String> {
        let alone = |helper: &Helper| self.helpers.iter().filter(|other| other.name.eq_ignore_ascii_case(&helper.name)).count() == 1;
        self.helpers.iter().map(|helper| if alone(helper) { helper.name.clone() } else { helper.long() }).collect()
    }

    /// The list `/agents` shows. `model` and `effort` are the conversation's,
    /// for what each helper would run on when nothing else is asked.
    pub fn agents_text(&self, model: &str, effort: Option<&str>) -> String {
        let names = self.call_names();
        let row = |(helper, name): (&Helper, &String)| {
            let runs = unasked(helper.wish(), model, effort).words();
            format!("  {name} ({})\n      {}\n      runs on {runs}", helper.origin(), helper.about)
        };
        let rows: Vec<String> = self.helpers.iter().zip(&names).map(row).collect();
        format!("Helper agents\n{}\nRun one: /agent <name> <task>\n{WHAT}", rows.join("\n"))
    }
}
