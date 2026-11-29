//! Helper agents: a plugin's agent runs one task in a conversation of its
//! own, started by the user (`/agent`) or by the agent (the tool `run_agent`).
//! The shapes are what the Codex engine 0.169.0 sent for a second
//! conversation and for a tool that Triton Code answers itself.

use serde_json::{Value, json};
use triton_code::args::Mode;
use triton_code::protocol::Incoming;
use triton_code::session::Session;

use crate::FakeLink;
use crate::custom::{open_with_plugins, with_plugins};
use crate::session::{answer, methods, notice, open, said};

fn last(link: &FakeLink) -> (&str, &Value) {
    let (method, params) = link.requests.last().expect("a request");
    (method.as_str(), params)
}

/// The user started the helper: request 3 opened its conversation "h1", request 4 gave it its task.
pub(crate) fn running(name: &str) -> (Session, FakeLink) {
    let (mut session, mut link) = open_with_plugins(name, Mode::Supervised);
    session.line(&mut link, "/agent code-explorer map the code");
    answer(&mut session, &mut link, 3, json!({ "thread": { "id": "h1" } }));
    notice(&mut session, &mut link, "turn/started", json!({ "threadId": "h1", "turn": { "id": "hu1" } }));
    (session, link)
}

/// The agent's turn "u1" runs (request 3) and calls the tool: the engine's request `id`, the call `call`.
fn called(session: &mut Session, link: &mut FakeLink, id: u64, call: &str, given: Value) {
    let item = json!({ "type": "dynamicToolCall", "id": call, "tool": "run_agent", "arguments": given, "status": "inProgress" });
    notice(session, link, "item/started", json!({ "threadId": "t1", "turnId": "u1", "item": item }));
    let params = json!({ "threadId": "t1", "turnId": "u1", "callId": call, "namespace": null, "tool": "run_agent", "arguments": given });
    session.incoming(link, Incoming::Ask { id: json!(id), method: "item/tool/call".to_string(), params });
}

fn in_a_turn(name: &str) -> (Session, FakeLink) {
    let (mut session, mut link) = open_with_plugins(name, Mode::Supervised);
    session.line(&mut link, "look around");
    notice(&mut session, &mut link, "turn/started", json!({ "threadId": "t1", "turn": { "id": "u1" } }));
    (session, link)
}

pub(crate) fn ends(session: &mut Session, link: &mut FakeLink, thread: &str, status: &str) {
    notice(session, link, "turn/completed", json!({ "threadId": thread, "turn": { "id": "x", "status": status, "error": null } }));
}

pub(crate) fn says(session: &mut Session, link: &mut FakeLink, thread: &str, text: &str) {
    notice(session, link, "item/completed", json!({ "threadId": thread, "item": { "type": "agentMessage", "id": "m1", "text": text } }));
}

fn answer_of(text: &str, success: bool) -> Value {
    json!({ "contentItems": [{ "type": "inputText", "text": text }], "success": success })
}

#[test]
fn the_helpers_are_listed_and_a_line_that_cannot_run_one_says_why() {
    let (mut session, mut link) = open_with_plugins("helpers-list", Mode::Supervised);
    let sent = link.requests.len();
    session.line(&mut link, "/agents");
    assert!(said(&session).contains("Helper agents") && said(&session).contains("code-explorer (plugin feature-dev)"), "{}", said(&session));
    session.line(&mut link, "/agent");
    session.line(&mut link, "/agent code-explorer");
    assert_eq!(said(&session).matches("/agent <name> <task>   run a helper agent on one task").count(), 2, "{}", said(&session));
    session.line(&mut link, "/agent nobody do it");
    assert!(said(&session).contains("No helper agent is named nobody. /agents lists them."));
    assert_eq!((link.requests.len(), session.busy), (sent, false));
}

