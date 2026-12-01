//! `/bg`: shell commands that run in the background while the conversation goes on.

use serde_json::json;
use triton_code::args::Mode;
use triton_code::protocol::Incoming;
use triton_code::session::Session;

use crate::FakeLink;
use crate::session::{methods, notice, open, said, setup};

/// Play the recorded output of the background commands into the session.
fn play_output(session: &mut Session, link: &mut FakeLink) {
    for (method, params) in crate::recorded("background") {
        notice(session, link, &method, params);
    }
}

fn answer(session: &mut Session, link: &mut FakeLink, id: u64, outcome: Result<serde_json::Value, String>) {
    session.incoming(link, Incoming::Answer { id, outcome });
}

#[test]
fn bg_starts_the_command_with_the_engine_in_the_working_folder_under_the_mode_s_sandbox() {
    let (mut session, mut link) = open("jobs-start", Mode::Plan);
    session.line(&mut link, "/bg npm run dev");
    assert_eq!(methods(&link).last(), Some(&"command/exec"));
    let params = &link.requests[2].1;
    assert_eq!((params["processId"].clone(), params["cwd"].clone()), (json!("bg-1"), json!("/work")));
    assert_eq!(params["sandboxPolicy"]["type"], "readOnly");
    assert!(said(&session).contains("Background command 1 started: npm run dev"), "{}", said(&session));
    assert_eq!(session.background_running(), 1);
    assert!(!session.busy && !session.must_wait(), "the input stays free");
    session.line(&mut link, "hello");
    assert_eq!(methods(&link).last(), Some(&"turn/start"));
}

#[test]
fn output_is_kept_the_end_is_told_and_bg_lists_and_shows_them() {
    let (mut session, mut link) = open("jobs-list", Mode::Auto);
    session.line(&mut link, "/bg");
    assert!(said(&session).contains("No background commands. Start one with /bg <command>."));
    session.line(&mut link, "/bg ./count.sh");
    session.line(&mut link, "/bg ./serve.sh");
    play_output(&mut session, &mut link);
    answer(&mut session, &mut link, 3, Ok(json!({ "exitCode": 3, "stdout": "", "stderr": "" })));
    assert!(said(&session).contains("Background command 1 ended with exit code 3: ./count.sh"), "{}", said(&session));
    assert_eq!(session.background_running(), 1);
    session.line(&mut link, "/bg");
    let listed = said(&session);
    assert!(listed.contains("1. ./count.sh · exit 3 · four"), "{listed}");
    assert!(listed.contains("2. ./serve.sh · running · start"), "{listed}");
    session.line(&mut link, "/bg show 1");
    assert!(said(&session).contains("Background command 1 (exit 3): ./count.sh\n  one\n  two\n  three\n  four"), "{}", said(&session));
    session.line(&mut link, "/bg show 9");
    assert!(said(&session).contains("No background command 9. /bg lists them."));
}

#[test]
fn bg_stop_ends_the_command_and_the_end_says_it_was_stopped() {
    let (mut session, mut link) = open("jobs-stop", Mode::Auto);
    session.line(&mut link, "/bg ./serve.sh");
    session.line(&mut link, "/bg stop 1");
    assert_eq!(
        link.requests.last().map(|(method, params)| (method.as_str(), params.clone())),
        Some(("command/exec/terminate", json!({ "processId": "bg-1" })))
    );
    answer(&mut session, &mut link, 4, Ok(json!({})));
    answer(&mut session, &mut link, 3, Ok(json!({ "exitCode": 137, "stdout": "", "stderr": "" })));
    assert!(said(&session).contains("Background command 1 stopped: ./serve.sh"), "{}", said(&session));
    session.line(&mut link, "/bg stop 1");
    assert!(said(&session).contains("Background command 1 is not running."));
    assert_eq!(session.background_running(), 0);
}

#[test]
fn a_command_the_engine_refuses_says_why_and_counts_as_ended() {
    let (mut session, mut link) = open("jobs-refused", Mode::Auto);
    session.line(&mut link, "/bg make");
    answer(&mut session, &mut link, 3, Err("duplicate active command/exec process id".to_string()));
    assert!(said(&session).contains("Background command 1 failed"), "{}", said(&session));
    assert_eq!(session.background_running(), 0);
    assert!(!session.busy);
}

#[test]
fn the_next_message_carries_the_output_of_the_commands_that_ended_since_the_last_one() {
    let (mut session, mut link) = open("jobs-report", Mode::Auto);
    session.line(&mut link, "/bg ./count.sh");
    session.line(&mut link, "/bg ./serve.sh");
    play_output(&mut session, &mut link);
    answer(&mut session, &mut link, 3, Ok(json!({ "exitCode": 3, "stdout": "", "stderr": "" })));
    session.line(&mut link, "why did it fail?");
    let text = link.requests.last().map(|(_, params)| params["input"][0]["text"].as_str().unwrap_or_default().to_string()).unwrap_or_default();
    assert!(text.starts_with("why did it fail?\n\n"), "{text}");
    assert!(text.contains("Background command 1: ./count.sh\nExit code: 3\nLast 50 lines of output:\none\ntwo\nthree\nfour"), "{text}");
    assert!(!text.contains("serve.sh"), "a running command is not reported");
    assert!(said(&session).contains("Sent along: the output of background command 1."), "{}", said(&session));
    assert!(!said(&session).contains("why did it fail?\n\nBackground"), "the conversation shows what was typed");
    notice(&mut session, &mut link, "turn/completed", json!({ "turn": { "id": "u1", "status": "completed" } }));
    session.line(&mut link, "and now?");
    let next = link.requests.last().map(|(_, params)| params["input"][0]["text"].clone());
    assert_eq!(next, Some(json!("and now?")), "each ended command is reported once");
}

#[test]
fn piped_input_cannot_start_a_background_command() {
    let (mut session, mut link) = (Session::new(setup("jobs-piped", Mode::Auto, false)), FakeLink::default());
    session.open(&mut link, "0.1.0", None, false);
    session.line(&mut link, "/bg rm -rf build");
    assert!(!methods(&link).contains(&"command/exec"));
    assert!(said(&session).contains("/bg works when you type at the keyboard"), "{}", said(&session));
}
