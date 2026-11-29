//! Teams at work: teammates start, send and receive messages, ask questions
//! and stop. The engine only records what it is sent. A message is delivered
//! the way the real gateway took it on 2026-11-28: as a call and its result,
//! followed by one fixed line that starts a turn or joins the running one.

use serde_json::{Value, json};
use triton_code::args::Mode;
use triton_code::protocol::Incoming;
use triton_code::session::{Effect, Session, Setup};
use triton_code::team;

use crate::FakeLink;
use crate::session::{answer, methods, notice, open, said, setup};

/// A session with a person at the keyboard whose conversation "t1" is open.
fn teams_with(name: &str, live: bool) -> (Session, FakeLink) {
    let setup = Setup { team: true, ..setup(name, Mode::Supervised, live) };
    let (mut session, mut link) = (Session::new(setup), FakeLink::default());
    session.open(&mut link, "0.1.0", None, false);
    answer(&mut session, &mut link, 2, json!({ "thread": { "id": "t1" } }));
    (session, link)
}

pub(crate) fn teams(name: &str) -> (Session, FakeLink) {
    teams_with(name, true)
}

/// The same, and the lead's turn "u1" runs.
pub(crate) fn leading(name: &str) -> (Session, FakeLink) {
    let (mut session, mut link) = teams(name);
    session.line(&mut link, "start a team");
    notice(&mut session, &mut link, "turn/started", json!({ "threadId": "t1", "turn": { "id": "u1" } }));
    (session, link)
}

/// The conversation `thread` calls a tool: the engine's request `id`.
pub(crate) fn call(session: &mut Session, link: &mut FakeLink, thread: &str, id: u64, tool: &str, given: Value) {
    let item = json!({ "type": "dynamicToolCall", "id": format!("c{id}"), "tool": tool, "arguments": given, "status": "inProgress" });
    notice(session, link, "item/started", json!({ "threadId": thread, "turnId": "u", "item": item }));
    let params = json!({ "threadId": thread, "turnId": "u", "callId": format!("c{id}"), "namespace": null, "tool": tool, "arguments": given });
    session.incoming(link, Incoming::Ask { id: json!(id), method: "item/tool/call".to_string(), params });
}

pub(crate) fn send(session: &mut Session, link: &mut FakeLink, thread: &str, id: u64, to: &str, message: &str) {
    call(session, link, thread, id, team::SEND, json!({ "to": to, "message": message }));
}

/// The lead starts a teammate; its conversation `thread` opens and its turn "<thread>-u" runs.
pub(crate) fn start(session: &mut Session, link: &mut FakeLink, name: &str, thread: &str) {
    call(session, link, "t1", 30, team::START, json!({ "name": name, "task": "read the tests" }));
    let asked = link.requests.len() as u64;
    answer(session, link, asked, json!({ "thread": { "id": thread } }));
    begins(session, link, thread);
}

pub(crate) fn begins(session: &mut Session, link: &mut FakeLink, thread: &str) {
    notice(session, link, "turn/started", json!({ "threadId": thread, "turn": { "id": format!("{thread}-u") } }));
}

pub(crate) fn ends(session: &mut Session, link: &mut FakeLink, thread: &str, status: &str) {
    notice(session, link, "turn/completed", json!({ "threadId": thread, "turn": { "id": "x", "status": status, "error": null } }));
}

fn last(link: &FakeLink) -> (&str, &Value) {
    let (method, params) = link.requests.last().expect("a request");
    (method.as_str(), params)
}

/// The methods of the requests sent after the first `before`.
pub(crate) fn since(link: &FakeLink, before: usize) -> Vec<&str> {
    methods(link).split_off(before)
}

pub(crate) fn replied(link: &FakeLink, id: u64) -> (String, bool) {
    let (_, result) = link.replies.iter().rev().find(|(asked, _)| *asked == json!(id)).expect("an answer");
    (result["contentItems"][0]["text"].as_str().unwrap_or_default().to_string(), result["success"] == true)
}