#[test]
fn a_helper_gets_a_conversation_of_its_own_with_its_instructions_and_the_task() {
    let (mut session, mut link) = open_with_plugins("helpers-start", Mode::Supervised);
    session.line(&mut link, "/agent code-explorer map the code");
    let (method, params) = last(&link);
    let instructions = params["developerInstructions"].as_str().unwrap_or_default();
    assert_eq!((method, &params["cwd"], &params["ephemeral"], &params["sandbox"]), ("thread/start", &json!("/work"), &json!(true), &json!("read-only")));
    assert!(instructions.starts_with("You are running inside Triton Code") && instructions.ends_with("You are an expert code analyst."), "{instructions}");
    // A helper cannot start helpers.
    assert!(params.get("dynamicTools").is_none() && session.busy);
    answer(&mut session, &mut link, 3, json!({ "thread": { "id": "h1" } }));
    let (method, params) = last(&link);
    assert_eq!((method, &params["threadId"], &params["input"][0]["text"]), ("turn/start", &json!("h1"), &json!("map the code")));
    assert!(said(&session).contains("┌ Agent code-explorer: map the code"), "{}", said(&session));
}

#[test]
fn its_steps_are_counted_and_what_it_does_stays_out_of_the_conversation() {
    let (mut session, mut link) = running("helpers-steps");
    for id in ["c1", "c2"] {
        let item = json!({ "type": "commandExecution", "id": id, "command": "cat zebra.txt", "commandActions": [] });
        notice(&mut session, &mut link, "item/started", json!({ "threadId": "h1", "item": item }));
    }
    notice(&mut session, &mut link, "item/agentMessage/delta", json!({ "threadId": "h1", "delta": "secret words" }));
    let text = said(&session);
    assert!(text.contains("running… · 2 steps"), "{text}");
    assert!(!text.contains("zebra") && !text.contains("secret words"), "{text}");
    // The conversation's own turn is not the helper's.
    assert_eq!(session.feed.turn, None);
}

#[test]
fn its_report_is_shown_and_goes_to_the_agent_with_the_next_message() {
    let (mut session, mut link) = running("helpers-report");
    says(&mut session, &mut link, "h1", "The code has 3 parts.");
    ends(&mut session, &mut link, "h1", "completed");
    assert!(!session.busy && said(&session).contains("The code has 3 parts."), "{}", said(&session));
    assert!(said(&session).contains("done, 0 steps"), "{}", said(&session));
    session.line(&mut link, "thanks");
    let (method, params) = last(&link);
    // The message is only what the user typed; the report goes just before it, as a tool's result.
    assert_eq!((method, &params["threadId"], &params["input"][0]["text"]), ("turn/start", &json!("t1"), &json!("thanks")));
    let (method, params) = &link.requests[link.requests.len() - 2];
    assert_eq!((method.as_str(), &params["threadId"]), ("thread/inject_items", &json!("t1")));
    let (call, result) = (&params["items"][0], &params["items"][1]);
    assert_eq!((&call["type"], &call["name"], &result["type"]), (&json!("function_call"), &json!("run_agent"), &json!("function_call_output")));
    let arguments: Value = serde_json::from_str(call["arguments"].as_str().unwrap_or_default()).expect("arguments");
    assert_eq!(arguments, json!({ "agent": "code-explorer", "task": "map the code" }));
    assert_eq!(result["output"], "The user ran the helper agent code-explorer. Its report:\nThe code has 3 parts.");
    let id = call["call_id"].as_str().unwrap_or_default();
    assert!(call["call_id"] == result["call_id"] && !id.is_empty() && id.len() <= 64, "{id}");
    // Once only.
    ends(&mut session, &mut link, "t1", "completed");
    session.line(&mut link, "more");
    assert_eq!(injected(&link), 1);
}

fn injected(link: &FakeLink) -> usize {
    methods(link).iter().filter(|method| **method == "thread/inject_items").count()
}

#[test]
fn each_report_has_an_id_of_its_own_and_one_the_engine_refuses_is_said() {
    let (mut session, mut link) = running("helpers-two-reports");
    ends(&mut session, &mut link, "h1", "completed");
    session.line(&mut link, "/agent general count");
    let asked = link.requests.len() as u64;
    answer(&mut session, &mut link, asked, json!({ "thread": { "id": "h2" } }));
    ends(&mut session, &mut link, "h2", "completed");
    session.line(&mut link, "thanks");
    let sent = link.requests.len() as u64;
    let items = &link.requests[link.requests.len() - 2].1["items"];
    assert_eq!(items.as_array().map(Vec::len), Some(4));
    assert!(items[0]["call_id"] != items[2]["call_id"], "{items}");
    // The message's own turn goes on.
    session.incoming(&mut link, Incoming::Answer { id: sent - 1, outcome: Err("no items".to_string()) });
    assert!(session.busy && said(&session).contains("Adding the helper agent's report failed"), "{}", said(&session));
}

