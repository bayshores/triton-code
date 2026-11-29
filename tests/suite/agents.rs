//! Agents the user can open: every helper and teammate keeps a conversation of
//! its own, can be written to, also after its task, and can be stopped alone.
//! Verified live on 2026-11-29: a helper that has reported takes another turn.

use serde_json::{Value, json};
use triton_code::protocol::Incoming;
use triton_code::report::export_text;
use triton_code::session::{Session, Skill};
use triton_code::team::{self, State};

use crate::FakeLink;
use crate::helpers::{ends, running, says};
use crate::session::{answer, notice, said};
use crate::teams::{begins, call, command_question, delivered, input, interrupts, leading, replied, send, since, start, teams};

/// The agents the session lists, as (name, state).
pub(crate) fn listed(session: &Session) -> Vec<(String, State)> {
    session.agents().into_iter().map(|agent| (agent.name, agent.state)).collect()
}

pub(crate) fn id_of(session: &Session, name: &str) -> u64 {
    session.agents().into_iter().find(|agent| agent.name == name).unwrap_or_else(|| panic!("no agent {name}: {:?}", listed(session))).id
}

/// An agent's own conversation as text.
pub(crate) fn chat(session: &Session, name: &str) -> String {
    let log = session.agent_log(id_of(session, name)).expect("its conversation");
    export_text(&log.entries, "/work", "/home", 0)
}

fn refused(session: &mut Session, link: &mut FakeLink, reason: &str) {
    let id = link.requests.len() as u64;
    session.incoming(link, Incoming::Answer { id, outcome: Err(reason.to_string()) });
}

/// The user's helper has reported, and the lead's conversation "t1" heard it with a message.
fn reported(name: &str) -> (Session, FakeLink) {
    let (mut session, mut link) = running(name);
    says(&mut session, &mut link, "h1", "It has 3 parts.");
    ends(&mut session, &mut link, "h1", "completed");
    session.line(&mut link, "first");
    ends(&mut session, &mut link, "t1", "completed");
    (session, link)
}

/// One turn the user's words start in an agent's conversation, which answers `reply`.
fn exchange(session: &mut Session, link: &mut FakeLink, name: &str, thread: &str, words: &str, reply: &str) {
    let id = id_of(session, name);
    session.tell_agent(link, id, words);
    begins(session, link, thread);
    says(session, link, thread, reply);
    ends(session, link, thread, "completed");
}

/// The lead starts a helper with the tool: the engine's request 40, its conversation "h1".
fn sent_helper(session: &mut Session, link: &mut FakeLink) {
    call(session, link, "t1", 40, "run_agent", json!({ "agent": "general", "task": "count the files" }));
    let asked = link.requests.len() as u64;
    answer(session, link, asked, json!({ "thread": { "id": "h1" } }));
    begins(session, link, "h1");
}

#[test]
fn a_finished_helper_keeps_its_chat_and_can_be_written_to() {
    let (mut session, mut link) = running("agents-follow");
    assert_eq!(listed(&session), [("code-explorer".to_string(), State::Working)]);
    says(&mut session, &mut link, "h1", "It has 3 parts.");
    ends(&mut session, &mut link, "h1", "completed");
    assert_eq!(listed(&session), [("code-explorer".to_string(), State::Done)]);
    let shown = chat(&session, "code-explorer");
    assert!(shown.contains("map the code") && shown.contains("It has 3 parts."), "{shown}");
    let before = link.requests.len();
    let id = id_of(&session, "code-explorer");
    session.tell_agent(&mut link, id, "name them");
    assert_eq!((since(&link, before), input(&link, before)), (vec!["turn/start"], ("h1", "name them")));
    assert_eq!(link.requests[before].1["collaborationMode"]["mode"], "default");
    // Only the helper works: the main conversation stays free, and escape has something to stop.
    assert!(!session.busy && session.working());
    begins(&mut session, &mut link, "h1");
    assert_eq!(listed(&session)[0].1, State::Working);
    says(&mut session, &mut link, "h1", "A, B and C.");
    ends(&mut session, &mut link, "h1", "completed");
    assert!(!session.working() && listed(&session)[0].1 == State::Done);
    let shown = chat(&session, "code-explorer");
    assert!(shown.contains("name them") && shown.contains("A, B and C."), "{shown}");
    assert!(!said(&session).contains("A, B and C."), "{}", said(&session));
}

#[test]
fn agents_with_the_same_name_are_numbered() {
    let (mut session, mut link) = running("agents-names");
    ends(&mut session, &mut link, "h1", "completed");
    session.line(&mut link, "/agent code-explorer map the tests");
    let asked = link.requests.len() as u64;
    answer(&mut session, &mut link, asked, json!({ "thread": { "id": "h2" } }));
    let names: Vec<String> = listed(&session).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["code-explorer", "code-explorer 2"]);
    assert!(chat(&session, "code-explorer 2").contains("map the tests"));
}

