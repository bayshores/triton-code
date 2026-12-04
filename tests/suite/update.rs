//! Updates: the check, the background install, the line under the input and the notes.

use std::cell::Cell;

use serde_json::json;
use triton_code::config::Settings;
use triton_code::env::Env;
use triton_code::theme::Tone;
use triton_code::update::{
    Found, Install, Look, Release, acquire_lock, check, footer_text, found_text, how_installed, installs_itself, is_newer, look, note_points, notes_to_show,
    read_release, read_state, release_notes_text, update_lines, update_status, write_state,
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
    assert_eq!(footer_text(&Found::Available("0.7.0".into())), Some(("0.7.0 is out · /update".to_string(), Tone::Grey)));
    assert_eq!(footer_text(&Found::Failed("0.7.0".into())), Some(("update failed · /update".to_string(), Tone::Bad)));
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

#[test]
fn a_check_by_hand_skips_the_wait_and_tells_each_step() {
    let home = temp_dir("update-by-hand");
    let asked = Cell::new(0);
    let fetch = || {
        asked.set(asked.get() + 1);
        Some(release("0.7.0"))
    };
    check(&home, "0.6.0", 1_000, &fetch, None);
    let steps = std::cell::RefCell::new(Vec::new());
    let progress = |found: Found| steps.borrow_mut().push(found);
    let install = |_: &str| Ok(());
    let found = look(&home, "0.6.0", 2_000, &Look { force: true, fetch: &fetch, install: Some(&install), progress: &progress });
    assert_eq!(asked.get(), 2);
    assert_eq!(found, Found::Installed("0.7.0".to_string()));
    assert_eq!(steps.into_inner(), [Found::Installing("0.7.0".to_string())]);
    let unread = look(&temp_dir("update-by-hand-offline"), "0.6.0", 1, &Look { force: true, fetch: &|| None, install: None, progress: &|_| {} });
    assert_eq!(unread, Found::Unreachable);
}

#[test]
fn the_line_under_the_input_shows_the_check_and_the_install_while_they_run() {
    assert_eq!(footer_text(&Found::Checking), Some(("checking for updates…".to_string(), Tone::Grey)));
    assert_eq!(footer_text(&Found::Installing("0.7.0".into())), Some(("installing 0.7.0…".to_string(), Tone::Grey)));
    assert_eq!(footer_text(&Found::Unreachable), None);
}

#[test]
fn a_check_by_hand_says_in_words_how_it_went() {
    assert_eq!(found_text(&Found::Newest, "0.7.0", Install::Npm, false), Some("0.7.0 is the newest version.".to_string()));
    assert_eq!(found_text(&Found::Installing("0.8.0".into()), "0.7.0", Install::Npm, false), Some("0.8.0 is out. Installing it…".to_string()));
    let installed = found_text(&Found::Installed("0.8.0".into()), "0.7.0", Install::Npm, false).unwrap_or_default();
    assert!(installed.starts_with("Updated 0.7.0 → 0.8.0. Restart Triton Code to use it"), "{installed}");
    let source = found_text(&Found::Available("0.8.0".into()), "0.7.0", Install::Source, false).unwrap_or_default();
    assert!(source.contains("git pull"), "{source}");
    let windows = found_text(&Found::Available("0.8.0".into()), "0.7.0", Install::Npm, true).unwrap_or_default();
    assert!(windows.contains("npm install -g"), "{windows}");
    assert!(found_text(&Found::Unreachable, "0.7.0", Install::Npm, false).unwrap_or_default().contains("could not be read"));
    assert!(found_text(&Found::Failed("0.8.0".into()), "0.7.0", Install::Npm, false).unwrap_or_default().contains("update.log"));
    assert_eq!(found_text(&Found::Checking, "0.7.0", Install::Npm, false), None);
}

#[test]
fn status_says_the_version_what_is_out_and_how_updates_come() {
    let home = temp_dir("update-status");
    assert_eq!(update_status(&home, "0.7.0", Install::Npm, true, 0), "0.7.0 · not checked yet · installs itself with npm");
    write_state(&home, &json!({ "checked": 60_000, "version": "0.8.0" }));
    assert_eq!(
        update_status(&home, "0.7.0", Install::Npm, false, 240_000),
        "0.7.0 · 0.8.0 is out (checked 3 min ago) · automatic updates are off; /update installs"
    );
    write_state(&home, &json!({ "installed": "0.8.0" }));
    assert_eq!(
        update_status(&home, "0.7.0", Install::Npm, true, 60_000),
        "0.7.0 · 0.8.0 is installed, restart to use it (checked just now) · installs itself with npm"
    );
    assert_eq!(update_status(&home, "0.8.0", Install::Source, true, 60_000), "0.8.0 · the newest (checked just now) · built from source");
}

#[test]
fn the_install_lock_excludes_others_keeps_fresh_empty_locks_and_releases_on_drop() {
    let home = temp_dir("update-lock");
    let held = acquire_lock(&home, 1_000).expect("first acquires lock");
    assert!(acquire_lock(&home, 2_000).is_none(), "second cannot take active lock");
    drop(held);
    assert!(!home.join("update.lock").exists(), "dropping removes lock");
    std::fs::write(home.join("update.lock"), "").expect("fresh empty lock");
    assert!(acquire_lock(&home, 3_000).is_none(), "fresh empty lock is not deleted");
    std::fs::write(home.join("update.lock"), "1000").expect("stale lock");
    let taken = acquire_lock(&home, 1_000 + 11 * 60_000).expect("stale lock is taken over");
    drop(taken);
    write_state(&home, &json!({ "checked": 1 }));
    let temps: Vec<_> = std::fs::read_dir(&home).expect("dir").flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).collect();
    assert!(temps.is_empty(), "atomic write leaves no temp files");
}