#[test]
fn escape_stops_a_helper_and_nothing_is_handed_over() {
    let (mut session, mut link) = running("helpers-stop");
    assert!(session.stop(&mut link));
    assert_eq!(last(&link), ("turn/interrupt", &json!({ "threadId": "h1", "turnId": "hu1" })));
    ends(&mut session, &mut link, "h1", "interrupted");
    assert!(!session.busy && said(&session).contains("└ stopped"), "{}", said(&session));
    session.line(&mut link, "next");
    assert_eq!((&last(&link).1["input"][0]["text"], injected(&link)), (&json!("next"), 0));
}

#[test]
fn a_helper_stopped_before_its_conversation_is_open_never_gets_its_task() {
    let (mut session, mut link) = open_with_plugins("helpers-early", Mode::Supervised);
    session.line(&mut link, "/agent code-explorer map the code");
    assert!(session.stop(&mut link));
    answer(&mut session, &mut link, 3, json!({ "thread": { "id": "h1" } }));
    assert_eq!(methods(&link).iter().filter(|method| **method == "turn/start").count(), 0);
    assert!(!session.busy && said(&session).contains("└ stopped"), "{}", said(&session));
}

#[test]
fn a_helper_that_fails_says_why() {
    let (mut session, mut link) = running("helpers-fail");
    let turn = json!({ "id": "hu1", "status": "failed", "error": { "message": "the model is gone" } });
    notice(&mut session, &mut link, "turn/completed", json!({ "threadId": "h1", "turn": turn }));
    assert!(!session.busy && said(&session).contains("the model is gone"), "{}", said(&session));
    // The engine refusing to open its conversation ends it too.
    session.line(&mut link, "/agent code-explorer again");
    let asked = link.requests.len() as u64;
    session.incoming(&mut link, Incoming::Answer { id: asked, outcome: Err("no more conversations".to_string()) });
    assert!(!session.busy && said(&session).contains("no more conversations"), "{}", said(&session));
}

#[test]
fn the_conversation_gets_a_tool_that_starts_helpers_with_a_choice_of_model_and_effort() {
    let (_, link) = open_with_plugins("helpers-tool", Mode::Supervised);
    let tool = &link.requests[1].1["dynamicTools"][0];
    assert_eq!((&tool["type"], &tool["name"]), (&json!("function"), &json!("run_agent")));
    let fields = &tool["inputSchema"]["properties"];
    assert_eq!(fields["agent"]["enum"], json!(["general", "code-explorer"]));
    assert_eq!(fields["model"]["enum"], json!(["api-deepseek-4.1-flash", "api-glm-5.3-flash", "api-muse-glimmer-30b"]));
    assert_eq!(fields["effort"]["enum"], json!(["low", "high"]));
    assert_eq!(tool["inputSchema"]["required"], json!(["agent", "task"]));
    let about = tool["description"].as_str().unwrap_or_default();
    assert!(about.contains("code-explorer: Deeply analyzes existing codebase features") && about.contains("general: Does any task."), "{about}");
    assert!(about.ends_with("api-muse-glimmer-30b, called Muse (none)."), "{about}");
    // The built-in helper is there without any plugin.
    let (_, link) = open("helpers-built-in", Mode::Supervised);
    assert_eq!(link.requests[1].1["dynamicTools"][0]["inputSchema"]["properties"]["agent"]["enum"], json!(["general"]));
}