fn no(text: &str) -> (String, bool) {
    (text.to_string(), false)
}

fn yes(text: &str) -> (String, bool) {
    (text.to_string(), true)
}

/// What the delivery sent as request `at` says.
pub(crate) fn delivered(link: &FakeLink, at: usize) -> (&str, &str) {
    let params = &link.requests[at].1;
    (params["threadId"].as_str().unwrap_or_default(), params["items"][1]["output"].as_str().unwrap_or_default())
}

/// The texts the turn sent as request `at` starts with.
pub(crate) fn input(link: &FakeLink, at: usize) -> (&str, &str) {
    let params = &link.requests[at].1;
    (params["threadId"].as_str().unwrap_or_default(), params["input"][0]["text"].as_str().unwrap_or_default())
}

pub(crate) fn command_question(session: &mut Session, link: &mut FakeLink, thread: &str, id: u64) {
    let params = json!({ "threadId": thread, "turnId": "u", "itemId": "x1", "command": "rm notes.txt", "cwd": "/work" });
    session.incoming(link, Incoming::Ask { id: json!(id), method: "item/commandExecution/requestApproval".to_string(), params });
}

pub(crate) fn interrupts(link: &FakeLink) -> Vec<&str> {
    let asked = link.requests.iter().filter(|(method, _)| method == "turn/interrupt");
    asked.map(|(_, params)| params["threadId"].as_str().unwrap_or_default()).collect()
}

#[test]
fn only_a_session_with_a_person_at_the_keyboard_gets_the_team_tools() {
    let (_, link) = teams("teams-tools");
    let tools = link.requests[1].1["dynamicTools"].as_array().expect("tools");
    let names: Vec<&str> = tools.iter().filter_map(|tool| tool["name"].as_str()).collect();
    assert_eq!(names, ["run_agent", "start_teammate", "send_team_message", "stop_teammate", "ask_user"]);
    assert_eq!(tools[1]["inputSchema"]["properties"]["agent"]["enum"], json!(["general"]));
    let (mut session, mut link) = open("teams-none", Mode::Supervised);
    assert_eq!(link.requests[1].1["dynamicTools"].as_array().map(Vec::len), Some(1));
    call(&mut session, &mut link, "t1", 40, team::START, json!({ "name": "ada", "task": "x" }));
    assert_eq!(replied(&link, 40), no(team::NOT_HERE));
}

#[test]
fn a_teammate_gets_a_temporary_conversation_with_its_task_in_the_instructions() {
    let (mut session, mut link) = leading("teams-start");
    call(&mut session, &mut link, "t1", 50, team::START, json!({ "name": "Ada", "task": "read the tests", "effort": "low" }));
    let (method, params) = last(&link);
    let instructions = params["developerInstructions"].as_str().unwrap_or_default();
    assert_eq!((method, &params["ephemeral"], &params["sandbox"]), ("thread/start", &json!(true), &json!("read-only")));
    assert_eq!(params["dynamicTools"], json!([team::send_tool()]));
    assert!(instructions.starts_with("You are running inside Triton Code") && instructions.contains("You are the teammate ada"), "{instructions}");
    assert!(instructions.ends_with("Your task:\nread the tests"), "{instructions}");
    assert!(link.replies.is_empty() && said(&session).contains("start_teammate Ada"), "{}", said(&session));
    let asked = link.requests.len() as u64;
    answer(&mut session, &mut link, asked, json!({ "thread": { "id": "m1" } }));
    assert_eq!(replied(&link, 50), yes(&team::started("ada")));
    // The first message is a fixed line: the task is never the user's own words.
    let (method, params) = last(&link);
    assert_eq!((method, input(&link, link.requests.len() - 1)), ("turn/start", ("m1", "Do the task in your instructions.")));
    let collaboration = &params["collaborationMode"];
    assert_eq!((&collaboration["mode"], &collaboration["settings"]["reasoning_effort"]), (&json!("default"), &json!("low")));
    assert!(session.working());
}

