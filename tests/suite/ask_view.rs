//! How the agent's questions are drawn above the input: choices, ticks, the
//! typed answer, previews and the list that sends several answers.

use serde_json::{Value, json};
use triton_code::approval::{Card, quiz_card};
use triton_code::ask::Quiz;
use triton_code::dock::{Area, Dock, DockState};

use crate::dock::{BASE, dock};

fn question(header: &str, many: bool) -> Value {
    let option = |label: &str| json!({ "label": label, "description": format!("About {label}.") });
    json!({ "header": header, "question": format!("Which {header}?"), "options": [option("One"), option("Two")], "multi_select": many })
}

fn card(questions: &[Value]) -> Card {
    quiz_card(Quiz::from_tool(&json!({ "questions": questions })).expect("good questions"))
}

fn drawn(card: &Card, choice: usize, typed: &str) -> Dock {
    let chars: Vec<char> = typed.chars().collect();
    dock(&DockState { asking: Some(card), choice, cursor: chars.len(), chars: &chars, ..BASE })
}

fn quiz(card: &mut Card) -> &mut Quiz {
    card.quiz.as_mut().expect("questions")
}

fn rule() -> String {
    format!("── question {}", "─".repeat(48))
}

#[test]
fn a_question_shows_its_choices_what_they_mean_and_a_row_to_type_in() {
    let made = drawn(&card(&[question("size", false)]), 1, "");
    let expected = [
        "",
        &rule(),
        " Which size?",
        "   1. One",
        "      About One.",
        " ▸ 2. Two",
        "      About Two.",
        "   3. Type your own answer",
        "",
        " ↑↓ choose · enter confirm · esc declines",
    ];
    assert_eq!(made.lines, expected);
    let areas = [Area { top: 3, count: 2, row: 0 }, Area { top: 5, count: 2, row: 1 }, Area { top: 7, count: 1, row: 2 }];
    assert_eq!((made.answers.as_slice(), made.row, made.col), (areas.as_slice(), 5, 0));
}

#[test]
fn where_several_may_be_picked_there_are_boxes_and_a_done_row() {
    let mut asked = card(&[question("checks", true)]);
    quiz(&mut asked).pick(1);
    let made = drawn(&asked, 3, "lint");
    let expected = [
        "   1. [ ] One",
        "          About One.",
        "   2. [x] Two",
        "          About Two.",
        "   3. [x] lint",
        " ▸ Done",
        "",
        " ↑↓ choose · space ticks · Done confirms · esc declines",
    ];
    assert_eq!(&made.lines[3..], expected);
    assert_eq!(made.answers.len(), 4);
}

#[test]
fn the_highlighted_typed_row_shows_the_text_with_the_cursor_after_it() {
    let made = drawn(&card(&[question("size", false)]), 2, "");
    assert_eq!((made.lines[7].as_str(), made.row, made.col), (" ▸ 3. Type your own answer", 7, 6));
    let made = drawn(&card(&[question("size", false)]), 2, "mine");
    assert_eq!((made.lines[7].as_str(), made.row, made.col), (" ▸ 3. mine", 7, 10));
    assert_eq!(made.lines.last().map(String::as_str), Some(" enter confirms · esc clears, then declines"));
}

#[test]
fn a_long_typed_answer_wraps_under_itself() {
    let words = "word ".repeat(20);
    let made = drawn(&card(&[question("size", false)]), 2, &words);
    assert!(made.lines[7].starts_with(" ▸ 3. word word") && made.lines[8].starts_with("      word"), "{:#?}", made.lines);
    assert_eq!(made.row, 8);
}

#[test]
fn the_highlighted_choice_s_preview_is_under_the_list() {
    let with = json!({ "label": "Box", "description": "A box.", "preview": "+--+\n+--+" });
    let asked = card(&[json!({ "header": "h", "question": "Which?", "options": [with, { "label": "None", "description": "No box." }] })]);
    let made = drawn(&asked, 0, "");
    let dashes = "╌".repeat(60);
    assert_eq!(&made.lines[8..12], [dashes.as_str(), " +--+", " +--+", dashes.as_str()]);
    assert!(!drawn(&asked, 1, "").lines.iter().any(|row| row.contains("+--+")));
}

#[test]
fn several_questions_have_tabs_and_end_with_a_list_that_sends_them() {
    let mut asked = card(&[question("size", false), question("color", false)]);
    let made = drawn(&asked, 0, "");
    assert_eq!(&made.lines[2..4], [" [size]  color  Send", " Which size?"]);
    assert_eq!(made.lines.last().map(String::as_str), Some(" ↑↓ choose · enter confirm · ←→ questions · esc declines"));
    quiz(&mut asked).pick(0);
    quiz(&mut asked).forward();
    let made = drawn(&asked, 1, "");
    let expected = [
        " size ✓  color  [Send]",
        " Send these answers?",
        "   size: One",
        "   color: no answer yet",
        "   1. Send answers",
        " ▸ 2. Go back",
        "",
        " ↑↓ choose · enter confirm · ← back · esc declines",
    ];
    assert_eq!(&made.lines[2..], expected);
    assert_eq!(made.answers, [Area { top: 6, count: 1, row: 0 }, Area { top: 7, count: 1, row: 1 }]);
}

#[test]
fn a_hidden_answer_is_drawn_as_dots_and_a_question_without_choices_is_only_typed() {
    let asked = json!({ "id": "t", "header": "Token", "question": "Paste the token.", "isSecret": true });
    let hidden = quiz_card(Quiz::from_engine(&[asked]).expect("a question"));
    let made = drawn(&hidden, 0, "abc");
    assert_eq!(&made.lines[2..4], [" Paste the token.", " ▸ •••"]);
    assert!(!made.lines.iter().any(|row| row.contains("abc")));
    assert_eq!(drawn(&hidden, 0, "").lines[3], " ▸ Type the answer");
}

#[test]
fn a_locked_dialog_says_how_to_answer_and_a_helper_s_name_is_shown() {
    let mut asked = card(&[question("size", false)]);
    asked.title = "Question · agent bo".to_string();
    let made = dock(&DockState { asking: Some(&asked), locked: true, ..BASE });
    assert_eq!(made.lines[2], " Question · agent bo");
    assert_eq!(made.lines.last().map(String::as_str), Some(" press ↑ or ↓ first · your typing is in the message box"));
}

#[test]
fn ten_or_more_choices_align_the_typed_cursor_and_clip_the_empty_hint() {
    let options: Vec<Value> = (1..=10).map(|n| json!({ "label": format!("Choice {n}"), "description": "" })).collect();
    let asked = json!({ "id": "q", "header": "h", "question": "Pick?", "isOther": true, "options": options });
    let card = quiz_card(Quiz::from_engine(&[asked]).expect("a question"));
    let made = drawn(&card, 10, "hi");
    assert_eq!((made.lines[made.row].as_str(), made.col), (" ▸ 11. hi", 9));
    let narrow = triton_code::rows::Ctx { width: 20, ..crate::dock::CTX };
    let empty = triton_code::dock::build_dock(&DockState { asking: Some(&card), choice: 10, ..BASE }, &narrow);
    assert!(triton_code::width::text_width(&empty.lines[empty.row]) <= 20, "{:?}", empty.lines[empty.row]);
}
