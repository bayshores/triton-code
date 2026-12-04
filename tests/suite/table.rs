//! Tables written with pipes.

use triton_code::table::{is_table, is_table_row, table_lines};

fn rows(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| line.to_string()).collect()
}

#[test]
fn a_table_is_rows_of_pipes_with_a_rule_as_the_second_row() {
    assert!(is_table_row("| a | b |") && !is_table_row("a | b") && !is_table_row("plain"));
    assert!(is_table(&rows(&["| a | b |", "|---|---|", "| 1 | 2 |"])));
    assert!(!is_table(&rows(&["| a | b |", "| 1 | 2 |"])), "no rule under the header");
}

#[test]
fn every_row_of_a_drawn_table_has_the_same_width() {
    let plain = |text: &str| text.to_string();
    let drawn = table_lines(&rows(&["| name | n |", "|---|---|", "| alpha | 1 |", "| b | 22 |"]), &plain, 40);
    let widths: Vec<usize> = drawn.iter().map(|line| line.chars().count()).collect();
    assert!(widths.iter().all(|width| *width == widths[0]), "{drawn:?}");
    assert!(drawn.iter().any(|line| line.contains("alpha")) && drawn.iter().any(|line| line.contains("22")));
}

#[test]
fn a_trailing_escaped_backslash_still_ends_its_cell_and_an_escaped_pipe_stays_inside() {
    let plain = |text: &str| text.to_string();
    let drawn = table_lines(&rows(&["| path | pipe |", "|---|---|", r"| C:\\ | a\|b |"]), &plain, 40);
    assert!(drawn.iter().any(|line| line.contains(r"C:\\") && line.contains("a|b")), "{drawn:?}");
    assert_eq!(drawn[3].matches('│').count(), 3, "{drawn:?}");
}
