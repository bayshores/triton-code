//! The gateway's own list of models, for `/model`. It is asked with `curl`,
//! which keeps an HTTP library out of the program.

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::Value;

/// The chat models in the gateway's answer, or why there are none to read.
pub fn chat_models(body: &str) -> Result<Vec<String>, String> {
    let answer: Value = serde_json::from_str(body).map_err(|_| "the gateway's answer was not a model list".to_string())?;
    if let Some(message) = answer["error"]["message"].as_str() {
        return Err(message.to_string());
    }
    let models = answer["data"].as_array().ok_or("the gateway's answer was not a model list")?;
    let chat = models.iter().filter(|model| model["mode"] == "chat");
    Ok(chat.filter_map(|model| model["id"].as_str()).map(str::to_string).collect())
}

/// Ask the gateway at `base_url`. The key goes to `curl` through its input, so
/// it never appears in the list of running programs.
pub fn fetch_models(base_url: &str, key: &str) -> Result<Vec<String>, String> {
    let url = format!("{base_url}/v1/models");
    let mut curl = Command::new("curl");
    curl.args(["-s", "--max-time", "15", "-H", "@-", &url]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = curl.spawn().map_err(|error| format!("curl could not be started: {error}"))?;
    if let Some(mut input) = child.stdin.take() {
        let _ = write!(input, "Authorization: Bearer {key}");
    }
    let output = child.wait_with_output().map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(format!("the gateway at {base_url} could not be reached"));
    }
    chat_models(&String::from_utf8_lossy(&output.stdout))
}
