//! `/mcp login` and `/mcp logout`: the login in a browser that some MCP
//! servers want. The engine does the login and keeps what it gets; Triton
//! opens the address and says how it ended.

use serde_json::{Value, json};

use super::extend::Step;
use super::{Effect, Session};
use crate::browser::is_web;
use crate::protocol::Link;

/// How long the engine waits for the login in the browser, in seconds.
const LOGIN_SECONDS: u64 = 300;

/// MCP server startup failures and logout state kept across the session.
#[derive(Default)]
pub(crate) struct Servers {
    pub(crate) failed: Vec<String>,
    pub(crate) logging_out: bool,
}

/// True when the engine's reason says the server is a program on this computer, which has no login.
fn has_no_login(reason: &str) -> bool {
    reason.contains("only supported for streamable")
}

/// What is said when a login or logout is asked for a server that is a program on this computer.
fn no_login(name: &str) -> String {
    format!("{name} is a program on this computer. Only an MCP server on the web can have a login.")
}

impl Session {
    /// The engine refused a step of `/mcp` or `/plugins`. A login asked for a server that has none is said plainly.
    pub(crate) fn refused(&mut self, step: &Step, reason: &str) {
        if step.is_panel() && self.panels.open.is_some() {
            return self.panel_status(format!("{} failed: {reason}", step.what()), crate::theme::Tone::Bad);
        }
        match step {
            Step::LoginAsked { name } if has_no_login(reason) => self.say(&no_login(name)),
            _ => self.fail(step.what(), reason),
        }
    }

    /// /mcp login: ask the engine where to log in.
    pub(crate) fn login(&mut self, link: &mut dyn Link, name: &str) {
        let params = json!({ "name": name, "threadId": self.thread, "timeoutSecs": LOGIN_SECONDS });
        self.ask_engine(link, "mcpServer/oauth/login", params, Step::LoginAsked { name: name.to_string() });
    }

    /// The engine gave the address: open it for a person, and show it either way.
    pub(crate) fn login_address(&mut self, name: &str, result: &Value) {
        let address = result["authorizationUrl"].as_str().unwrap_or_default();
        if !is_web(address) {
            return self.say(&format!("The engine gave an address to log in to {name} that is not a web address; it is not opened:\n{address}"));
        }
        let wait = format!("The engine waits {} minutes for the login; /mcp login {name} starts again.", LOGIN_SECONDS / 60);
        if self.setup.live {
            self.effects.push(Effect::Open(address.to_string()));
            self.say(&format!("Your browser opens to log in to {name}. If it does not, open this address yourself:\n{address}\n{wait}"));
        } else {
            self.say(&format!("Open this address in a browser to log in to {name}:\n{address}\n{wait}"));
        }
    }

    /// The engine says a login ended: load the servers again and list them, or give the reason.
    pub(crate) fn login_ended(&mut self, link: &mut dyn Link, params: &Value) {
        let name = params["name"].as_str().unwrap_or_default().to_string();
        if params["success"] == true {
            self.servers.failed.retain(|failed| *failed != name);
            let done = format!("Logged in to the MCP server {name}.");
            return self.ask_engine(link, "config/mcpServer/reload", json!({}), Step::Loaded { done });
        }
        let reason = params["error"].as_str().unwrap_or("no reason was given");
        self.note(&format!("The login to the MCP server {name} did not finish: {reason}"));
    }

    /// /mcp logout: the engine's own command does it, so the interface runs it; lines typed meanwhile wait.
    pub(crate) fn logout(&mut self, name: &str) {
        self.servers.logging_out = true;
        self.effects.push(Effect::Logout(name.to_string()));
    }

    /// What the engine's logout command printed, or why it could not run.
    pub fn logged_out(&mut self, link: &mut dyn Link, name: &str, outcome: Result<String, String>) {
        self.servers.logging_out = false;
        match outcome {
            Ok(printed) if printed.contains("No OAuth credentials") => self.say(&format!("{name} was not logged in.")),
            Ok(_) => {
                let done = format!("Logged out of the MCP server {name}.");
                self.ask_engine(link, "config/mcpServer/reload", json!({}), Step::Loaded { done });
            }
            Err(reason) if has_no_login(&reason) => self.say(&no_login(name)),
            Err(reason) => self.fail("Logging out", &reason),
        }
        self.release(link);
    }
}
