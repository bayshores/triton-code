//! The session: typed lines, the engine's lines, approvals and commands, with
//! an engine that only records what it is sent.

use serde_json::{Value, json};
use triton_code::args::Mode;
use triton_code::config::Config;
use triton_code::protocol::{Incoming, TESTED_ENGINE};
use triton_code::rows::{Ctx, layout_rows};
use triton_code::session::{Effect, Session, Setup, shell_command};
use triton_code::theme::PLAIN;
use triton_code::transcript::{Collapse, Item};
use triton_code::words::own_words;

use crate::{FakeLink, recorded, temp_dir};

const CTX: Ctx = Ctx { theme: PLAIN, width: 90, cwd: Some("/work"), home: "/home/x", verbose: false, now: 0, utc_offset: 0 };

pub(crate) fn setup(name: &str, mode: Mode, live: bool) -> Setup {
    let config = Config { home: temp_dir(name), base_url: "https://gateway.test".to_string(), model: "api-glm-5.3".to_string(), mode, effort: None };
    Setup { config, cwd: "/work".to_string(), home: "/home/x".to_string(), utc_offset: 0, words: own_words(), live, team: false, collapse: Collapse::Looks }
}

/// A session whose conversation "t1" is open in plain mode (`live: false`).
pub(crate) fn open_plain(name: &str, mode: Mode) -> (Session, FakeLink) {
    let (mut session, mut link) = (Session::new(setup(name, mode, false)), FakeLink::default());
    session.open(&mut link, "0.1.0", None, false);
    answer(&mut session, &mut link, 2, json!({ "thread": { "id": "t1" } }));
    (session, link)
}

/// A session whose conversation "t1" is open: request 1 listed the skills, request 2 opened it.
pub(crate) fn open(name: &str, mode: Mode) -> (Session, FakeLink) {
    let (mut session, mut link) = (Session::new(setup(name, mode, true)), FakeLink::default());
    session.open(&mut link, "0.1.0", None, false);
    answer(&mut session, &mut link, 2, json!({ "thread": { "id": "t1" } }));
    (session, link)
}

pub(crate) fn answer(session: &mut Session, link: &mut FakeLink, id: u64, result: Value) {
    session.incoming(link, Incoming::Answer { id, outcome: Ok(result) });
}

pub(crate) fn notice(session: &mut Session, link: &mut FakeLink, method: &str, params: Value) {
    session.incoming(link, Incoming::Notice { method: method.to_string(), params });
}

/// Play a recording into the session up to and including the first line named `until`.
/// What the engine asked arrives as a request with id 7.
pub(crate) fn play(session: &mut Session, link: &mut FakeLink, name: &str, until: &str) {
    for (method, params) in recorded(name) {
        let asks = method.ends_with("requestApproval") || method.ends_with("requestUserInput") || method.ends_with("elicitation/request");
        let incoming = if asks { Incoming::Ask { id: json!(7), method: method.clone(), params } } else { Incoming::Notice { method: method.clone(), params } };
        session.incoming(link, incoming);
        if method == until {
            return;
        }
    }
}

pub(crate) fn methods(link: &FakeLink) -> Vec<&str> {
    link.requests.iter().map(|(method, _)| method.as_str()).collect()
}

fn rows(session: &Session) -> Vec<String> {
    layout_rows(&session.log.entries, &CTX)
}

pub(crate) fn said(session: &Session) -> String {
    rows(session).join("\n")
}

#[test]
fn opening_lists_the_skills_and_starts_a_conversation_under_the_mode() {
    let (session, link) = open("session-open", Mode::Edits);
    assert_eq!(methods(&link), ["skills/list", "thread/start"]);
    assert_eq!(link.requests[1].1["sandbox"], "workspace-write");
    assert!(matches!(session.log.entries[0].item, Item::Banner(_)));
    assert!(!session.busy);
}

#[test]
fn a_message_starts_a_turn_and_lines_typed_meanwhile_wait_their_turn() {
    let (mut session, mut link) = open("session-message", Mode::Supervised);
    session.line(&mut link, "first");
    session.line(&mut link, "second");
    session.line(&mut link, "third");
    assert_eq!((methods(&link).len(), session.busy, session.waiting()), (3, true, 2));
    assert_eq!(link.requests[2].1["input"][0]["text"], "first");
    assert_eq!(link.requests[2].1["sandboxPolicy"]["type"], "readOnly");
    notice(&mut session, &mut link, "turn/started", json!({ "turn": { "id": "u1" } }));
    notice(&mut session, &mut link, "turn/completed", json!({ "turn": { "status": "completed" } }));
    assert_eq!(link.requests[3].1["input"][0]["text"], "second");
    assert_eq!((session.busy, session.waiting()), (true, 1));
}

#[test]
fn a_line_that_starts_with_a_path_is_a_message() {
    let (mut session, mut link) = open("session-path", Mode::Supervised);
    session.line(&mut link, "/Users/x/shot.png what is this?");
    assert_eq!(methods(&link)[2], "turn/start");
    assert_eq!(link.requests[2].1["input"][0]["text"], "/Users/x/shot.png what is this?");
}

