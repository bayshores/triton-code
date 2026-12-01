//! Flag parsing and usage errors.

use triton_code::args::{Mode, OutputFormat, parse_args, usage_text};
use triton_code::fault::Fault;

#[test]
fn parses_every_supported_flag() {
    let flags = parse_args(&["-C", "/tmp/x", "--mode", "edits", "--model", "big", "-p", "hi"]).unwrap();
    assert_eq!(flags.cwd.as_deref(), Some("/tmp/x"));
    assert_eq!(flags.mode, Some(Mode::Edits));
    assert_eq!(flags.model.as_deref(), Some("big"));
    assert_eq!(flags.print.as_deref(), Some("hi"));
}

#[test]
fn plan_is_a_mode() {
    assert_eq!(parse_args(&["--mode", "plan"]).unwrap().mode, Some(Mode::Plan));
}

#[test]
fn rejects_an_unknown_mode_and_names_the_real_ones() {
    let Err(Fault::Usage(text)) = parse_args(&["--mode", "yolo"]) else { panic!("expected a usage fault") };
    assert_eq!(text, "Unknown mode: yolo (use supervised, edits, auto, full, plan)");
}

#[test]
fn rejects_an_unknown_flag_and_a_flag_without_its_value() {
    assert_eq!(parse_args(&["--frobnicate"]), Err(Fault::Usage("Unknown flag: --frobnicate".to_string())));
    assert_eq!(parse_args(&["--model"]), Err(Fault::Usage("--model needs a value".to_string())));
}

#[test]
fn parses_resume_and_continue() {
    let flags = parse_args(&["--resume", "abc", "-c"]).unwrap();
    assert_eq!(flags.resume.as_deref(), Some("abc"));
    assert!(flags.continue_last);
}

#[test]
fn plain_is_a_flag_without_a_value() {
    assert!(parse_args(&["--plain"]).unwrap().plain);
}

#[test]
fn the_help_lists_every_mode() {
    assert!(usage_text().contains("supervised | edits | auto | full | plan"));
    assert!(usage_text().contains("gateway model (default: api-deepseek-4.1-flash)"));
}

#[test]
fn update_is_a_command_the_help_names() {
    assert!(parse_args(&["update"]).unwrap().update);
    assert!(!parse_args(&[]).unwrap().update);
    assert!(usage_text().contains("update              install a newer version"));
}

#[test]
fn add_dir_can_be_given_more_than_once_and_the_help_names_it() {
    let flags = parse_args(&["--add-dir", "../docs", "--add-dir", "/data"]).expect("flags");
    assert_eq!(flags.add_dirs, ["../docs", "/data"]);
    assert!(matches!(parse_args(&["--add-dir"]), Err(Fault::Usage(_))));
    assert!(usage_text().contains("--add-dir <dir>"));
}

#[test]
fn the_output_format_of_a_one_shot_run_is_text_json_or_stream_json() {
    assert_eq!(parse_args(&["-p", "hi"]).unwrap().output_format, OutputFormat::Text);
    assert_eq!(parse_args(&["-p", "hi", "--output-format", "json"]).unwrap().output_format, OutputFormat::Json);
    assert_eq!(parse_args(&["--output-format", "stream-json", "-p", "hi"]).unwrap().output_format, OutputFormat::StreamJson);
    assert_eq!(parse_args(&["-p", "hi", "--output-format", "xml"]), Err(Fault::Usage("Unknown output format: xml (use text, json, stream-json)".to_string())));
    assert_eq!(parse_args(&["--output-format", "json"]), Err(Fault::Usage("--output-format works with -p only".to_string())));
    assert!(usage_text().contains("--output-format <f> text | json | stream-json (with -p)"));
}
