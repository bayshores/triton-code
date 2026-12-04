//! The house rules, checked: what every change to this repository must keep.

use std::path::Path;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
/// Source modules that hold only types or constants, so they have no test module of their own.
const UNTESTED: [&str; 2] = ["fault", "look"];
/// The longest a source file may be before it is split.
const MOST_LINES: usize = 600;
/// Folders in the repository root whose files are kept in git and checked by the house rules.
const KEPT_DIRS: [&str; 4] = ["src", "tests", "npm", ".github"];
/// Subfolders never walked by the house checks (build output, dependencies, local indexes).
const SKIPPED_DIRS: [&str; 5] = [".git", "target", ".und", "built", "node_modules"];

fn read(path: &str) -> String {
    std::fs::read_to_string(Path::new(ROOT).join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// Recursively collect relative file paths under `rel`, skipping generated and local folders.
fn walk_dir(base: &Path, rel: &str, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(base.join(rel)) else { return };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = format!("{rel}/{name}");
        let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if is_dir && path != "npm/out" && !SKIPPED_DIRS.contains(&name.as_str()) {
            walk_dir(base, &path, out);
        } else if !is_dir {
            out.push(path);
        }
    }
}

/// The files of the folders that are kept in git, as (path, text); files that are not text are left out.
fn tracked() -> Vec<(String, String)> {
    let root = Path::new(ROOT);
    let mut paths = Vec::new();
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            // In a git worktree `.git` is a file that names where the repository is; it is not kept in git.
            if name != ".git" && name != ".DS_Store" && entry.file_type().is_ok_and(|kind| kind.is_file()) {
                paths.push(name);
            }
        }
    }
    for dir in KEPT_DIRS {
        walk_dir(root, dir, &mut paths);
    }
    paths.sort();
    paths.into_iter().filter_map(|path| std::fs::read_to_string(root.join(&path)).ok().map(|text| (path, text))).collect()
}

/// The names after `prefix` at the start of a line: `pub mod x;` gives "x".
fn modules(text: &str, prefix: &str) -> Vec<String> {
    text.lines().filter_map(|line| line.strip_prefix(prefix)).map(|rest| rest.trim_end_matches(';').to_string()).collect()
}

/// True when `rest` starts with a made-up example username (`x` or `someone`) at a word boundary.
fn is_dummy_user(rest: &str) -> bool {
    let boundary = |after: &str| after.chars().next().is_none_or(|ch| !ch.is_ascii_alphanumeric() && ch != '_');
    rest.strip_prefix("someone").is_some_and(boundary) || rest.strip_prefix('x').is_some_and(boundary)
}