#[test]
fn an_attached_picture_goes_with_the_message_that_tags_it() {
    let (mut session, mut link) = open("session-image", Mode::Supervised);
    assert_eq!(session.attach_image("/tmp/a.png".into()), "[Image #1]");
    assert_eq!(session.attach_image("/tmp/b.png".into()), "[Image #2]");
    session.line(&mut link, "compare [Image #2] with [Image #9]");
    let input = &link.requests[2].1["input"];
    assert_eq!(input[0]["text"], "compare [Image #2] with [Image #9]");
    assert_eq!(input[1], json!({ "type": "localImage", "path": "/tmp/b.png" }));
    assert_eq!(input.as_array().map(Vec::len), Some(2));
}

#[test]
fn a_line_typed_before_the_conversation_is_open_is_sent_once_it_is() {
    let (mut session, mut link) = (Session::new(setup("session-early", Mode::Auto, true)), FakeLink::default());
    session.open(&mut link, "0.1.0", None, false);
    session.line(&mut link, "hello");
    assert_eq!(methods(&link).len(), 2);
    answer(&mut session, &mut link, 2, json!({ "thread": { "id": "t1" } }));
    assert_eq!(methods(&link)[2], "turn/start");
    assert_eq!(link.requests[2].1["approvalsReviewer"], "auto_review");
}

#[test]
fn a_shell_line_is_run_by_the_engine_for_a_person_and_is_a_message_for_piped_input() {
    assert_eq!((shell_command(" !ls -la "), shell_command("!"), shell_command("ls")), (Some("ls -la"), Some(""), None));
    let (mut session, mut link) = open("session-shell", Mode::Supervised);
    session.line(&mut link, "!");
    session.line(&mut link, "!ls -la");
    assert_eq!(link.requests[2], ("thread/shellCommand".to_string(), json!({ "threadId": "t1", "command": "ls -la" })));
    assert!(session.busy && rows(&session).contains(&"▌ !ls -la".to_string()));
    let (mut piped, mut link) = (Session::new(setup("session-piped", Mode::Supervised, false)), FakeLink::default());
    piped.open(&mut link, "0.1.0", None, false);
    answer(&mut piped, &mut link, 2, json!({ "thread": { "id": "t1" } }));
    piped.line(&mut link, "!ls");
    assert_eq!(methods(&link)[2], "turn/start");
}

#[test]
fn a_message_that_starts_with_a_skill_s_name_carries_the_skill() {
    let (mut session, mut link) = open_plain("session-skill", Mode::Supervised);
    let listed = json!({ "data": [{ "skills": [
        { "name": "tide-word", "description": "Gives the tide word.", "path": "/skills/tide-word/SKILL.md", "enabled": true },
        { "name": "off", "description": "", "path": "/skills/off/SKILL.md", "enabled": false },
    ] }] });
    answer(&mut session, &mut link, 1, listed);
    assert_eq!(session.skills.len(), 1);
    session.line(&mut link, "$tide-word what is it?");
    let input = &link.requests[2].1["input"];
    assert_eq!(input[1], json!({ "type": "skill", "name": "tide-word", "path": "/skills/tide-word/SKILL.md" }));
    session.line(&mut link, "/skills");
    assert!(said(&session).contains("└ $tide-word  Gives the tide word.\n  Start a message with $name to use one."));
}

#[test]
fn an_approved_command_is_answered_with_accept_and_the_step_stops_waiting() {
    let (mut session, mut link) = open("session-approve", Mode::Supervised);
    session.line(&mut link, "make the file");
    play(&mut session, &mut link, "approve", "item/commandExecution/requestApproval");
    let card = session.asking().expect("a question");
    assert_eq!(card.question, "Run this command?");
    assert!(said(&session).contains("└ waiting for your answer"));
    session.line(&mut link, "1");
    assert_eq!(link.replies, [(json!(7), json!({ "decision": "accept" }))]);
    assert!(session.asking().is_none() && !said(&session).contains("waiting for your answer"));
}

#[test]
fn saying_no_cancels_and_marks_the_step_refused() {
    let (mut session, mut link) = open("session-refuse", Mode::Supervised);
    session.line(&mut link, "make the file");
    play(&mut session, &mut link, "approve", "item/commandExecution/requestApproval");
    assert!(session.stop(&mut link));
    assert_eq!(link.replies, [(json!(7), json!({ "decision": "cancel" }))]);
    assert!(said(&session).contains("└ refused"));
    play(&mut session, &mut link, "approve", "item/commandExecution/requestApproval");
    session.line(&mut link, "what?");
    assert_eq!(link.replies[1].1, json!({ "decision": "cancel" }));
}

#[test]
fn a_change_s_dialog_is_built_from_the_step_the_engine_announced() {
    let (mut session, mut link) = open("session-change", Mode::Supervised);
    session.line(&mut link, "patch it");
    play(&mut session, &mut link, "patchask", "item/fileChange/requestApproval");
    let card = session.asking().expect("a question");
    assert_eq!((card.question.as_str(), card.files.len()), ("Change 2 files?", 2));
    session.answer(&mut link, 1);
    assert_eq!(link.replies, [(json!(7), json!({ "decision": "acceptForSession" }))]);
}