#[test]
fn a_message_to_the_busy_lead_arrives_as_a_tool_result_in_its_turn() {
    let (mut session, mut link) = leading("teams-to-lead");
    start(&mut session, &mut link, "ada", "m1");
    let before = link.requests.len();
    send(&mut session, &mut link, "m1", 60, "Lead", "found it");
    assert_eq!(replied(&link, 60), yes(team::SENT));
    assert_eq!(since(&link, before), ["thread/inject_items", "turn/start"]);
    assert_eq!(delivered(&link, before), ("t1", "Message from ada:\nfound it"));
    assert_eq!(input(&link, before + 1), ("t1", team::ARRIVED));
    assert!(said(&session).contains("ada → lead: found it"), "{}", said(&session));
}

#[test]
fn an_idle_lead_is_woken_when_a_teammate_finishes() {
    let (mut session, mut link) = leading("teams-finish");
    start(&mut session, &mut link, "ada", "m1");
    ends(&mut session, &mut link, "t1", "completed");
    assert!(!session.busy && session.working());
    notice(&mut session, &mut link, "item/completed", json!({ "threadId": "m1", "item": { "type": "agentMessage", "id": "a1", "text": "All pass." } }));
    let before = link.requests.len();
    ends(&mut session, &mut link, "m1", "completed");
    assert_eq!(since(&link, before), ["thread/inject_items", "turn/start"]);
    assert_eq!(delivered(&link, before), ("t1", "Message from ada:\nI am idle now. My last answer: All pass."));
    assert!(session.busy && said(&session).contains("ada → lead: I am idle now."), "{}", said(&session));
}

#[test]
fn a_message_wakes_an_idle_teammate_and_joins_a_busy_one() {
    let (mut session, mut link) = leading("teams-to-mate");
    start(&mut session, &mut link, "ada", "m1");
    ends(&mut session, &mut link, "m1", "completed");
    let before = link.requests.len();
    send(&mut session, &mut link, "t1", 61, "ada", "check b");
    assert_eq!(since(&link, before), ["thread/inject_items", "turn/start"]);
    assert_eq!(delivered(&link, before), ("m1", "Message from lead:\ncheck b"));
    assert_eq!(input(&link, before + 1), ("m1", team::ARRIVED));
    begins(&mut session, &mut link, "m1");
    send(&mut session, &mut link, "t1", 62, "ada", "and c");
    assert_eq!(since(&link, before + 2), ["thread/inject_items", "turn/start"]);
    // To nobody, or with nothing in it.
    send(&mut session, &mut link, "t1", 63, "zed", "x");
    assert_eq!(replied(&link, 63), no(&team::not_sent(&["ada"])));
    send(&mut session, &mut link, "t1", 64, "ada", "  ");
    assert_eq!(replied(&link, 64), no(team::EMPTY));
}

#[test]
fn teammates_write_to_each_other_and_the_user_sees_it() {
    let (mut session, mut link) = leading("teams-between");
    start(&mut session, &mut link, "ada", "m1");
    start(&mut session, &mut link, "bo", "m2");
    let before = link.requests.len();
    send(&mut session, &mut link, "m1", 60, "bo", "is it green");
    assert_eq!(delivered(&link, before), ("m2", "Message from ada:\nis it green"));
    assert!(said(&session).contains("ada → bo: is it green"), "{}", said(&session));
    send(&mut session, &mut link, "m1", 61, "ada", "me");
    assert_eq!(replied(&link, 61), no(&team::not_sent(&["lead", "bo"])));
}

