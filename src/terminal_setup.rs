//! /terminal-setup: make Shift+Return start a new line in the terminal the person uses.
//!
//! Terminals that know the enhanced key codes report Shift+Return by themselves.
//! The terminal inside VS Code, Cursor and Windsurf does not, so a key binding is
//! added there that sends Escape then Return, which Triton Code reads as Alt+Return.

use std::path::PathBuf;

use crate::env::Env;

/// The editors built on VS Code, by the name of their settings folder.
const EDITORS: [&str; 5] = ["Code", "Code - Insiders", "Cursor", "Windsurf", "VSCodium"];

const BINDING: &str = "  {\n    \"key\": \"shift+enter\",\n    \"command\": \"workbench.action.terminal.sendSequence\",\n    \"args\": { \"text\": \"\\u001b\\r\" },\n    \"when\": \"terminalFocus\"\n  }";

const FALLBACK: &str = "Other keys that make a new line: Option+Return (Alt+Return), or type \\ then Return, or Ctrl+J.";

/// A `keybindings.json` text with the Shift+Return binding added; `None` when
/// it already binds Shift+Return, so a binding of the person's is never changed.
pub fn add_binding(text: &str) -> Option<String> {
    if text.contains("\"shift+enter\"") {
        return None;
    }
    let Some((open, close, last)) = array_bounds(text) else {
        return Some(format!("{text}[\n{BINDING}\n]\n"));
    };
    Some(match last {
        Some(last) => format!("{},\n{BINDING}{}", &text[..last + 1], &text[last + 1..]),
        None => format!("{}\n{BINDING}\n{}", &text[..open + 1], &text[close..]),
    })
}

fn skip_string(bytes: &[u8], at: usize) -> usize {
    let mut index = at + 1;
    while index < bytes.len() {
        if bytes[index] == b'\\' {
            index += 2;
        } else if bytes[index] == b'"' {
            return index + 1;
        } else {
            index += 1;
        }
    }
    bytes.len()
}

fn skip_non_code(bytes: &[u8], at: usize) -> Option<usize> {
    match (bytes[at], bytes.get(at + 1)) {
        (b'"', _) => Some(skip_string(bytes, at)),
        (b'/', Some(b'/')) => Some(bytes[at + 2..].iter().position(|byte| *byte == b'\n').map_or(bytes.len(), |n| at + 3 + n)),
        (b'/', Some(b'*')) => Some(bytes[at + 2..].windows(2).position(|pair| pair == b"*/").map_or(bytes.len(), |n| at + 4 + n)),
        _ => None,
    }
}

fn array_bounds(text: &str) -> Option<(usize, usize, Option<usize>)> {
    let (bytes, mut at) = (text.as_bytes(), 0);
    let (mut open, mut close) = (None, None);
    while at < bytes.len() {
        if let Some(next) = skip_non_code(bytes, at) {
            at = next;
            continue;
        }
        match bytes[at] {
            b'[' if open.is_none() => open = Some(at),
            b']' => close = Some(at),
            _ => {}
        }
        at += 1;
    }
    let (Some(open), Some(close)) = (open, close) else { return None };
    (close > open).then(|| (open, close, last_brace(&bytes[..close], open + 1)))
}

fn last_brace(bytes: &[u8], start: usize) -> Option<usize> {
    let (mut at, mut last) = (start, None);
    while at < bytes.len() {
        if let Some(next) = skip_non_code(bytes, at) {
            at = next;
            continue;
        }
        if bytes[at] == b'}' {
            last = Some(at);
        }
        at += 1;
    }
    last
}

/// The settings folders of the VS Code family that exist on this computer.
pub fn editor_folders(env: &Env) -> Vec<PathBuf> {
    let Some(base) = settings_base(env) else { return Vec::new() };
    EDITORS.iter().map(|name| base.join(name).join("User")).filter(|folder| folder.is_dir()).collect()
}

fn settings_base(env: &Env) -> Option<PathBuf> {
    if cfg!(windows) {
        return env.filled("APPDATA").map(PathBuf::from);
    }
    let home = PathBuf::from(env.home()?);
    if cfg!(target_os = "macos") {
        return Some(home.join("Library").join("Application Support"));
    }
    Some(env.filled("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from))
}

/// Set up the terminal and say what was done. `enhanced` is true when this
/// terminal already reports Shift+Return by itself.
pub fn setup_terminal(env: &Env, enhanced: bool) -> String {
    if enhanced {
        return "This terminal already makes a new line with Shift+Return. Nothing to set up.".to_string();
    }
    match env.get("TERM_PROGRAM").unwrap_or_default() {
        "vscode" => setup_editors(env),
        "Apple_Terminal" => "Apple's Terminal sends Shift+Return as a plain Return. Turn on Terminal > Settings > Profiles > Keyboard > \
                             \"Use Option as Meta key\", then Option+Return makes a new line. Or type \\ then Return."
            .to_string(),
        "iTerm.app" => format!("Update iTerm2 to 3.5 or later and start Triton Code again: Shift+Return then makes a new line. {FALLBACK}"),
        _ => format!("This terminal does not report Shift+Return. {FALLBACK}"),
    }
}

fn setup_editors(env: &Env) -> String {
    let folders = editor_folders(env);
    if folders.is_empty() {
        return format!("No VS Code, Cursor or Windsurf settings folder was found. {FALLBACK}");
    }
    let lines: Vec<String> = folders.iter().map(|folder| bind_in(&folder.join("keybindings.json"))).collect();
    format!("{}\nShift+Return makes a new line in the editor's terminal now.", lines.join("\n"))
}

fn bind_in(file: &std::path::Path) -> String {
    let shown = file.display();
    let old = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return format!("Could not read {shown}: {error}"),
    };
    let Some(new) = add_binding(&old) else {
        return format!("{shown} already binds Shift+Return; left as it is.");
    };
    if !old.is_empty() && std::fs::write(file.with_extension("json.bak"), &old).is_err() {
        return format!("Could not save a copy of {shown}; left as it is.");
    }
    match std::fs::write(file, new) {
        Ok(()) => format!("Added Shift+Return to {shown}."),
        Err(error) => format!("Could not write {shown}: {error}"),
    }
}