#[test]
fn a_question_s_pick_goes_back_under_the_question_s_id_and_leaving_it_stops_the_turn() {
    let (mut session, mut link) = open("session-question", Mode::Plan);
    session.line(&mut link, "plan it");
    play(&mut session, &mut link, "plan", "item/tool/requestUserInput");
    let quiz = session.asking().and_then(|card| card.quiz.as_ref()).expect("a question");
    assert_eq!(quiz.questions[0].header, "Output");
    session.line(&mut link, "2");
    assert_eq!(link.replies, [(json!(7), json!({ "answers": { "output_format": { "answers": ["TSV bytes + path"] } } }))]);
    play(&mut session, &mut link, "plan", "item/tool/requestUserInput");
    session.refuse(&mut link);
    assert_eq!(link.replies[1].1, json!({ "answers": {} }));
    assert_eq!(methods(&link).last(), Some(&"turn/interrupt"));
}

#[test]
fn a_plan_is_put_to_the_user_and_approving_it_starts_a_turn_in_the_chosen_mode() {
    let (mut session, mut link) = open("session-plan", Mode::Plan);
    session.line(&mut link, "plan it");
    assert_eq!(link.requests[2].1["collaborationMode"]["mode"], "plan");
    play(&mut session, &mut link, "plan", "item/tool/requestUserInput");
    session.answer(&mut link, 0);
    play(&mut session, &mut link, "plan", "turn/completed");
    let card = session.asking().expect("the plan's question");
    assert_eq!((card.title.as_str(), session.busy), ("Plan ready", false));
    session.answer(&mut link, 1);
    assert_eq!(session.mode, Mode::Edits);
    let (method, params) = link.requests.last().expect("a request");
    assert_eq!((method.as_str(), params["input"][0]["text"].as_str()), ("turn/start", Some("The plan is approved. Carry it out.")));
    assert_eq!((params["collaborationMode"]["mode"].as_str(), params["sandboxPolicy"]["type"].as_str()), (Some("default"), Some("workspaceWrite")));
    assert!(said(&session).contains("≈ Plan · approved"));
}

#[test]
fn keeping_on_planning_leaves_plan_mode_on() {
    let (mut session, mut link) = open("session-replan", Mode::Plan);
    session.line(&mut link, "plan it");
    play(&mut session, &mut link, "plan", "item/tool/requestUserInput");
    session.answer(&mut link, 0);
    play(&mut session, &mut link, "plan", "turn/completed");
    let before = link.requests.len();
    session.line(&mut link, "3");
    assert_eq!((session.mode, link.requests.len(), session.busy), (Mode::Plan, before, false));
    assert!(said(&session).contains("≈ Plan · sent back"));
}

#[test]
fn stopping_interrupts_the_running_turn_and_does_nothing_when_idle() {
    let (mut session, mut link) = open("session-stop", Mode::Supervised);
    assert!(!session.stop(&mut link));
    session.line(&mut link, "go");
    notice(&mut session, &mut link, "turn/started", json!({ "turn": { "id": "u1" } }));
    assert!(session.stop(&mut link));
    assert_eq!(link.requests.last(), Some(&("turn/interrupt".to_string(), json!({ "threadId": "t1", "turnId": "u1" }))));
    notice(&mut session, &mut link, "turn/completed", json!({ "turn": { "status": "interrupted" } }));
    assert_eq!(rows(&session).last().map(String::as_str), Some("≈ Stopped"));
    assert!(!session.busy);
}

#[test]
fn shift_tab_goes_round_the_modes_and_the_choice_is_saved_except_plan() {
    let (mut session, _) = open("session-cycle", Mode::Auto);
    session.cycle_mode();
    assert_eq!(session.mode, Mode::Supervised);
    session.cycle_mode();
    session.cycle_mode();
    assert_eq!(session.mode, Mode::Plan);
    session.cycle_mode();
    assert_eq!(session.mode, Mode::Auto);
}

#[test]
fn commands_are_answered_at_once_even_during_a_turn() {
    let (mut session, mut link) = open("session-commands", Mode::Supervised);
    session.line(&mut link, "go");
    let before = link.requests.len();
    session.line(&mut link, "/status");
    session.line(&mut link, "/mode edits");
    session.line(&mut link, "/nonsense");
    session.line(&mut link, "/compact");
    let text = said(&session);
    assert!(text.contains("└ model:        api-glm-5.3") && text.contains("conversation: t1"));
    assert!(text.contains("└ mode: edits (from the next message)"));
    assert!(text.contains("└ unknown command: /nonsense (try /help)"));
    assert!(text.contains("└ /compact works between turns. Press esc to stop this one first."));
    assert_eq!((link.requests.len(), session.mode), (before, Mode::Edits));
}