#[test]
fn a_teammate_that_cannot_start_says_why() {
    let (mut session, mut link) = leading("teams-names");
    for (name, thread) in [("ada", "m1"), ("bo", "m2"), ("cy", "m3")] {
        start(&mut session, &mut link, name, thread);
    }
    let before = link.requests.len();
    call(&mut session, &mut link, "t1", 40, team::START, json!({ "name": "dee", "task": "x" }));
    assert_eq!((replied(&link, 40), link.requests.len()), (no(team::NOT_STARTED), before));
    call(&mut session, &mut link, "t1", 41, team::STOP, json!({ "name": "CY" }));
    assert_eq!(replied(&link, 41), yes(team::STOPPED));
    for (id, given, why) in [
        (42, json!({ "name": "ada", "task": "x" }), team::NOT_STARTED),
        (43, json!({ "name": "dee", "task": " " }), "Not started: give the teammate a task."),
        (44, json!({ "name": "dee", "task": "x", "model": "gpt-9" }), "Not started: An agent cannot be given the model gpt-9."),
        (45, json!({ "name": "dee", "task": "x", "agent": "nobody" }), "Not started: No helper agent is named nobody."),
    ] {
        call(&mut session, &mut link, "t1", id, team::START, given);
        let (text, success) = replied(&link, id);
        assert!(!success && text.starts_with(why), "{text}");
    }
    call(&mut session, &mut link, "t1", 46, team::START, json!({ "name": "dee", "task": "x" }));
    let asked = link.requests.len() as u64;
    session.incoming(&mut link, Incoming::Answer { id: asked, outcome: Err("no room".to_string()) });
    assert_eq!(replied(&link, 46), no("Not started: no room"));
    start(&mut session, &mut link, "dee", "m4");
}

#[test]
fn three_helpers_or_teammates_work_at_once_and_the_rest_wait() {
    let (mut session, mut link) = leading("teams-places");
    for (name, thread) in [("ada", "m1"), ("bo", "m2"), ("cy", "m3")] {
        start(&mut session, &mut link, name, thread);
    }
    let starts = |link: &FakeLink| methods(link).iter().filter(|method| **method == "thread/start").count();
    let before = starts(&link);
    call(&mut session, &mut link, "t1", 70, "run_agent", json!({ "agent": "general", "task": "count" }));
    assert!(starts(&link) == before && said(&session).contains("waits for a free place"), "{}", said(&session));
    ends(&mut session, &mut link, "m1", "completed");
    assert_eq!(starts(&link), before + 1);
    // All places are taken again: ada is woken only when one is free.
    let sent = link.requests.len();
    send(&mut session, &mut link, "t1", 71, "ada", "more");
    assert_eq!(link.requests.len(), sent);
    ends(&mut session, &mut link, "m2", "completed");
    assert!((sent..link.requests.len()).any(|at| input(&link, at) == ("m1", team::ARRIVED)), "{:?}", since(&link, sent));
}

#[test]
fn a_teammate_s_question_carries_its_name_and_stays_when_the_lead_s_turn_ends() {
    let (mut session, mut link) = leading("teams-ask");
    start(&mut session, &mut link, "ada", "m1");
    start(&mut session, &mut link, "bo", "m2");
    session.line(&mut link, "next");
    command_question(&mut session, &mut link, "m1", 80);
    assert_eq!(session.asking().map(|card| card.title.as_str()), Some("Run command · agent ada"));
    ends(&mut session, &mut link, "t1", "completed");
    let before = link.requests.len();
    // While a question is on screen nothing is delivered to the lead, and typed lines wait.
    send(&mut session, &mut link, "m2", 81, "lead", "hi");
    assert!(session.asking().is_some() && link.requests.len() == before && session.waiting() == 1);
    session.answer(&mut link, 0);
    assert_eq!(link.replies.last(), Some(&(json!(80), json!({ "decision": "accept" }))));
    assert_eq!(since(&link, before), ["turn/start", "thread/inject_items", "turn/start"]);
    assert_eq!(input(&link, before), ("t1", "next"));
}

