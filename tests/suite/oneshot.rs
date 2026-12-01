//! One-shot mode: one message in, the conversation out, questions refused.

use serde_json::json;
use triton_code::args::Mode;
use triton_code::oneshot::{OneShot, Step};
use triton_code::protocol::Incoming;
use triton_code::rows::Ctx;
use triton_code::theme::PLAIN;

use crate::{FakeLink, recorded};

const CTX: Ctx = Ctx { theme: PLAIN, width: 72, cwd: Some("/work"), home: "/home/x", verbose: false, now: 0, utc_offset: 0 };

fn notice(method: &str, params: serde_json::Value) -> Incoming {
    Incoming::Notice { method: method.to_string(), params }
}

fn started(link: &mut FakeLink) -> OneShot {
    let mut shot = OneShot::begin(link, "/work", "say hi", Mode::Supervised, "api-glm-5.3", None, "Surfed");
    let opened = Incoming::Answer { id: 1, outcome: Ok(json!({ "thread": { "id": "t1" } })) };
    assert_eq!(shot.handle(link, opened, &CTX, &mut Vec::new()), Step::Continue);
    shot
}

/// Play a recording through a one-shot run; the exit code and what was printed.
fn played(name: &str) -> (i32, String) {
    let mut link = FakeLink::default();
    let mut shot = started(&mut link);
    let mut out = Vec::new();
    for (method, params) in recorded(name) {
        if let Step::Done(code) = shot.handle(&mut link, notice(&method, params), &CTX, &mut out) {
            return (code, String::from_utf8(out).expect("text"));
        }
    }
    panic!("the recording has no end of turn");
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
fn the_saved_effort_goes_with_the_one_message_when_the_model_takes_it() {
    for (model, sent) in [("api-glm-5.3", json!("high")), ("api-muse-glimmer-30b", json!(null))] {
        let mut link = FakeLink::default();
        let mut shot = OneShot::begin(&mut link, "/work", "say hi", Mode::Supervised, model, Some("high"), "Surfed");
        let opened = Incoming::Answer { id: 1, outcome: Ok(json!({ "thread": { "id": "t1" } })) };
        shot.handle(&mut link, opened, &CTX, &mut Vec::new());
        assert_eq!(link.requests[1].1["collaborationMode"]["settings"]["reasoning_effort"], sent);
    }
}

#[test]
fn a_plain_answer_is_printed_once_with_its_closing_line() {
    let (code, out) = played("basic");
    assert_eq!(code, 0);
    let rows: Vec<&str> = out.lines().collect();
    assert_eq!(&rows[..8], ["· thought", "", "  1", "  2", "  3", "  4", "  5", "  done"]);
    assert!(rows[9].starts_with("≈ Surfed ") && rows[9].contains(" · 11.9k tokens · "), "{}", rows[9]);
    assert_eq!(rows.len(), 10);
}

#[test]
fn steps_are_printed_with_what_they_returned() {
    let (code, out) = played("write");
    assert_eq!(code, 0);
    assert!(out.contains("┌ Create w.txt\n│ 1 +hi\n└ added 1 line\n"), "{out}");
    assert!(out.contains("┌ Run curl -I https://example.com\n"), "{out}");
}

#[test]
fn an_approval_is_refused_and_the_run_says_so_at_the_end() {
    let mut link = FakeLink::default();
    let mut shot = started(&mut link);
    let mut out = Vec::new();
    let ask = Incoming::Ask { id: json!(0), method: "item/commandExecution/requestApproval".to_string(), params: json!({}) };
    shot.handle(&mut link, ask, &CTX, &mut out);
    assert_eq!(link.replies, [(json!(0), json!({ "decision": "decline" }))]);
    let tool = Incoming::Ask { id: json!(1), method: "mcpServer/elicitation/request".to_string(), params: json!({}) };
    shot.handle(&mut link, tool, &CTX, &mut out);
    assert_eq!(link.replies[1], (json!(1), json!({ "action": "decline" })));
    shot.handle(&mut link, notice("turn/completed", json!({ "turn": { "status": "completed" } })), &CTX, &mut out);
    assert!(String::from_utf8(out).unwrap().contains("2 actions needed approval and got none"));
}

#[test]
fn a_question_is_answered_with_nothing() {
    let mut link = FakeLink::default();
    let mut shot = started(&mut link);
    let ask = Incoming::Ask { id: json!(3), method: "item/tool/requestUserInput".to_string(), params: json!({}) };
    shot.handle(&mut link, ask, &CTX, &mut Vec::new());
    assert_eq!(link.replies, [(json!(3), json!({ "answers": {} }))]);
}

#[test]
fn a_failed_turn_prints_the_engine_s_reason_and_exits_with_1() {
    let mut link = FakeLink::default();
    let mut shot = started(&mut link);
    let mut out = Vec::new();
    shot.handle(&mut link, notice("error", json!({ "error": { "message": "401 Unauthorized" }, "willRetry": false })), &CTX, &mut out);
    let done = shot.handle(&mut link, notice("turn/completed", json!({ "turn": { "status": "failed", "error": null } })), &CTX, &mut out);
    assert_eq!(done, Step::Done(1));
    assert_eq!(String::from_utf8(out).unwrap(), "[error]\n└ 401 Unauthorized\n");
}

#[test]
fn a_request_the_engine_rejects_and_an_engine_that_stops_both_end_the_run() {
    let mut link = FakeLink::default();
    let mut shot = started(&mut link);
    let mut out = Vec::new();
    let rejected = Incoming::Answer { id: 2, outcome: Err("unknown model".to_string()) };
    assert_eq!(shot.handle(&mut link, rejected, &CTX, &mut out), Step::Done(1));
    assert_eq!(shot.handle(&mut link, Incoming::Closed, &CTX, &mut out), Step::Done(1));
    assert_eq!(String::from_utf8(out).unwrap(), "unknown model\nThe engine stopped before it answered.\n");
}

#[test]
fn more_folders_go_with_the_one_message() {
    let mut link = FakeLink::default();
    let mut shot = OneShot::begin(&mut link, "/work", "say hi", Mode::Edits, "api-glm-5.3", None, "Surfed");
    shot.add_folders(vec!["/docs".to_string()]);
    let opened = Incoming::Answer { id: 1, outcome: Ok(json!({ "thread": { "id": "t1" } })) };
    shot.handle(&mut link, opened, &CTX, &mut Vec::new());
    assert_eq!(link.requests[1].1["sandboxPolicy"]["writableRoots"], json!(["/docs"]));
    assert!(link.requests[1].1["input"][1]["text"].as_str().is_some_and(|text| text.ends_with("/docs")));
}