#[test]
fn a_message_to_a_working_helper_joins_its_turn_and_the_report_says_so() {
    let (mut session, mut link) = running("agents-join");
    let id = id_of(&session, "code-explorer");
    let before = link.requests.len();
    session.tell_agent(&mut link, id, "also the tests");
    assert_eq!((since(&link, before), input(&link, before)), (vec!["turn/start"], ("h1", "also the tests")));
    says(&mut session, &mut link, "h1", "Done.");
    ends(&mut session, &mut link, "h1", "completed");
    session.line(&mut link, "thanks");
    let report = link.requests[link.requests.len() - 2].1["items"][1]["output"].as_str().unwrap_or_default();
    assert!(report.contains("The user wrote to me directly: also the tests\n\nDone."), "{report}");
}

#[test]
fn a_refused_message_does_not_end_the_helper_and_is_not_reported_as_said() {
    let (mut session, mut link) = running("agents-refused");
    let id = id_of(&session, "code-explorer");
    session.tell_agent(&mut link, id, "also the tests");
    refused(&mut session, &mut link, "not now");
    assert!(session.busy && listed(&session)[0].1 == State::Working);
    assert!(chat(&session, "code-explorer").contains("not delivered: not now"), "{}", chat(&session, "code-explorer"));
    says(&mut session, &mut link, "h1", "Done.");
    ends(&mut session, &mut link, "h1", "completed");
    session.line(&mut link, "thanks");
    let report = link.requests[link.requests.len() - 2].1["items"][1]["output"].as_str().unwrap_or_default();
    assert!(report.contains("Done.") && !report.contains("also the tests"), "{report}");
}

#[test]
fn words_the_engine_refused_are_not_told_to_the_lead() {
    let (mut session, mut link) = leading("agents-untold");
    start(&mut session, &mut link, "ada", "m1");
    session.line(&mut link, "/tell ada add one");
    refused(&mut session, &mut link, "not now");
    let before = link.requests.len();
    ends(&mut session, &mut link, "m1", "completed");
    assert_eq!(delivered(&link, before), ("t1", "Message from ada:\nI am idle now. I gave no answer."));
}

#[test]
fn the_main_chat_hears_of_an_exchange_with_a_finished_agent_with_the_user_s_next_message() {
    let (mut session, mut link) = reported("agents-aside");
    let before = link.requests.len();
    exchange(&mut session, &mut link, "code-explorer", "h1", "and b?", "B too.");
    assert_eq!(since(&link, before), ["turn/start"]);
    session.line(&mut link, "next");
    assert_eq!(since(&link, before + 1), ["thread/inject_items", "turn/start"]);
    let told = "Message from code-explorer:\nThe user wrote to me directly: and b?\n\nI am idle now. My last answer: B too.";
    assert_eq!(delivered(&link, before + 1), ("t1", told));
    assert_eq!(input(&link, before + 2), ("t1", "next"));
    // Once only.
    ends(&mut session, &mut link, "t1", "completed");
    let before = link.requests.len();
    session.line(&mut link, "more");
    assert_eq!(since(&link, before), ["turn/start"]);
}

#[test]
fn writing_to_an_idle_teammate_does_not_wake_the_lead() {
    let (mut session, mut link) = leading("agents-quiet");
    start(&mut session, &mut link, "ada", "m1");
    ends(&mut session, &mut link, "t1", "completed");
    ends(&mut session, &mut link, "m1", "completed");
    begins(&mut session, &mut link, "t1");
    ends(&mut session, &mut link, "t1", "completed");
    let before = link.requests.len();
    exchange(&mut session, &mut link, "ada", "m1", "and b?", "B too.");
    assert_eq!(since(&link, before), ["turn/start"]);
    assert!(!session.busy);
    session.line(&mut link, "next");
    assert_eq!(since(&link, before + 1), ["thread/inject_items", "turn/start"]);
    let told = "Message from ada:\nThe user wrote to me directly: and b?\n\nI am idle now. My last answer: B too.";
    assert_eq!(delivered(&link, before + 1), ("t1", told));
}