#[test]
fn leaving_a_teammate_s_question_stops_only_that_teammate() {
    let (mut session, mut link) = leading("teams-leave");
    start(&mut session, &mut link, "ada", "m1");
    let question = json!({ "id": "a", "header": "H", "question": "Which?", "options": [{ "label": "x", "description": "" }] });
    let params = json!({ "threadId": "m1", "turnId": "u", "itemId": "q1", "questions": [question] });
    session.incoming(&mut link, Incoming::Ask { id: json!(82), method: "item/tool/requestUserInput".to_string(), params });
    session.refuse(&mut link);
    assert_eq!(interrupts(&link), ["m1"]);
    let before = link.requests.len();
    ends(&mut session, &mut link, "m1", "interrupted");
    assert_eq!(delivered(&link, before), ("t1", "Message from ada:\nI am idle now. My turn was interrupted."));
}

#[test]
fn escape_stops_all_work_and_the_team_waits_for_the_user() {
    let (mut session, mut link) = leading("teams-escape");
    start(&mut session, &mut link, "ada", "m1");
    assert!(session.stop(&mut link));
    assert_eq!(interrupts(&link), ["m1", "t1"]);
    assert!(said(&session).contains(team::TEAM_WAITS), "{}", said(&session));
    let before = link.requests.len();
    ends(&mut session, &mut link, "m1", "interrupted");
    ends(&mut session, &mut link, "t1", "interrupted");
    assert!(link.requests.len() == before && !session.busy && !session.working());
    session.line(&mut link, "/tell ada go on");
    assert_eq!((since(&link, before), input(&link, before)), (vec!["turn/start"], ("m1", "go on")));
    // With the lead idle, a working teammate is still something to stop.
    begins(&mut session, &mut link, "m1");
    assert!(!session.busy && session.stop(&mut link));
    assert_eq!(interrupts(&link).last(), Some(&"m1"));
}

#[test]
fn after_twenty_turns_started_by_messages_the_team_waits() {
    let (mut session, mut link) = leading("teams-pause");
    start(&mut session, &mut link, "ada", "m1");
    ends(&mut session, &mut link, "t1", "completed");
    for turn in 0..u64::from(team::AUTO_TURNS) {
        send(&mut session, &mut link, "m1", 100 + turn, "lead", "again");
        assert_eq!(input(&link, link.requests.len() - 1), ("t1", team::ARRIVED), "turn {turn}");
        notice(&mut session, &mut link, "turn/started", json!({ "threadId": "t1", "turn": { "id": "u" } }));
        ends(&mut session, &mut link, "t1", "completed");
    }
    let before = link.requests.len();
    send(&mut session, &mut link, "m1", 200, "lead", "once more");
    assert!(link.requests.len() == before && said(&session).contains("20 turns"), "{}", said(&session));
    session.line(&mut link, "ok");
    assert_eq!(since(&link, before), ["turn/start", "thread/inject_items", "turn/start"]);
    assert_eq!(delivered(&link, before + 1), ("t1", "Message from ada:\nonce more"));
}

#[test]
fn the_user_sees_the_teammates_and_stops_one() {
    let (mut session, mut link) = leading("teams-commands");
    start(&mut session, &mut link, "ada", "m1");
    let item = json!({ "type": "commandExecution", "id": "x1", "command": "ls", "status": "inProgress" });
    notice(&mut session, &mut link, "item/started", json!({ "threadId": "m1", "item": item }));
    notice(&mut session, &mut link, "thread/tokenUsage/updated", json!({ "threadId": "m1", "tokenUsage": { "total": { "totalTokens": 1200 } } }));
    session.line(&mut link, "/team");
    assert!(said(&session).contains("ada · api-glm-5.3 · working · 1 step · 1.2k tokens"), "{}", said(&session));
    session.line(&mut link, "/usage");
    assert!(said(&session).contains("teammates") && session.feed.tokens == 0, "{}", said(&session));
    session.line(&mut link, "/team ADA");
    let ada = session.agents()[0].id;
    assert_eq!(session.effects.pop(), Some(Effect::Watch(ada)));
    assert!(session.agent_log(ada).is_some() && session.agents().len() == 1);
    for line in ["/team bo", "/team stop bo", "/tell bo hi"] {
        session.line(&mut link, line);
    }
    assert_eq!(said(&session).matches("No teammate is called bo.").count(), 3, "{}", said(&session));
    session.line(&mut link, "/tell ada");
    assert!(said(&session).contains("/tell <name> <message>"), "{}", said(&session));
    session.line(&mut link, "/team stop ada");
    assert!(interrupts(&link) == ["m1"] && said(&session).contains("Stopped ada."), "{}", said(&session));
    let before = link.requests.len();
    ends(&mut session, &mut link, "m1", "interrupted");
    session.line(&mut link, "/team");
    assert!(link.requests.len() == before && said(&session).contains("No teammates."), "{}", said(&session));
}

