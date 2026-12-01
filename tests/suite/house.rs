//! The house rules, checked: what every change to this repository must keep.

use std::path::Path;

use triton_code::files::list_files;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
/// Source modules that hold only types or constants, so they have no test module of their own.
const UNTESTED: [&str; 2] = ["fault", "look"];
/// The longest a source file may be before it is split.
const MOST_LINES: usize = 600;

fn read(path: &str) -> String {
    std::fs::read_to_string(Path::new(ROOT).join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The files of the folders that are kept in git, as (path, text); files that are not text are left out.
fn tracked() -> Vec<(String, String)> {
    // In a git worktree `.git` is a file that names where the repository is; it is not kept in git.
    let kept =
        |path: &String| ["src/", "tests/", "npm/bin/", ".github/"].iter().any(|folder| path.starts_with(folder)) || (!path.contains('/') && path != ".git");
    let files = list_files(Path::new(ROOT), 5_000).into_iter().filter(kept).filter(|path| !path.starts_with("npm/out"));
    files.filter_map(|path| std::fs::read_to_string(Path::new(ROOT).join(&path)).ok().map(|text| (path, text))).collect()
}

/// The names after `prefix` at the start of a line: `pub mod x;` gives "x".
fn modules(text: &str, prefix: &str) -> Vec<String> {
    text.lines().filter_map(|line| line.strip_prefix(prefix)).map(|rest| rest.trim_end_matches(';').to_string()).collect()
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
    let private = [["@gma", "il.com"], ["/private", "/tmp"], ["Co-Auth", "ored-By"], ["BEGIN ", "PRIVATE KEY"]];
    let home = ["/Us", "ers/"].concat();
    for (path, text) in tracked() {
        for pieces in private {
            assert!(!text.contains(&pieces.concat()), "{path} contains {}", pieces.concat());
        }
        // A home folder in an example is a made-up one: /Users/x or /Users/someone.
        for (at, _) in text.match_indices(&home) {
            let rest = &text[at + home.len()..];
            assert!(rest.starts_with('x') || rest.starts_with("someone"), "{path} names a real home folder");
        }
    }
}

#[test]
fn the_program_depends_on_two_libraries_only() {
    let manifest = read("Cargo.toml");
    let section = manifest.split("[dependencies]").nth(1).and_then(|rest| rest.split("\n[").next()).unwrap_or_default();
    let names: Vec<&str> = section.lines().filter_map(|line| line.split_once(" = ")).map(|(name, _)| name).collect();
    assert_eq!(names, ["crossterm", "serde_json"], "a new library needs a reason: change this test in the same commit and say why in its message");
}

#[test]
fn the_npm_package_names_the_engine_version_the_readme_names() {
    let manifest = read("npm/package.json");
    let version = manifest.split("\"@openai/codex\": \"").nth(1).and_then(|rest| rest.split('"').next()).unwrap_or_default();
    assert!(!version.is_empty() && read("README.md").contains(&format!("codex-cli {version}")), "README and npm/package.json name different engine versions");
    assert_eq!(version, triton_code::protocol::TESTED_ENGINE, "the program and npm/package.json name different engine versions");
    assert!(read("README.md").contains(triton_code::report::INSTALL), "the program and the README give different install commands");
}
