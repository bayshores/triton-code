//! Runs the Codex engine as a child program and passes lines to and from it.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::config::{Config, KEY_NAME};
use crate::env::Env;
use crate::fault::Fault;
use crate::protocol::{Incoming, Link, initialize_params, notice_line, parse_incoming, reply_line, request_line};

/// The name Triton's gateway entry has in the engine's settings.
pub const PROVIDER: &str = "tritonai";

const MISSING: &str = "Triton Code needs the Codex engine. Install it with: npm install -g @openai/codex";

/// The program that runs the engine, and the arguments that come before the engine's own.
/// TRITON_CODEX_BIN names the program; TRITON_CODEX_ENTRY, when set, is a script that
/// program runs (the npm package starts the engine as `node codex.js`).
pub fn engine_program(env: &Env, windows: bool) -> (String, Vec<String>) {
    if let Some(program) = env.filled("TRITON_CODEX_BIN") {
        return (program.to_string(), env.filled("TRITON_CODEX_ENTRY").map(str::to_string).into_iter().collect());
    }
    match npm_entry(env).filter(|_| windows) {
        Some(script) => ("node".to_string(), vec![script]),
        None => ("codex".to_string(), Vec::new()),
    }
}

/// On Windows, npm installs the engine as `codex.cmd`, which cannot be started
/// like a program. This finds the script behind it: the first folder of PATH
/// that holds `codex.cmd` also holds `node_modules/@openai/codex/bin/codex.js`.
/// A folder with a real `codex.exe` earlier in PATH wins, and gives `None`.
pub fn npm_entry(env: &Env) -> Option<String> {
    let folders = env.filled("PATH").or(env.filled("Path"))?;
    for folder in std::env::split_paths(folders) {
        if folder.join("codex.exe").is_file() {
            return None;
        }
        let script = folder.join("node_modules").join("@openai").join("codex").join("bin").join("codex.js");
        if folder.join("codex.cmd").is_file() && script.is_file() {
            return Some(script.to_string_lossy().into_owned());
        }
    }
    None
}

/// The folder the engine keeps its own files in, inside Triton's home, so the
/// user's own Codex setup is never read or changed.
pub fn engine_home(config: &Config) -> PathBuf {
    config.home.join("codex")
}

/// True when a line from `engine.log` is a stack frame or footer rather than the cause.
fn is_log_noise(line: &str) -> bool {
    line.is_empty() || line == "^" || line.starts_with("at ") || line.starts_with("Node.js v") || line.starts_with("note: run with `RUST_BACKTRACE")
}

/// True when a line from `engine.log` states an error directly.
fn is_error_line(line: &str) -> bool {
    let head = line.split_whitespace().next().unwrap_or_default();
    let lower = head.to_ascii_lowercase();
    lower.ends_with("error:") || lower == "fatal:" || line.contains("panicked at ")
}

/// The last meaningful error line written to `engine.log`, if any.
pub fn last_engine_error(home: &Path) -> Option<String> {
    let text = fs::read_to_string(home.join("engine.log")).ok()?;
    let tail: Vec<&str> = text.lines().map(str::trim).filter(|line| !is_log_noise(line)).rev().take(40).collect();
    tail.iter().find(|line| is_error_line(line)).or_else(|| tail.first()).map(|line| (*line).to_string())
}

/// Where the engine keeps the logins of MCP servers: in a file in its own
/// folder. Its other choice, the system's keychain, is shared with the user's
/// own Codex, whose logins Triton must not read, replace or remove.
const LOGIN_STORE: &str = "mcp_oauth_credentials_store=\"file\"";

/// The engine's own tools for helper agents stay off: they refuse the gateway's
/// model names and their messages would mix into the conversation. Triton Code
/// has its own tool, `run_agent`.
const NO_ENGINE_HELPERS: &str = "agents.enabled=false";

/// The arguments of the engine's own command that forgets the login of the MCP server `name`.
pub fn logout_args(name: &str) -> Vec<String> {
    ["mcp", "logout", name, "-c", LOGIN_STORE].map(String::from).to_vec()
}

