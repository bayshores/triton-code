//! The conversation as rows, in Triton Code's own look. Drawn without color so
//! the rows can be compared as text.

use triton_code::feed::{FeedState, feed};
use triton_code::rows::{Ctx, item_rows, layout_rows, work_summary};
use triton_code::theme::{ColorDepth, PLAIN, Theme, Tone, strip_ansi};
use triton_code::transcript::{Act, BannerInfo, ChangeKind, Collapse, FileChange, Item, Outcome, PlanState, Quiet, Step, Thought, Transcript, Work};
use triton_code::width::text_width;

use crate::recorded;

const CTX: Ctx = Ctx { theme: PLAIN, width: 60, cwd: Some("/work"), home: "/home/x", verbose: false, now: 0, utc_offset: 0 };

fn run(id: &str, command: &str) -> Step {
    Step::new(id, Act::Run, command)
}

fn done(text: &str) -> Outcome {
    Outcome { text: text.to_string(), failed: false }
}

fn last_rows(log: &Transcript, ctx: &Ctx) -> Vec<String> {
    item_rows(&log.entries.last().expect("an item").item, ctx)
}

#[test]
fn a_sent_message_has_a_bar_beside_every_row() {
    let mut log = Transcript::new(Collapse::None);
    log.user("first line\n\nthird line that is long enough to wrap around the edge");
    let rows = last_rows(&log, &Ctx { width: 30, ..CTX });
    assert_eq!(rows[0], "▌ first line");
    assert_eq!(rows[1], "▌");
    assert!(rows.len() > 3 && rows.iter().all(|row| row.starts_with('▌') && text_width(row) <= 30));
}

#[test]
fn an_answer_is_indented_two_columns_and_has_no_mark() {
    let mut log = Transcript::new(Collapse::None);
    log.answer("Hello there.\n\nSecond paragraph.");
    assert_eq!(last_rows(&log, &CTX), ["  Hello there.", "", "  Second paragraph."]);
}

#[test]
fn a_step_opens_with_its_name_and_closes_on_its_last_row() {
    let mut log = Transcript::new(Collapse::None);
    log.call(run("c1", "seq 5"));
    assert_eq!(last_rows(&log, &CTX), ["┌ Run seq 5", "└ running…"]);
    assert_eq!(last_rows(&log, &Ctx { now: 3_400, ..CTX })[1], "└ running… 3s");
    log.result("c1", done("1\n2\n3\n4\n5\n"));
    assert_eq!(last_rows(&log, &CTX), ["┌ Run seq 5", "│ 1", "│ 2", "│ 3", "└ … 2 more lines"]);
    assert_eq!(last_rows(&log, &Ctx { verbose: true, ..CTX }).len(), 6);
}

#[test]
fn a_step_says_when_it_waits_was_refused_or_was_stopped() {
    let mut log = Transcript::new(Collapse::None);
    log.call(run("c1", "rm -rf build"));
    log.asking("c1", true);
    assert_eq!(last_rows(&log, &CTX)[1], "└ waiting for your answer");
    log.asking("c1", false);
    log.deny("c1");
    assert_eq!(last_rows(&log, &CTX)[1], "└ refused");
    log.call(run("c2", "sleep 60"));
    log.stop();
    assert_eq!(last_rows(&log, &CTX)[1], "└ stopped");
}

#[test]
fn the_bracket_is_green_when_a_step_worked_and_red_when_it_failed() {
    let color = Ctx { theme: Theme::new(ColorDepth::TrueColor), ..CTX };
    let mut log = Transcript::new(Collapse::None);
    log.call(run("c1", "true"));
    log.result("c1", done(""));
    assert!(last_rows(&log, &color)[0].starts_with(&color.theme.paint(Tone::Ok, "┌")));
    log.call(run("c2", "false"));
    log.result("c2", Outcome { text: "boom".to_string(), failed: true });
    let rows = last_rows(&log, &color);
    assert!(rows[0].starts_with(&color.theme.paint(Tone::Bad, "┌")));
    assert_eq!(strip_ansi(&rows[1]), "└ boom");
}

#[test]
fn an_edit_shows_its_numbered_lines_between_the_brackets() {
    let diff = "@@ -1,3 +1,3 @@\n alpha\n-beta\n+beta changed\n gamma\n@@ -6 +6,2 @@\n zeta\n+the end\n";
    let file = FileChange { path: "/work/notes.txt".to_string(), kind: ChangeKind::Update, diff: diff.to_string() };
    let mut log = Transcript::new(Collapse::None);
    log.call(Step::new("f1", Act::Change(vec![file]), ""));
    log.result("f1", done(""));
    let expected = [
        "┌ Edit notes.txt",
        "│ 1  alpha",
        "│ 2 -beta",
        "│ 2 +beta changed",
        "│ 3  gamma",
        "│   …",
        "│ 6  zeta",
        "│ 7 +the end",
        "└ added 2 lines, removed 1 line",
    ];
    assert_eq!(last_rows(&log, &CTX), expected);
}

