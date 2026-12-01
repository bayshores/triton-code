//! /review: the engine reviews the changes in the conversation, and its findings are shown as an answer.
//! Measured on codex 0.169.0 (2026-11-30): `review/start` runs inline, in the same conversation; the
//! turn has `enteredReviewMode` and `exitedReviewMode` items, then an `agentMessage` with the findings.
//! `turn/interrupt` with the id from `turn/started` stops it.

use serde_json::json;
use triton_code::args::Mode;
use triton_code::transcript::Item;

use crate::session::{methods, notice, open, play, said};

#[test]
fn review_looks_at_the_uncommitted_changes_and_shows_the_findings_as_an_answer() {
    let (mut session, mut link) = open("review-plain", Mode::Auto);
    session.line(&mut link, "/review");
    assert_eq!(link.requests[2], ("review/start".to_string(), json!({ "threadId": "t1", "target": { "type": "uncommittedChanges" } })));
    assert!(session.busy);
    session.line(&mut link, "meanwhile");
    assert_eq!(session.waiting(), 1);
    play(&mut session, &mut link, "review", "turn/completed");
    let answers: Vec<&str> =
        session.log.entries.iter().filter_map(|entry| if let Item::Answer(answer) = &entry.item { Some(answer.text.as_str()) } else { None }).collect();
    assert_eq!(answers.len(), 1, "{answers:?}");
    assert!(answers[0].contains("[P1] `add` subtracts instead of adding"), "{answers:?}");
    assert!(!said(&session).contains("Review the current code changes"), "the engine's own request is not shown as the user's");
    assert_eq!(methods(&link).last(), Some(&"turn/start"), "the waiting line goes once the review is done");
}

#[test]
fn review_with_words_asks_for_that_review() {
    let (mut session, mut link) = open("review-custom", Mode::Auto);
    session.line(&mut link, "/review only the parser, for typos");
    assert_eq!(link.requests[2].1["target"], json!({ "type": "custom", "instructions": "only the parser, for typos" }));
}

#[test]
fn review_works_between_turns_and_escape_stops_it() {
    let (mut session, mut link) = open("review-stop", Mode::Auto);
    session.line(&mut link, "hello");
    session.line(&mut link, "/review");
    assert!(said(&session).contains("/review works between turns."), "{}", said(&session));
    notice(&mut session, &mut link, "turn/completed", json!({ "turn": { "status": "completed" } }));
    session.line(&mut link, "/review");
    play(&mut session, &mut link, "review", "turn/started");
    assert!(session.stop(&mut link));
    let (method, params) = link.requests.last().expect("a request");
    assert_eq!((method.as_str(), params["turnId"].as_str()), ("turn/interrupt", Some("01a22f39-262e-7fc1-9818-47d83ed67678")));
}

#[test]
fn a_refused_review_frees_the_input() {
    let (mut session, mut link) = open("review-refused", Mode::Auto);
    session.line(&mut link, "/review");
    session.incoming(&mut link, triton_code::protocol::Incoming::Answer { id: 3, outcome: Err("not a git repository".to_string()) });
    assert!(!session.busy);
    assert!(said(&session).contains("The review failed"), "{}", said(&session));
}