#[test]
fn compact_and_init_go_to_the_engine_between_turns() {
    let (mut session, mut link) = open("session-engine-commands", Mode::Supervised);
    session.line(&mut link, "/compact");
    assert_eq!(link.requests.last(), Some(&("thread/compact/start".to_string(), json!({ "threadId": "t1" }))));
    notice(&mut session, &mut link, "turn/started", json!({ "turn": { "id": "u1" } }));
    notice(&mut session, &mut link, "turn/completed", json!({ "turn": { "status": "completed" } }));
    session.line(&mut link, "/init keep it short");
    let (method, params) = link.requests.last().expect("a request");
    assert_eq!(method, "turn/start");
    assert!(params["input"][0]["text"].as_str().is_some_and(|text| text.starts_with("Look through this project") && text.ends_with("keep it short")));
    assert_eq!(rows(&session).iter().filter(|row| row.starts_with("▌ /init")).count(), 1);
}

#[test]
fn resume_lists_this_folder_s_conversations_and_goes_back_to_one_by_number() {
    let (mut session, mut link) = open_plain("session-resume", Mode::Supervised);
    session.line(&mut link, "/resume");
    assert_eq!(link.requests[2], ("thread/list".to_string(), json!({ "cwd": "/work", "limit": 10 })));
    assert!(session.must_wait());
    answer(&mut session, &mut link, 3, json!({ "data": [{ "id": "old-1", "preview": "Fix the parser\nmore" }, { "id": "old-2", "preview": "Write tests" }] }));
    assert!(!session.must_wait());
    assert!(said(&session).contains("└ 1. Fix the parser  (old-1)\n  2. Write tests  (old-2)\n  Run: /resume <number>"));
    session.line(&mut link, "/resume 9");
    assert!(said(&session).contains("no conversation 9; run /resume to see the list"));
    session.line(&mut link, "/resume 2");
    assert_eq!(link.requests[3], ("thread/resume".to_string(), json!({ "threadId": "old-2" })));
    let turns = json!([{ "items": [
        { "type": "userMessage", "id": "m1", "content": [{ "type": "text", "text": "Write tests" }] },
        { "type": "agentMessage", "id": "m2", "text": "Done: 3 tests." },
    ] }]);
    answer(&mut session, &mut link, 4, json!({ "thread": { "id": "old-2", "turns": turns } }));
    let shown = rows(&session);
    assert_eq!(&shown[shown.len() - 5..], ["▌ Write tests", "", "  Done: 3 tests.", "", "Conversation resumed."]);
}

#[test]
fn continuing_resumes_the_newest_conversation_or_starts_fresh_when_there_is_none() {
    let (mut session, mut link) = (Session::new(setup("session-continue", Mode::Supervised, true)), FakeLink::default());
    session.open(&mut link, "0.1.0", None, true);
    assert_eq!(link.requests[1], ("thread/list".to_string(), json!({ "cwd": "/work", "limit": 1 })));
    answer(&mut session, &mut link, 2, json!({ "data": [{ "id": "newest" }] }));
    assert_eq!(link.requests[2], ("thread/resume".to_string(), json!({ "threadId": "newest" })));
    let (mut empty, mut link) = (Session::new(setup("session-continue-none", Mode::Supervised, true)), FakeLink::default());
    empty.open(&mut link, "0.1.0", None, true);
    answer(&mut empty, &mut link, 2, json!({ "data": [] }));
    assert_eq!(methods(&link)[2], "thread/start");
}

#[test]
fn clear_starts_a_fresh_conversation_and_keeps_the_header() {
    let (mut session, mut link) = open("session-clear", Mode::Supervised);
    session.line(&mut link, "/help");
    session.line(&mut link, "/clear");
    assert_eq!(methods(&link).last(), Some(&"thread/start"));
    assert!(matches!(session.log.entries[0].item, Item::Banner(_)));
    assert_eq!(rows(&session).last().map(String::as_str), Some("Fresh conversation started."));
    assert!(!said(&session).contains("/help"));
}

#[test]
fn quit_copy_and_tui_are_handed_to_the_interface() {
    let (mut session, mut link) = open("session-effects", Mode::Supervised);
    session.line(&mut link, "/copy");
    assert!(said(&session).contains("Nothing to copy yet"));
    session.log.answer("The answer.");
    session.line(&mut link, "/copy");
    session.line(&mut link, "/tui default");
    session.line(&mut link, "/quit");
    let farewell = "Resume this conversation with:\ntriton-code --resume t1\n".to_string();
    assert_eq!(session.effects, [Effect::Copy("The answer.".to_string()), Effect::SetView("default".to_string()), Effect::Quit(farewell)]);
    assert!(session.done && said(&session).contains("Copied the last answer (11 characters)."));
}

#[test]
fn the_model_is_switched_for_the_next_message_and_the_bare_command_asks_for_the_list() {
    let (mut session, mut link) = open_plain("session-model", Mode::Supervised);
    session.line(&mut link, "/model");
    assert_eq!(session.effects, [Effect::ListModels]);
    session.models_listed(Ok(vec!["api-glm-5.3-flash".to_string(), "api-muse-glimmer-30b".to_string()]));
    assert!(said(&session).contains("  api-glm-5.3-flash\n    api-muse-glimmer-30b\n  Switch with /model <name>."));
    session.line(&mut link, "/model api-glm-5.3-flash");
    session.line(&mut link, "hi");
    assert_eq!(link.requests.last().expect("a request").1["model"], "api-glm-5.3-flash");
}

