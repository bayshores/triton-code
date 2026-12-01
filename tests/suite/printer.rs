//! Printing a conversation once: only rows that are final go out.

use triton_code::printer::Printer;
use triton_code::rows::Ctx;
use triton_code::theme::PLAIN;
use triton_code::transcript::{Act, BannerInfo, Collapse, Outcome, Step, Transcript};

const CTX: Ctx = Ctx { theme: PLAIN, width: 60, cwd: None, home: "/home/x", verbose: false, now: 0, utc_offset: 0 };

fn flushed(printer: &mut Printer, log: &Transcript) -> (String, Vec<String>) {
    let mut out = Vec::new();
    let pending = printer.flush(log, &CTX, &mut out);
    (String::from_utf8(out).expect("text"), pending)
}

#[test]
fn a_streaming_answer_is_printed_line_by_line_and_never_twice() {
    let (mut log, mut printer) = (Transcript::new(Collapse::None), Printer::default());
    log.delta("First line.\nSecond");
    assert_eq!(flushed(&mut printer, &log), ("  First line.\n".to_string(), vec!["  Second".to_string()]));
    log.delta(" line.\n");
    assert_eq!(flushed(&mut printer, &log).0, "  Second line.\n");
    log.end_answer();
    assert_eq!(flushed(&mut printer, &log), (String::new(), Vec::new()));
}

#[test]
fn a_table_at_the_end_of_a_streaming_answer_is_held_back() {
    let (mut log, mut printer) = (Transcript::new(Collapse::None), Printer::default());
    log.delta("Sizes:\n\n| a | b |\n|---|---|\n| 1 | 2 |\n");
    assert_eq!(flushed(&mut printer, &log).0, "  Sizes:\n");
    log.end_answer();
    assert!(flushed(&mut printer, &log).0.contains('1'));
}

#[test]
fn a_running_step_is_pending_until_it_has_its_result() {
    let (mut log, mut printer) = (Transcript::new(Collapse::None), Printer::default());
    log.user("go");
    log.call(Step::new("c1", Act::Run, "true"));
    let (out, pending) = flushed(&mut printer, &log);
    assert_eq!(out, "▌ go\n");
    assert_eq!(pending, ["", "┌ Run true", "└ running…"]);
    log.result("c1", Outcome::default());
    assert_eq!(flushed(&mut printer, &log), ("\n┌ Run true\n└ no output\n".to_string(), Vec::new()));
}

#[test]
fn after_a_clear_the_header_is_not_printed_again() {
    let (mut log, mut printer) = (Transcript::new(Collapse::None), Printer::default());
    log.banner(BannerInfo::default());
    log.user("one");
    flushed(&mut printer, &log);
    log.clear();
    log.user("two");
    assert_eq!(flushed(&mut printer, &log).0, "\n▌ two\n");
}

#[test]
fn after_a_cut_what_is_left_is_not_printed_again() {
    let (mut log, mut printer) = (Transcript::new(Collapse::None), Printer::default());
    log.banner(BannerInfo::default());
    log.user("one");
    log.user("two");
    flushed(&mut printer, &log);
    log.cut(2);
    log.user("three");
    assert_eq!(flushed(&mut printer, &log).0, "\n▌ three\n");
}
