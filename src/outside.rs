//! Ctrl+G: the message is written in the person's own text editor. The text goes
//! to a file in Triton's home, the editor runs on it, and what the file holds
//! afterwards comes back. Handing the terminal over is the caller's part.

use std::path::Path;
use std::process::Command;

use crate::env::Env;

/// The editor to run: `$VISUAL`, else `$EDITOR`, else vi (notepad on Windows).
pub fn editor_command(env: &Env, windows: bool) -> String {
    let fallback = if windows { "notepad" } else { "vi" };
    let trimmed = |name: &str| env.filled(name).map(str::trim).filter(|value| !value.is_empty());
    trimmed("VISUAL").or_else(|| trimmed("EDITOR")).unwrap_or(fallback).to_string()
}

/// Split an editor command into program and arguments, keeping quoted parts whole.
pub fn split_command(command: &str, windows: bool) -> Vec<String> {
    let (mut words, mut word, mut quote, mut chars) = (Vec::new(), String::new(), None, command.chars());
    while let Some(character) = chars.next() {
        match (character, quote) {
            ('\\', None) if !windows => word.extend(chars.next()),
            ('\'' | '"', None) => quote = Some(character),
            (_, Some(open)) if character == open => quote = None,
            (_, None) if character.is_whitespace() => words.extend((!word.is_empty()).then(|| std::mem::take(&mut word))),
            _ => word.push(character),
        }
    }
    words.extend((!word.is_empty()).then_some(word));
    words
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
    let outcome = run_editor(&editor_command(env, windows), &path, windows);
    let written = outcome.and_then(|()| std::fs::read_to_string(&path).map_err(|error| format!("Could not read {}: {error}", path.display())));
    let _ = std::fs::remove_file(&path);
    written.map(|text| without_last_newline(&text).to_string())
}

/// Run `command` (a program, maybe with its own words such as `code --wait`) on the file, and wait.
fn run_editor(command: &str, path: &Path, windows: bool) -> Result<(), String> {
    let words = split_command(command, windows);
    let fallback = if windows { "notepad" } else { "vi" };
    let (program, args) = words.split_first().map_or((fallback, &[][..]), |(first, rest)| (first.as_str(), rest));
    let status = Command::new(program).args(args).arg(path).status().map_err(|error| format!("Could not start the editor {program}: {error}"))?;
    if status.success() { Ok(()) } else { Err(format!("The editor {program} ended with an error; the input is unchanged")) }
}