fn effort_sent(link: &FakeLink) -> &Value {
    &link.requests.last().expect("a request").1["collaborationMode"]["settings"]["reasoning_effort"]
}

fn saved_effort(session: &Session) -> Value {
    let home = session.engine_folder().parent().expect("the home").to_path_buf();
    triton_code::config::read_settings(&home).get("effort").cloned().unwrap_or(Value::Null)
}

#[test]
fn the_effort_is_shown_set_saved_and_sent_with_each_message_after() {
    let (mut session, mut link) = open_plain("session-effort", Mode::Supervised);
    session.line(&mut link, "/effort");
    let text = said(&session);
    assert!(text.contains("effort: default (none is sent)") && text.contains("api-glm-5.3 takes: low, high."), "{text}");
    session.line(&mut link, "/effort low");
    assert!(said(&session).contains("└ effort: low"), "{}", said(&session));
    assert_eq!(saved_effort(&session), "low");
    session.line(&mut link, "go");
    assert_eq!(effort_sent(&link), "low");
    // During a turn it counts from the next message.
    session.line(&mut link, "/effort HIGH");
    assert!(said(&session).contains("effort: high (from the next message)"), "{}", said(&session));
    notice(&mut session, &mut link, "turn/completed", json!({ "turn": { "id": "u1", "status": "completed" } }));
    session.line(&mut link, "again");
    assert_eq!(effort_sent(&link), "high");
    notice(&mut session, &mut link, "turn/completed", json!({ "turn": { "id": "u2", "status": "completed" } }));
    session.line(&mut link, "/effort default");
    assert!(said(&session).contains("└ effort: default (none is sent)"), "{}", said(&session));
    session.line(&mut link, "more");
    assert_eq!((saved_effort(&session), effort_sent(&link)), (Value::Null, &Value::Null));
}

#[test]
fn a_level_the_model_does_not_take_is_refused_and_a_saved_one_is_not_sent_to_it() {
    let (mut session, mut link) = open("session-effort-no", Mode::Supervised);
    session.line(&mut link, "/effort max");
    assert!(said(&session).contains("└ api-glm-5.3 takes: low, high. Change it: /effort low | high | default"), "{}", said(&session));
    assert_eq!(session.effort, None);
    session.line(&mut link, "/effort low");
    session.line(&mut link, "/model api-muse-glimmer-30b");
    let text = said(&session);
    assert!(text.contains("model: api-muse-glimmer-30b") && text.contains("effort: low, saved but not sent: api-muse-glimmer-30b does not take it"), "{text}");
    session.line(&mut link, "/effort high");
    assert!(said(&session).contains("└ api-muse-glimmer-30b takes no effort level."), "{}", said(&session));
    session.line(&mut link, "hi");
    assert_eq!((session.effort.as_deref(), effort_sent(&link)), (Some("low"), &Value::Null));
    session.line(&mut link, "/status");
    assert!(said(&session).contains("effort:       low, saved but not sent"), "{}", said(&session));
}

#[test]
fn export_writes_a_file_in_the_working_folder_and_never_over_one_that_is_there() {
    let folder = temp_dir("session-export-cwd");
    let mut made = setup("session-export", Mode::Supervised, true);
    made.cwd = folder.to_string_lossy().into_owned();
    let (mut session, mut link) = (Session::new(made), FakeLink::default());
    session.log.answer("Kept.");
    session.line(&mut link, "/export out.txt");
    session.line(&mut link, "/export out.txt");
    assert!(std::fs::read_to_string(folder.join("out.txt")).expect("the file").contains("  Kept."));
    let text = said(&session);
    assert!(text.contains("Saved the conversation to out.txt") && text.contains("out.txt is already there; give another name"));
}

#[test]
fn a_request_the_engine_rejects_is_explained_and_frees_the_input() {
    let (mut session, mut link) = open("session-rejected", Mode::Supervised);
    session.line(&mut link, "hi");
    session.line(&mut link, "again");
    session.incoming(&mut link, Incoming::Answer { id: 3, outcome: Err("401 Unauthorized".to_string()) });
    let text = said(&session);
    assert!(text.contains("The message failed\n└ 401 Unauthorized\n  The gateway rejected TRITONAI_API_KEY (model api-glm-5.3)."));
    assert_eq!(link.requests.last().expect("a request").1["input"][0]["text"], "again");
}

#[test]
fn an_engine_that_stops_ends_the_session() {
    let (mut session, mut link) = open("session-closed", Mode::Supervised);
    session.line(&mut link, "hi");
    session.incoming(&mut link, Incoming::Closed);
    assert!(session.done && !session.busy);
    assert!(matches!(session.effects.last(), Some(Effect::Quit(_))));
    assert!(said(&session).contains("The engine failed"));
}

