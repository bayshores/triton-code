//! Putting text on the clipboard: the system's own command where there is one,
//! else the sequence that asks the terminal to do it.

use std::io::Write;
use std::process::{Command, Stdio};

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Bytes as base64 text, the form the terminal's clipboard sequence takes.
pub fn base64(bytes: &[u8]) -> String {
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let group = chunk.iter().fold(0u32, |all, byte| all << 8 | u32::from(*byte)) << (8 * (3 - chunk.len()));
        for place in 0..4 {
            let letter = LETTERS[(group >> (18 - 6 * place) & 63) as usize] as char;
            text.push(if place <= chunk.len() { letter } else { '=' });
        }
    }
    text
}

/// The sequence that asks the terminal to copy `text`.
pub fn terminal_copy(text: &str) -> String {
    format!("\u{1b}]52;c;{}\u{7}", base64(text.as_bytes()))
}

/// Copy `text`. `out` reaches the terminal, for when there is no system command.
pub fn copy_text(text: &str, out: &mut dyn Write) {
    if cfg!(target_os = "macos") && pipe_to("pbcopy", text) {
        return;
    }
    let _ = out.write_all(terminal_copy(text).as_bytes()).and_then(|()| out.flush());
}

/// Start a command and give it the text. False when it could not be started.
fn pipe_to(command: &str, text: &str) -> bool {
    let child = Command::new(command).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let Ok(mut child) = child else { return false };
    let written = child.stdin.take().is_some_and(|mut input| input.write_all(text.as_bytes()).is_ok());
    let exited = child.wait().is_ok_and(|status| status.success());
    written && exited
}
