//! More folders the agent may write in: /add-dir and --add-dir.
//! Measured on codex 0.169.0 (2026-11-30): with the folder in `writableRoots` of a
//! `workspaceWrite` sandbox, a command run without approval writes a file there.

use serde_json::json;
use triton_code::args::Mode;
use triton_code::protocol::FOLDERS_NOTE;
use triton_code::session::Session;
use triton_code::transcript::Item;

use crate::session::{answer, notice, open, said, setup};
use crate::{FakeLink, temp_dir};

fn real(path: &std::path::Path) -> String {
    triton_code::paths::plain_path(&std::fs::canonicalize(path).expect("a real path").to_string_lossy()).to_string()
}

/// Every note in the conversation, unwrapped.
fn notes(session: &Session) -> String {
    let note = |entry: &triton_code::transcript::Entry| if let Item::Note(note) = &entry.item { Some(note.text.clone()) } else { None };
    session.log.entries.iter().filter_map(note).collect::<Vec<_>>().join("\n")
}

fn ended(session: &mut Session, link: &mut FakeLink) {
    notice(session, link, "turn/completed", json!({ "turn": { "status": "completed" } }));
}

#[test]
fn an_added_folder_is_writable_in_every_later_turn_and_told_to_the_model_once() {
    let (mut session, mut link) = open("folders-add", Mode::Edits);
    let folder = temp_dir("folders-extra");
    session.line(&mut link, &format!("/add-dir {}", folder.display()));
    let shown = real(&folder);
    assert!(notes(&session).contains(&format!("The agent may now also work in {shown}")), "{}", notes(&session));
    session.line(&mut link, "first");
    let first = &link.requests[2].1;
    assert_eq!(first["sandboxPolicy"]["writableRoots"], json!([shown]));
    assert_eq!(first["input"][1]["text"], format!("{FOLDERS_NOTE} {shown}"));
    assert!(!said(&session).contains(FOLDERS_NOTE), "the conversation shows only what was typed");
    ended(&mut session, &mut link);
    session.line(&mut link, "second");
    let second = &link.requests[3].1;
    assert_eq!((second["sandboxPolicy"]["writableRoots"].clone(), second["input"].as_array().map(Vec::len)), (json!([shown]), Some(1)));
}

#[test]
fn bare_add_dir_lists_the_folders_and_a_wrong_one_is_refused() {
    let (mut session, mut link) = open("folders-list", Mode::Edits);
    session.line(&mut link, "/add-dir");
    assert!(said(&session).contains("No more folders yet. Add one with /add-dir <folder>."), "{}", said(&session));
    session.line(&mut link, "/add-dir no-such-folder-here");
    assert!(said(&session).contains("There is no folder no-such-folder-here."), "{}", said(&session));
    let folder = temp_dir("folders-listed");
    session.add_folder(real(&folder));
    session.add_folder(real(&folder));
    session.line(&mut link, "/add-dir");
    assert!(notes(&session).contains(&format!("The agent may also work in:\n  {}", real(&folder))), "{}", notes(&session));
    session.line(&mut link, "/status");
    assert!(notes(&session).contains(&format!("more folders: {}", real(&folder))), "{}", notes(&session));
    assert_eq!(notes(&session).matches(&real(&folder)).count(), 2, "a folder is added once");
}

#[test]
fn a_folder_from_the_command_line_is_told_with_the_first_message() {
    let mut session = Session::new(setup("folders-flag", Mode::Auto, true));
    let mut link = FakeLink::default();
    session.add_folder("/docs".to_string());
    session.open(&mut link, "0.1.0", None, false);
    answer(&mut session, &mut link, 2, json!({ "thread": { "id": "t1" } }));
    session.line(&mut link, "hello");
    assert_eq!(link.requests[2].1["input"][1]["text"], format!("{FOLDERS_NOTE} /docs"));
}

#[test]
fn a_fresh_conversation_is_told_again_and_a_resumed_one_hides_the_note() {
    let (mut session, mut link) = open("folders-fresh", Mode::Edits);
    session.add_folder("/docs".to_string());
    session.line(&mut link, "first");
    ended(&mut session, &mut link);
    session.line(&mut link, "/clear");
    answer(&mut session, &mut link, 4, json!({ "thread": { "id": "t2" } }));
    session.line(&mut link, "again");
    assert_eq!(link.requests[4].1["input"][1]["text"], format!("{FOLDERS_NOTE} /docs"));
    let mut resumed = Session::new(setup("folders-resumed", Mode::Edits, true));
    let mut link = FakeLink::default();
    resumed.open(&mut link, "0.1.0", Some("t1"), false);
    let said_parts = json!([{ "type": "text", "text": "first" }, { "type": "text", "text": format!("{FOLDERS_NOTE} /docs") }]);
    let turns = json!([{ "id": "u1", "items": [{ "type": "userMessage", "content": said_parts }] }]);
    answer(&mut resumed, &mut link, 2, json!({ "thread": { "id": "t1", "turns": turns } }));
    assert!(said(&resumed).contains("first") && !said(&resumed).contains(FOLDERS_NOTE), "{}", said(&resumed));
}