#[test]
fn an_engine_that_is_not_the_tested_version_is_said_once_with_how_to_get_the_tested_one() {
    let (mut session, mut link) = open("session-engine", Mode::Supervised);
    let greeting = |version: &str| Incoming::Answer { id: 99, outcome: Ok(json!({ "userAgent": format!("triton-code/{version} (Mac OS 15; arm64) x") })) };
    session.incoming(&mut link, greeting(TESTED_ENGINE));
    assert!(!said(&session).contains("was tested with"), "{}", said(&session));
    session.line(&mut link, "/status");
    assert!(said(&session).contains(&format!("engine:       Codex {TESTED_ENGINE}")), "{}", said(&session));
    session.incoming(&mut link, greeting("0.200.1"));
    let text = said(&session);
    assert!(text.contains(&format!("This is Codex 0.200.1. Triton Code was tested with {TESTED_ENGINE}.")), "{text}");
    assert!(text.contains("npm install -g") && text.contains("https://github.com/bayshores/triton-code/releases/latest/download/triton-code.tgz"), "{text}");
    assert_eq!(text.matches("was tested with").count(), 1);
    session.incoming(&mut link, greeting("0.200.1"));
    assert_eq!(said(&session).matches("was tested with").count(), 1);
    session.line(&mut link, "/status");
    assert!(said(&session).contains(&format!("engine:       Codex 0.200.1 (tested with {TESTED_ENGINE})")), "{}", said(&session));
}

#[test]
fn update_asks_the_interface_to_look_now_and_says_each_step() {
    let (mut session, mut link) = open("session-update", Mode::Supervised);
    session.line(&mut link, "/update");
    assert_eq!(session.effects, [Effect::Update]);
    assert!(said(&session).contains("Checking for a newer version…"));
    session.update_found(&triton_code::update::Found::Checking);
    session.update_found(&triton_code::update::Found::Installing("9.0.0".to_string()));
    assert!(said(&session).contains("9.0.0 is out. Installing it…"));
    session.line(&mut link, "/status");
    assert!(said(&session).contains(&format!("update:       {} · not checked yet", env!("CARGO_PKG_VERSION"))), "{}", said(&session));
}

#[test]
fn agent_form_keeps_owner_across_fields_and_releases_waiting_lines_when_typed_ends() {
    let (mut session, mut link) = (Session::new(Setup { team: true, ..setup("session-form-owner", Mode::Supervised, true) }), FakeLink::default());
    session.open(&mut link, "0.1.0", None, false);
    answer(&mut session, &mut link, 2, json!({ "thread": { "id": "t1" } }));
    session.line(&mut link, "go");
    notice(&mut session, &mut link, "turn/started", json!({ "threadId": "t1", "turn": { "id": "u1" } }));
    session.line(&mut link, "queued");
    let start = json!({ "threadId": "t1", "turnId": "u1", "callId": "c1", "tool": "start_teammate", "arguments": { "name": "ada", "task": "work" } });
    session.incoming(&mut link, Incoming::Ask { id: json!(5), method: "item/tool/call".to_string(), params: start });
    answer(&mut session, &mut link, 4, json!({ "thread": { "id": "m1" } }));
    let schema = json!({ "type": "object", "required": ["a", "b"], "properties": { "a": { "type": "string" }, "b": { "type": "string" } } });
    let ask = json!({ "threadId": "m1", "serverName": "srv", "mode": "form", "message": "fill", "requestedSchema": schema });
    session.incoming(&mut link, Incoming::Ask { id: json!(9), method: "mcpServer/elicitation/request".to_string(), params: ask });
    session.line(&mut link, "");
    assert!(session.asking().is_some_and(|card| card.title.contains(" · agent ada")));
    session.line(&mut link, "one");
    assert!(session.asking().is_some_and(|card| card.title.contains(" · agent ada")));
    notice(&mut session, &mut link, "turn/completed", json!({ "threadId": "t1", "turn": { "id": "u1", "status": "completed" } }));
    assert!(session.asking().is_some() && session.waiting() == 1);
    session.line(&mut link, "two");
    assert!(session.asking().is_none() && session.waiting() == 0);
    assert_eq!(link.requests.last().expect("queued turn").1["input"][0]["text"], "queued");
}

#[test]
fn picture_refusal_holds_waiting_lines_and_first_turn_reset_retells_folders() {
    let (mut session, mut link) = open("session-pic-wait", Mode::Auto);
    session.add_folder("/docs".to_string());
    session.line(&mut link, "look at pic");
    notice(&mut session, &mut link, "turn/started", json!({ "turn": { "id": "u1" } }));
    session.line(&mut link, "next msg");
    notice(&mut session, &mut link, "item/completed", json!({ "turnId": "u1", "item": { "type": "imageView", "id": "v1", "path": "/work/a.png" } }));
    let err = json!({ "message": "function_call_output only supports text" });
    notice(&mut session, &mut link, "turn/completed", json!({ "turn": { "id": "u1", "status": "failed", "error": err } }));
    assert!(session.asking().is_some() && !session.busy && session.waiting() == 1);
    session.answer(&mut link, 0);
    let open_id = link.requests.len() as u64;
    answer(&mut session, &mut link, open_id, json!({ "thread": { "id": "t2" } }));
    let last = &link.requests.last().expect("released turn").1;
    assert_eq!((&last["threadId"], &last["input"][0]["text"]), (&json!("t2"), &json!("next msg")));
    assert!(last["input"][1]["text"].as_str().is_some_and(|text| text.starts_with(triton_code::protocol::FOLDERS_NOTE)));
}

