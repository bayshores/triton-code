//! Ctrl+G: the message is written in the person's own text editor. The text goes
//! to a file in Triton's home, the editor runs on it, and what the file holds
//! afterwards comes back. Handing the terminal over is the caller's part.

use std::path::Path;
use std::process::Command;

use crate::env::Env;

/// The editor to run: `$VISUAL`, else `$EDITOR`, else vi (notepad on Windows).
pub fn editor_command(env: &Env, windows: bool) -> String {
    let fallback = if windows { "notepad" } else { "vi" };
    env.filled("VISUAL").or(env.filled("EDITOR")).unwrap_or(fallback).trim().to_string()
}

/// The text without one line break at its end, which editors add when they save.
pub fn without_last_newline(text: &str) -> &str {
    let text = text.strip_suffix('\n').unwrap_or(text);
    text.strip_suffix('\r').unwrap_or(text)
}

/// Write `text` to a file in `home`, run the editor on it and wait, then return
/// what the file holds. The file is removed afterwards. An editor that cannot
/// start or ends with an error gives the reason instead.
pub fn edit_outside(home: &Path, text: &str, env: &Env, windows: bool) -> Result<String, String> {
    let path = home.join(format!("message-{}.md", std::process::id()));
    std::fs::write(&path, text).map_err(|error| format!("Could not write {}: {error}", path.display()))?;
    let outcome = run_editor(&editor_command(env, windows), &path);
    let written = outcome.and_then(|()| std::fs::read_to_string(&path).map_err(|error| format!("Could not read {}: {error}", path.display())));
    let _ = std::fs::remove_file(&path);
    written.map(|text| without_last_newline(&text).to_string())
}

/// Run `command` (a program, maybe with its own words such as `code --wait`) on the file, and wait.
fn run_editor(command: &str, path: &Path) -> Result<(), String> {
    let mut words = command.split_whitespace();
    let program = words.next().unwrap_or("vi");
    let status = Command::new(program).args(words).arg(path).status().map_err(|error| format!("Could not start the editor {program}: {error}"))?;
    if status.success() { Ok(()) } else { Err(format!("The editor {program} ended with an error; the input is unchanged")) }
}