#[test]
fn a_long_change_is_cut_until_it_is_opened() {
    let content: String = (1..=20).map(|number| format!("line {number}\n")).collect();
    let file = FileChange { path: "/work/new.txt".to_string(), kind: ChangeKind::Add, diff: content };
    let mut log = Transcript::new(Collapse::None);
    log.call(Step::new("f1", Act::Change(vec![file]), ""));
    log.result("f1", done(""));
    let rows = last_rows(&log, &CTX);
    assert_eq!(
        (rows[0].as_str(), rows[1].as_str(), rows[13].as_str(), rows[14].as_str()),
        ("┌ Create new.txt", "│  1 +line 1", "│ … 8 more lines", "└ added 20 lines")
    );
    assert_eq!(last_rows(&log, &Ctx { verbose: true, ..CTX }).len(), 22);
}

#[test]
fn a_group_of_looks_is_one_line_until_it_is_opened() {
    let mut log = Transcript::new(Collapse::Looks);
    log.think();
    log.thought(3, "where is main");
    log.call(Step::new("r1", Act::Read { path: "/work/a.rs".to_string() }, "cat a.rs"));
    log.call(Step::new("r2", Act::Read { path: "/work/b.rs".to_string() }, "cat b.rs"));
    log.call(Step::new("s1", Act::Search { query: "main".to_string(), path: String::new() }, "rg main"));
    assert_eq!(last_rows(&log, &CTX), ["· thought 3s, read 2 files, searched 1 pattern…"]);
    log.result("r1", done("fn main() {}\n"));
    log.answer("Found it.");
    let Item::Work(work) = &log.entries[0].item else { panic!("a group") };
    assert_eq!(work_summary(work), "thought 3s, read 2 files, searched 1 pattern");
    let open = item_rows(&log.entries[0].item, &Ctx { verbose: true, ..CTX });
    assert_eq!(&open[..4], ["· thought 3s", "  where is main", "┌ Read a.rs", "└ 1 line"]);
}

#[test]
fn a_note_under_the_item_above_hangs_beside_a_closing_bracket_without_an_empty_row() {
    let mut log = Transcript::new(Collapse::None);
    log.user("!ls");
    log.note("a.rs\nb.rs", None, true);
    log.note("[error]", Some(Tone::Bad), false);
    assert_eq!(layout_rows(&log.entries, &CTX), ["▌ !ls", "└ a.rs", "  b.rs", "", "[error]"]);
}

#[test]
fn the_header_shows_the_trident_the_model_the_folder_and_the_notice() {
    let mut log = Transcript::new(Collapse::None);
    log.banner(BannerInfo { version: "0.1.0".to_string(), model: "api-glm-5.3".to_string(), folder: "~/Code/x".to_string() });
    let rows = last_rows(&log, &CTX);
    assert_eq!(&rows[..3], ["█ █ █  Triton Code 0.1.0", "▀███▀  api-glm-5.3", "  █    ~/Code/x"]);
    assert!(rows[3].starts_with("Unofficial. Not affiliated"));
    assert!(rows.iter().all(|row| text_width(row) <= 60));
}

#[test]
fn a_plan_says_where_it_stands_and_a_turn_closes_with_time_tokens_and_the_clock() {
    let mut log = Transcript::new(Collapse::None);
    log.plan("1. Write the script");
    assert_eq!(last_rows(&log, &CTX), ["≈ Plan", "  1. Write the script"]);
    log.plan_state(PlanState::Approved);
    assert_eq!(item_rows(&log.entries[0].item, &CTX)[0], "≈ Plan · approved");
    log.now = (16 * 3_600 + 32 * 60) * 1_000;
    log.end("Surfed", 12_000, 1_234);
    assert_eq!(last_rows(&log, &CTX), ["≈ Surfed 12s · 1.2k tokens · 4:32 PM"]);
}

#[test]
fn a_recorded_conversation_fits_the_width_and_shows_the_edit() {
    let mut log = Transcript::new(Collapse::Looks);
    let mut state = FeedState::default();
    state.word = "Surfed".to_string();
    for (method, params) in recorded("update") {
        feed(&method, &params, &mut log, &mut state);
    }
    let rows = layout_rows(&log.entries, &Ctx { width: 72, ..CTX });
    assert!(rows.iter().all(|row| text_width(row) <= 72), "a row is too wide");
    assert!(rows.contains(&"┌ Change 2 files".to_string()));
    assert!(rows.contains(&"│ 2 +beta changed".to_string()));
    assert!(rows.contains(&"└ added 2 lines, removed 2 lines".to_string()));
    assert!(rows.last().is_some_and(|row| row.starts_with("≈ Surfed ")));
}

#[test]
fn thinking_breaks_between_words() {
    let thought = Thought { text: "alpha beta gamma delta\nlast".to_string(), seconds: Some(2) };
    let work = Item::Work(Work { steps: vec![Quiet::Thought(thought)], open: true, done: true });
    assert_eq!(item_rows(&work, &Ctx { width: 14, ..CTX }), ["· thought 2s", "  alpha beta", "  gamma delta", "  last"]);
}

#[test]
fn a_running_step_clips_long_progress_to_the_screen_width() {
    let mut step = run("c1", "cargo test");
    step.progress = "running a very long progress description that exceeds twenty columns".to_string();
    let rows = item_rows(&Item::Step(step), &Ctx { width: 24, ..CTX });
    assert!(rows.iter().all(|row| text_width(row) <= 24), "{rows:?}");
}
