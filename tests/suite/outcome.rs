//! A step's name, argument and short outcome, and the closing line's numbers.

use triton_code::outcome::{Shown, clock, count_diff, diff_lines, format_span, format_tokens, outcome_lines, step_argument, step_name};
use triton_code::transcript::{Act, ChangeKind, FileChange, Outcome, Step};

const SHOWN: Shown = Shown { cwd: Some("/work"), home: "/home/x", room: 60, all: false };

fn change(kind: ChangeKind, diff: &str) -> FileChange {
    FileChange { path: "/work/src/a.rs".to_string(), kind, diff: diff.to_string() }
}

fn with_result(mut step: Step, text: &str, failed: bool) -> Step {
    step.outcome = Some(Outcome { text: text.to_string(), failed });
    step
}

#[test]
fn a_step_is_named_for_what_it_does() {
    let named = |kind| step_name(&Act::Change(vec![change(kind, "")]));
    assert_eq!((named(ChangeKind::Add), named(ChangeKind::Update), named(ChangeKind::Delete)), ("Create", "Edit", "Delete"));
    assert_eq!(step_name(&Act::Change(vec![change(ChangeKind::Add, ""), change(ChangeKind::Add, "")])), "Change");
    assert_eq!(step_name(&Act::Run), "Run");
}

#[test]
fn the_argument_is_the_file_seen_from_the_working_folder_or_the_command_on_one_line() {
    let read = Step::new("1", Act::Read { path: "/work/src/a.rs".to_string() }, "cat src/a.rs");
    assert_eq!(step_argument(&read, &SHOWN), "src/a.rs");
    let run = Step::new("2", Act::Run, "cargo test\n  --quiet");
    assert_eq!(step_argument(&run, &SHOWN), "cargo test --quiet");
    let search = Step::new("3", Act::Search { query: "fn main".to_string(), path: "/work/src".to_string() }, "rg 'fn main' src");
    assert_eq!(step_argument(&search, &SHOWN), "\"fn main\" in src");
    let unknown = Step::new("4", Act::List { path: String::new() }, "ls");
    assert_eq!(step_argument(&unknown, &SHOWN), "ls");
    let two = Step::new("5", Act::Change(vec![change(ChangeKind::Add, ""), change(ChangeKind::Add, "")]), "");
    assert_eq!(step_argument(&two, &SHOWN), "2 files");
}

#[test]
fn a_long_file_path_is_cut_at_the_front() {
    let read = Step::new("1", Act::Read { path: "/work/a/long/way/down/file.rs".to_string() }, "");
    assert_eq!(step_argument(&read, &Shown { room: 12, ..SHOWN }), "…own/file.rs");
}

#[test]
fn looks_say_how_much_they_returned_instead_of_showing_it() {
    let read = with_result(Step::new("1", Act::Read { path: "a".to_string() }, ""), "one\ntwo\n", false);
    assert_eq!(outcome_lines(&read, &SHOWN), ["2 lines"]);
    let empty = with_result(Step::new("1", Act::Read { path: "a".to_string() }, ""), "", false);
    assert_eq!(outcome_lines(&empty, &SHOWN), ["empty file"]);
    let search = with_result(Step::new("2", Act::Search { query: "x".to_string(), path: String::new() }, ""), "a:1:x\n", false);
    assert_eq!(outcome_lines(&search, &SHOWN), ["1 match"]);
    let list = with_result(Step::new("3", Act::List { path: ".".to_string() }, ""), "a\nb\n", false);
    assert_eq!(outcome_lines(&list, &SHOWN), ["2 entries"]);
}

#[test]
fn a_command_shows_its_first_rows_and_how_many_more_there_are() {
    let run = with_result(Step::new("1", Act::Run, "seq 5"), "1\n2\n3\n4\n5\n", false);
    assert_eq!(outcome_lines(&run, &SHOWN), ["1", "2", "3", "… 2 more lines"]);
    assert_eq!(outcome_lines(&run, &Shown { all: true, ..SHOWN }).len(), 5);
    let padded = with_result(Step::new("5", Act::Run, "wc -l a"), "       3 a\n", false);
    assert_eq!(outcome_lines(&padded, &SHOWN), ["3 a"]);
    let quiet = with_result(Step::new("2", Act::Run, "true"), "\n", false);
    assert_eq!(outcome_lines(&quiet, &SHOWN), ["no output"]);
    let failed = with_result(Step::new("3", Act::Run, "false"), "", true);
    assert_eq!(outcome_lines(&failed, &SHOWN), ["failed"]);
    assert!(outcome_lines(&Step::new("4", Act::Run, "x"), &SHOWN).is_empty());
}

