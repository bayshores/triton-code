//! Dialogs on a short screen: what is asked stays, the answers scroll, the
//! preview is cut; and what the keys row says while typing is kept aside.

use serde_json::{Value, json};
use triton_code::approval::{Card, command_card, quiz_card};
use triton_code::ask::Quiz;
use triton_code::dock::{Dock, DockState};

use crate::dock::{BASE, dock};

fn command() -> Card {
    let steps: Vec<String> = (1..=12).map(|number| format!("echo step{number}")).collect();
    command_card(&json!({ "command": format!("/bin/zsh -lc '{}'", steps.join("\n")), "availableDecisions": ["accept", "cancel"] }))
}

fn questions() -> Card {
    let option = |number: usize| json!({ "label": format!("Choice {number}"), "description": "What it means." });
    let preview = json!({ "label": "Choice 1", "description": "What it means.", "preview": "a\nb\nc\nd\ne\nf" });
    let options: Vec<Value> = std::iter::once(preview).chain((2..=4).map(option)).collect();
    quiz_card(Quiz::from_tool(&json!({ "questions": [{ "header": "h", "question": "Which one?", "options": options }] })).expect("good"))
}

fn short(card: &Card, choice: usize, rows: usize) -> Dock {
    dock(&DockState { asking: Some(card), choice, rows, ..BASE })
}

#[test]
fn a_preview_is_cut_at_its_end_so_what_is_asked_stays() {
    let made = short(&command(), 0, 10);
    let expected = ["  echo step1", " … 11 more lines", " Run this command?", " ▸ 1. Yes", "   2. No", ""];
    assert_eq!((made.lines.len(), made.lines[2].as_str()), (10, " Run command"));
    assert_eq!(&made.lines[3..9], expected);
    let roomy = short(&command(), 0, 16);
    assert!(roomy.lines.len() == 16 && roomy.lines[3].starts_with('╌') && roomy.lines[4] == "  echo step1", "{:#?}", roomy.lines);
}

#[test]
fn without_a_limit_or_with_room_nothing_is_cut() {
    assert_eq!(short(&command(), 0, 0).lines, short(&command(), 0, 80).lines);
    let all = short(&command(), 0, 0).lines;
    assert!(all.iter().any(|row| row.contains("echo step10")) && all.iter().any(|row| row == " … 2 more lines"), "{all:#?}");
}

#[test]
fn answers_that_do_not_fit_scroll_around_the_highlighted_one() {
    for choice in 0..5 {
        let made = short(&questions(), choice, 9);
        assert!(made.lines.len() <= 9, "{:#?}", made.lines);
        assert!(made.lines.iter().any(|row| row == " Which one?"), "{:#?}", made.lines);
        assert!(made.lines[made.row].starts_with(" ▸"), "{choice}: {:#?}", made.lines);
        assert!(made.lines.iter().any(|row| row.contains("more")), "{:#?}", made.lines);
        assert!(made.answers.iter().any(|area| area.row == choice), "{:?}", made.answers);
        assert!(made.answers.iter().all(|area| area.top + area.count <= made.lines.len()));
    }
}

#[test]
fn the_smallest_screen_still_shows_the_question_and_the_highlighted_answer() {
    for rows in [3, 4, 5] {
        for card in [command(), questions()] {
            let made = short(&card, 1, rows);
            assert!(made.lines.len() <= rows, "{:#?}", made.lines);
            assert!(made.lines.iter().any(|row| row.ends_with('?')), "{:#?}", made.lines);
            assert!(made.lines[made.row].starts_with(" ▸ "), "{rows}: {:#?}", made.lines);
        }
    }
}

#[test]
fn while_typing_is_kept_aside_the_keys_row_says_so() {
    let made = dock(&DockState { asking: Some(&command()), locked: true, ..BASE });
    assert_eq!(made.lines.last().map(String::as_str), Some(" press ↑ or ↓ first · your typing is in the message box"));
}

#[test]
fn empty_body_with_left_out_does_not_panic_and_two_digit_options_align() {
    let mut empty = command();
    empty.body.clear();
    empty.left_out = 3;
    empty.options = (1..=10).map(|n| format!("Option {n} with enough words to wrap onto a second line")).collect();
    let made = dock(&DockState { asking: Some(&empty), choice: 9, ..BASE });
    let tenth = made.lines.iter().position(|row| row.starts_with(" ▸ 10.")).expect("option 10");
    assert!(made.lines[tenth + 1].starts_with("       ") && !made.lines[tenth + 1].starts_with("        "), "{:?}", &made.lines[tenth..=tenth + 1]);
}

#[test]
fn a_scrolled_typed_field_maps_clicks_to_the_visible_rows() {
    let field = triton_code::form::fields_from(&json!({ "properties": { "note": { "type": "string" } }, "required": ["note"] })).remove(0);
    let place = triton_code::form::Place { server: "s", message: "", at: (0, 1), picked: &[], trouble: "" };
    let card = triton_code::form::field_card(&field, &place);
    let chars: Vec<char> = "0\n1\n2\n3\n4\n5\n6\n7".chars().collect();
    let made = dock(&DockState { asking: Some(&card), chars: &chars, cursor: chars.len(), rows: 4, ..BASE });
    let mut scroll = triton_code::view::Scroll::default();
    let frame = triton_code::view::full_frame(triton_code::rows::Laid::default(), made, &mut scroll, (60, 5), &triton_code::theme::PLAIN);
    let row = frame.lines.iter().position(|line| line.trim() == "7").expect("visible last row");
    assert_eq!(triton_code::view::hit_test(&frame, row, 2), Some(triton_code::view::Hit::Input(chars.len() - 1)));
}