#[test]
fn the_plain_view_prints_a_teammate_and_without_a_person_there_are_no_teams() {
    let (mut session, mut link) = teams_with("teams-plain", false);
    start(&mut session, &mut link, "ada", "m1");
    notice(&mut session, &mut link, "item/completed", json!({ "threadId": "m1", "item": { "type": "agentMessage", "id": "a1", "text": "Green." } }));
    session.line(&mut link, "/team ada");
    assert!(session.effects.is_empty() && said(&session).contains("Task: read the tests") && said(&session).contains("Green."), "{}", said(&session));
    let (mut session, mut link) = open("teams-unavailable", Mode::Supervised);
    session.line(&mut link, "/team");
    session.line(&mut link, "/tell ada hi");
    assert_eq!(said(&session).matches("Teams need a person").count(), 2, "{}", said(&session));
}

#[test]
fn a_fresh_conversation_or_a_dead_engine_ends_the_team() {
    let (mut session, mut link) = leading("teams-clear");
    start(&mut session, &mut link, "ada", "m1");
    ends(&mut session, &mut link, "t1", "completed");
    command_question(&mut session, &mut link, "m1", 83);
    session.refuse(&mut link);
    session.line(&mut link, "/clear");
    assert_eq!(interrupts(&link), ["m1"]);
    let before = link.requests.len();
    ends(&mut session, &mut link, "m1", "interrupted");
    session.line(&mut link, "/team");
    assert!(link.requests.len() == before && said(&session).contains("No teammates."), "{}", said(&session));
    let (mut session, mut link) = leading("teams-dead");
    start(&mut session, &mut link, "ada", "m1");
    command_question(&mut session, &mut link, "m1", 84);
    session.incoming(&mut link, Incoming::Closed);
    assert!(session.done && session.asking().is_none() && !session.working());
}

#[test]
fn only_the_lead_starts_and_stops_and_a_stopped_teammate_is_answered_no() {
    let (mut session, mut link) = leading("teams-who");
    start(&mut session, &mut link, "ada", "m1");
    call(&mut session, &mut link, "m1", 90, team::START, json!({ "name": "bo", "task": "x" }));
    assert_eq!(replied(&link, 90), no("Triton Code has no tool named start_teammate."));
    call(&mut session, &mut link, "m1", 91, "run_agent", json!({ "agent": "general", "task": "x" }));
    assert_eq!(replied(&link, 91), no("Triton Code has no tool named run_agent."));
    call(&mut session, &mut link, "t1", 92, team::STOP, json!({ "name": "bo" }));
    assert_eq!(replied(&link, 92), no(team::NO_SUCH));
    call(&mut session, &mut link, "t1", 93, team::STOP, json!({ "name": "ada" }));
    assert_eq!((replied(&link, 93), interrupts(&link)), (yes(team::STOPPED), vec!["m1"]));
    send(&mut session, &mut link, "m1", 94, "lead", "x");
    assert_eq!(replied(&link, 94), no("This agent was stopped."));
}

