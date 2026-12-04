//! The conversation model: what joins, what groups, what a turn's end does.

use triton_code::theme::Tone;
use triton_code::transcript::{Act, BannerInfo, Collapse, Item, Outcome, PlanState, Quiet, Step, Transcript, is_settled};

fn read(id: &str) -> Step {
    Step::new(id, Act::Read { path: "a.rs".to_string() }, "cat a.rs")
}

fn run(id: &str) -> Step {
    Step::new(id, Act::Run, "cargo test")
}

fn done(text: &str) -> Outcome {
    Outcome { text: text.to_string(), failed: false }
}

fn kinds(log: &Transcript) -> Vec<&'static str> {
    let kind = |item: &Item| match item {
        Item::Banner(_) => "banner",
        Item::User(_) => "user",
        Item::Answer(_) => "answer",
        Item::Step(_) => "step",
        Item::Work(_) => "work",
        Item::Note(_) => "note",
        Item::Plan { .. } => "plan",
        Item::End { .. } => "end",
    };
    log.entries.iter().map(|entry| kind(&entry.item)).collect()
}

#[test]
fn pieces_of_an_answer_join_until_something_else_happens() {
    let mut log = Transcript::new(Collapse::None);
    log.delta("Hel");
    log.delta("lo");
    log.call(run("c1"));
    log.delta("Done");
    assert_eq!(kinds(&log), ["answer", "step", "answer"]);
    let Item::Answer(first) = &log.entries[0].item else { panic!("an answer") };
    assert_eq!((first.text.as_str(), first.done), ("Hello", true));
    assert!(log.end_answer(), "text had streamed");
    assert!(!log.end_answer(), "and is not reported twice");
}

#[test]
fn notes_of_the_same_kind_join_and_a_different_kind_starts_a_new_one() {
    let mut log = Transcript::new(Collapse::None);
    log.note("one", None, true);
    log.note("two\n", None, true);
    log.note("red", Some(Tone::Bad), false);
    assert_eq!(kinds(&log), ["note", "note"]);
    let Item::Note(first) = &log.entries[0].item else { panic!("a note") };
    assert_eq!(first.text, "one\ntwo\n");
}

#[test]
fn looking_steps_are_gathered_into_one_group_and_others_stand_alone() {
    let mut log = Transcript::new(Collapse::Looks);
    log.call(read("r1"));
    log.call(read("r2"));
    log.call(run("c1"));
    log.call(read("r3"));
    assert_eq!(kinds(&log), ["work", "step", "work"]);
    let Item::Work(first) = &log.entries[0].item else { panic!("a group") };
    assert_eq!((first.steps.len(), first.done), (2, true));
}

#[test]
fn commands_are_gathered_too_when_everything_is_collapsed_and_nothing_when_nothing_is() {
    let mut all = Transcript::new(Collapse::All);
    all.call(read("r1"));
    all.call(run("c1"));
    assert_eq!(kinds(&all), ["work"]);
    let mut none = Transcript::new(Collapse::None);
    none.call(read("r1"));
    none.think();
    assert_eq!(kinds(&none), ["step"]);
}

#[test]
fn a_result_goes_to_its_step_also_inside_a_group() {
    let mut log = Transcript::new(Collapse::Looks);
    log.call(read("r1"));
    log.call(run("c1"));
    assert!(log.result("r1", done("fn main() {}")));
    assert!(log.result("c1", Outcome { text: "boom".to_string(), failed: true }));
    assert!(!log.result("nope", done("")));
    let Item::Work(work) = &log.entries[0].item else { panic!("a group") };
    let Quiet::Step(step) = &work.steps[0] else { panic!("a step") };
    assert_eq!(step.outcome, Some(done("fn main() {}")));
    assert!(is_settled(&log.entries[1].item));
}

#[test]
fn a_refused_step_keeps_no_result() {
    let mut log = Transcript::new(Collapse::None);
    log.call(run("c1"));
    log.deny("c1");
    assert!(log.result("c1", done("ignored")));
    let Item::Step(step) = &log.entries[0].item else { panic!("a step") };
    assert!(step.denied && step.outcome.is_none());
}

#[test]
fn a_step_s_time_counts_from_the_answer_to_its_question() {
    let mut log = Transcript::new(Collapse::None);
    log.now = 1_000;
    log.call(run("c1"));
    log.asking("c1", true);
    log.now = 9_000;
    log.asking("c1", false);
    let Item::Step(step) = &log.entries[0].item else { panic!("a step") };
    assert_eq!((step.asking, step.since), (false, 9_000));
}

#[test]
fn thinking_is_timed_in_its_group() {
    let mut log = Transcript::new(Collapse::Looks);
    log.think();
    log.thought(3, " weigh the options \n");
    let Item::Work(work) = &log.entries[0].item else { panic!("a group") };
    let Quiet::Thought(thought) = &work.steps[0] else { panic!("a thought") };
    assert_eq!((thought.seconds, thought.text.as_str()), (Some(3), "weigh the options"));
}

#[test]
fn the_end_of_a_turn_settles_everything_and_adds_the_closing_line() {
    let mut log = Transcript::new(Collapse::Looks);
    log.call(read("r1"));
    log.call(run("c1"));
    log.delta("partial");
    log.now = 5_000;
    log.end("Surfed", 4_200, 1_234);
    assert!(log.entries.iter().all(|entry| is_settled(&entry.item)));
    let Item::Step(step) = &log.entries[1].item else { panic!("a step") };
    assert!(step.dead);
    assert_eq!(log.entries.last().map(|entry| &entry.item), Some(&Item::End { word: "Surfed".to_string(), ms: 4_200, tokens: 1_234, at: 5_000 }));
}

#[test]
fn every_change_raises_the_version_and_the_item_s_revision() {
    let mut log = Transcript::new(Collapse::None);
    log.delta("a");
    let (version, rev) = (log.version, log.entries[0].rev);
    log.delta("b");
    assert!(log.version > version && log.entries[0].rev > rev);
    assert_ne!(log.entries[0].uid, 0);
}

#[test]
fn clearing_keeps_only_the_header() {
    let mut log = Transcript::new(Collapse::None);
    log.banner(BannerInfo::default());
    log.user("hi");
    log.answer("hello");
    log.clear();
    assert_eq!(kinds(&log), ["banner"]);
    assert_eq!(log.epoch, 1);
}

#[test]
fn a_plan_is_ready_until_the_user_answers() {
    let mut log = Transcript::new(Collapse::None);
    log.plan("# Plan");
    log.plan_state(PlanState::Approved);
    assert_eq!(log.entries[0].item, Item::Plan { text: "# Plan".to_string(), state: PlanState::Approved });
}

#[test]
fn stop_clear_and_cut_reset_streamed_state() {
    let mut log = Transcript::new(Collapse::None);
    log.delta("part");
    log.stop();
    assert!(!log.end_answer());
    log.delta("part");
    log.clear();
    assert!(!log.end_answer());
    log.delta("part");
    log.cut(0);
    assert!(!log.end_answer());
}