#[test]
fn the_agent_starts_a_helper_and_gets_its_report_as_the_tool_s_answer() {
    let (mut session, mut link) = in_a_turn("helpers-called");
    let given = json!({ "agent": "code-explorer", "task": "count the files" });
    called(&mut session, &mut link, 9, "c1", given.clone());
    assert_eq!(last(&link).0, "thread/start");
    // The agent's task goes into the helper's instructions: it is never sent as the user's words.
    let instructions = last(&link).1["developerInstructions"].as_str().unwrap_or_default().to_string();
    assert!(instructions.ends_with("You are an expert code analyst.\n\nYour task:\ncount the files"), "{instructions}");
    answer(&mut session, &mut link, 4, json!({ "thread": { "id": "h1" } }));
    assert_eq!(
        (last(&link).0, &last(&link).1["input"]),
        ("turn/start", &json!([{ "type": "text", "text": "Do the task in your instructions.", "text_elements": [] }]))
    );
    says(&mut session, &mut link, "h1", "7 files.");
    ends(&mut session, &mut link, "h1", "completed");
    assert_eq!(link.replies.last(), Some(&(json!(9), answer_of("7 files.", true))));
    // The agent's own turn goes on, and shows the helper as one step with its report.
    assert!(session.busy);
    let item = json!({ "type": "dynamicToolCall", "id": "c1", "tool": "run_agent", "arguments": given, "status": "completed",
                       "contentItems": [{ "type": "inputText", "text": "7 files." }], "success": true });
    notice(&mut session, &mut link, "item/completed", json!({ "threadId": "t1", "turnId": "u1", "item": item }));
    let text = said(&session);
    assert!(text.contains("┌ Agent code-explorer: count the files") && text.contains("└ 7 files."), "{text}");
    // The agent has the report already: nothing is added to the next message.
    ends(&mut session, &mut link, "t1", "completed");
    session.line(&mut link, "ok");
    assert_eq!((&last(&link).1["input"][0]["text"], injected(&link)), (&json!("ok"), 0));
}

#[test]
fn a_call_that_names_no_helper_is_answered_at_once() {
    let (mut session, mut link) = in_a_turn("helpers-wrong");
    let sent = link.requests.len();
    called(&mut session, &mut link, 9, "c1", json!({ "agent": "nobody", "task": "count" }));
    let (id, reply) = link.replies.last().expect("a reply");
    assert_eq!((id, &reply["success"]), (&json!(9), &json!(false)));
    let why = reply["contentItems"][0]["text"].as_str().unwrap_or_default();
    assert!(why.contains("No helper agent is named nobody") && why.contains("The helper agents are: general, code-explorer."), "{why}");
    called(&mut session, &mut link, 10, "c2", json!({ "agent": "code-explorer", "task": " " }));
    assert_eq!(link.replies.last().map(|(id, reply)| (id, &reply["success"])), Some((&json!(10), &json!(false))));
    let params = json!({ "threadId": "t1", "turnId": "u1", "callId": "c3", "tool": "other", "arguments": {} });
    session.incoming(&mut link, Incoming::Ask { id: json!(11), method: "item/tool/call".to_string(), params });
    assert_eq!(link.replies.last(), Some(&(json!(11), answer_of("Triton Code has no tool named other.", false))));
    assert_eq!(link.requests.len(), sent);
}

fn runs_on(link: &FakeLink) -> (&str, &Value, &Value) {
    let (method, params) = last(link);
    (method, &params["model"], &params["collaborationMode"]["settings"]["reasoning_effort"])
}

#[test]
fn the_agent_chooses_a_helper_s_model_and_effort_and_both_are_shown() {
    let (mut session, mut link) = in_a_turn("helpers-chosen");
    let given = json!({ "agent": "general", "task": "count", "model": "api-glm-5.3-flash", "effort": "low" });
    called(&mut session, &mut link, 9, "c1", given.clone());
    answer(&mut session, &mut link, 4, json!({ "thread": { "id": "h1" } }));
    assert_eq!(runs_on(&link), ("turn/start", &json!("api-glm-5.3-flash"), &json!("low")));
    assert_eq!(link.requests.last().map(|(_, params)| &params["collaborationMode"]["settings"]["model"]), Some(&json!("api-glm-5.3-flash")));
    assert!(said(&session).contains("┌ Agent general: count\n│ api-glm-5.3-flash, effort low"), "{}", said(&session));
    says(&mut session, &mut link, "h1", "7.");
    ends(&mut session, &mut link, "h1", "completed");
    let item = json!({ "type": "dynamicToolCall", "id": "c1", "tool": "run_agent", "arguments": given, "status": "completed",
                       "contentItems": [{ "type": "inputText", "text": "7." }], "success": true });
    notice(&mut session, &mut link, "item/completed", json!({ "threadId": "t1", "turnId": "u1", "item": item }));
    assert!(said(&session).contains("│ api-glm-5.3-flash, effort low\n└ 7."), "{}", said(&session));
}

