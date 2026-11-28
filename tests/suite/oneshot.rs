//! One-shot mode: one message in, the answer out, questions refused.

use serde_json::json;
use triton_code::args::Mode;
use triton_code::oneshot::{OneShot, Step};
use triton_code::protocol::Incoming;

use crate::FakeLink;

fn notice(method: &str, params: serde_json::Value) -> Incoming {
    Incoming::Notice { method: method.to_string(), params }
}

fn started(link: &mut FakeLink) -> OneShot {
    let mut shot = OneShot::begin(link, "/work", "say hi", Mode::Supervised, "api-glm-5.3", "");
    let opened = Incoming::Answer { id: 1, outcome: Ok(json!({ "thread": { "id": "t1" } })) };
    assert_eq!(shot.handle(link, opened, &mut Vec::new()), Step::Continue);
    shot
}

#[test]
fn the_turn_starts_when_the_conversation_is_open() {
    let mut link = FakeLink::default();
    started(&mut link);
    let methods: Vec<&str> = link.requests.iter().map(|(method, _)| method.as_str()).collect();
    assert_eq!(methods, ["thread/start", "turn/start"]);
    assert_eq!(link.requests[1].1["threadId"], "t1");
    assert_eq!(link.requests[1].1["input"][0]["text"], "say hi");
}

#[test]
fn the_last_answer_is_printed_when_the_turn_completes() {
    let mut link = FakeLink::default();
    let mut shot = started(&mut link);
    let mut out = Vec::new();
    for text in ["Looking.", "Hi there.\n"] {
        shot.handle(&mut link, notice("item/completed", json!({ "item": { "type": "agentMessage", "text": text } })), &mut out);
    }
    let done = shot.handle(&mut link, notice("turn/completed", json!({ "turn": { "status": "completed" } })), &mut out);
    assert_eq!(done, Step::Done(0));
    assert_eq!(String::from_utf8(out).unwrap(), "Hi there.\n");
}

#[test]
fn an_approval_is_refused_and_the_refusal_is_reported() {
    let mut link = FakeLink::default();
    let mut shot = started(&mut link);
    let mut out = Vec::new();
    let ask = Incoming::Ask { id: json!(0), method: "item/commandExecution/requestApproval".to_string(), params: json!({}) };
    shot.handle(&mut link, ask, &mut out);
    assert_eq!(link.replies, [(json!(0), json!({ "decision": "decline" }))]);
    shot.handle(&mut link, notice("turn/completed", json!({ "turn": { "status": "completed" } })), &mut out);
    assert!(String::from_utf8(out).unwrap().contains("1 action(s) needed approval and were refused"));
}

#[test]
fn a_failed_turn_prints_the_engine_s_reason_and_exits_with_1() {
    let mut link = FakeLink::default();
    let mut shot = started(&mut link);
    let mut out = Vec::new();
    let failed = json!({ "turn": { "status": "failed", "error": { "message": "401 Unauthorized" } } });
    assert_eq!(shot.handle(&mut link, notice("turn/completed", failed), &mut out), Step::Done(1));
    assert!(String::from_utf8(out).unwrap().contains("401 Unauthorized"));
}

#[test]
fn the_engine_stopping_early_is_an_error() {
    let mut link = FakeLink::default();
    let mut shot = started(&mut link);
    let mut out = Vec::new();
    assert_eq!(shot.handle(&mut link, Incoming::Closed, &mut out), Step::Done(1));
    assert_eq!(String::from_utf8(out).unwrap(), "The engine stopped before it answered.\n");
}