/// Refuse real home-folder paths for macOS, Linux, and Windows while allowing made-up examples.
fn check_home_paths(path: &str, text: &str) {
    let prefixes = [["/Us", "ers/"], ["/ho", "me/"], [r"C:\Us", r"ers\"]];
    let bytes = text.as_bytes();
    for pieces in prefixes {
        let prefix = pieces.concat();
        for (at, _) in text.match_indices(&prefix) {
            // Skip sub-paths where a Unix home prefix is not at the path root.
            if prefix.starts_with('/') && at > 0 && bytes[at - 1].is_ascii_alphanumeric() {
                continue;
            }
            assert!(is_dummy_user(&text[at + prefix.len()..]), "{path} names a real home folder");
        }
    }
}

/// True when a Cargo.toml section header (without brackets) is a dependency table.
fn is_dep_section(section: &str) -> bool {
    let parts: Vec<&str> = section.split('.').collect();
    let is_dep = |word: &str| matches!(word, "dependencies" | "dev-dependencies" | "build-dependencies");
    matches!(parts.as_slice(), [one] if is_dep(one)) || (parts.first() == Some(&"target") && parts.last().is_some_and(|last| is_dep(last)))
}

/// Dependency name declared via `[dependencies.<name>]` table syntax, if any.
fn dep_subtable_name(section: &str) -> Option<String> {
    let (parent, name) = section.rsplit_once('.')?;
    is_dep_section(parent).then(|| name.trim().to_string())
}

/// Every dependency declared anywhere in `Cargo.toml` across all dependency tables.
fn declared_dependencies(manifest: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut in_deps = false;
    for raw in manifest.lines() {
        let line = raw.split('#').next().unwrap_or_default().trim();
        if let Some(section) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            let section = section.trim();
            in_deps = is_dep_section(section);
            if let Some(name) = dep_subtable_name(section) {
                names.push(name);
            }
            continue;
        }
        if !in_deps {
            continue;
        }
        if let Some((name, _)) = line.split_once('=') {
            names.push(name.trim().to_string());
        }
    }
    names
}

#[test]
fn every_source_module_has_a_test_module() {
    let tested = modules(&read("tests/suite/main.rs"), "mod ");
    let missing: Vec<String> =
        modules(&read("src/lib.rs"), "pub mod ").into_iter().filter(|name| !tested.contains(name) && !UNTESTED.contains(&name.as_str())).collect();
    assert!(missing.is_empty(), "add tests/suite/<name>.rs and `mod <name>;` in tests/suite/main.rs for: {missing:?}");
}

#[test]
fn the_source_has_no_shortcuts() {
    // Written in two pieces, so this file does not contain what it looks for.
    let banned = [[".unw", "rap()"], ["#[al", "low("], ["#![al", "low("], ["to", "do!("], ["unimple", "mented!("], ["db", "g!("], ["TO", "DO"], ["FIX", "ME"]];
    for (path, text) in tracked().into_iter().filter(|(path, _)| path.starts_with("src/")) {
        for pieces in banned {
            let word = pieces.concat();
            assert!(!text.contains(&word), "{path} contains {word}: handle the case, or say why it cannot happen with expect(\"...\")");
        }
        let lines = text.lines().count();
        assert!(lines <= MOST_LINES, "{path} has {lines} lines; split it (at most {MOST_LINES})");
    }
}

#[test]
fn nothing_private_is_in_the_repository() {
    let personal = [["@gma", "il.com"], ["@uc", "sd.edu"], ["/private", "/tmp"], ["Co-Auth", "ored-By"], ["BEGIN ", "PRIVATE KEY"]];
    let tokens = [["sk-pr", "oj-"], ["sk-an", "t-"], ["gh", "p_"], ["gh", "o_"], ["github_", "pat_"], ["AK", "IA"]];
    for (path, text) in tracked() {
        for pieces in personal.into_iter().chain(tokens) {
            assert!(!text.contains(&pieces.concat()), "{path} contains {}", pieces.concat());
        }
        check_home_paths(&path, &text);
    }
}

#[test]
fn the_program_depends_on_two_libraries_only() {
    let names = declared_dependencies(&read("Cargo.toml"));
    assert_eq!(names, ["crossterm", "serde_json"], "a new library needs a reason: change this test in the same commit and say why in its message");
}

#[test]
fn the_changelog_has_a_section_for_the_current_version() {
    let manifest = read("Cargo.toml");
    let version = manifest.lines().find_map(|line| line.strip_prefix("version = \"")).and_then(|rest| rest.strip_suffix('"')).unwrap_or_default();
    let heading = format!("## {version}");
    let changelog = read("CHANGELOG.md");
    let mut section = changelog.lines().skip_while(|line| *line != heading).skip(1).take_while(|line| !line.starts_with("## "));
    assert!(!version.is_empty() && section.any(|line| line.starts_with("- ")), "CHANGELOG.md must have `{heading}` with at least one `- ` item");
}

#[test]
fn the_npm_package_names_the_engine_version_the_readme_names() {
    let manifest = read("npm/package.json");
    let version = manifest.split("\"@openai/codex\": \"").nth(1).and_then(|rest| rest.split('"').next()).unwrap_or_default();
    assert!(!version.is_empty() && read("README.md").contains(&format!("codex-cli {version}")), "README and npm/package.json name different engine versions");
    assert_eq!(version, triton_code::protocol::TESTED_ENGINE, "the program and npm/package.json name different engine versions");
    assert!(read("README.md").contains(triton_code::report::INSTALL), "the program and the README give different install commands");
}
