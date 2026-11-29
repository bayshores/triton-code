//! The agent asks the user: who gets the tool `ask_user`, how a call is shown,
//! answered, refused and left, and how a typed line answers in plain mode.

use serde_json::{Value, json};
use triton_code::args::Mode;
use triton_code::ask;
use triton_code::protocol::Incoming;
use triton_code::session::{INSTRUCTIONS, Session};
use triton_code::team;

use crate::session::{methods, notice, open, said};
use crate::teams::{begins, call, interrupts, leading, replied, start, teams};
use crate::{FakeLink, recorded};

fn option(label: &str) -> Value {
    json!({ "label": label, "description": format!("About {label}.") })
}

fn question(header: &str, many: bool) -> Value {
    json!({ "header": header, "question": format!("Which {header}?"), "options": [option("One"), option("Two"), option("Three")], "multi_select": many })
}

/// The lead's turn runs and it asks these questions: the engine's request 60.
fn asked(name: &str, questions: &[Value]) -> (Session, FakeLink) {
    let (mut session, mut link) = leading(name);
    call(&mut session, &mut link, "t1", 60, ask::TOOL, json!({ "questions": questions }));
    (session, link)
}

/// What the tool answered to request 60.
fn answers(link: &FakeLink) -> Value {
    let (said, success) = replied(link, 60);
    assert!(success, "{said}");
    serde_json::from_str::<Value>(&said).expect("the reply is JSON")["answers"].clone()
}

fn picked(link: &FakeLink, at: usize) -> Value {
    answers(link)[at]["picked"].clone()
}

#[test]
fn a_person_s_conversation_gets_the_question_tool_last_and_is_told_of_it() {
    let (_, link) = teams("asking-tools");
    let params = &link.requests[1].1;
    let tools = params["dynamicTools"].as_array().expect("tools");
    assert_eq!(tools.last(), Some(&ask::tool()));
    assert_eq!(params["developerInstructions"], format!("{INSTRUCTIONS}\n\n{}", ask::SENTENCE));
    let (_, link) = open("asking-none", Mode::Supervised);
    let params = &link.requests[1].1;
    assert_eq!(params["developerInstructions"], INSTRUCTIONS);
    assert!(!params["dynamicTools"].to_string().contains(ask::TOOL));
}

#[test]
fn a_call_shows_the_questions_and_a_pick_answers_the_tool() {
    let (mut session, mut link) = asked("asking-one", &[question("size", false)]);
    let card = session.asking().expect("a question");
    assert_eq!(card.quiz.as_ref().map(|quiz| quiz.questions[0].words.as_str()), Some("Which size?"));
    assert!(link.replies.is_empty());
    session.answer(&mut link, 1);
    assert_eq!(picked(&link, 0), json!(["Two"]));
    assert!(session.asking().is_none() && session.busy, "the turn goes on");
}

#[test]
fn several_questions_are_answered_only_when_they_are_sent() {
    let (mut session, mut link) = asked("asking-two", &[question("size", false), question("checks", true)]);
    session.quiz(&mut link, |quiz| quiz.pick(0));
    session.quiz(&mut link, |quiz| quiz.pick(2));
    session.quiz(&mut link, |quiz| quiz.pick(1));
    session.quiz(&mut link, ask::Quiz::confirm);
    assert!(link.replies.is_empty() && session.asking().is_some());
    session.quiz(&mut link, ask::Quiz::send);
    assert_eq!((picked(&link, 0), picked(&link, 1)), (json!(["One"]), json!(["Two", "Three"])));
}

#[test]
fn a_call_with_bad_questions_is_refused_with_the_reason_and_nothing_is_shown() {
    let (session, link) = asked("asking-bad", &[]);
    assert_eq!(replied(&link, 60), ("Give 1 to 4 questions.".to_string(), false));
    assert!(session.asking().is_none());
}

#[test]
fn only_the_main_conversation_with_a_person_there_may_ask() {
    let asks = json!({ "questions": [question("size", false)] });
    let (mut session, mut link) = open("asking-piped", Mode::Supervised);
    call(&mut session, &mut link, "t1", 60, ask::TOOL, asks.clone());
    assert!(session.asking().is_none() && !replied(&link, 60).1);
    let (mut session, mut link) = leading("asking-mate");
    start(&mut session, &mut link, "ada", "m1");
    call(&mut session, &mut link, "m1", 61, ask::TOOL, asks);
    assert!(session.asking().is_none() && !replied(&link, 61).1);
}

#[test]
fn leaving_a_question_tells_the_tool_then_stops_the_turn() {
    let (mut session, mut link) = asked("asking-leave", &[question("size", false)]);
    session.refuse(&mut link);
    assert_eq!(replied(&link, 60), (ask::DECLINED.to_string(), false));
    assert_eq!(interrupts(&link), ["t1"]);
    assert!(session.asking().is_none() && !said(&session).contains(team::TEAM_WAITS), "{}", said(&session));
}

