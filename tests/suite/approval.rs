//! Approval dialogs, built from requests the engine really sent.

use serde_json::{Value, json};
use triton_code::approval::{Answer, CardKind, change_card, command_card, decision_reply, plan_card, question_card, question_reply, tool_card, tool_reply};
use triton_code::args::Mode;
use triton_code::transcript::{ChangeKind, FileChange};

use crate::recorded;

fn request(recording: &str, method: &str) -> Value {
    recorded(recording).into_iter().find(|(name, _)| name == method).expect("the request").1
}

fn file(path: &str, kind: ChangeKind) -> FileChange {
    FileChange { path: path.to_string(), kind, diff: "hi\n".to_string() }
}

#[test]
fn a_command_is_shown_without_its_shell_with_the_engine_s_reason() {
    let card = command_card(&request("approve", "item/commandExecution/requestApproval"));
    assert_eq!((card.kind, card.title.as_str()), (CardKind::Command, "Run command"));
    assert_eq!(card.body, ["printf 'yes\\n' > approve_me.txt"]);
    assert_eq!(card.note, "Create approve_me.txt in the workspace (sandbox is read-only)?");
    assert_eq!(card.summary, "Run printf 'yes\\n' > approve_me.txt");
    assert_eq!(card.question, "Run this command?");
}

#[test]
fn a_command_s_answers_are_the_decisions_the_engine_offers_and_no() {
    let card = command_card(&request("write", "item/commandExecution/requestApproval"));
    assert_eq!(card.options, ["Yes", "Yes, and don't ask again for commands that start with curl -sI https://example.com", "No"]);
    assert_eq!(card.answers, [Answer::Once, Answer::Always, Answer::No]);
    assert_eq!(decision_reply(&card, Answer::Once), Some(json!({ "decision": "accept" })));
    assert_eq!(decision_reply(&card, Answer::No), Some(json!({ "decision": "cancel" })));
    let always = json!({ "decision": { "acceptWithExecpolicyAmendment": { "execpolicy_amendment": ["curl", "-sI", "https://example.com"] } } });
    assert_eq!(decision_reply(&card, Answer::Always), Some(always));
}

#[test]
fn the_shell_is_left_out_of_what_never_asks_again_and_a_bare_request_still_offers_yes_and_no() {
    let card = command_card(&request("approve", "item/commandExecution/requestApproval"));
    assert_eq!(card.options[1], "Yes, and don't ask again for commands that start with printf 'yes\\n' > approve_me.txt");
    let bare = command_card(&json!({ "command": "/bin/zsh -lc ls" }));
    assert_eq!(bare.options, ["Yes", "No"]);
    assert_eq!(bare.answers, [Answer::Once, Answer::No]);
    assert_eq!(decision_reply(&bare, Answer::Always), None);
}

#[test]
fn a_long_command_is_cut_in_the_preview() {
    let script: String = (1..=14).map(|number| format!("echo {number}\n")).collect();
    let card = command_card(&json!({ "command": format!("/bin/zsh -lc '{}'", script.trim_end()) }));
    assert_eq!(card.body.len(), 11);
    assert_eq!(card.body[10], "… 4 more lines");
}

#[test]
fn a_change_asks_by_file_name_and_what_happens_to_it() {
    let params = request("patchask", "item/fileChange/requestApproval");
    let created = change_card(&[file("/work/src/p.txt", ChangeKind::Add)], &params, Some("/work"), "/home/x");
    assert_eq!((created.title.as_str(), created.question.as_str(), created.subject.as_str()), ("Create file", "Create p.txt?", "p.txt"));
    assert_eq!((created.note.as_str(), created.summary.as_str()), ("src/p.txt", "Create src/p.txt"));
    assert_eq!(created.answers, [Answer::Once, Answer::Session, Answer::No]);
    assert_eq!(decision_reply(&created, Answer::Session), Some(json!({ "decision": "acceptForSession" })));
    let edited = change_card(&[file("/work/a.rs", ChangeKind::Update)], &params, Some("/work"), "/home/x");
    assert_eq!(edited.question, "Edit a.rs?");
    let both = change_card(&[file("/work/a.rs", ChangeKind::Update), file("/work/b.rs", ChangeKind::Delete)], &params, Some("/work"), "/home/x");
    assert_eq!((both.title.as_str(), both.question.as_str(), both.note.as_str()), ("Change files", "Change 2 files?", "a.rs, b.rs"));
    assert_eq!(both.files.len(), 2);
}

