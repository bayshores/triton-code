//! A plan that is only a placeholder is not put to the user: the agent is asked, once, to go on.

use serde_json::json;
use triton_code::args::Mode;
use triton_code::session::{Session, is_placeholder};

use crate::FakeLink;
use crate::session::{notice, open, said};

fn planned(session: &mut Session, link: &mut FakeLink, id: &str, plan: &str) {
    notice(session, link, "turn/started", json!({ "turn": { "id": id } }));
    notice(session, link, "item/completed", json!({ "item": { "type": "plan", "id": format!("{id}-plan"), "text": plan } }));
    notice(session, link, "turn/completed", json!({ "turn": { "id": id, "status": "completed" } }));
}

const REAL: &str = "1. Read src/transform.py and its tests.\n2. Give each lot its own id prefix.\n3. Add a test for South and Scholars.";

#[test]
fn a_placeholder_is_told_apart_from_a_plan() {
    assert!(is_placeholder("[placeholder - will be updated]\n"));
    assert!(is_placeholder("  "));
    assert!(is_placeholder("TBD"));
    assert!(is_placeholder("[a long plan that is only one bracket and says nothing more at all here]"));
    assert!(!is_placeholder(REAL));
}

#[test]
fn a_placeholder_plan_asks_the_agent_to_go_on_once_and_then_stops() {
    let (mut session, mut link) = open("planning-placeholder", Mode::Plan);
    session.line(&mut link, "make the plan");
    planned(&mut session, &mut link, "u1", "[placeholder - will be updated]\n");
    assert!(session.asking().is_none());
    assert!(session.busy);
    let (method, params) = link.requests.last().cloned().expect("a request");
    assert_eq!(method, "turn/start");
    assert!(params["input"][0]["text"].as_str().is_some_and(|text| text.contains("placeholder")));
    assert!(said(&session).contains("The agent wrote a placeholder instead of a plan; it is asked to go on."));
    let asked = link.requests.len();
    planned(&mut session, &mut link, "u2", "[still a placeholder]");
    assert_eq!(link.requests.len(), asked);
    assert!(session.asking().is_none() && !session.busy);
    assert!(said(&session).contains("Again no real plan. Tell the agent what to do next."));
}

#[test]
fn a_real_plan_is_put_to_the_user_and_a_new_message_allows_another_nudge() {
    let (mut session, mut link) = open("planning-real", Mode::Plan);
    session.line(&mut link, "make the plan");
    planned(&mut session, &mut link, "u1", "TBD");
    planned(&mut session, &mut link, "u2", REAL);
    assert_eq!(session.asking().map(|card| card.title.clone()), Some("Plan ready".to_string()));
    session.answer(&mut link, 2);
    session.line(&mut link, "plan again");
    let asked = link.requests.len();
    planned(&mut session, &mut link, "u3", "TBD");
    assert_eq!(link.requests.len(), asked + 1);
}