/// Forget the login of the MCP server `name`: what the engine's command printed, or why it failed.
pub fn log_out(config: &Config, env: &Env, name: &str) -> Result<String, String> {
    let (program, first) = engine_program(env, cfg!(windows));
    let ran = Command::new(program).args(first).args(logout_args(name)).env("CODEX_HOME", engine_home(config)).stdin(Stdio::null()).output();
    let output = ran.map_err(|error| format!("The engine's logout command could not start: {error}"))?;
    let last = |bytes: &[u8]| String::from_utf8_lossy(bytes).lines().rfind(|line| !line.trim().is_empty()).unwrap_or_default().trim().to_string();
    if output.status.success() { Ok(last(&output.stdout)) } else { Err(last(&output.stderr)) }
}

/// The arguments that start the engine pointed at the gateway. Nothing is
/// written to a settings file, and the key is named, not passed.
pub fn launch_args(config: &Config) -> Vec<String> {
    let quoted = |text: &str| Value::from(text).to_string();
    let address = quoted(&format!("{}/v1", config.base_url));
    let entry = format!("model_providers.{PROVIDER}={{name=\"TritonAI\", base_url={address}, env_key=\"{KEY_NAME}\", wire_api=\"responses\"}}");
    let provider = format!("model_provider=\"{PROVIDER}\"");
    let settings = [provider, format!("model={}", quoted(&config.model)), entry, LOGIN_STORE.to_string(), NO_ENGINE_HELPERS.to_string()];
    let mut args = vec!["app-server".to_string()];
    for setting in settings {
        args.extend(["-c".to_string(), setting]);
    }
    args
}

/// The running engine.
pub struct Engine {
    child: Child,
    /// None once it is closed, as the engine is left.
    input: Option<ChildStdin>,
    next_id: u64,
}

/// How long the engine may take to end by itself once its input is closed.
const LEAVE_WAIT: Duration = Duration::from_secs(1);

impl Engine {
    /// Start the engine and greet it. Every line it writes goes to `sink`, from
    /// another thread; `Incoming::Closed` is the last one.
    pub fn start(config: &Config, env: &Env, sink: impl Fn(Incoming) + Send + 'static) -> Result<Engine, Fault> {
        let home = engine_home(config);
        let failed = |error: std::io::Error| Fault::Config(format!("Cannot start the engine: {error}"));
        fs::create_dir_all(&home).map_err(failed)?;
        let log = File::create(config.home.join("engine.log")).map_err(failed)?;
        let (program, first) = engine_program(env, cfg!(windows));
        let mut child = Command::new(program)
            .args(first)
            .args(launch_args(config))
            .env("CODEX_HOME", &home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log)
            .spawn()
            .map_err(|error| if error.kind() == ErrorKind::NotFound { Fault::Config(MISSING.to_string()) } else { failed(error) })?;
        let (input, output) = (child.stdin.take(), child.stdout.take());
        let (Some(input), Some(output)) = (input, output) else {
            return Err(Fault::Config("Cannot start the engine: no pipe to it".to_string()));
        };
        thread::spawn(move || pump(BufReader::new(output), sink));
        let mut engine = Engine { child, input: Some(input), next_id: 1 };
        engine.request("initialize", initialize_params(env!("CARGO_PKG_VERSION")));
        engine.write(&notice_line("initialized"));
        Ok(engine)
    }

    fn write(&mut self, line: &str) {
        // A failed write means the engine is gone; the reader reports `Closed`.
        if let Some(input) = self.input.as_mut() {
            let _ = writeln!(input, "{line}").and_then(|()| input.flush());
        }
    }
}

/// Pass each line the engine writes to `sink`, then say it closed.
fn pump(output: impl BufRead, sink: impl Fn(Incoming)) {
    for line in output.lines().map_while(Result::ok) {
        if let Some(incoming) = parse_incoming(&line) {
            sink(incoming);
        }
    }
    sink(Incoming::Closed);
}

impl Link for Engine {
    fn request(&mut self, method: &str, params: Value) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.write(&request_line(id, method, params));
        id
    }

    fn reply(&mut self, id: &Value, result: Value) {
        self.write(&reply_line(id, result));
    }
}

impl Drop for Engine {
    /// Close the engine's input and give it a moment to end by itself: it then
    /// ends the background commands it runs, which a kill would leave running.
    fn drop(&mut self) {
        drop(self.input.take());
        let deadline = Instant::now() + LEAVE_WAIT;
        while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