#[test]
fn leaving_a_question_holds_the_team_but_lets_it_finish_what_it_does() {
    let (mut session, mut link) = leading("asking-hold");
    start(&mut session, &mut link, "ada", "m1");
    call(&mut session, &mut link, "t1", 60, ask::TOOL, json!({ "questions": [question("size", false)] }));
    session.stop(&mut link);
    assert_eq!(interrupts(&link), ["t1"], "the teammate goes on");
    assert!(said(&session).contains(team::TEAM_WAITS), "{}", said(&session));
}

#[test]
fn input_that_ends_leaves_the_question() {
    let (mut session, mut link) = asked("asking-drain", &[question("size", false)]);
    session.drain(&mut link);
    assert_eq!(replied(&link, 60), (ask::DECLINED.to_string(), false));
}

#[test]
fn a_typed_line_picks_by_number_and_several_numbers_by_commas() {
    let (mut session, mut link) = asked("asking-lines", &[question("size", false), question("checks", true)]);
    session.line(&mut link, " 2 ");
    session.line(&mut link, "1, 3");
    assert!(link.replies.is_empty());
    session.line(&mut link, "1");
    assert_eq!((picked(&link, 0), picked(&link, 1)), (json!(["Two"]), json!(["One", "Three"])));
}

#[test]
fn a_typed_line_that_is_not_a_number_is_the_answer() {
    let (mut session, mut link) = asked("asking-words", &[question("size", false)]);
    session.line(&mut link, "something between");
    assert_eq!(answers(&link)[0]["typed"], "something between");
}

#[test]
fn an_empty_line_or_a_number_that_is_not_offered_asks_again() {
    let (mut session, mut link) = asked("asking-again", &[question("size", false)]);
    for line in ["", "  ", "0", "4", "1,2"] {
        session.line(&mut link, line);
        assert!(link.replies.is_empty() && session.asking().is_some(), "{line:?}");
    }
    assert!(session.waiting_lines().is_empty());
}

#[test]
fn quit_and_a_shell_line_work_while_a_question_is_open() {
    let (mut session, mut link) = asked("asking-quit", &[question("size", false)]);
    session.line(&mut link, "!ls");
    assert!(link.replies.is_empty() && session.asking().is_some());
    assert_eq!(session.waiting_lines(), ["!ls"], "the turn runs, so it waits");
    session.line(&mut link, "/quit");
    assert!(session.done);
}

#[test]
fn a_question_goes_away_when_its_turn_ends() {
    let (mut session, mut link) = asked("asking-ended", &[question("size", false)]);
    begins(&mut session, &mut link, "t1");
    notice(&mut session, &mut link, "turn/completed", json!({ "threadId": "t1", "turn": { "id": "t1-u", "status": "failed", "error": null } }));
    assert!(session.asking().is_none() && link.replies.is_empty());
}

#[test]
fn a_recorded_question_is_one_step_that_shows_what_was_asked_and_answered() {
    let (mut session, mut link) = teams("asking-recorded");
    for (method, params) in recorded("ask").into_iter().take(3) {
        if method != "item/tool/call" {
            notice(&mut session, &mut link, &method, params);
            continue;
        }
        session.incoming(&mut link, Incoming::Ask { id: json!(0), method, params });
        for choice in [3, 2] {
            session.quiz(&mut link, |quiz| quiz.pick(choice));
        }
        session.quiz(&mut link, ask::Quiz::send);
    }
    let shown = said(&session);
    assert!(shown.contains("Question") && shown.contains("Language, Testing"), "{shown}");
    assert!(shown.contains("Which language should I use? → Rust") && shown.contains("How should I test it? → No tests"), "{shown}");
    assert!(!shown.contains("\"picked\""), "{shown}");
    assert!(methods(&link).len() == 2);
}

#[test]
fn a_question_the_engine_gave_up_on_before_the_reply_arrived_still_says_it_was_not_answered() {
    let (mut session, mut link) = asked("asking-cancelled", &[question("size", false)]);
    let item = |status: &str| {
        json!({ "threadId": "t1", "turnId": "t1-u", "item": { "type": "dynamicToolCall", "id": "c1", "tool": ask::TOOL,
        "arguments": { "questions": [question("size", false)] }, "status": status, "contentItems": null, "success": if status == "failed" { json!(false) } else { json!(null) } } })
    };
    notice(&mut session, &mut link, "item/started", item("inProgress"));
    session.refuse(&mut link);
    notice(&mut session, &mut link, "item/completed", item("failed"));
    let shown = said(&session);
    assert!(shown.contains(ask::DECLINED) && !shown.contains("failed"), "{shown}");
}
