//! Drawing under the terminal's scrollback, and drawing a whole screen.

use triton_code::screen::{Painter, Screen};

fn lines(rows: &[&str]) -> Vec<String> {
    rows.iter().map(|row| row.to_string()).collect()
}

#[test]
fn the_input_area_is_drawn_under_the_conversation_and_the_cursor_sits_in_the_input() {
    let mut screen = Screen::default();
    assert_eq!(screen.draw(lines(&["rule", "ψ hi", "status"]), 1, 4), "rule\r\nψ hi\r\nstatus\r\u{1b}[1A\u{1b}[4C");
}

#[test]
fn new_conversation_lines_go_above_the_input_area_and_a_smaller_area_leaves_nothing_behind() {
    let mut screen = Screen::default();
    screen.draw(lines(&["rule", "ψ ", "status"]), 1, 2);
    assert_eq!(screen.print("hello\n"), "\r\u{1b}[1A\u{1b}[Jhello\r\nrule\r\nψ \r\nstatus\r\u{1b}[1A\u{1b}[2C");
    assert_eq!(screen.draw(lines(&["ψ "]), 0, 2), "\r\u{1b}[1A\u{1b}[Jψ \r\u{1b}[2C");
    assert_eq!(screen.draw(lines(&["ψ a"]), 0, 3), "\r\u{1b}[Jψ a\r\u{1b}[3C");
}

#[test]
fn text_and_a_new_input_area_go_out_in_one_write() {
    let mut screen = Screen::default();
    screen.draw(lines(&["old"]), 0, 0);
    assert_eq!(screen.update("row\n", lines(&["new"]), 0, 1), "\r\u{1b}[Jrow\r\nnew\r\u{1b}[1C");
}

#[test]
fn text_without_a_line_end_waits_for_the_rest_of_its_line() {
    let mut screen = Screen::default();
    assert_eq!(screen.print("par"), "");
    assert_eq!(screen.print("tial\nnext"), "partial\r\n");
    assert_eq!(screen.close(), "next\r\n");
}

#[test]
fn closing_removes_the_input_area_once() {
    let mut screen = Screen::default();
    screen.draw(lines(&["a", "b"]), 1, 0);
    assert_eq!(screen.close(), "\r\u{1b}[1A\u{1b}[J");
    assert_eq!((screen.close(), screen.draw(lines(&["a"]), 0, 0)), (String::new(), String::new()));
}

#[test]
fn a_frame_is_drawn_from_the_top_and_only_changed_rows_are_written_again() {
    let mut painter = Painter::default();
    let first = painter.paint(&lines(&["one", "two"]), Some((1, 2)), 10);
    assert_eq!(first, "\u{1b}[?2026h\u{1b}[?25l\u{1b}[2J\u{1b}[1;1Hone\u{1b}[0m\u{1b}[K\u{1b}[2;1Htwo\u{1b}[0m\u{1b}[K\u{1b}[2;3H\u{1b}[?25h\u{1b}[?2026l");
    assert_eq!(painter.paint(&lines(&["one", "two"]), Some((1, 2)), 10), "");
    let next = painter.paint(&lines(&["one", "2"]), Some((1, 2)), 10);
    assert!(next.contains("\u{1b}[2;1H2\u{1b}[0m") && !next.contains("one"));
}

#[test]
fn a_shorter_frame_clears_the_rows_it_no_longer_has_and_a_long_line_is_cut() {
    let mut painter = Painter::default();
    painter.paint(&lines(&["one", "two", "three"]), None, 10);
    let shorter = painter.paint(&lines(&["one"]), None, 10);
    assert!(shorter.contains("\u{1b}[2;1H\u{1b}[0m\u{1b}[K") && shorter.contains("\u{1b}[3;1H\u{1b}[0m\u{1b}[K"));
    let cut = painter.paint(&lines(&["abcdefghijklmnop"]), None, 5);
    assert!(cut.contains("\u{1b}[1;1Habcde\u{1b}[0m") || cut.contains("\u{1b}[1;1Habcd…"));
    let narrower = painter.paint(&lines(&["abcdefghijklmnop"]), None, 3);
    assert!(narrower.contains("\u{1b}[1;1Habc\u{1b}[0m"));
    painter.reset();
    assert!(painter.paint(&lines(&["abcdefghijklmnop"]), None, 5).contains("\u{1b}[2J"));
}

#[test]
fn an_out_of_range_cursor_row_does_not_erase_above_the_input_area() {
    let mut screen = Screen::default();
    screen.draw(lines(&["top", "bottom"]), 9, 0);
    assert_eq!(screen.draw(lines(&["only"]), 0, 0), "\r\u{1b}[1A\u{1b}[Jonly\r");
}