#[test]
fn a_teammate_stopped_early_never_works() {
    let (mut session, mut link) = leading("teams-early");
    call(&mut session, &mut link, "t1", 50, team::START, json!({ "name": "ada", "task": "x" }));
    let opening = link.requests.len() as u64;
    call(&mut session, &mut link, "t1", 51, team::STOP, json!({ "name": "ada" }));
    assert_eq!(replied(&link, 50), no("Not started: it was stopped."));
    answer(&mut session, &mut link, opening, json!({ "thread": { "id": "m1" } }));
    assert_eq!(link.requests.len() as u64, opening);
    // Stopped after its task went out and before the engine named the turn: the turn is stopped when it is named.
    call(&mut session, &mut link, "t1", 52, team::START, json!({ "name": "bo", "task": "x" }));
    let opening = link.requests.len() as u64;
    answer(&mut session, &mut link, opening, json!({ "thread": { "id": "m2" } }));
    call(&mut session, &mut link, "t1", 53, team::STOP, json!({ "name": "bo" }));
    assert!(interrupts(&link).is_empty());
    begins(&mut session, &mut link, "m2");
    assert_eq!(interrupts(&link), ["m2"]);
}

#[test]
fn a_teammate_whose_turn_the_engine_refuses_is_reported() {
    let (mut session, mut link) = leading("teams-refused");
    call(&mut session, &mut link, "t1", 50, team::START, json!({ "name": "ada", "task": "x" }));
    let opening = link.requests.len() as u64;
    answer(&mut session, &mut link, opening, json!({ "thread": { "id": "m1" } }));
    let turn = link.requests.len();
    session.incoming(&mut link, Incoming::Answer { id: turn as u64, outcome: Err("the model is gone".to_string()) });
    assert_eq!(delivered(&link, turn), ("t1", "Message from ada:\nI am idle now. My turn failed: the model is gone"));
    session.line(&mut link, "/team");
    assert!(said(&session).contains("ada · api-glm-5.3 · idle"), "{}", said(&session));
}

#[test]
fn the_user_s_waiting_line_goes_before_a_team_message() {
    let (mut session, mut link) = leading("teams-first");
    start(&mut session, &mut link, "ada", "m1");
    session.line(&mut link, "next");
    let before = link.requests.len();
    send(&mut session, &mut link, "m1", 60, "lead", "hi");
    assert_eq!(link.requests.len(), before);
    ends(&mut session, &mut link, "t1", "completed");
    assert_eq!(since(&link, before), ["turn/start", "thread/inject_items", "turn/start"]);
    assert_eq!((input(&link, before), input(&link, before + 2)), (("t1", "next"), ("t1", team::ARRIVED)));
}

#[test]
fn a_refused_compaction_does_not_keep_the_lead_s_messages_back() {
    let (mut session, mut link) = leading("teams-compact");
    start(&mut session, &mut link, "ada", "m1");
    ends(&mut session, &mut link, "t1", "completed");
    session.line(&mut link, "/compact");
    let asked = link.requests.len();
    send(&mut session, &mut link, "m1", 60, "lead", "hi");
    assert_eq!(link.requests.len(), asked);
    session.incoming(&mut link, Incoming::Answer { id: asked as u64, outcome: Err("no".to_string()) });
    assert_eq!(since(&link, asked), ["thread/inject_items", "turn/start"]);
}

#[test]
fn the_lead_hears_what_the_user_told_a_teammate_with_its_next_message() {
    let (mut session, mut link) = leading("teams-told");
    start(&mut session, &mut link, "ada", "m1");
    session.line(&mut link, "/tell ada add one");
    let before = link.requests.len();
    send(&mut session, &mut link, "m1", 60, "lead", "it is 71");
    assert_eq!(delivered(&link, before), ("t1", "Message from ada:\nThe user wrote to me directly: add one\n\nit is 71"));
    // The row on screen is the message alone, and the lead is told once.
    assert!(said(&session).contains("ada → lead: it is 71"), "{}", said(&session));
    let before = link.requests.len();
    send(&mut session, &mut link, "m1", 61, "lead", "done");
    assert_eq!(delivered(&link, before), ("t1", "Message from ada:\ndone"));
}
