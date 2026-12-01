//! Updates: the check, the background install, the line under the input and the notes.

use std::cell::Cell;

use serde_json::json;
use triton_code::config::Settings;
use triton_code::env::Env;
use triton_code::theme::Tone;
use triton_code::update::{
    Found, Install, Release, check, footer_text, how_installed, installs_itself, is_newer, note_points, notes_to_show, read_release, read_state,
    release_notes_text, update_lines, write_state,
};

use crate::temp_dir;

fn release(version: &str) -> Release {
    Release { version: version.to_string(), notes: vec!["one".to_string(), "two".to_string()] }
}

#[test]
fn a_later_version_is_newer() {
    assert!(is_newer("0.7.0", "0.6.0"));
    assert!(is_newer("v0.10.0", "0.9.3"));
    assert!(is_newer("1.0.0", "0.99.99"));
    assert!(!is_newer("0.6.0", "0.6.0"));
    assert!(!is_newer("0.5.9", "0.6.0"));
    assert!(!is_newer("nightly", "0.6.0"));
}

#[test]
fn the_release_page_answer_gives_the_version_and_the_points() {
    let answer = json!({ "tag_name": "v0.7.0", "body": "Fixes:\n- updates install themselves\n* notes after an update\nInstall or update: `npm ...`" });
    let found = read_release(&answer.to_string()).expect("a release");
    assert_eq!(found.version, "0.7.0");
    assert_eq!(found.notes, ["updates install themselves", "notes after an update"]);
    assert_eq!(read_release("{\"message\": \"Not Found\"}"), None);
    assert_eq!(read_release("not json"), None);
}

#[test]
fn the_install_line_is_not_a_point() {
    assert_eq!(note_points("- Install or update: npm install -g x\n- real"), ["real"]);
}

#[test]
fn the_npm_start_script_marks_an_npm_install() {
    assert_eq!(how_installed(&Env::of(&[("TRITON_CODE_INSTALL", "npm")])), Install::Npm);
    assert_eq!(how_installed(&Env::of(&[])), Install::Source);
}

#[test]
fn only_an_npm_install_off_windows_installs_itself_unless_turned_off() {
    let npm = Env::of(&[("TRITON_CODE_INSTALL", "npm")]);
    let none = Settings::new();
    assert!(installs_itself(&npm, &none, false));
    assert!(!installs_itself(&npm, &none, true));
    assert!(!installs_itself(&Env::of(&[]), &none, false));
    assert!(!installs_itself(&Env::of(&[("TRITON_CODE_INSTALL", "npm"), ("TRITON_CODE_DISABLE_AUTOUPDATE", "1")]), &none, false));
    let off = json!({ "autoUpdates": false }).as_object().expect("an object").clone();
    assert!(!installs_itself(&npm, &off, false));
}

#[test]
fn a_newer_release_is_installed_once() {
    let home = temp_dir("update-install");
    let installs = Cell::new(0);
    let install = |_: &str| {
        installs.set(installs.get() + 1);
        Ok(())
    };
    let fetch = || Some(release("0.7.0"));
    assert_eq!(check(&home, "0.6.0", 1, &fetch, Some(&install)), Found::Installed("0.7.0".to_string()));
    assert_eq!(check(&home, "0.6.0", 2, &fetch, Some(&install)), Found::Installed("0.7.0".to_string()));
    assert_eq!(installs.get(), 1);
    assert_eq!(read_state(&home)["installed"], "0.7.0");
}

#[test]
fn without_an_install_a_newer_release_is_only_told() {
    let home = temp_dir("update-told");
    assert_eq!(check(&home, "0.6.0", 1, &|| Some(release("0.7.0")), None), Found::Available("0.7.0".to_string()));
}

#[test]
fn a_failed_install_is_told() {
    let home = temp_dir("update-failed");
    let install = |_: &str| Err("no npm".to_string());
    assert_eq!(check(&home, "0.6.0", 1, &|| Some(release("0.7.0")), Some(&install)), Found::Failed("0.7.0".to_string()));
}

#[test]
fn the_newest_version_or_an_unread_page_says_nothing() {
    let home = temp_dir("update-newest");
    assert_eq!(check(&home, "0.7.0", 1, &|| Some(release("0.7.0")), None), Found::Newest);
    assert_eq!(check(&temp_dir("update-offline"), "0.6.0", 1, &|| None, None), Found::Newest);
    assert_eq!(footer_text(&Found::Newest), None);
}

#[test]
fn a_recent_check_is_not_asked_again() {
    let home = temp_dir("update-recent");
    let asked = Cell::new(0);
    let fetch = || {
        asked.set(asked.get() + 1);
        Some(release("0.7.0"))
    };
    check(&home, "0.6.0", 1_000, &fetch, None);
    check(&home, "0.6.0", 2_000, &fetch, None);
    assert_eq!(asked.get(), 1);
    check(&home, "0.6.0", 1_000 + 31 * 60 * 1_000, &fetch, None);
    assert_eq!(asked.get(), 2);
}

#[test]
fn the_line_under_the_input_says_how_it_went() {
    assert_eq!(footer_text(&Found::Installed("0.7.0".into())), Some(("updated to 0.7.0 · restart to use it".to_string(), Tone::Ok)));
    assert_eq!(footer_text(&Found::Available("0.7.0".into())), Some(("0.7.0 is out · triton-code update".to_string(), Tone::Grey)));
    assert_eq!(footer_text(&Found::Failed("0.7.0".into())), Some(("update failed · triton-code update".to_string(), Tone::Bad)));
}

#[test]
fn the_notes_show_once_on_the_new_version() {
    let home = temp_dir("update-notes");
    write_state(&home, &json!({ "version": "0.7.0", "notes": ["one", "two"] }));
    assert_eq!(notes_to_show(&home, "0.6.0"), None);
    assert_eq!(notes_to_show(&home, "0.7.0").as_deref(), Some("New in 0.7.0:\n• one\n• two"));
    assert_eq!(notes_to_show(&home, "0.7.0"), None);
}

#[test]
fn release_notes_shows_every_point_or_where_to_read_them() {
    let home = temp_dir("update-release-notes");
    assert!(release_notes_text(&home, "0.7.0").starts_with("No notes are saved for 0.7.0."));
    let notes: Vec<String> = (1..=7).map(|n| format!("point {n}")).collect();
    write_state(&home, &json!({ "version": "0.7.0", "notes": notes }));
    let text = release_notes_text(&home, "0.7.0");
    assert!(text.contains("• point 7"));
}

#[test]
fn update_says_what_to_do_for_each_install() {
    let newer = release("0.7.0");
    assert_eq!(update_lines("0.7.0", Install::Npm, false, Some(&newer)).0[1], "0.7.0 is the newest version.");
    assert!(update_lines("0.6.0", Install::Npm, false, Some(&newer)).1);
    assert!(update_lines("0.6.0", Install::Source, false, Some(&newer)).0[1].contains("git pull"));
    assert!(update_lines("0.6.0", Install::Npm, true, Some(&newer)).0[1].contains("npm install -g"));
    assert!(update_lines("0.6.0", Install::Npm, false, None).0[1].starts_with("The release page could not be read"));
}
