//! Engine notices become conversation items. The recordings are real: the Codex
//! engine 0.169.0 on the gateway, with the folder path replaced.

use serde_json::json;
use triton_code::feed::{FeedState, feed, unwrap_command};
use triton_code::theme::Tone;
use triton_code::transcript::{Act, ChangeKind, Collapse, Item, Note, PlanState, Quiet, Step, Transcript, is_settled};

use crate::recorded;

fn play(name: &str, collapse: Collapse) -> (Transcript, FeedState) {
    let mut log = Transcript::new(collapse);
    let mut state = FeedState::default();
    state.word = "Surfed".to_string();
    for (method, params) in recorded(name) {
        feed(&method, &params, &mut log, &mut state);
    }
    (log, state)
}

fn steps(log: &Transcript) -> Vec<&Step> {
    log.entries.iter().filter_map(|entry| if let Item::Step(step) = &entry.item { Some(step) } else { None }).collect()
}

fn answers(log: &Transcript) -> Vec<&str> {
    log.entries.iter().filter_map(|entry| if let Item::Answer(answer) = &entry.item { Some(answer.text.as_str()) } else { None }).collect()
}

#[test]
fn a_streamed_answer_is_shown_once_and_the_turn_gets_its_closing_line() {
    let (log, state) = play("basic", Collapse::None);
    assert_eq!(answers(&log), ["1\n2\n3\n4\n5\ndone"]);
    let Some(Item::End { word, tokens, .. }) = log.entries.last().map(|entry| &entry.item) else { panic!("a closing line") };
    assert_eq!((word.as_str(), *tokens), ("Surfed", 11_860));
    assert_eq!(state.context, Some((11_860, 258_400)));
    assert!(!state.failed && state.turn.is_none());
}

#[test]
fn thinking_is_kept_in_a_group_when_groups_are_on() {
    let (log, _) = play("basic", Collapse::Looks);
    let Item::Work(work) = &log.entries[0].item else { panic!("a group first") };
    let Quiet::Thought(thought) = &work.steps[0] else { panic!("a thought") };
    assert_eq!(thought.text, "The user wants a simple count. No tools needed.");
    assert_eq!(thought.seconds, Some(0));
}

#[test]
fn an_approved_command_gets_its_result_and_a_declined_one_is_marked_refused() {
    let (log, _) = play("approve", Collapse::None);
    let shown = steps(&log);
    assert_eq!(shown[0].command, "printf 'yes\\n' > approve_me.txt");
    assert_eq!(shown[0].act, Act::Run);
    assert!(shown[0].outcome.as_ref().is_some_and(|outcome| !outcome.failed));
    assert_eq!(shown[1].act, Act::Read { path: "/work/approve_me.txt".to_string() });
    assert_eq!(shown[1].outcome.as_ref().map(|outcome| outcome.text.as_str()), Some("yes\n"));
    let declined = shown.iter().find(|step| step.command.contains("decline_me")).expect("the declined step");
    assert!(declined.denied && declined.outcome.is_none());
    assert!(log.entries.iter().all(|entry| is_settled(&entry.item)));
}

#[test]
fn a_file_change_carries_the_file_and_what_was_written() {
    let (log, _) = play("write", Collapse::None);
    let shown = steps(&log);
    let Act::Change(files) = &shown[0].act else { panic!("a change first, got {:?}", shown[0].act) };
    assert_eq!((files[0].path.as_str(), files[0].kind, files[0].diff.as_str()), ("/work/w.txt", ChangeKind::Add, "hi\n"));
    let failed = shown.iter().find(|step| step.command == "curl -I https://example.com").expect("the failed curl");
    assert!(failed.outcome.as_ref().is_some_and(|outcome| outcome.failed));
}

#[test]
fn looks_are_gathered_and_a_plan_becomes_an_item_of_its_own() {
    let (log, _) = play("plan", Collapse::Looks);
    assert!(matches!(log.entries[0].item, Item::Work(_)));
    let plan = log.entries.iter().find_map(|entry| if let Item::Plan { text, state } = &entry.item { Some((text, state)) } else { None });
    let (text, state) = plan.expect("a plan");
    assert!(text.starts_with("# Three Largest Files Script"));
    assert_eq!(*state, PlanState::Ready);
}

#[test]
fn a_failed_turn_says_error_in_red_and_gives_the_engine_s_reason() {
    let mut log = Transcript::new(Collapse::None);
    let mut state = FeedState::default();
    feed("error", &json!({ "error": { "message": "401 Unauthorized" }, "willRetry": false }), &mut log, &mut state);
    feed("turn/completed", &json!({ "turn": { "status": "failed", "error": null } }), &mut log, &mut state);
    assert!(state.failed);
    let notes: Vec<&Note> = log.entries.iter().filter_map(|entry| if let Item::Note(note) = &entry.item { Some(note) } else { None }).collect();
    assert_eq!((notes[0].text.as_str(), notes[0].tone), ("[error]\n", Some(Tone::Bad)));
    assert_eq!(notes[1].text, "401 Unauthorized\n");
}

#[test]
fn an_interrupted_turn_gets_no_closing_line_and_its_steps_end() {
    let mut log = Transcript::new(Collapse::None);
    let mut state = FeedState::default();
    let item = json!({ "type": "commandExecution", "id": "c1", "command": "/bin/zsh -lc 'sleep 60'", "commandActions": [] });
    feed("item/started", &json!({ "item": item }), &mut log, &mut state);
    feed("turn/completed", &json!({ "turn": { "status": "interrupted" } }), &mut log, &mut state);
    assert_eq!(log.entries.len(), 1);
    assert!(steps(&log)[0].dead);
}

