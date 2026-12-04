//! What Triton says to the Codex engine: the lines it writes, and how the lines
//! it reads are told apart. One JSON message per line, in both directions.

use serde_json::{Value, json};

use crate::args::Mode;
use crate::modes::{Sandbox, engine_mode};

/// One line from the engine.
#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    /// The answer to a request Triton sent.
    Answer {
        /// The id of Triton's request.
        id: u64,
        /// The result, or the engine's error text.
        outcome: Result<Value, String>,
    },
    /// The engine asks Triton something and waits: an approval or a question.
    Ask {
        /// The id to answer with.
        id: Value,
        /// What is asked, for example `item/commandExecution/requestApproval`.
        method: String,
        /// The details.
        params: Value,
    },
    /// The engine reports something and does not wait.
    Notice {
        /// What happened, for example `item/completed`.
        method: String,
        /// The details.
        params: Value,
    },
    /// The engine's output ended.
    Closed,
}

/// Something Triton can send requests and answers through.
pub trait Link {
    /// Send a request; the returned id comes back in the engine's `Answer`.
    fn request(&mut self, method: &str, params: Value) -> u64;
    /// Answer something the engine asked.
    fn reply(&mut self, id: &Value, result: Value);
}

/// Read one line; `None` when it is not a message.
pub fn parse_incoming(line: &str) -> Option<Incoming> {
    let mut message: Value = serde_json::from_str(line).ok()?;
    let params = message.get_mut("params").map(Value::take).unwrap_or(Value::Null);
    let method = message.get("method").and_then(Value::as_str).map(str::to_string);
    let id = message.get("id").filter(|value| !value.is_null()).cloned();
    match (method, id) {
        (Some(method), Some(id)) => Some(Incoming::Ask { id, method, params }),
        (Some(method), None) => Some(Incoming::Notice { method, params }),
        (None, Some(id)) => Some(Incoming::Answer { id: id.as_u64()?, outcome: outcome(&mut message) }),
        (None, None) => None,
    }
}

fn outcome(message: &mut Value) -> Result<Value, String> {
    if let Some(error) = message.get("error").filter(|value| !value.is_null()) {
        let text = error.get("message").and_then(Value::as_str).unwrap_or("the engine reported an error");
        return Err(text.to_string());
    }
    Ok(message.get_mut("result").map(Value::take).unwrap_or(Value::Null))
}

/// The line for a request.
pub fn request_line(id: u64, method: &str, params: Value) -> String {
    json!({ "id": id, "method": method, "params": params }).to_string()
}

/// The line that answers something the engine asked.
pub fn reply_line(id: &Value, result: Value) -> String {
    json!({ "id": id, "result": result }).to_string()
}

/// What refuses a question of the engine that is not put to the user. Each kind
/// of question wants its own answer.
pub fn refusal(method: &str) -> Value {
    match method {
        "mcpServer/elicitation/request" => json!({ "action": "decline" }),
        _ if method.ends_with("requestUserInput") => json!({ "answers": {} }),
        _ => json!({ "decision": "decline" }),
    }
}

/// The line for a notice without details.
pub fn notice_line(method: &str) -> String {
    json!({ "method": method }).to_string()
}

/// The version of the Codex engine Triton Code is tested with. The npm package brings exactly this one.
pub const TESTED_ENGINE: &str = "0.169.0";

/// The engine's version, from its answer to the first request: it stands after the caller's name, as in `triton-code/0.169.0 (...)`.
pub fn engine_version(greeting: &Value) -> Option<String> {
    let agent = greeting["userAgent"].as_str()?;
    let version = agent.split_whitespace().next()?.split_once('/')?.1;
    Some(version.to_string()).filter(|version| version.starts_with(|first: char| first.is_ascii_digit()))
}

/// The first request: who is calling. The experimental part of the protocol
/// carries plan mode and the question dialog.
pub fn initialize_params(version: &str) -> Value {
    json!({
        "clientInfo": { "name": "triton-code", "title": "Triton Code", "version": version },
        "capabilities": { "experimentalApi": true },
    })
}

fn approval_policy(mode: Mode) -> &'static str {
    if engine_mode(mode).asks { "on-request" } else { "never" }
}

fn reviewer(mode: Mode) -> &'static str {
    if engine_mode(mode).reviewed { "auto_review" } else { "user" }
}

/// Start a conversation in `cwd` under `mode`; `instructions` are Triton's own
/// words to the model, added to the engine's.
pub fn thread_start(cwd: &str, mode: Mode, instructions: &str) -> Value {
    let sandbox = match engine_mode(mode).sandbox {
        Sandbox::ReadOnly => "read-only",
        Sandbox::Workspace => "workspace-write",
        Sandbox::Open => "danger-full-access",
    };
    json!({
        "cwd": cwd,
        "sandbox": sandbox,
        "approvalPolicy": approval_policy(mode),
        "approvalsReviewer": reviewer(mode),
        "developerInstructions": instructions,
    })
}

/// The sandbox `mode` puts commands in, as a turn or a command of its own sends it.
pub fn sandbox_policy(mode: Mode) -> Value {
    match engine_mode(mode).sandbox {
        Sandbox::ReadOnly => json!({ "type": "readOnly", "networkAccess": false }),
        Sandbox::Workspace => json!({
            "type": "workspaceWrite", "writableRoots": [], "networkAccess": false,
            "excludeSlashTmp": false, "excludeTmpdirEnvVar": false,
        }),
        Sandbox::Open => json!({ "type": "dangerFullAccess" }),
    }
}

/// What tells the model about the more folders it may work in; the folders follow it.
pub const FOLDERS_NOTE: &str = "Note from Triton Code: besides the working folder, you may also read and write files in these folders:";

/// Let a turn write in more folders. A `workspaceWrite` sandbox gets them as writable
/// roots; a read-only one asks before any change, and full access fences nothing. With
/// `tell`, the model is told about them in a second part of the message.
pub fn add_folders(params: &mut Value, folders: &[String], tell: bool) {
    if folders.is_empty() {
        return;
    }
    if params["sandboxPolicy"]["type"] == "workspaceWrite" {
        params["sandboxPolicy"]["writableRoots"] = json!(folders);
    }
    if tell {
        let note = json!({ "type": "text", "text": format!("{FOLDERS_NOTE} {}", folders.join(", ")), "text_elements": [] });
        params["input"].as_array_mut().into_iter().for_each(|items| items.push(note.clone()));
    }
}

/// Send a message. The mode, the model and the effort travel with every turn,
/// because the engine keeps a turn's settings for the turns after it. No effort
/// is sent as none, which also takes back the effort of an earlier turn.
pub fn turn_start(thread: &str, text: &str, mode: Mode, model: &str, effort: Option<&str>) -> Value {
    let kind = if engine_mode(mode).plan { "plan" } else { "default" };
    json!({
        "threadId": thread,
        "input": [{ "type": "text", "text": text, "text_elements": [] }],
        "model": model,
        "approvalPolicy": approval_policy(mode),
        "approvalsReviewer": reviewer(mode),
        "sandboxPolicy": sandbox_policy(mode),
        "collaborationMode": {
            "mode": kind,
            "settings": { "model": model, "developer_instructions": null, "reasoning_effort": effort },
        },
    })
}