#[test]
fn stopping_an_agent_stops_only_it_and_a_helper_the_lead_started_still_answers() {
    let (mut session, mut link) = leading("agents-stop-one");
    start(&mut session, &mut link, "ada", "m1");
    sent_helper(&mut session, &mut link);
    let id = id_of(&session, "general");
    assert!(session.stop_agent(&mut link, id));
    assert_eq!(interrupts(&link), ["h1"]);
    ends(&mut session, &mut link, "h1", "interrupted");
    assert_eq!(replied(&link, 40), ("The helper agent was stopped before it was done.".to_string(), false));
    assert_eq!(listed(&session), [("ada".to_string(), State::Working), ("general".to_string(), State::Stopped)]);
    assert!(session.busy);
    // Nothing left to stop.
    assert!(!session.stop_agent(&mut link, id));
}

#[test]
fn the_lead_hears_of_a_teammate_the_user_stopped_with_the_next_message() {
    let (mut session, mut link) = leading("agents-stop-mate");
    start(&mut session, &mut link, "ada", "m1");
    ends(&mut session, &mut link, "t1", "completed");
    let id = id_of(&session, "ada");
    assert!(session.stop_agent(&mut link, id));
    assert_eq!(interrupts(&link), ["m1"]);
    let before = link.requests.len();
    ends(&mut session, &mut link, "m1", "interrupted");
    assert!(link.requests.len() == before && !session.working());
    session.line(&mut link, "next");
    assert_eq!(delivered(&link, before), ("t1", "Message from ada:\nI am idle now. My turn was interrupted."));
}

#[test]
fn writing_to_one_agent_after_escape_releases_only_its_messages() {
    let (mut session, mut link) = leading("agents-release");
    start(&mut session, &mut link, "ada", "m1");
    start(&mut session, &mut link, "bo", "m2");
    session.stop(&mut link);
    send(&mut session, &mut link, "m1", 60, "bo", "hi");
    for thread in ["m1", "m2", "t1"] {
        ends(&mut session, &mut link, thread, "interrupted");
    }
    assert_eq!(listed(&session)[1].1, State::Held);
    let before = link.requests.len();
    let ada = id_of(&session, "ada");
    session.tell_agent(&mut link, ada, "go on");
    assert_eq!((since(&link, before), input(&link, before)), (vec!["turn/start"], ("m1", "go on")));
    assert_eq!(listed(&session)[1].1, State::Held);
}

#[test]
fn a_helper_that_fails_takes_its_question_along() {
    let (mut session, mut link) = leading("agents-dead-question");
    sent_helper(&mut session, &mut link);
    command_question(&mut session, &mut link, "h1", 80);
    assert_eq!(session.asking().map(|card| card.title.as_str()), Some("Run command · agent general"));
    assert_eq!(listed(&session)[0].1, State::Asking);
    ends(&mut session, &mut link, "h1", "failed");
    assert!(session.asking().is_none(), "the question has no one to answer");
    assert_eq!(listed(&session)[0].1, State::Failed);
}

#[test]
fn a_finished_helper_s_question_stays_when_the_main_turn_ends() {
    let (mut session, mut link) = reported("agents-late-question");
    let id = id_of(&session, "code-explorer");
    session.line(&mut link, "go");
    session.tell_agent(&mut link, id, "remove the notes");
    command_question(&mut session, &mut link, "h1", 80);
    ends(&mut session, &mut link, "t1", "completed");
    assert_eq!(session.asking().map(|card| card.title.as_str()), Some("Run command · agent code-explorer"));
    session.answer(&mut link, 0);
    assert_eq!(link.replies.last(), Some(&(json!(80), json!({ "decision": "accept" }))));
}

#[test]
fn a_report_left_behind_does_not_reach_the_conversation_that_is_resumed() {
    let (mut session, mut link) = running("agents-resume");
    says(&mut session, &mut link, "h1", "It has 3 parts.");
    ends(&mut session, &mut link, "h1", "completed");
    session.line(&mut link, "/resume abc");
    let asked = link.requests.len() as u64;
    answer(&mut session, &mut link, asked, json!({ "thread": { "id": "abc", "turns": [] } }));
    assert!(session.agents().is_empty());
    let before = link.requests.len();
    session.line(&mut link, "hello");
    assert_eq!(since(&link, before), ["turn/start"]);
}

#[test]
fn clear_ends_the_agents_and_starts_their_count_again() {
    let (mut session, mut link) = running("agents-clear");
    let usage: Value = json!({ "threadId": "h1", "tokenUsage": { "total": { "totalTokens": 1200 } } });
    notice(&mut session, &mut link, "thread/tokenUsage/updated", usage);
    ends(&mut session, &mut link, "h1", "completed");
    session.line(&mut link, "/usage");
    assert!(said(&session).contains("helper agents") && said(&session).contains("1.2k"), "{}", said(&session));
    let id = id_of(&session, "code-explorer");
    session.tell_agent(&mut link, id, "more");
    begins(&mut session, &mut link, "h1");
    session.line(&mut link, "/clear");
    assert_eq!(interrupts(&link), ["h1"]);
    assert!(session.agents().is_empty() && !session.working());
    session.line(&mut link, "/usage");
    assert!(!said(&session).contains("1.2k"), "{}", said(&session));
    // What the engine still says about it is ignored.
    let before = link.requests.len();
    ends(&mut session, &mut link, "h1", "interrupted");
    assert_eq!(link.requests.len(), before);
}

