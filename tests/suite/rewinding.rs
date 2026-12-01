//! Going back to an earlier message, as the session does it: the dialogs, the
//! engine's revert, the conversation cut back and the files put back.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use triton_code::args::Mode;
use triton_code::session::{Effect, Session};
use triton_code::transcript::Item;

use crate::session::{answer, open, said};
use crate::{FakeLink, recorded, temp_dir};

const SAID: [&str; 3] = ["make a", "change a, make b", "delete b"];

/// Do to the disk what the engine did for this file change.
fn write_change(item: &Value) {
    for change in item["changes"].as_array().into_iter().flatten() {
        let path = Path::new(change["path"].as_str().unwrap_or_default());
        match change["kind"]["type"].as_str() {
            Some("add") => fs::write(path, change["diff"].as_str().unwrap_or_default()).expect("a file"),
            Some("delete") => fs::remove_file(path).expect("a removed file"),
            _ => fs::write(path, "two\n").expect("a file"),
        }
    }
}

/// The recorded three turns, each started by one of `SAID`, in a folder of the test's own.
fn three_turns(name: &str) -> (Session, FakeLink, PathBuf, Vec<String>) {
    let root = temp_dir(name);
    let (mut session, mut link) = open(name, Mode::Auto);
    let (mut turns, folder) = (Vec::new(), root.to_string_lossy().replace('\\', "/"));
    for (method, params) in recorded("rewind") {
        let params: Value = serde_json::from_str(&params.to_string().replace("/work", &folder)).expect("a message");
        if method == "turn/started" {
            session.line(&mut link, SAID[turns.len()]);
            turns.push(params["turn"]["id"].as_str().unwrap_or_default().to_string());
        }
        session.incoming(&mut link, triton_code::protocol::Incoming::Notice { method: method.clone(), params: params.clone() });
        if method == "item/started" && params["item"]["type"] == "fileChange" {
            write_change(&params["item"]);
        }
    }
    (session, link, root, turns)
}

fn options(session: &Session) -> Vec<String> {
    session.asking().map(|card| card.options.clone()).unwrap_or_default()
}

fn last_user(session: &Session) -> String {
    let user = |entry: &triton_code::transcript::Entry| if let Item::User(text) = &entry.item { Some(text.clone()) } else { None };
    session.log.entries.iter().rev().find_map(user).unwrap_or_default()
}

#[test]
fn the_conversation_and_the_code_go_back_to_before_a_message() {
    let (mut session, mut link, root, turns) = three_turns("rewind-both");
    assert_eq!(fs::read_to_string(root.join("a.txt")).ok().as_deref(), Some("two\n"));
    session.line(&mut link, "/rewind");
    assert_eq!(options(&session), ["delete b", "change a, make b", "make a", "Cancel"]);
    session.answer(&mut link, 1);
    assert_eq!(options(&session), ["Conversation and code", "Conversation only", "Code only", "Cancel"]);
    assert!(session.asking().is_some_and(|card| card.details[0].contains("2 files")));
    session.answer(&mut link, 0);
    let (method, params) = link.requests.last().cloned().expect("a request");
    assert_eq!((method.as_str(), params), ("thread/revert", json!({ "threadId": "t1", "beforeTurnId": turns[1] })));
    assert_eq!(last_user(&session), "/rewind");
    let id = link.requests.len() as u64;
    answer(&mut session, &mut link, id, json!({}));
    assert_eq!(fs::read_to_string(root.join("a.txt")).ok().as_deref(), Some("one\n"));
    assert!(!root.join("b.txt").exists());
    assert_eq!(last_user(&session), "make a");
    assert!(session.effects.contains(&Effect::Fill("change a, make b".to_string())));
    session.line(&mut link, "/rewind");
    assert_eq!(options(&session), ["make a", "Cancel"]);
}

#[test]
fn only_the_code_goes_back_and_the_conversation_stays() {
    let (mut session, mut link, root, _) = three_turns("rewind-code");
    let asked = link.requests.len();
    session.line(&mut link, "/rewind");
    session.answer(&mut link, 1);
    session.answer(&mut link, 2);
    assert_eq!(link.requests.len(), asked);
    assert_eq!(fs::read_to_string(root.join("a.txt")).ok().as_deref(), Some("one\n"));
    assert!(!root.join("b.txt").exists());
    assert!(said(&session).contains("delete b"));
    assert!(said(&session).contains("Put back 2 files."));
}

#[test]
fn only_the_conversation_goes_back_and_the_files_stay() {
    let (mut session, mut link, root, turns) = three_turns("rewind-chat");
    session.line(&mut link, "/rewind");
    session.answer(&mut link, 0);
    session.answer(&mut link, 1);
    assert_eq!(link.requests.last().map(|(_, params)| params["beforeTurnId"].clone()), Some(json!(turns[2])));
    let id = link.requests.len() as u64;
    answer(&mut session, &mut link, id, json!({}));
    assert_eq!(fs::read_to_string(root.join("a.txt")).ok().as_deref(), Some("two\n"));
    assert_eq!(last_user(&session), "change a, make b");
}

#[test]
fn cancelling_and_a_refused_revert_change_nothing() {
    let (mut session, mut link, root, _) = three_turns("rewind-cancel");
    session.line(&mut link, "/rewind");
    session.refuse(&mut link);
    assert!(session.asking().is_none());
    session.line(&mut link, "/rewind");
    session.answer(&mut link, 2);
    session.answer(&mut link, 0);
    let id = link.requests.len() as u64;
    session.incoming(&mut link, triton_code::protocol::Incoming::Answer { id, outcome: Err("no such turn".to_string()) });
    assert_eq!(fs::read_to_string(root.join("a.txt")).ok().as_deref(), Some("two\n"));
    assert!(said(&session).contains("no such turn"));
    assert!(said(&session).contains("delete b"));
}

#[test]
fn there_is_nothing_to_go_back_to_before_a_message_and_not_during_a_turn() {
    let (mut session, mut link) = open("rewind-empty", Mode::Auto);
    session.rewind();
    assert!(session.asking().is_none());
    assert!(said(&session).contains("No message to go back to yet."));
    session.line(&mut link, "hello");
    session.line(&mut link, "/rewind");
    assert!(said(&session).contains("/rewind works between turns."));
}

#[test]
fn a_resumed_conversation_goes_back_without_its_code() {
    let (mut session, mut link) = (Session::new(crate::session::setup("rewind-resumed", Mode::Auto, true)), FakeLink::default());
    session.open(&mut link, "0.1.0", Some("old"), false);
    let turns = json!([
        { "id": "u1", "items": [{ "type": "userMessage", "id": "m1", "content": [{ "type": "text", "text": "first" }] }] },
        { "id": "u2", "items": [{ "type": "userMessage", "id": "m2", "content": [{ "type": "text", "text": "second" }] }] },
    ]);
    answer(&mut session, &mut link, 2, json!({ "thread": { "id": "old", "turns": turns } }));
    session.line(&mut link, "/rewind");
    assert_eq!(options(&session), ["second", "first", "Cancel"]);
    session.answer(&mut link, 0);
    assert_eq!(options(&session), ["Conversation only", "Cancel"]);
    assert!(session.asking().is_some_and(|card| card.question.contains("cannot be put back")));
    session.answer(&mut link, 0);
    assert_eq!(link.requests.last().map(|(_, params)| params.clone()), Some(json!({ "threadId": "old", "beforeTurnId": "u2" })));
}