#[test]
fn team_waits_for_in_flight_fork_and_keeps_added_folders() {
    let (mut session, mut link) = (Session::new(Setup { team: true, ..setup("session-team-fork", Mode::Edits, true) }), FakeLink::default());
    session.add_folder("/docs".to_string());
    session.open(&mut link, "0.1.0", None, false);
    answer(&mut session, &mut link, 2, json!({ "thread": { "id": "t1" } }));
    session.line(&mut link, "go");
    let start = json!({ "threadId": "t1", "turnId": "u1", "callId": "c1", "tool": "start_teammate", "arguments": { "name": "ada", "task": "work" } });
    session.incoming(&mut link, Incoming::Ask { id: json!(5), method: "item/tool/call".to_string(), params: start });
    answer(&mut session, &mut link, 4, json!({ "thread": { "id": "m1" } }));
    assert_eq!(link.requests.last().expect("mate turn").1["sandboxPolicy"]["writableRoots"], json!(["/docs"]));
    let send = json!({ "threadId": "m1", "turnId": "mu1", "callId": "c2", "tool": "send_team_message", "arguments": { "to": "lead", "message": "hi" } });
    session.incoming(&mut link, Incoming::Ask { id: json!(6), method: "item/tool/call".to_string(), params: send });
    assert_eq!(link.requests.last().expect("lead join").1["sandboxPolicy"]["writableRoots"], json!(["/docs"]));
    notice(&mut session, &mut link, "turn/completed", json!({ "threadId": "t1", "turn": { "id": "u1", "status": "completed" } }));
    session.line(&mut link, "/fork");
    let fork_id = link.requests.len() as u64;
    notice(&mut session, &mut link, "turn/completed", json!({ "threadId": "m1", "turn": { "id": "mu1", "status": "completed" } }));
    assert_eq!(link.requests.len() as u64, fork_id, "team message waits while thread/fork is in flight");
    answer(&mut session, &mut link, fork_id, json!({ "thread": { "id": "t2" } }));
    assert_eq!(link.requests.last().expect("woken fork").1["threadId"], "t2");
}

#[test]
fn bg_keeps_added_folders_and_splits_subcommands_on_tabs() {
    let (mut session, mut link) = open("session-bg-folders", Mode::Edits);
    session.add_folder("/docs".to_string());
    session.line(&mut link, "/bg echo hi");
    assert_eq!(link.requests.last().expect("bg exec").1["sandboxPolicy"]["writableRoots"], json!(["/docs"]));
    let before = link.requests.len();
    session.line(&mut link, "/bg show\t1");
    assert_eq!(link.requests.len(), before);
    assert!(said(&session).contains("Background command 1 (running): echo hi"));
}

#[test]
fn late_interrupt_failure_does_not_clear_busy_for_the_next_turn() {
    let (mut session, mut link) = open("session-late-err", Mode::Supervised);
    session.line(&mut link, "first");
    notice(&mut session, &mut link, "turn/started", json!({ "turn": { "id": "u1" } }));
    assert!(session.stop(&mut link));
    notice(&mut session, &mut link, "turn/completed", json!({ "turn": { "id": "u1", "status": "interrupted" } }));
    session.line(&mut link, "second");
    session.line(&mut link, "third");
    session.incoming(&mut link, Incoming::Answer { id: 4, outcome: Err("already ended".to_string()) });
    assert!(session.busy && session.waiting() == 1 && link.requests.len() == 5);
}

#[test]
fn resume_forgets_old_helper_runs_and_rewind_guards_must_wait() {
    let (mut session, mut link) = open("session-resume-guard", Mode::Auto);
    session.line(&mut link, "go");
    notice(&mut session, &mut link, "turn/started", json!({ "turn": { "id": "u1" } }));
    let run = json!({ "threadId": "t1", "turnId": "u1", "callId": "c1", "tool": "run_agent", "arguments": { "agent": "general", "task": "count" } });
    session.incoming(&mut link, Incoming::Ask { id: json!(9), method: "item/tool/call".to_string(), params: run });
    answer(&mut session, &mut link, 4, json!({ "thread": { "id": "h1" } }));
    notice(&mut session, &mut link, "turn/completed", json!({ "threadId": "t1", "turn": { "id": "u1", "status": "completed" } }));
    session.line(&mut link, "/resume old-1");
    let resume_id = link.requests.len() as u64;
    answer(&mut session, &mut link, resume_id, json!({ "thread": { "id": "old-1", "turns": [] } }));
    notice(&mut session, &mut link, "turn/completed", json!({ "threadId": "h1", "turn": { "id": "hu1", "status": "completed" } }));
    assert!(link.replies.is_empty());
    session.line(&mut link, "/fork");
    session.rewind();
    assert!(session.asking().is_none() && said(&session).contains("/rewind works between turns."));
}

