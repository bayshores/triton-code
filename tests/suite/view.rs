//! The full-screen frame, what a click lands on, and selections.

use triton_code::dock::{Area, Dock, ListSpan, Spot};
use triton_code::rows::Laid;
use triton_code::theme::PLAIN;
use triton_code::view::{Hit, Scroll, Selection, full_frame, hit_test, selected_text, with_selection};

fn lines(rows: &[&str]) -> Vec<String> {
    rows.iter().map(|row| row.to_string()).collect()
}

fn laid(count: usize) -> Laid {
    Laid { rows: (0..count).map(|row| format!("row {row}")).collect(), owners: (0..count).map(|row| row / 2).collect() }
}

fn dock() -> Dock {
    let spots = vec![Spot { row: 0, col: 2 }, Spot { row: 0, col: 3 }, Spot { row: 0, col: 4 }];
    Dock { lines: lines(&["", "rule", "ψ ab", "rule", "status"]), row: 2, col: 4, list: None, input: (2, spots), answers: Vec::new(), serial: 0, bar: None }
}

#[test]
fn the_conversation_fills_the_rows_on_top_and_follows_its_end() {
    let mut scroll = Scroll::default();
    let frame = full_frame(laid(20), dock(), &mut scroll, (40, 10), &PLAIN);
    assert_eq!(frame.lines, ["row 15", "row 16", "row 17", "row 18", "row 19", "", "rule", "ψ ab", "rule", "status"]);
    assert_eq!((frame.top, frame.avail, frame.total, frame.cursor, frame.jump), (15, 5, 20, Some((7, 4)), false));
    let short = full_frame(laid(2), dock(), &mut Scroll::default(), (40, 10), &PLAIN);
    assert_eq!(&short.lines[..5], ["row 0", "row 1", "", "", ""]);
}

#[test]
fn scrolled_up_the_last_row_says_how_to_get_back_and_reaching_the_end_follows_again() {
    let mut scroll = Scroll { top: 3, follow: false };
    let frame = full_frame(laid(20), dock(), &mut scroll, (60, 10), &PLAIN);
    assert_eq!((frame.lines[0].as_str(), frame.jump), ("row 3", true));
    assert_eq!(frame.lines[4], format!("row 7{} Back to the end · click here or ctrl+end ", " ".repeat(4)));
    assert_eq!(hit_test(&frame, 4, 20), Some(Hit::Jump));
    let mut far = Scroll { top: 99, follow: false };
    let frame = full_frame(laid(20), dock(), &mut far, (60, 10), &PLAIN);
    assert_eq!((frame.top, far.follow, frame.jump), (15, true, false));
}

#[test]
fn an_input_area_taller_than_the_screen_loses_its_top_rows() {
    let frame = full_frame(laid(20), dock(), &mut Scroll::default(), (40, 4), &PLAIN);
    assert_eq!(frame.lines, ["row 19", "ψ ab", "rule", "status"]);
    assert_eq!((frame.avail, frame.dock_top, frame.cursor), (1, -1, Some((1, 4))));
}

#[test]
fn a_click_lands_on_an_item_the_input_a_list_row_or_an_answer() {
    let frame = full_frame(laid(20), dock(), &mut Scroll::default(), (40, 10), &PLAIN);
    assert_eq!(hit_test(&frame, 1, 0), Some(Hit::Item(8)));
    assert_eq!((hit_test(&frame, 7, 3), hit_test(&frame, 7, 30), hit_test(&frame, 7, 0)), (Some(Hit::Input(1)), Some(Hit::Input(2)), Some(Hit::Input(0))));
    assert_eq!(hit_test(&frame, 9, 3), None);
    let listed = Dock { list: Some(ListSpan { top: 1, start: 4, count: 2 }), ..dock() };
    let frame = full_frame(laid(20), listed, &mut Scroll::default(), (40, 10), &PLAIN);
    assert_eq!(hit_test(&frame, 6, 0), Some(Hit::List(4)));
    let asking = Dock {
        lines: lines(&["", "rule", "title", "question", "1. yes", "2. no", "   more", "", "foot"]),
        answers: vec![Area { top: 4, count: 1, row: 0 }, Area { top: 5, count: 2, row: 1 }],
        input: (0, Vec::new()),
        ..dock()
    };
    let frame = full_frame(laid(20), asking, &mut Scroll::default(), (40, 12), &PLAIN);
    let hits: Vec<Option<Hit>> = (6..12).map(|row| hit_test(&frame, row, 0)).collect();
    assert_eq!(hits, [None, Some(Hit::Answer(0)), Some(Hit::Answer(1)), Some(Hit::Answer(1)), None, None]);
}

#[test]
fn a_selection_is_shown_in_reverse_and_read_without_colors_in_reading_order() {
    let rows = lines(&["alpha beta", "gamma", "delta"]);
    let back = Selection { from: Spot { row: 1, col: 2 }, to: Spot { row: 0, col: 6 } };
    assert_eq!(selected_text(&rows, &back), "beta\ngam");
    let marked = with_selection(&rows, &back);
    assert!(marked[0].starts_with("alpha \u{1b}[7mbeta") && marked[2] == "delta");
    let one = Selection { from: Spot { row: 2, col: 1 }, to: Spot { row: 2, col: 3 } };
    assert_eq!(selected_text(&rows, &one), "elt");
}