#[test]
fn a_question_lists_its_options_with_their_descriptions_and_a_way_out() {
    let params = request("plan", "item/tool/requestUserInput");
    let card = question_card(&params["questions"][0], 0, 1);
    assert_eq!((card.kind, card.title.as_str(), card.note.as_str()), (CardKind::Question, "Output", ""));
    assert_eq!(card.question, "How should the script format its output?");
    assert_eq!(card.options, ["Readable table (Recommended)", "TSV bytes + path", "None of these (say it in your own words next)"]);
    assert_eq!(card.answers, [Answer::Pick, Answer::Pick, Answer::No]);
    assert!(card.details[0].starts_with("Human-friendly lines") && card.details[2].is_empty());
    assert_eq!(question_card(&params["questions"][0], 1, 3).note, "Question 2 of 3");
    assert_eq!(decision_reply(&card, Answer::Pick), None);
}

#[test]
fn answered_questions_go_back_by_their_ids() {
    let reply = question_reply(&[("output_format".to_string(), "TSV bytes + path".to_string())]);
    assert_eq!(reply, json!({ "answers": { "output_format": { "answers": ["TSV bytes + path"] } } }));
}

#[test]
fn a_plan_offers_to_start_in_auto_or_edits_mode_or_to_keep_planning() {
    let card = plan_card("# Plan\n\n1. Write it\n");
    assert_eq!((card.title.as_str(), card.question.as_str()), ("Plan ready", "Start on this plan?"));
    assert_eq!(card.body, ["# Plan", "", "1. Write it"]);
    assert_eq!(card.answers, [Answer::Start(Mode::Auto), Answer::Start(Mode::Edits), Answer::No]);
    assert_eq!(plan_card(" ").body, ["(the plan is empty)"]);
}

#[test]
fn a_tool_of_an_mcp_server_shows_what_it_is_given_and_offers_what_the_engine_can_remember() {
    let card = tool_card(&request("toolrefused", "mcpServer/elicitation/request"));
    assert_eq!((card.kind, card.title.as_str(), card.question.as_str(), card.subject.as_str()), (CardKind::Tool, "Use tool", "Let dice run roll?", "roll"));
    assert_eq!((card.summary.as_str(), card.note.as_str()), ("Tool dice.roll", "Roll the test die and return the number it shows."));
    assert_eq!(card.body, ["sides: 6"]);
    assert_eq!(card.options, ["Yes", "Yes, and don't ask again for this tool in this session", "Yes, and never ask again for this tool", "No"]);
    assert_eq!(card.answers, [Answer::Once, Answer::Session, Answer::Always, Answer::No]);
    let bare = tool_card(&json!({ "serverName": "docs", "_meta": { "tool_name": "find", "tool_params": { "query": "a\nb", "deep": true } } }));
    assert_eq!(
        (bare.options.clone(), bare.body.clone()),
        (vec!["Yes".to_string(), "No".to_string()], vec!["deep: true".to_string(), "query: a".to_string(), "b".to_string()])
    );
}

#[test]
fn a_tool_s_answer_is_sent_as_an_action_with_what_to_remember() {
    assert_eq!(tool_reply(Answer::Once), json!({ "action": "accept", "content": {} }));
    assert_eq!(tool_reply(Answer::Session), json!({ "action": "accept", "content": {}, "_meta": { "persist": "session" } }));
    assert_eq!(tool_reply(Answer::Always), json!({ "action": "accept", "content": {}, "_meta": { "persist": "always" } }));
    assert_eq!(tool_reply(Answer::No), json!({ "action": "decline" }));
}
