//! The detail view: paging, searching, and jumping between the user's messages.

use triton_code::editor::{Key, Press};
use triton_code::pager::{Pager, pager_frame, pager_key, pager_page};
use triton_code::theme::PLAIN;

fn rows(count: usize) -> Vec<String> {
    (0..count).map(|row| if row % 10 == 3 { format!("row {row} needle") } else { format!("row {row}") }).collect()
}

fn press(pager: &mut Pager, press: Press, rows: &[String]) -> bool {
    pager_key(pager, Key::plain(press), rows, 8, &[0, 12, 30])
}

fn kind(pager: &mut Pager, text: &str, rows: &[String]) {
    text.chars().for_each(|letter| {
        press(pager, Press::Char(letter), rows);
    });
}

#[test]
fn the_view_opens_at_the_end_with_a_rule_and_a_line_of_keys_under_the_rows() {
    let (rows, mut pager) = (rows(40), Pager::default());
    let frame = pager_frame(&rows, &mut pager, (60, 10), &PLAIN);
    assert_eq!((pager_page(10), frame.len(), frame[0].as_str(), frame[7].as_str()), (8, 10, "row 32", "row 39"));
    assert_eq!(frame[8], "─".repeat(60));
    assert_eq!(frame[9], "  Everything in full · ctrl+o or q closes · / searches");
    let few = pager_frame(&rows[..3], &mut Pager::default(), (60, 10), &PLAIN);
    assert_eq!((few[2].as_str(), few[3].as_str()), ("row 2", ""));
}

#[test]
fn keys_scroll_by_a_row_half_a_screen_a_screen_and_to_the_ends() {
    let (rows, mut pager) = (rows(40), Pager::default());
    pager_frame(&rows, &mut pager, (60, 10), &PLAIN);
    press(&mut pager, Press::Up, &rows);
    assert_eq!((pager.top, pager.follow), (31, false));
    pager_key(&mut pager, Key::ctrl('u'), &rows, 8, &[]);
    press(&mut pager, Press::PageUp, &rows);
    assert_eq!(pager.top, 19);
    press(&mut pager, Press::Char('g'), &rows);
    assert_eq!(pager.top, 0);
    press(&mut pager, Press::Up, &rows);
    press(&mut pager, Press::Char(' '), &rows);
    assert_eq!(pager.top, 8);
    press(&mut pager, Press::Char('G'), &rows);
    assert_eq!((pager.top, pager.follow), (32, true));
}

#[test]
fn q_escape_ctrl_o_and_ctrl_c_close_the_view() {
    let rows = rows(5);
    for key in [Key::plain(Press::Char('q')), Key::plain(Press::Escape), Key::ctrl('o'), Key::ctrl('c')] {
        assert!(!pager_key(&mut Pager::default(), key, &rows, 8, &[]));
    }
    assert!(pager_key(&mut Pager::default(), Key::plain(Press::Char('x')), &rows, 8, &[]));
}

#[test]
fn a_slash_searches_as_it_is_typed_and_n_steps_through_the_matches() {
    let (rows, mut pager) = (rows(40), Pager::default());
    pager_frame(&rows, &mut pager, (70, 10), &PLAIN);
    kind(&mut pager, "/NEED", &rows);
    assert_eq!((pager.hit, pager.top, pager.follow), (Some(33), 31, false));
    let frame = pager_frame(&rows, &mut pager, (70, 10), &PLAIN);
    assert!(frame[9].starts_with("  / NEED  ") && frame[9].ends_with("  4 of 4 · enter keeps · esc cancels"));
    assert_eq!(frame[9].chars().count(), 69);
    assert_eq!(frame[2], "row 33 needle", "the match is on screen, two rows from the top");
    assert!(press(&mut pager, Press::Char('q'), &rows), "q is part of the search while typing");
    press(&mut pager, Press::Backspace, &rows);
    press(&mut pager, Press::Return, &rows);
    assert_eq!((pager.typing.clone(), pager.query.as_str()), (None, "NEED"));
    kind(&mut pager, "n", &rows);
    assert_eq!((pager.hit, pager.top), (Some(3), 1));
    kind(&mut pager, "N", &rows);
    assert_eq!(pager.hit, Some(33));
    let frame = pager_frame(&rows, &mut pager, (90, 10), &PLAIN);
    assert!(frame[9].starts_with("  Everything in full · ctrl+o or q closes · / searches · n/N next match") && frame[9].ends_with("4 of 4"));
}

#[test]
fn a_search_that_finds_nothing_says_so_and_escape_gives_it_up() {
    let (rows, mut pager) = (rows(40), Pager::default());
    kind(&mut pager, "/zzz", &rows);
    assert!(pager_frame(&rows, &mut pager, (70, 10), &PLAIN)[9].contains("not found"));
    press(&mut pager, Press::Escape, &rows);
    assert_eq!((pager.typing.clone(), pager.query.as_str(), pager.hit), (None, "", None));
}

#[test]
fn braces_go_to_the_message_before_and_after() {
    let (rows, mut pager) = (rows(40), Pager::default());
    pager_frame(&rows, &mut pager, (60, 10), &PLAIN);
    kind(&mut pager, "{", &rows);
    assert_eq!((pager.top, pager.follow), (30, false));
    kind(&mut pager, "{{", &rows);
    assert_eq!(pager.top, 0);
    kind(&mut pager, "}", &rows);
    assert_eq!(pager.top, 12);
}

#[test]
fn an_agent_s_conversation_says_whose_it_is() {
    let mut pager = Pager { watched: "ada".to_string(), ..Pager::default() };
    let frame = pager_frame(&rows(3), &mut pager, (60, 10), &PLAIN);
    assert_eq!(frame[9], "  Agent ada · q closes · / searches");
}

#[test]
fn a_tiny_terminal_never_gets_more_rows_than_its_height() {
    let rows = rows(10);
    for height in 0..=3 {
        let frame = pager_frame(&rows, &mut Pager::default(), (40, height), &PLAIN);
        assert!(frame.len() <= height, "height {height}: {frame:?}");
    }
}
