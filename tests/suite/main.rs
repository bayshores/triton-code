//! All tests in one program, so the computer links once.

mod agent_bar;
mod agent_view;
mod agents;
mod ansi;
mod approval;
mod args;
mod ask;
mod ask_view;
mod asking;
mod background;
mod branch;
mod browser;
mod clipboard;
mod clock;
mod commands;
mod config;
mod custom;
mod dialog;
mod dock;
mod editor;
mod engine;
mod env;
mod extend;
mod feed;
mod files;
mod fill;
mod folders;
mod form;
mod full;
mod helpers;
mod hints;
mod hooks;
mod house;
mod images;
mod inputlog;
mod jobs;
mod keys;
mod levels;
mod login;
mod markdown;
mod models;
mod modes;
mod naming;
mod notify;
mod oneshot;
mod outcome;
mod outside;
mod pager;
mod panel;
mod panel_view;
mod paths;
mod pictures;
mod plain;
mod planning;
mod plugins;
mod pointer;
mod printer;
mod protocol;
mod report;
mod review;
mod rewind;
mod rewinding;
mod rows;
mod screen;
mod search;
mod servers;
mod session;
mod statusline;
mod table;
mod team;
mod teams;
mod terminal_setup;
mod theme;
mod transcript;
mod tui;
mod update;
mod view;
mod vim;
mod width;
mod words;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;
use triton_code::protocol::Link;

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A new empty folder that only this test uses.
pub fn temp_dir(name: &str) -> PathBuf {
    let unique = format!("triton-test-{}-{}-{name}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    let dir = std::env::temp_dir().join(unique);
    std::fs::create_dir_all(&dir).expect("a temporary folder");
    dir
}

/// The notices of a recorded conversation, as (method, params).
pub fn recorded(name: &str) -> Vec<(String, Value)> {
    let path = format!("{}/tests/fixtures/{name}.jsonl", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(path).expect("a recording");
    let message = |line: &str| -> (String, Value) {
        let message: Value = serde_json::from_str(line).expect("a message");
        (message["method"].as_str().unwrap_or_default().to_string(), message["params"].clone())
    };
    text.lines().map(message).collect()
}

/// An engine that only records what it is sent.
#[derive(Default)]
pub struct FakeLink {
    /// Every request: its method and its details.
    pub requests: Vec<(String, Value)>,
    /// Every answer: the id it answers and the result.
    pub replies: Vec<(Value, Value)>,
}

impl Link for FakeLink {
    fn request(&mut self, method: &str, params: Value) -> u64 {
        self.requests.push((method.to_string(), params));
        self.requests.len() as u64
    }

    fn reply(&mut self, id: &Value, result: Value) {
        self.replies.push((id.clone(), result));
    }
}

fn run_bin(args: &[&str], strip_key: bool) -> (Option<i32>, String) {
    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_triton-code"));
    cmd.args(args).stdin(std::process::Stdio::null());
    if strip_key {
        cmd.env_remove("TRITONAI_API_KEY");
    }
    let output = cmd.output().expect("triton-code binary ran");
    let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    (output.status.code(), text)
}

#[test]
fn the_binary_answers_help_and_version_and_rejects_bad_flags_or_missing_key() {
    let (code, help) = run_bin(&["--help"], false);
    assert_eq!(code, Some(0));
    assert!(help.contains("Usage: triton-code") && help.contains("Unofficial."), "{help}");
    let (code, version) = run_bin(&["--version"], false);
    assert_eq!(code, Some(0));
    assert!(version.contains(&format!("triton-code {}", env!("CARGO_PKG_VERSION"))), "{version}");
    let (code, bad) = run_bin(&["--no-such-flag"], false);
    assert_eq!(code, Some(1));
    assert!(bad.contains("Unknown flag: --no-such-flag"), "{bad}");
    let (code, missing) = run_bin(&[], true);
    assert_eq!(code, Some(1));
    assert!(missing.contains("TRITONAI_API_KEY"), "{missing}");
}

#[cfg(unix)]
#[test]
fn a_crashing_engine_on_startup_prints_its_log_error_and_exits_nonzero() {
    let home = temp_dir("bin-engine-crash");
    let script = home.join("crash.sh");
    let body = "#!/bin/sh\necho 'Error: Missing optional dependency @openai/codex-darwin-arm64.' >&2\necho 'Node.js v22.14.0' >&2\nexit 1\n";
    std::fs::write(&script, body).expect("crash script");
    for args in [&["--plain"][..], &["-p", "hi"][..]] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_triton-code"))
            .args(args)
            .stdin(std::process::Stdio::null())
            .env("TRITONAI_API_KEY", "made-up")
            .env("TRITON_CODE_HOME", &home)
            .env("TRITON_CODE_DISABLE_AUTOUPDATE", "1")
            .env("TRITON_CODEX_BIN", "sh")
            .env("TRITON_CODEX_ENTRY", &script)
            .output()
            .expect("triton-code ran");
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert_eq!(out.status.code(), Some(1), "{args:?}: {text}");
        assert!(text.contains("Error: Missing optional dependency @openai/codex-darwin-arm64."), "{args:?}: {text}");
    }
}
