//! Background commands: what the engine is asked, and what is kept of their output.

use serde_json::json;
use triton_code::background::{Job, JobState, decode_base64, exec_params, number_of, process_id, shell_argv};

#[test]
fn base64_from_the_engine_is_decoded_and_broken_text_gives_what_it_can() {
    assert_eq!(decode_base64("b25lCg=="), b"one\n");
    assert_eq!(decode_base64("dGhyZWUKZm91cg=="), b"three\nfour");
    assert_eq!(decode_base64("YQ=="), b"a");
    assert_eq!(decode_base64("YWI="), b"ab");
    assert_eq!(decode_base64("+/8="), [0xfb, 0xff]);
    assert_eq!(decode_base64(""), b"");
    assert_eq!(decode_base64("Y!Q"), b"a");
}

#[test]
fn the_command_runs_in_a_shell_streamed_without_a_time_limit_in_the_folder_under_the_sandbox() {
    assert_eq!(shell_argv("npm test", false), ["sh", "-c", "npm test"]);
    assert_eq!(shell_argv("npm test", true), ["cmd", "/C", "npm test"]);
    let sandbox = json!({ "type": "readOnly", "networkAccess": false });
    let params = exec_params("make", "bg-3", "/work", sandbox.clone());
    assert_eq!(params["processId"], "bg-3");
    assert_eq!(params["cwd"], "/work");
    assert_eq!(params["sandboxPolicy"], sandbox);
    assert_eq!(
        (params["streamStdoutStderr"].clone(), params["disableTimeout"].clone(), params["disableOutputCap"].clone()),
        (json!(true), json!(true), json!(true))
    );
    assert_eq!(params["command"].as_array().and_then(|argv| argv.last()), Some(&json!("make")));
    assert_eq!((process_id(3), number_of("bg-3"), number_of("other-3")), ("bg-3".to_string(), Some(3), None));
}

#[test]
fn the_last_lines_are_shown_without_colors_and_with_what_a_carriage_return_wrote_over() {
    let mut job = Job::new(1, "make");
    job.add_output(b"one\n\x1b[31mtwo\x1b[0m\n");
    job.add_output(b"10%\r50%\r100%\nfo");
    job.add_output(b"ur\n");
    assert_eq!(job.last_lines(3), ["two", "100%", "four"]);
    assert_eq!(job.last_lines(10), ["one", "two", "100%", "four"]);
    assert_eq!(Job::new(2, "true").last_lines(5), Vec::<String>::new());
}

#[test]
fn only_the_end_of_a_long_output_is_kept() {
    let mut job = Job::new(1, "yes");
    for _ in 0..100 {
        job.add_output(&b"y\n".repeat(10_000));
    }
    job.add_output(b"last\n");
    assert_eq!(job.last_lines(1), ["last"]);
    assert!(job.kept() <= 256 * 1024);
}

#[test]
fn a_row_says_the_number_the_command_its_state_and_its_last_line() {
    let mut job = Job::new(1, "npm run dev");
    assert_eq!(job.row(), "1. npm run dev · running");
    job.add_output(b"ready on :3000\n");
    assert_eq!(job.row(), "1. npm run dev · running · ready on :3000");
    job.state = JobState::Ended(2);
    assert_eq!(job.row(), "1. npm run dev · exit 2 · ready on :3000");
    job.stopping = true;
    job.state = JobState::Ended(137);
    assert_eq!(job.row(), "1. npm run dev · stopped · ready on :3000");
    job.state = JobState::Failed("no such program".to_string());
    assert_eq!(job.row(), "1. npm run dev · failed: no such program · ready on :3000");
}

#[test]
fn the_report_for_the_model_has_the_command_how_it_ended_and_at_most_fifty_lines() {
    let mut job = Job::new(4, "make test");
    for line in 1..=60 {
        job.add_output(format!("line {line}\n").as_bytes());
    }
    job.state = JobState::Ended(0);
    let report = job.report();
    assert!(report.starts_with("Background command 4: make test\nExit code: 0\nLast 50 lines of output:\nline 11\n"), "{report}");
    assert!(report.ends_with("line 60"));
    let mut quiet = Job::new(5, "true");
    quiet.state = JobState::Ended(0);
    assert_eq!(quiet.report(), "Background command 5: true\nExit code: 0\nNo output.");
}
