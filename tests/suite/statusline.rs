//! The status line: a command of the user's whose output is shown under the input.

use std::time::Duration;

use serde_json::json;
use triton_code::statusline::{StatusFacts, StatusLine, first_line, run_status_line, status_command, status_input};

use crate::temp_dir;

#[test]
fn the_command_is_the_status_line_setting_when_it_is_text() {
    let home = temp_dir("statusline-setting");
    assert_eq!(status_command(&home), None);
    std::fs::write(home.join("triton.json"), r#"{ "statusLine": "  " }"#).unwrap();
    assert_eq!(status_command(&home), None);
    std::fs::write(home.join("triton.json"), r#"{ "statusLine": "echo hi" }"#).unwrap();
    assert_eq!(status_command(&home).as_deref(), Some("echo hi"));
}

#[test]
fn the_command_gets_the_facts_as_one_json_object() {
    let facts = StatusFacts {
        model: "api-glm-5.3",
        mode: "auto",
        cwd: "/work",
        context: Some(42),
        tokens: 1_200,
        branch: "main",
        thread: Some("t1"),
        version: "0.8.0",
    };
    let input = status_input(&facts);
    assert!(!input.contains('\n'));
    let value: serde_json::Value = serde_json::from_str(&input).expect("JSON");
    assert_eq!(
        value,
        json!({
            "model": "api-glm-5.3", "mode": "auto", "cwd": "/work", "context_percent": 42, "turn_tokens": 1_200,
            "git_branch": "main", "thread_id": "t1", "version": "0.8.0",
        })
    );
    let unknown = status_input(&StatusFacts { context: None, branch: "", thread: None, ..facts });
    let value: serde_json::Value = serde_json::from_str(&unknown).expect("JSON");
    assert_eq!((value["context_percent"].clone(), value["git_branch"].clone(), value["thread_id"].clone()), (json!(null), json!(null), json!(null)));
}

#[test]
fn only_the_first_line_is_shown_and_an_empty_one_is_nothing() {
    assert_eq!(first_line("\u{1b}[32mgreen\u{1b}[0m\r\nsecond\n").as_deref(), Some("\u{1b}[32mgreen\u{1b}[0m"));
    assert_eq!(first_line("  \nsecond"), None);
    assert_eq!(first_line(""), None);
}

#[test]
fn non_sgr_escapes_and_control_characters_are_stripped_while_colors_stay() {
    let raw = "\u{1b}[2J\u{1b}[32mok\u{1b}[0m\u{1b}[?25l\u{1b}]8;;https://example.com\x07link\u{1b}]8;;\u{1b}\\\t\r\x07end";
    assert_eq!(first_line(raw).as_deref(), Some("\u{1b}[32mok\u{1b}[0mlink end"));
    assert_eq!(first_line("\u{1b}[2J\u{1b}[32m   \u{1b}[0m"), None);
}

#[test]
fn a_failing_command_shows_nothing_on_every_platform() {
    let folder = temp_dir("statusline-fail");
    assert_eq!(run_status_line("exit 1", &folder.to_string_lossy(), "{}", Duration::from_secs(5)), None);
}

#[test]
fn it_runs_in_the_working_folder_and_prints_what_it_read() {
    let folder = temp_dir("statusline-run");
    let shown = run_status_line("echo hello", &folder.to_string_lossy(), "{}", Duration::from_secs(5));
    assert_eq!(shown.as_deref(), Some("hello"));
}

#[cfg(unix)]
#[test]
fn it_reads_the_facts_and_keeps_colors_and_a_failure_or_a_slow_command_shows_nothing() {
    let folder = temp_dir("statusline-unix");
    let cwd = folder.to_string_lossy().into_owned();
    let read = run_status_line("cat; echo; pwd", &cwd, r#"{"model":"m"}"#, Duration::from_secs(5));
    assert_eq!(read.as_deref(), Some(r#"{"model":"m"}"#));
    let place = run_status_line("basename \"$PWD\"", &cwd, "{}", Duration::from_secs(5));
    assert_eq!(place, folder.file_name().map(|name| name.to_string_lossy().into_owned()));
    let colored = run_status_line(r"printf '\033[32mok\033[0m\nmore'", &cwd, "{}", Duration::from_secs(5));
    assert_eq!(colored.as_deref(), Some("\u{1b}[32mok\u{1b}[0m"));
    assert_eq!(run_status_line("echo no; exit 3", &cwd, "{}", Duration::from_secs(5)), None);
    let started = std::time::Instant::now();
    assert_eq!(run_status_line("sleep 5; echo late", &cwd, "{}", Duration::from_millis(300)), None);
    assert!(started.elapsed() < Duration::from_secs(3), "the slow command is not waited for");
}

#[test]
fn it_runs_at_once_then_after_a_change_or_a_turn_but_never_twice_within_a_few_seconds() {
    let mut line = StatusLine::default();
    assert!(line.due(0, "a", false), "the first time");
    assert!(!line.due(100, "b", false), "it is still running");
    line.finished(Some("shown".to_string()));
    assert_eq!(line.text, "shown");
    assert!(!line.due(1_000, "b", false), "too soon after the last run");
    assert!(line.due(3_500, "b", false), "the facts changed");
    line.finished(None);
    assert_eq!(line.text, "", "an error shows nothing");
    assert!(!line.due(7_000, "b", false), "nothing changed");
    assert!(!line.due(7_100, "b", true), "a turn runs");
    assert!(line.due(7_200, "b", false), "the turn ended");
    line.finished(None);
    assert!(!line.due(8_000, "b", true));
    assert!(!line.due(9_000, "b", false), "the turn ended too soon after the last run");
    assert!(line.due(10_300, "b", false), "it waited for the gap");
    line.finished(None);
    assert!(line.due(41_000, "b", false), "it is run again now and then");
}
