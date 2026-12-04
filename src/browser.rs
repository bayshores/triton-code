//! Opening a web address in the user's browser, for a login an MCP server
//! wants. Only web addresses are opened: an address comes from a server, and
//! it is handed to a program of this computer.

use std::process::{Command, Stdio};

use crate::env::Env;

/// True for an address a browser opens: it starts with `http://` or
/// `https://`, has something after that, and holds no space, control, or unsafe URI character.
pub fn is_web(address: &str) -> bool {
    let rest = address.strip_prefix("https://").or_else(|| address.strip_prefix("http://"));
    let bad = |character: char| character.is_whitespace() || character.is_control() || matches!(character, '"' | '<' | '>' | '`' | '\\');
    rest.is_some_and(|rest| !rest.is_empty()) && !address.chars().any(bad)
}

/// The program that opens `address` on this kind of `system` ("macos",
/// "windows", anything else), and its arguments. The variable BROWSER names
/// another program.
pub fn opener(env: &Env, system: &str, address: &str) -> (String, Vec<String>) {
    let address = address.to_string();
    match (env.filled("BROWSER").map(str::trim).filter(|program| !program.is_empty()), system) {
        (Some(program), _) => (program.to_string(), vec![address]),
        (None, "macos") => ("open".to_string(), vec![address]),
        (None, "windows") => ("rundll32".to_string(), vec!["url.dll,FileProtocolHandler".to_string(), address]),
        (None, _) => ("xdg-open".to_string(), vec![address]),
    }
}

/// Open `address` in the browser. False when it is not a web address or no
/// program could be started; the address is shown to the user either way.
pub fn open_address(env: &Env, address: &str) -> bool {
    if !is_web(address) {
        return false;
    }
    let (program, arguments) = opener(env, std::env::consts::OS, address);
    let started = Command::new(program).args(arguments).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let Ok(mut child) = started else { return false };
    // Wait for it on a thread of its own, so the program that opened the browser does not linger.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    true
}