#[test]
fn a_helper_without_a_choice_works_like_the_conversation() {
    let (mut session, mut link) = in_a_turn("helpers-same");
    session.line(&mut link, "/effort high");
    // The plugin's file says "model: sonnet", which the gateway has no name for.
    called(&mut session, &mut link, 9, "c1", json!({ "agent": "code-explorer", "task": "count" }));
    answer(&mut session, &mut link, 4, json!({ "thread": { "id": "h1" } }));
    assert_eq!(runs_on(&link), ("turn/start", &json!("api-glm-5.3"), &json!("high")));
}

#[test]
fn a_helper_the_user_starts_shows_what_it_runs_on() {
    let (session, link) = running("helpers-user-runs");
    assert_eq!(runs_on(&link), ("turn/start", &json!("api-glm-5.3"), &json!(null)));
    assert!(said(&session).contains("┌ Agent code-explorer: map the code\n│ api-glm-5.3\n"), "{}", said(&session));
}

#[test]
fn a_model_or_effort_that_cannot_be_used_is_answered_at_once() {
    let (mut session, mut link) = in_a_turn("helpers-wrong-model");
    let sent = link.requests.len();
    let muse = json!({ "agent": "general", "task": "count", "model": "api-muse-glimmer-30b", "effort": "low" });
    called(&mut session, &mut link, 9, "c1", muse);
    let why = answer_of("api-muse-glimmer-30b takes no effort level: leave effort out.", false);
    assert_eq!(link.replies.last(), Some(&(json!(9), why)));
    called(&mut session, &mut link, 10, "c2", json!({ "agent": "general", "task": "count", "model": "sonnet" }));
    let (id, reply) = link.replies.last().expect("a reply");
    assert_eq!((id, &reply["success"], link.requests.len()), (&json!(10), &json!(false), sent));
}

#[test]
fn at_most_three_helpers_run_at_once_and_the_next_starts_when_one_is_done() {
    let (mut session, mut link) = in_a_turn("helpers-three");
    for (index, call) in ["c1", "c2", "c3", "c4"].iter().enumerate() {
        called(&mut session, &mut link, 20 + index as u64, call, json!({ "agent": "code-explorer", "task": format!("task {call}") }));
    }
    let starts = |link: &FakeLink| methods(link).iter().filter(|method| **method == "thread/start").count();
    // One conversation of the agent's own, and three of helpers.
    assert_eq!(starts(&link), 4);
    assert!(said(&session).contains("waits for a free place"), "{}", said(&session));
    answer(&mut session, &mut link, 4, json!({ "thread": { "id": "h1" } }));
    ends(&mut session, &mut link, "h1", "completed");
    assert_eq!((starts(&link), last(&link).0), (5, "thread/start"));
    assert_eq!(link.replies.last(), Some(&(json!(20), answer_of("It gave no answer.", true))));
}

#[test]
fn the_helpers_the_agent_started_are_stopped_when_its_turn_ends() {
    let (mut session, mut link) = in_a_turn("helpers-orphan");
    called(&mut session, &mut link, 9, "c1", json!({ "agent": "code-explorer", "task": "count" }));
    answer(&mut session, &mut link, 4, json!({ "thread": { "id": "h1" } }));
    notice(&mut session, &mut link, "turn/started", json!({ "threadId": "h1", "turn": { "id": "hu1" } }));
    ends(&mut session, &mut link, "t1", "interrupted");
    assert_eq!(last(&link), ("turn/interrupt", &json!({ "threadId": "h1", "turnId": "hu1" })));
    assert!(!session.busy);
    ends(&mut session, &mut link, "h1", "interrupted");
    // The call belonged to a turn that is over: nothing is answered.
    assert!(link.replies.is_empty() && !session.busy);
}