#[test]
fn a_command_the_user_typed_shows_what_it_printed_and_gets_no_closing_line() {
    let mut log = Transcript::new(Collapse::None);
    let mut state = FeedState::default();
    log.user("!ls");
    let item = |status: &str, output: &str, code: i64| json!({ "item": { "type": "commandExecution", "id": "c1", "command": "/bin/zsh -lc ls", "source": "userShell", "status": status, "commandActions": [], "aggregatedOutput": output, "exitCode": code } });
    feed("turn/started", &json!({ "turn": { "id": "t1" } }), &mut log, &mut state);
    feed("item/started", &item("inProgress", "", 0), &mut log, &mut state);
    feed("item/completed", &item("completed", "\u{1b}[32ma.rs\u{1b}[0m\nb.rs\t1\n", 0), &mut log, &mut state);
    feed("turn/completed", &json!({ "turn": { "status": "completed" } }), &mut log, &mut state);
    assert_eq!(log.entries.len(), 2);
    let Item::Note(note) = &log.entries[1].item else { panic!("a note") };
    assert_eq!((note.text.as_str(), note.mark, note.tone), ("a.rs\nb.rs  1\n", true, None));
    log.user("!false");
    feed("item/completed", &item("failed", "", 1), &mut log, &mut state);
    let Item::Note(failed) = &log.entries[3].item else { panic!("a note") };
    assert_eq!((failed.text.as_str(), failed.tone), ("Exit code 1\n", Some(Tone::Bad)));
}

#[test]
fn a_compaction_is_noted_and_gets_no_closing_line() {
    let mut log = Transcript::new(Collapse::None);
    let mut state = FeedState::default();
    feed("turn/started", &json!({ "turn": { "id": "t1" } }), &mut log, &mut state);
    feed("item/completed", &json!({ "item": { "type": "contextCompaction", "id": "x" } }), &mut log, &mut state);
    feed("turn/completed", &json!({ "turn": { "status": "completed" } }), &mut log, &mut state);
    assert_eq!(log.entries.len(), 1);
    assert!(matches!(&log.entries[0].item, Item::Note(note) if note.text == "≈ Conversation compacted\n"));
}

#[test]
fn the_shell_the_engine_wraps_a_command_in_is_not_shown() {
    assert_eq!(unwrap_command("/bin/zsh -lc 'wc -l notes.txt'"), "wc -l notes.txt");
    assert_eq!(unwrap_command("/bin/zsh -lc ls"), "ls");
    assert_eq!(unwrap_command("/bin/zsh -lc \"printf 'hi\\\\n' > u.txt\""), "printf 'hi\\n' > u.txt");
    assert_eq!(unwrap_command("bash -lc 'echo '\"'\"'x'\"'\"''"), "echo 'x'");
    assert_eq!(unwrap_command("git status -c x"), "git status -c x");
}

#[test]
fn a_tool_of_an_mcp_server_shows_what_it_answered_and_a_refused_one_is_marked() {
    let (log, _) = play("tool", Collapse::Looks);
    let ran = steps(&log)[0];
    assert_eq!(ran.act, Act::Tool { name: "dice.roll".to_string() });
    assert_eq!(ran.outcome.as_ref().map(|outcome| (outcome.text.as_str(), outcome.failed)), Some(("The die shows 4.", false)));
    let (log, _) = play("toolrefused", Collapse::Looks);
    let refused = steps(&log)[0];
    assert_eq!(refused.act, Act::Tool { name: "dice.roll {\"sides\":6}".to_string() });
    assert!(refused.denied && refused.outcome.is_none());
}

#[test]
fn a_tool_that_fails_shows_the_reason() {
    let mut log = Transcript::new(Collapse::Looks);
    let item = json!({ "type": "mcpToolCall", "id": "t1", "server": "docs", "tool": "find", "status": "failed", "arguments": {}, "result": null, "error": { "message": "timed out" } });
    feed("item/completed", &json!({ "item": item }), &mut log, &mut FeedState::default());
    assert_eq!(steps(&log)[0].outcome.as_ref().map(|outcome| (outcome.text.as_str(), outcome.failed)), Some(("timed out", true)));
}

#[test]
fn a_helper_agent_the_agent_started_is_one_step_with_its_task_and_its_report() {
    let (log, _) = play("helper", Collapse::Looks);
    let step = steps(&log)[0];
    assert_eq!((&step.act, step.command.as_str()), (&Act::Agent { name: "code-explorer".to_string() }, "count the files"));
    assert_eq!(step.outcome.as_ref().map(|outcome| (outcome.text.as_str(), outcome.failed)), Some(("The helper counted 7 files.", false)));
    // One that did not work is marked as failed.
    let mut log = Transcript::new(Collapse::Looks);
    let item = json!({ "type": "dynamicToolCall", "id": "c1", "tool": "run_agent", "arguments": { "agent": "scribe", "task": "sum up" },
                       "status": "completed", "contentItems": [{ "type": "inputText", "text": "The helper agent failed: no model" }], "success": false });
    feed("item/completed", &json!({ "item": item }), &mut log, &mut FeedState::default());
    assert_eq!(steps(&log)[0].outcome.as_ref().map(|outcome| outcome.failed), Some(true));
}
