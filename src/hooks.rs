//! Hooks: commands that a plugin has the engine run by itself at certain
//! moments of a conversation. The engine runs a hook only once it is trusted;
//! `/hooks` lists them, trusts one, or stops trusting one.

use serde_json::{Value, json};

use crate::paths::clip_end;

/// What a hook is, in one sentence.
const WHAT: &str = "A hook is a command that a plugin runs by itself at a certain moment, for example each time you send a message.";

/// How `/hooks` is used.
pub const USAGE: &str = "/hooks                    list the hooks
/hooks trust <number>     let one run
/hooks untrust <number>   stop it again
A hook is a command that a plugin runs by itself at a certain moment, for example each time you send a message.";

/// What a `/hooks` line asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookAsk {
    /// List the hooks.
    List,
    /// Let the hook with this number in the list run.
    Trust(usize),
    /// Stop the hook with this number in the list.
    Untrust(usize),
}

/// Whether the engine runs a hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    /// It runs.
    Trusted,
    /// It was never trusted: it does not run.
    Untrusted,
    /// It changed after it was trusted: it does not run.
    Changed,
    /// Whoever manages this computer set it: it runs, and it cannot be changed here.
    Managed,
}

/// A hook as the engine reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hook {
    /// What the engine calls it.
    pub key: String,
    /// The moment it runs at, as the engine names it: `userPromptSubmit`.
    pub event: String,
    /// What it runs.
    pub command: String,
    /// Where it comes from: a plugin's name, or the engine's word for the source.
    pub from: String,
    /// What the engine wants back to trust it as it is now.
    pub hash: String,
    /// Whether the engine runs it.
    pub trust: Trust,
}

/// Read what follows `/hooks`. The error is the text shown to the user.
pub fn parse_hooks(arg: &str) -> Result<HookAsk, String> {
    let words: Vec<&str> = arg.split_whitespace().collect();
    let number = |word: &str| word.parse::<usize>().ok().filter(|number| *number > 0).ok_or_else(|| USAGE.to_string());
    match words.as_slice() {
        [] | ["list"] => Ok(HookAsk::List),
        ["trust", word] => Ok(HookAsk::Trust(number(word)?)),
        ["untrust", word] => Ok(HookAsk::Untrust(number(word)?)),
        _ => Err(USAGE.to_string()),
    }
}

/// The hooks in the engine's answer to `hooks/list`, in the engine's order.
pub fn hooks_from(result: &Value) -> Vec<Hook> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let hook = |hook: &Value| {
        let trust = match hook["trustStatus"].as_str() {
            Some("trusted") => Trust::Trusted,
            Some("managed") => Trust::Managed,
            Some("modified") => Trust::Changed,
            _ => Trust::Untrusted,
        };
        let plugin = hook["pluginId"].as_str().map(|id| id.split('@').next().unwrap_or_default().to_string());
        let command = hook["command"].as_str().map_or_else(|| format!("(a {} hook)", text(&hook["handlerType"])), str::to_string);
        Hook {
            key: text(&hook["key"]),
            event: text(&hook["eventName"]),
            command,
            from: plugin.unwrap_or_else(|| text(&hook["source"])),
            hash: text(&hook["currentHash"]),
            trust,
        }
    };
    let entries = result["data"].as_array().into_iter().flatten();
    entries.flat_map(|entry| entry["hooks"].as_array().into_iter().flatten()).map(hook).collect()
}

/// The moment a hook runs at, in plain words.
pub fn when(event: &str) -> String {
    let words = match event {
        "userPromptSubmit" => "when you send a message",
        "preToolUse" => "before a tool runs",
        "postToolUse" => "after a tool ran",
        "permissionRequest" => "when an action asks first",
        "sessionStart" => "when a conversation starts",
        "sessionEnd" => "when a conversation ends",
        "stop" => "when the agent finishes a turn",
        "interrupt" => "when a turn is stopped",
        "preCompact" => "before the conversation is made shorter",
        "postCompact" => "after the conversation was made shorter",
        "preModelRequest" => "before the model is asked",
        "postModelRequest" => "after the model answered",
        "subagentStart" => "when a helper agent starts",
        "subagentStop" => "when a helper agent finishes",
        other => return format!("at {other}"),
    };
    words.to_string()
}

/// The list `/hooks` shows: each hook with its number, where it comes from,
/// when it runs, whether it runs, and its command; then how to change one.
pub fn hooks_text(hooks: &[Hook]) -> String {
    if hooks.is_empty() {
        return format!("No hooks. {WHAT}");
    }
    let state = |trust: Trust| match trust {
        Trust::Trusted => "runs",
        Trust::Untrusted => "does not run: not trusted",
        Trust::Changed => "does not run: changed since you trusted it",
        Trust::Managed => "runs: set by whoever manages this computer",
    };
    let from = hooks.iter().map(|hook| hook.from.chars().count()).max().unwrap_or(0);
    let row = |(index, hook): (usize, &Hook)| {
        let head = format!("  {}. {:<from$}   {}   {}", index + 1, hook.from, when(&hook.event), state(hook.trust));
        format!("{head}\n       {}", clip_end(&hook.command, 160))
    };
    let rows: Vec<String> = hooks.iter().enumerate().map(row).collect();
    let how = "Let one run: /hooks trust <number>     Stop one: /hooks untrust <number>";
    format!("Hooks\n{}\n{how}\n{WHAT}\nRead a hook's command before you trust it: it runs without asking.", rows.join("\n"))
}

/// The hook with this number in the list. The error is the text shown to the user.
pub fn pick_hook(hooks: &[Hook], number: usize) -> Result<&Hook, String> {
    let hook = number.checked_sub(1).and_then(|index| hooks.get(index)).ok_or_else(|| format!("No hook has the number {number}. /hooks lists them."))?;
    if hook.trust == Trust::Managed { Err(format!("Hook {number} is set by whoever manages this computer; it cannot be changed here.")) } else { Ok(hook) }
}

/// What is written to the engine's settings to trust a hook as it is now.
pub fn trust_write(hook: &Hook) -> Value {
    json!({ "keyPath": "hooks.state", "mergeStrategy": "upsert", "value": { hook.key.as_str(): { "trusted_hash": hook.hash } } })
}

/// What is written to the engine's settings to stop trusting a hook.
pub fn untrust_write(hook: &Hook) -> Value {
    let quoted = Value::from(hook.key.as_str());
    json!({ "keyPath": format!("hooks.state.{quoted}"), "mergeStrategy": "replace", "value": null })
}

/// What is said when a hook has run, from the engine's `hook/completed`
/// notice. Nothing for a hook that ran quietly.
pub fn hook_note(run: &Value) -> Option<String> {
    let loud = |entry: &&Value| entry["kind"] != "context";
    let said: Vec<&str> = run["entries"].as_array().into_iter().flatten().filter(loud).filter_map(|entry| entry["text"].as_str()).collect();
    let moment = when(run["eventName"].as_str().unwrap_or_default());
    let head = match run["status"].as_str() {
        Some("blocked") if run["eventName"] == "userPromptSubmit" => "A hook stopped your message; the model did not get it".to_string(),
        Some("blocked") => format!("A hook ({moment}) blocked this"),
        Some("failed") => format!("A hook ({moment}) failed"),
        Some("stopped") => format!("A hook ({moment}) stopped the turn"),
        _ if said.is_empty() => return None,
        _ => format!("A hook ({moment}) says"),
    };
    let text = if said.is_empty() { "it gave no reason".to_string() } else { clip_end(&said.join(" "), 300) };
    Some(format!("{head}: {text}\n/hooks lists the hooks."))
}
