//! The lines to and from the engine.

use serde_json::json;
use triton_code::args::Mode;
use triton_code::protocol::{FOLDERS_NOTE, Incoming, add_folders, engine_version, parse_incoming, refusal, reply_line, request_line, thread_start, turn_start};

#[test]
fn a_line_with_a_method_and_an_id_is_the_engine_asking() {
    let line = r#"{"id":0,"method":"item/commandExecution/requestApproval","params":{"command":"ls"}}"#;
    let asked = Incoming::Ask { id: json!(0), method: "item/commandExecution/requestApproval".to_string(), params: json!({ "command": "ls" }) };
    assert_eq!(parse_incoming(line), Some(asked));
}

#[test]
fn a_line_with_only_a_method_is_a_notice() {
    let notice = Incoming::Notice { method: "turn/started".to_string(), params: json!({ "threadId": "t" }) };
    assert_eq!(parse_incoming(r#"{"method":"turn/started","params":{"threadId":"t"}}"#), Some(notice.clone()));
    assert_eq!(parse_incoming(r#"{"id":null,"method":"turn/started","params":{"threadId":"t"}}"#), Some(notice));
}

#[test]
fn a_line_with_only_an_id_is_an_answer_with_a_result_or_an_error_text() {
    let good = Incoming::Answer { id: 3, outcome: Ok(json!({ "thread": { "id": "t" } })) };
    assert_eq!(parse_incoming(r#"{"id":3,"result":{"thread":{"id":"t"}}}"#), Some(good.clone()));
    assert_eq!(parse_incoming(r#"{"id":3,"result":{"thread":{"id":"t"}},"error":null}"#), Some(good));
    let bad = Incoming::Answer { id: 4, outcome: Err("no such thread".to_string()) };
    assert_eq!(parse_incoming(r#"{"id":4,"error":{"code":-32600,"message":"no such thread"}}"#), Some(bad));
}

#[test]
fn a_line_that_is_not_a_message_is_skipped() {
    assert_eq!(parse_incoming("not json"), None);
    assert_eq!(parse_incoming("{}"), None);
}

#[test]
fn requests_and_replies_are_single_lines_of_json() {
    let request: serde_json::Value = serde_json::from_str(&request_line(2, "turn/interrupt", json!({ "threadId": "t" }))).unwrap();
    assert_eq!(request, json!({ "id": 2, "method": "turn/interrupt", "params": { "threadId": "t" } }));
    let reply: serde_json::Value = serde_json::from_str(&reply_line(&json!(0), json!({ "decision": "accept" }))).unwrap();
    assert_eq!(reply, json!({ "id": 0, "result": { "decision": "accept" } }));
    assert!(!request_line(2, "x", json!({ "text": "a\nb" })).contains('\n'));
}

#[test]
fn a_conversation_starts_with_the_modes_sandbox_and_triton_s_instructions() {
    let supervised = thread_start("/work", Mode::Supervised, "be brief");
    assert_eq!(supervised["sandbox"], "read-only");
    assert_eq!(supervised["approvalPolicy"], "on-request");
    assert_eq!(supervised["approvalsReviewer"], "user");
    assert_eq!(supervised["developerInstructions"], "be brief");
    assert_eq!(thread_start("/work", Mode::Auto, "")["approvalsReviewer"], "auto_review");
    let full = thread_start("/work", Mode::Full, "");
    assert_eq!((full["sandbox"].as_str(), full["approvalPolicy"].as_str()), (Some("danger-full-access"), Some("never")));
}

#[test]
fn every_turn_carries_the_mode_so_a_switch_takes_effect() {
    let edits = turn_start("t1", "hello", Mode::Edits, "api-glm-5.3", None);
    assert_eq!(edits["threadId"], "t1");
    assert_eq!(edits["input"][0], json!({ "type": "text", "text": "hello", "text_elements": [] }));
    assert_eq!(edits["sandboxPolicy"]["type"], "workspaceWrite");
    assert_eq!(edits["collaborationMode"]["mode"], "default");
    let plan = turn_start("t1", "hello", Mode::Plan, "api-glm-5.3", Some("low"));
    assert_eq!(plan["sandboxPolicy"], json!({ "type": "readOnly", "networkAccess": false }));
    assert_eq!(plan["collaborationMode"]["mode"], "plan");
    assert_eq!(plan["collaborationMode"]["settings"]["model"], "api-glm-5.3");
    // No effort is said as none, which also clears the effort of an earlier turn.
    assert_eq!(plan["collaborationMode"]["settings"]["reasoning_effort"], "low");
    assert_eq!(edits["collaborationMode"]["settings"].get("reasoning_effort"), Some(&json!(null)));
}

#[test]
fn each_kind_of_question_is_refused_in_its_own_terms() {
    assert_eq!(refusal("item/commandExecution/requestApproval"), json!({ "decision": "decline" }));
    assert_eq!(refusal("item/tool/requestUserInput"), json!({ "answers": {} }));
    assert_eq!(refusal("mcpServer/elicitation/request"), json!({ "action": "decline" }));
}

#[test]
fn the_engine_s_version_is_read_from_its_first_answer() {
    let greeting = json!({ "userAgent": "triton-code/0.169.0 (Mac OS 15.5.0; arm64) term/1.0 (triton-code; 0.3.0)", "platformOs": "macos" });
    assert_eq!(engine_version(&greeting), Some("0.169.0".to_string()));
    assert_eq!(engine_version(&json!({ "userAgent": "odd" })), None);
    assert_eq!(engine_version(&json!({ "thread": { "id": "t1" } })), None);
}

#[test]
fn more_folders_are_writable_in_the_workspace_sandbox_and_told_to_the_model_when_asked() {
    let folders = ["/docs".to_string(), "/data".to_string()];
    let mut edits = turn_start("t1", "hello", Mode::Edits, "api-glm-5.3", None);
    add_folders(&mut edits, &folders, true);
    assert_eq!(edits["sandboxPolicy"]["writableRoots"], json!(["/docs", "/data"]));
    let told = format!("{FOLDERS_NOTE} /docs, /data");
    assert_eq!(edits["input"][1], json!({ "type": "text", "text": told, "text_elements": [] }));
    let mut later = turn_start("t1", "again", Mode::Edits, "api-glm-5.3", None);
    add_folders(&mut later, &folders, false);
    assert_eq!((later["sandboxPolicy"]["writableRoots"].clone(), later["input"].as_array().map(Vec::len)), (json!(["/docs", "/data"]), Some(1)));
    // Full mode is fenced by nothing, and a read-only sandbox has no writable folders.
    for mode in [Mode::Full, Mode::Supervised] {
        let mut params = turn_start("t1", "hi", mode, "api-glm-5.3", None);
        let before = params["sandboxPolicy"].clone();
        add_folders(&mut params, &folders, false);
        assert_eq!(params["sandboxPolicy"], before);
    }
    let mut none = turn_start("t1", "hi", Mode::Edits, "api-glm-5.3", None);
    add_folders(&mut none, &[], true);
    assert_eq!(none["input"].as_array().map(Vec::len), Some(1));
}
