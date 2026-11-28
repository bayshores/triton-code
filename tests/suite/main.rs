//! All tests in one program, so the computer links once.

mod ansi;
mod args;
mod config;
mod engine;
mod markdown;
mod modes;
mod oneshot;
mod paths;
mod protocol;
mod theme;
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
