//! A conversation's name (/rename) and a copy of it to go on in (/fork).

use serde_json::json;
use triton_code::args::Mode;
use triton_code::protocol::Incoming;

use crate::FakeLink;
use crate::recorded;
use crate::session::{answer, methods, notice, open, open_plain, said, setup};

#[test]
fn rename_sends_the_name_and_says_it_once_the_engine_took_it() {
    let (mut session, mut link) = open("naming-rename", Mode::Auto);
    session.line(&mut link, "/rename");
    assert!(said(&session).contains("This conversation has no name yet. Give it one with /rename <name>."), "{}", said(&session));
    session.line(&mut link, "/rename tide work");
    assert_eq!(link.requests[2], ("thread/name/set".to_string(), json!({ "threadId": "t1", "name": "tide work" })));
    answer(&mut session, &mut link, 3, json!({}));
    assert!(said(&session).contains("Named this conversation: tide work"), "{}", said(&session));
    session.line(&mut link, "/rename");
    assert!(said(&session).contains("name: tide work"));
    session.line(&mut link, "/status");
    assert!(said(&session).contains("name:         tide work"), "{}", said(&session));
}

#[test]
fn a_refused_name_is_not_kept() {
    let (mut session, mut link) = open("naming-refused", Mode::Auto);
    session.line(&mut link, "/rename tide work");
    session.incoming(&mut link, Incoming::Answer { id: 3, outcome: Err("no such thread".to_string()) });
    assert!(said(&session).contains("Naming the conversation failed"), "{}", said(&session));
    session.line(&mut link, "/rename");
    assert!(said(&session).contains("no name yet"));
}

#[test]
fn the_engine_s_name_notice_and_a_resumed_conversation_give_the_name() {
    let (mut session, mut link) = open("naming-notice", Mode::Auto);
    for (method, params) in recorded("name") {
        notice(&mut session, &mut link, &method, params);
    }
    session.line(&mut link, "/rename");
    assert!(said(&session).contains("name: tide work"), "{}", said(&session));
    let (mut resumed, mut link) = (triton_code::session::Session::new(setup("naming-resumed", Mode::Auto, true)), FakeLink::default());
    resumed.open(&mut link, "0.1.0", Some("t9"), false);
    answer(&mut resumed, &mut link, 2, json!({ "thread": { "id": "t9", "name": "harbor", "turns": [] } }));
    resumed.line(&mut link, "/rename");
    assert!(said(&resumed).contains("name: harbor"), "{}", said(&resumed));
}

#[test]
fn the_resume_list_shows_a_name_in_place_of_the_first_message() {
    let (mut session, mut link) = open_plain("naming-list", Mode::Auto);
    session.line(&mut link, "/resume");
    let listed = json!({ "data": [
        { "id": "a1", "name": "tide work", "preview": "fix the parser" },
        { "id": "b2", "name": null, "preview": "write the tests" },
    ] });
    answer(&mut session, &mut link, 3, listed);
    let text = said(&session);
    assert!(text.contains("1. tide work  (a1)") && text.contains("2. write the tests  (b2)"), "{text}");
}

#[test]
fn fork_goes_on_in_a_copy_and_says_how_to_go_back_to_the_original() {
    let (mut session, mut link) = open("naming-fork", Mode::Auto);
    session.line(&mut link, "/fork");
    assert_eq!(link.requests[2], ("thread/fork".to_string(), json!({ "threadId": "t1", "excludeTurns": true })));
    session.line(&mut link, "next");
    assert_eq!(methods(&link).len(), 3, "a message waits for the copy");
    answer(&mut session, &mut link, 3, json!({ "thread": { "id": "t2", "name": "tide work", "forkedFromId": "t1" } }));
    let text = said(&session);
    assert!(text.contains("Forked. This conversation is now a copy (t2)"), "{text}");
    assert!(text.contains("/resume t1"), "{text}");
    assert_eq!(link.requests[3].0, "turn/start");
    assert_eq!(link.requests[3].1["threadId"], "t2");
    session.line(&mut link, "/status");
    assert!(said(&session).contains("conversation: t2"));
    assert!(said(&session).contains("name:         tide work"));
}

#[test]
fn fork_works_between_turns_and_a_refused_one_keeps_the_conversation() {
    let (mut session, mut link) = open("naming-fork-busy", Mode::Auto);
    session.line(&mut link, "hello");
    session.line(&mut link, "/fork");
    assert!(said(&session).contains("/fork works between turns."), "{}", said(&session));
    notice(&mut session, &mut link, "turn/completed", json!({ "turn": { "status": "completed" } }));
    session.line(&mut link, "/fork");
    let asked = link.requests.len() as u64;
    session.incoming(&mut link, Incoming::Answer { id: asked, outcome: Err("cannot fork".to_string()) });
    assert!(said(&session).contains("Forking the conversation failed"), "{}", said(&session));
    session.line(&mut link, "/status");
    assert!(said(&session).contains("conversation: t1"));
}
