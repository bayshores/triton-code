//! What the engine reports, put into the conversation: answers, steps with
//! their results, plans, and each turn's closing line.

use serde_json::Value;

use crate::ask;
use crate::team::is_tool;
use crate::theme::Tone;
use crate::transcript::{Act, ChangeKind, FileChange, Outcome, Step, Transcript};

/// What is known about the turn in progress.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeedState {
    /// The word for the closing line, e.g. "Surfed".
    pub word: String,
    /// The last turn failed.
    pub failed: bool,
    /// The id of the turn in progress, for interrupting it.
    pub turn: Option<String>,
    /// Tokens used by the whole conversation so far.
    pub tokens: u64,
    /// Tokens the last request filled, and how many the model can hold.
    pub context: Option<(u64, u64)>,
    tokens_before: u64,
    started: u64,
    problem: Option<String>,
    /// The model did something this turn. A turn that only ran the user's own
    /// shell command or a compaction gets no closing line.
    worked: bool,
}

/// The most rows of a user's shell command shown in the conversation.
const SHELL_ROWS: usize = 20;

impl FeedState {
    /// Tokens used since the turn in progress started.
    pub fn turn_tokens(&self) -> u64 {
        self.tokens.saturating_sub(self.tokens_before)
    }
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

/// Put one notice from the engine into the conversation; unknown kinds are ignored.
pub fn feed(method: &str, params: &Value, log: &mut Transcript, state: &mut FeedState) {
    let item = &params["item"];
    match method {
        "turn/started" => start_turn(&params["turn"], log, state),
        "item/started" => started(item, log, state),
        "item/agentMessage/delta" => log.delta(text(params, "delta")),
        "item/completed" => completed(item, log, state),
        "thread/tokenUsage/updated" => count_tokens(&params["tokenUsage"], state),
        "error" if params["willRetry"] != true => state.problem = Some(text(&params["error"], "message").to_string()),
        "turn/completed" => end_turn(&params["turn"], log, state),
        _ => {}
    }
}

fn start_turn(turn: &Value, log: &Transcript, state: &mut FeedState) {
    state.turn = turn["id"].as_str().map(str::to_string);
    state.tokens_before = state.tokens;
    state.started = log.now;
    state.problem = None;
    state.worked = false;
}

fn count_tokens(usage: &Value, state: &mut FeedState) {
    state.tokens = usage["total"]["totalTokens"].as_u64().unwrap_or(state.tokens);
    let filled = usage["last"]["totalTokens"].as_u64();
    state.context = filled.zip(usage["modelContextWindow"].as_u64());
}

/// True for the items the model produces; the user's own message and shell command are not.
fn is_work(item: &Value) -> bool {
    !matches!(text(item, "type"), "userMessage" | "contextCompaction") && item["source"] != "userShell"
}

fn started(item: &Value, log: &mut Transcript, state: &mut FeedState) {
    state.worked |= is_work(item);
    if item["type"] == "reasoning" {
        return log.think();
    }
    if let Some(step) = step_of(item) {
        log.call(step);
    }
}

fn completed(item: &Value, log: &mut Transcript, state: &mut FeedState) {
    state.worked |= is_work(item);
    match text(item, "type") {
        "commandExecution" if item["source"] == "userShell" => shell_note(item, log),
        "agentMessage" => {
            let whole = text(item, "text").trim();
            if !log.end_answer() && !whole.is_empty() {
                log.answer(whole);
            }
        }
        "reasoning" => log.thought(seconds(item), &thinking(item)),
        "plan" => log.plan(text(item, "text")),
        "contextCompaction" => log.note("≈ Conversation compacted", Some(Tone::Grey), false),
        _ => finish_step(item, log),
    }
}

/// What a shell command typed by the user printed, under the line that shows the command.
fn shell_note(item: &Value, log: &mut Transcript) {
    let plain = crate::theme::strip_ansi(text(item, "aggregatedOutput")).replace('\t', "  ");
    let clean: String = plain.chars().filter(|character| *character == '\n' || !character.is_control()).collect();
    let rows: Vec<&str> = clean.trim_end().lines().map(str::trim_end).collect();
    let mut shown: Vec<String> = rows.iter().take(SHELL_ROWS).map(|row| row.to_string()).collect();
    if rows.len() > shown.len() {
        shown.push(crate::outcome::more_lines(rows.len() - shown.len()));
    }
    let code = item["exitCode"].as_i64().unwrap_or(0);
    if code != 0 {
        shown.push(format!("Exit code {code}"));
    }
    let said = if shown.is_empty() { "no output".to_string() } else { shown.join("\n") };
    log.note(&said, if code == 0 { None } else { Some(Tone::Bad) }, true);
}

/// How long an item took, in whole seconds.
fn seconds(item: &Value) -> u64 {
    let (from, to) = (item["startedAtMs"].as_u64(), item["completedAtMs"].as_u64());
    from.zip(to).map_or(0, |(from, to)| (to.saturating_sub(from) + 500) / 1000)
}

fn thinking(item: &Value) -> String {
    let parts = |name: &str| -> Vec<&str> { item[name].as_array().into_iter().flatten().filter_map(Value::as_str).collect() };
    let content = parts("content");
    if content.is_empty() { parts("summary").join("\n") } else { content.join("\n") }
}

/// A step's result goes to its step; a step that never announced itself is added first.
fn finish_step(item: &Value, log: &mut Transcript) {
    let Some(step) = step_of(item) else { return };
    let (id, act) = (step.id.clone(), step.act.clone());
    if !log.change(&id, |shown| shown.act = act) {
        log.call(step);
    }
    let status = text(item, "status");
    if status == "declined" || TOOL_REFUSED.contains(&text(&item["error"], "message")) {
        return log.deny(&id);
    }
    let failed = status == "failed" || item["success"] == false || item["exitCode"].as_i64().is_some_and(|code| code != 0);
    let said = match text(item, "type") {
        "mcpToolCall" => tool_text(item),
        "dynamicToolCall" => own_text(item),
        _ => text(item, "aggregatedOutput").to_string(),
    };
    log.result(&id, Outcome { text: said, failed });
}

/// What one of Triton Code's own tools answered; for questions, what was asked and answered.
/// When a question is left, the engine may give up on the call before the reply reaches it,
/// and then it reports no answer at all.
fn own_text(item: &Value) -> String {
    let parts = item["contentItems"].as_array().into_iter().flatten().filter_map(|part| part["text"].as_str());
    let said = parts.collect::<Vec<_>>().join("\n");
    if item["tool"] != ask::TOOL {
        return said;
    }
    if said.is_empty() && item["success"] != true {
        return ask::DECLINED.to_string();
    }
    ask::answered(&said).unwrap_or(said)
}

/// What the engine reports for a tool of an MCP server the user said no to.
const TOOL_REFUSED: [&str; 2] = ["user rejected MCP tool call", "user cancelled MCP tool call"];

/// What a tool of an MCP server answered: its text, or why it failed.
fn tool_text(item: &Value) -> String {
    let parts: Vec<&str> = item["result"]["content"].as_array().into_iter().flatten().filter_map(|part| part["text"].as_str()).collect();
    if parts.is_empty() { text(&item["error"], "message").to_string() } else { parts.join("\n") }
}

/// A tool of an MCP server as "server.tool", with what it is given when that is something.
fn tool_name(item: &Value) -> String {
    let given = item["arguments"].as_object().filter(|given| !given.is_empty()).map(|_| format!(" {}", item["arguments"]));
    format!("{}.{}{}", text(item, "server"), text(item, "tool"), given.unwrap_or_default())
}

/// The step an item stands for; `None` for items that are not steps, and for a
/// command the user typed, which the session shows itself.
fn step_of(item: &Value) -> Option<Step> {
    let id = item["id"].as_str()?;
    match text(item, "type") {
        "commandExecution" if item["source"] != "userShell" => Some(command_step(id, item)),
        "fileChange" => Some(Step::new(id, Act::Change(changes(item)), "")),
        "mcpToolCall" => Some(Step::new(id, Act::Tool { name: tool_name(item) }, "")),
        "webSearch" => Some(Step::new(id, Act::Web { query: text(item, "query").to_string() }, "")),
        "dynamicToolCall" => Some(own_step(id, item)),
        _ => None,
    }
}

/// A tool Triton Code answers itself: the one that asks the user, shown with the headers of its questions;
/// one of a team's, shown with whom it is about; or the one that starts a helper agent, shown with its
/// name, and its task as the step's command.
fn own_step(id: &str, item: &Value) -> Step {
    let (tool, given) = (text(item, "tool"), &item["arguments"]);
    if tool == ask::TOOL {
        return Step::new(id, Act::Ask, &ask::headers(given));
    }
    if is_tool(tool) {
        let about = given["name"].as_str().or(given["to"].as_str()).unwrap_or_default();
        return Step::new(id, Act::Tool { name: format!("{tool} {about}") }, "");
    }
    Step::new(id, Act::Agent { name: text(given, "agent").to_string() }, text(given, "task"))
}

/// A command is a look when the engine classified every part of it as reading,
/// searching or listing; the first part names it.
fn command_step(id: &str, item: &Value) -> Step {
    let empty = Vec::new();
    let actions = item["commandActions"].as_array().unwrap_or(&empty);
    let looks: Vec<Act> = actions.iter().filter_map(look_of).collect();
    let act = if !looks.is_empty() && looks.len() == actions.len() { looks[0].clone() } else { Act::Run };
    let command = match actions.as_slice() {
        [only] => text(only, "command").to_string(),
        _ => unwrap_command(text(item, "command")),
    };
    Step::new(id, act, &command)
}

fn look_of(action: &Value) -> Option<Act> {
    let path = text(action, "path").to_string();
    match text(action, "type") {
        "read" => Some(Act::Read { path }),
        "search" => Some(Act::Search { query: text(action, "query").to_string(), path }),
        "listFiles" => Some(Act::List { path }),
        _ => None,
    }
}

/// The files of a change the engine announces.
pub fn changes(item: &Value) -> Vec<FileChange> {
    let change = |change: &Value| {
        let kind = match text(&change["kind"], "type") {
            "add" => ChangeKind::Add,
            "delete" => ChangeKind::Delete,
            _ => ChangeKind::Update,
        };
        FileChange { path: text(change, "path").to_string(), kind, diff: text(change, "diff").to_string() }
    };
    item["changes"].as_array().into_iter().flatten().map(change).collect()
}

/// The engine runs a command through a shell: `/bin/zsh -lc 'ls'` is shown as `ls`.
pub fn unwrap_command(command: &str) -> String {
    let Some((shell, script)) = command.split_once(" -lc ").or_else(|| command.split_once(" -c ")) else {
        return command.to_string();
    };
    if shell.contains(' ') || !shell.ends_with("sh") {
        return command.to_string();
    }
    let inner = |quote: char| script.strip_prefix(quote).and_then(|rest| rest.strip_suffix(quote));
    if let Some(single) = inner('\'') {
        return single.replace("'\"'\"'", "'").replace("'\\''", "'");
    }
    match inner('"') {
        Some(double) => unescape(double),
        None => script.to_string(),
    }
}

/// Inside double quotes a backslash keeps the next character as it is.
fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        let escapes = character == '\\' && characters.peek().is_some_and(|next| "\"\\$`".contains(*next));
        out.push(if escapes { characters.next().unwrap_or(character) } else { character });
    }
    out
}

fn end_turn(turn: &Value, log: &mut Transcript, state: &mut FeedState) {
    log.end_answer();
    state.turn = None;
    state.failed = false;
    let took = turn["durationMs"].as_u64().unwrap_or(log.now.saturating_sub(state.started));
    match text(turn, "status") {
        "completed" if state.worked => log.end(&state.word, took, state.tokens.saturating_sub(state.tokens_before)),
        "completed" | "interrupted" => log.stop(),
        _ => fail_turn(turn, log, state),
    }
}

/// The failure in red, and under it what the engine said.
fn fail_turn(turn: &Value, log: &mut Transcript, state: &mut FeedState) {
    state.failed = true;
    log.stop();
    log.note("[error]", Some(Tone::Bad), false);
    let stated = turn["error"]["message"].as_str().map(str::to_string);
    if let Some(reason) = stated.or(state.problem.take()) {
        log.note(&reason, None, true);
    }
}
