//! The git branch of a folder, read from the files git keeps; no command is run.

use std::fs;
use std::path::{Path, PathBuf};

/// The branch the folder is on, a short commit id when on none, or "" outside a repository.
pub fn git_branch(cwd: &Path) -> String {
    let head = git_dir(cwd).and_then(|dir| fs::read_to_string(dir.join("HEAD")).ok()).unwrap_or_default();
    let head = head.trim();
    match head.strip_prefix("ref: refs/heads/") {
        Some(branch) => branch.to_string(),
        None => head.chars().take(7).collect(),
    }
}

/// The folder holding HEAD: `.git` here or in a parent. In a worktree `.git` is a file that names it.
fn git_dir(from: &Path) -> Option<PathBuf> {
    let dir = from.ancestors().find(|dir| dir.join(".git").exists())?;
    let dot = dir.join(".git");
    if dot.is_dir() {
        return Some(dot);
    }
    let text = fs::read_to_string(&dot).ok()?;
    let named = text.lines().find_map(|line| line.strip_prefix("gitdir: "))?;
    Some(dir.join(named.trim()))
}
