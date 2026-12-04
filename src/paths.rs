//! How paths and long text are shown on screen.

use std::path::Path;

use crate::look::CUT;

/// Relative to the working folder when inside it, else with ~ for the home folder.
pub fn display_path(path: &str, cwd: Option<&str>, home: &str) -> String {
    // "Has a root" and not "is absolute": on Windows `/work/a` has a root but no drive, and still counts.
    if !Path::new(path).has_root() {
        return path.to_string();
    }
    if let Some(inside) = cwd.filter(|cwd| !cwd.is_empty()).and_then(|cwd| Path::new(path).strip_prefix(cwd).ok()) {
        let inside = inside.to_string_lossy();
        return if inside.is_empty() { ".".to_string() } else { inside.into_owned() };
    }
    if home.is_empty() {
        return path.to_string();
    }
    match Path::new(path).strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Ok(rest) => format!("~/{}", rest.to_string_lossy()),
        Err(_) => path.to_string(),
    }
}

/// The home folder of the person running the program.
pub fn home_dir() -> String {
    std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default()
}

/// Windows gives a folder's real path as `\\?\C:\work`; many programs do not
/// take that form, so the plain `C:\work` is used. Other paths stay as they are.
pub fn plain_path(path: &str) -> &str {
    match path.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => rest,
        _ => path,
    }
}

/// The real form of a folder typed by the user: found from `cwd`, or from `home`
/// when it starts with `~`. The error says, in words, why it is not a folder.
pub fn real_folder(asked: &str, cwd: &str, home: &str) -> Result<String, String> {
    let typed = if asked == "~" {
        Path::new(home).to_path_buf()
    } else if let Some(rest) = asked.strip_prefix("~/").or_else(|| asked.strip_prefix("~\\")) {
        Path::new(home).join(rest.trim_start_matches(['/', '\\']))
    } else {
        Path::new(cwd).join(asked)
    };
    let real = std::fs::canonicalize(&typed).map_err(|_| format!("There is no folder {asked}."))?;
    if !real.is_dir() {
        return Err(format!("{asked} is a file, not a folder."));
    }
    Ok(plain_path(&real.to_string_lossy()).to_string())
}

fn length(text: &str) -> usize {
    text.chars().count()
}

/// Cut long text at the end, marking the cut.
pub fn clip_end(text: &str, max: usize) -> String {
    if length(text) <= max {
        return text.to_string();
    }
    text.chars().take(max.saturating_sub(1)).collect::<String>() + CUT
}

/// Cut a long path at the front, so the file name at the end is never lost.
pub fn clip_start(text: &str, max: usize) -> String {
    let size = length(text);
    if size <= max {
        return text.to_string();
    }
    CUT.to_string() + &text.chars().skip(size + 1 - max).collect::<String>()
}

/// Cut a long folder path at the front between folder names: "/…/last/two".
pub fn clip_folder(path: &str, max: usize) -> String {
    if length(path) <= max {
        return path.to_string();
    }
    let parts: Vec<&str> = path.split('/').collect();
    let tail = |from: usize| format!("/{CUT}/{}", parts[from..].join("/"));
    let mut kept = parts.len() - 1;
    while kept > 1 && length(&tail(kept - 1)) <= max {
        kept -= 1;
    }
    let short = tail(kept);
    if length(&short) <= max { short } else { clip_start(path, max) }
}
