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
