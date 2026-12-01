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
    let (Some(open), Some(close)) = (text.find('['), text.rfind(']')) else {
        return Some(format!("{}[\n{BINDING}\n]\n", text));
    };
    let inside = &text[open + 1..close];
    Some(match inside.rfind('}') {
        Some(last) => format!("{},\n{BINDING}{}", &text[..open + 1 + last + 1], &text[open + 1 + last + 1..]),
        None => format!("{}\n{BINDING}\n{}", &text[..open + 1], &text[close..]),
    })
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
    let old = std::fs::read_to_string(file).unwrap_or_default();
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