#[test]
fn a_change_is_counted_from_the_engine_s_diff() {
    let edit = change(ChangeKind::Update, "@@ -1,3 +1,3 @@\n alpha\n-beta\n+beta changed\n gamma\n@@ -6 +6,2 @@\n zeta\n+the end\n");
    assert_eq!(count_diff(&edit), (2, 1));
    assert_eq!(count_diff(&change(ChangeKind::Add, "hi\nthere\n")), (2, 0));
    assert_eq!(count_diff(&change(ChangeKind::Delete, "remove me\n")), (0, 1));
    let step = with_result(Step::new("1", Act::Change(vec![edit]), ""), "", false);
    assert_eq!(outcome_lines(&step, &SHOWN), ["added 2 lines, removed 1 line"]);
}

#[test]
fn the_rows_of_a_change_carry_their_line_numbers_and_a_gap_between_stretches() {
    let edit = change(ChangeKind::Update, "@@ -1,3 +1,3 @@\n alpha\n-beta\n+beta changed\n gamma\n@@ -6 +6,2 @@\n zeta\n+the end\n");
    let rows: Vec<(char, Option<usize>)> = diff_lines(&edit).iter().map(|line| (line.sign, line.number)).collect();
    assert_eq!(rows, [(' ', Some(1)), ('-', Some(2)), ('+', Some(2)), (' ', Some(3)), ('…', None), (' ', Some(6)), ('+', Some(7))]);
    assert_eq!(diff_lines(&edit)[2].text, "beta changed");
}

#[test]
fn the_closing_line_s_numbers_are_short() {
    assert_eq!((format_tokens(651), format_tokens(1_234), format_tokens(3_400_000)), ("651".to_string(), "1.2k".to_string(), "3.4M".to_string()));
    assert_eq!(
        (format_span(900), format_span(12_300), format_span(125_000), format_span(3_725_000)),
        ("0s".to_string(), "12s".to_string(), "2m 5s".to_string(), "1h 2m".to_string())
    );
}

#[test]
fn the_clock_is_local_and_twelve_hour() {
    let afternoon = (16 * 3_600 + 32 * 60) * 1_000;
    assert_eq!(clock(afternoon, 0), "4:32 PM");
    assert_eq!(clock(afternoon, -8 * 3_600), "8:32 AM");
    assert_eq!(clock(0, 0), "12:00 AM");
    assert_eq!(clock(12 * 3_600_000, 0), "12:00 PM");
}

#[test]
fn a_helper_agent_s_step_names_the_helper_and_its_task() {
    let step = Step::new("h1", Act::Agent { name: "code-explorer".to_string() }, "map the\ncode");
    let shown = Shown { cwd: None, home: "/home/x", room: 60, all: false };
    assert_eq!((step_name(&step.act), step_argument(&step, &shown)), ("Agent", "code-explorer: map the code".to_string()));
}

#[test]
fn a_long_answer_to_a_question_is_wrapped_so_all_of_it_can_be_read() {
    let words = "word ".repeat(30);
    let step = with_result(Step::new("1", Act::Ask, "Layout"), &format!("Which layout?\n  → {words}end"), false);
    let rows = outcome_lines(&step, &Shown { room: 40, ..SHOWN });
    assert!(rows.iter().all(|row| row.chars().count() <= 40), "{rows:#?}");
    assert_eq!((rows[0].as_str(), rows.join(" ").matches("word").count()), ("Which layout?", 30));
    assert!(rows[1].starts_with("  → word") && rows[2].starts_with("    word") && rows[rows.len() - 1].ends_with("end"), "{rows:#?}");
}