#[test]
fn blind_model_config_and_deduped_images_apply_to_agents() {
    let (mut session, mut link) = (Session::new(Setup { team: true, ..setup("session-agent-img", Mode::Auto, true) }), FakeLink::default());
    let mut patch = triton_code::config::Settings::new();
    patch.insert("noToolPictures".to_string(), json!(["api-glm-5.3"]));
    triton_code::config::write_settings(&session.setup().config.home, patch).expect("settings");
    session.open(&mut link, "0.1.0", None, false);
    answer(&mut session, &mut link, 2, json!({ "thread": { "id": "t1" } }));
    let start = json!({ "threadId": "t1", "turnId": "u1", "callId": "c1", "tool": "start_teammate", "arguments": { "name": "ada", "task": "work" } });
    session.incoming(&mut link, Incoming::Ask { id: json!(5), method: "item/tool/call".to_string(), params: start });
    assert_eq!(link.requests.last().expect("mate start").1["config"], json!({ "features": { "view_image": false } }));
    answer(&mut session, &mut link, 3, json!({ "thread": { "id": "m1" } }));
    let (a, b) = (session.attach_image("/tmp/a.png".into()), session.attach_image("/tmp/b.png".into()));
    let id = session.agents()[0].id;
    session.tell_agent(&mut link, id, &format!("{a} vs {b} vs {a}"));
    let inputs = link.requests.last().expect("mate turn").1["input"].as_array().expect("inputs");
    assert_eq!(inputs.len(), 3);
    assert_eq!((&inputs[1]["path"], &inputs[2]["path"]), (&json!("/tmp/a.png"), &json!("/tmp/b.png")));
}

#[test]
fn review_sets_word_and_checkpoint_and_init_runs_turn_prep() {
    let (mut session, mut link) = open("session-review-init", Mode::Auto);
    session.add_folder("/docs".to_string());
    session.line(&mut link, "/review");
    play(&mut session, &mut link, "review", "turn/completed");
    let end = session.log.entries.iter().rev().find_map(|entry| if let Item::End { word, .. } = &entry.item { Some(word.as_str()) } else { None });
    assert!(end.is_some_and(|word| !word.is_empty()), "{end:?}");
    assert_eq!(session.log.points.list.len(), 1);
    session.line(&mut link, "/init");
    notice(&mut session, &mut link, "turn/started", json!({ "turn": { "id": "u2" } }));
    notice(&mut session, &mut link, "turn/completed", json!({ "turn": { "id": "u2", "status": "completed" } }));
    session.line(&mut link, "/rewind");
    session.answer(&mut link, 0);
    session.answer(&mut link, 0);
    let revert_id = link.requests.len() as u64;
    answer(&mut session, &mut link, revert_id, json!({}));
    session.line(&mut link, "/init");
    let last = &link.requests.last().expect("init turn").1;
    assert!(last["input"][1]["text"].as_str().is_some_and(|text| text.starts_with(triton_code::protocol::FOLDERS_NOTE)));
}

#[test]
fn an_engine_that_stops_before_opening_a_thread_prints_its_error_and_marks_failure() {
    let (mut session, mut link) = (Session::new(setup("session-startup-crash", Mode::Supervised, true)), FakeLink::default());
    session.open(&mut link, "0.1.0", None, false);
    let log = session.setup().config.home.join("engine.log");
    std::fs::write(&log, "Error: Missing optional dependency @openai/codex-darwin-arm64.\n    at Object.<anonymous> (codex.js:116:9)\nNode.js v22.14.0\n")
        .expect("engine log");
    session.incoming(&mut link, Incoming::Closed);
    assert!(session.done && session.failed && !session.busy);
    let Some(Effect::Quit(farewell)) = session.effects.last() else { panic!("expected Quit effect") };
    assert!(farewell.contains("The engine stopped unexpectedly."), "{farewell}");
    assert!(farewell.contains("Error: Missing optional dependency @openai/codex-darwin-arm64."), "{farewell}");
    assert!(farewell.contains("engine.log"), "{farewell}");
    assert!(!farewell.contains("--resume"), "{farewell}");
}

#[test]
fn normal_quit_is_not_marked_failed_and_engine_crash_with_thread_keeps_resume_hint() {
    let (mut normal, mut link) = open("session-normal-quit", Mode::Supervised);
    normal.line(&mut link, "/quit");
    assert!(normal.done && !normal.failed);
    let (mut crashed, mut link) = open("session-mid-crash", Mode::Supervised);
    crashed.incoming(&mut link, Incoming::Closed);
    assert!(crashed.done && crashed.failed);
    let Some(Effect::Quit(farewell)) = crashed.effects.last() else { panic!("expected Quit effect") };
    assert!(farewell.contains("The engine stopped unexpectedly.") && farewell.contains("triton-code --resume t1"), "{farewell}");
}