#[test]
fn a_helper_s_tokens_are_counted_once_across_its_turns() {
    let (mut session, mut link) = running("agents-tokens");
    let usage = |total: u64| json!({ "threadId": "h1", "tokenUsage": { "total": { "totalTokens": total } } });
    notice(&mut session, &mut link, "thread/tokenUsage/updated", usage(1000));
    ends(&mut session, &mut link, "h1", "completed");
    let id = id_of(&session, "code-explorer");
    session.tell_agent(&mut link, id, "more");
    begins(&mut session, &mut link, "h1");
    notice(&mut session, &mut link, "thread/tokenUsage/updated", usage(1500));
    ends(&mut session, &mut link, "h1", "completed");
    session.line(&mut link, "/usage");
    assert!(said(&session).contains("1.5k more") && !said(&session).contains("2.5k"), "{}", said(&session));
}

#[test]
fn tell_writes_to_a_helper_by_its_name_and_a_teammate_cannot_take_that_name() {
    let (mut session, mut link) = teams("agents-tell");
    session.line(&mut link, "/agent general count the files");
    let asked = link.requests.len() as u64;
    answer(&mut session, &mut link, asked, json!({ "thread": { "id": "h1" } }));
    begins(&mut session, &mut link, "h1");
    ends(&mut session, &mut link, "h1", "completed");
    let before = link.requests.len();
    session.line(&mut link, "/tell General name them");
    assert_eq!((since(&link, before), input(&link, before)), (vec!["turn/start"], ("h1", "name them")));
    session.line(&mut link, "start a team");
    call(&mut session, &mut link, "t1", 50, team::START, json!({ "name": "general", "task": "x" }));
    assert_eq!(replied(&link, 50), (team::NOT_STARTED.to_string(), false));
}

#[test]
fn a_line_that_waits_is_sent_when_a_dead_question_leaves() {
    let (mut session, mut link) = leading("agents-waiting-line");
    start(&mut session, &mut link, "ada", "m1");
    session.line(&mut link, "later");
    command_question(&mut session, &mut link, "m1", 80);
    ends(&mut session, &mut link, "t1", "completed");
    assert_eq!(session.waiting_lines(), ["later"]);
    let before = link.requests.len();
    ends(&mut session, &mut link, "m1", "failed");
    assert!(session.waiting_lines().is_empty() && session.asking().is_none(), "{:?}", since(&link, before));
    assert_eq!(input(&link, before), ("t1", "later"));
}

#[test]
fn words_for_a_helper_that_is_stopping_wait_for_its_turn_to_end() {
    let (mut session, mut link) = running("agents-stopping");
    let id = id_of(&session, "code-explorer");
    assert!(session.stop_agent(&mut link, id));
    let before = link.requests.len();
    session.tell_agent(&mut link, id, "wait, go on");
    assert_eq!(link.requests.len(), before, "the turn that is stopping gets nothing");
    ends(&mut session, &mut link, "h1", "interrupted");
    assert_eq!((since(&link, before), input(&link, before)), (vec!["turn/start"], ("h1", "wait, go on")));
}

#[test]
fn stopping_an_agent_that_does_nothing_holds_nothing_back() {
    let (mut session, mut link) = leading("agents-stop-idle");
    start(&mut session, &mut link, "ada", "m1");
    ends(&mut session, &mut link, "m1", "completed");
    let id = id_of(&session, "ada");
    assert!(!session.stop_agent(&mut link, id));
    let before = link.requests.len();
    send(&mut session, &mut link, "t1", 41, "ada", "one more");
    assert_eq!(since(&link, before), ["thread/inject_items", "turn/start"]);
    assert_eq!(delivered(&link, before).0, "m1");
}

#[test]
fn a_skill_named_in_words_to_an_agent_goes_along() {
    let (mut session, mut link) = reported("agents-skill");
    session.skills.push(Skill { name: "tide-word".to_string(), about: String::new(), path: "/skills/tide-word/SKILL.md".to_string() });
    let before = link.requests.len();
    let id = id_of(&session, "code-explorer");
    session.tell_agent(&mut link, id, "$tide-word what is it?");
    let input = &link.requests[before].1["input"];
    assert_eq!(input[1], json!({ "type": "skill", "name": "tide-word", "path": "/skills/tide-word/SKILL.md" }));
}