#[test]
fn a_question_from_a_helper_names_the_helper_and_is_answered_like_any_other() {
    let (mut session, mut link) = running("helpers-ask");
    let params = json!({ "threadId": "h1", "turnId": "hu1", "itemId": "x1", "command": "rm notes.txt", "cwd": "/work" });
    session.incoming(&mut link, Incoming::Ask { id: json!(11), method: "item/commandExecution/requestApproval".to_string(), params: params.clone() });
    let card = session.asking().expect("a question");
    assert_eq!(card.title, "Run command · agent code-explorer");
    assert!(card.summary.ends_with("(agent code-explorer)"), "{}", card.summary);
    session.answer(&mut link, 0);
    assert_eq!(link.replies.last().map(|(id, _)| id), Some(&json!(11)));
    // The same question from the agent itself names nobody.
    let mut own = params;
    own["threadId"] = json!("t1");
    session.incoming(&mut link, Incoming::Ask { id: json!(12), method: "item/commandExecution/requestApproval".to_string(), params: own });
    assert_eq!(session.asking().map(|card| card.title.as_str()), Some("Run command"));
}

#[test]
fn an_engine_that_refuses_the_tool_gets_a_conversation_without_it() {
    let (mut session, mut link) = with_plugins("helpers-refused", Mode::Supervised);
    session.incoming(&mut link, Incoming::Answer { id: 2, outcome: Err("unknown field `dynamicTools`".to_string()) });
    let (method, params) = last(&link);
    assert!(method == "thread/start" && params.get("dynamicTools").is_none());
    assert!(said(&session).contains("The engine did not take the tool") && said(&session).contains("still works"), "{}", said(&session));
    answer(&mut session, &mut link, 3, json!({ "thread": { "id": "t1" } }));
    assert!(!session.done);
    // Refused again, it is a failure like any other.
    let (mut session, mut link) = with_plugins("helpers-refused-twice", Mode::Supervised);
    session.incoming(&mut link, Incoming::Answer { id: 2, outcome: Err("no".to_string()) });
    session.incoming(&mut link, Incoming::Answer { id: 3, outcome: Err("still no".to_string()) });
    assert!(session.done && said(&session).contains("Opening the conversation failed"));
}

#[test]
fn usage_counts_what_the_helpers_used() {
    let (mut session, mut link) = running("helpers-usage");
    notice(&mut session, &mut link, "thread/tokenUsage/updated", json!({ "threadId": "h1", "tokenUsage": { "total": { "totalTokens": 1234 } } }));
    ends(&mut session, &mut link, "h1", "completed");
    session.line(&mut link, "/usage");
    assert!(said(&session).contains("helper agents") && said(&session).contains("1.2k"), "{}", said(&session));
    assert_eq!(session.feed.tokens, 0);
}

#[test]
fn a_fresh_conversation_forgets_the_helpers_and_ignores_what_the_engine_still_says_about_them() {
    let (mut session, mut link) = in_a_turn("helpers-clear");
    called(&mut session, &mut link, 9, "c1", json!({ "agent": "code-explorer", "task": "count" }));
    answer(&mut session, &mut link, 4, json!({ "thread": { "id": "h1" } }));
    ends(&mut session, &mut link, "t1", "interrupted");
    session.line(&mut link, "/clear");
    let opened = link.requests.len() as u64;
    answer(&mut session, &mut link, opened, json!({ "thread": { "id": "t2" } }));
    session.line(&mut link, "hello again");
    assert!(session.busy);
    // The old helper's turn ends late: the new conversation's turn goes on.
    ends(&mut session, &mut link, "h1", "interrupted");
    assert!(session.busy && link.replies.is_empty());
    let params = json!({ "threadId": "h1", "itemId": "x1", "command": "ls" });
    session.incoming(&mut link, Incoming::Ask { id: json!(12), method: "item/commandExecution/requestApproval".to_string(), params });
    assert!(session.asking().is_none() && link.replies.last().map(|(id, _)| id) == Some(&json!(12)));
}
