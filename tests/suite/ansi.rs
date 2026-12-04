//! Cutting styled text by screen columns.

use triton_code::ansi::{clip_styled, plain_columns, reverse_columns, word_at, wrap_styled};

const RED: &str = "\u{1b}[31m";
const OFF: &str = "\u{1b}[0m";

#[test]
fn a_styled_line_wraps_at_the_width_and_each_row_keeps_its_color() {
    assert_eq!(wrap_styled("abcdef", 4), ["abcd", "ef"]);
    assert_eq!(wrap_styled(&format!("{RED}abcdef{OFF}gh"), 4), [format!("{RED}abcd{OFF}"), format!("{RED}ef{OFF}gh")]);
    assert_eq!(wrap_styled("", 4), [""]);
    assert_eq!(wrap_styled("日本語", 4), ["日本", "語"]);
}

#[test]
fn a_styled_line_wraps_between_words_when_a_row_has_a_space() {
    assert_eq!(wrap_styled("aaa bbb ccc", 8), ["aaa bbb", "ccc"]);
    assert_eq!(wrap_styled(&format!("{RED}aaa bbb{OFF} ccc"), 5), [format!("{RED}aaa{OFF}"), format!("{RED}bbb{OFF}"), "ccc".to_string()]);
}

#[test]
fn cutting_keeps_the_first_row() {
    assert_eq!(clip_styled(&format!("{RED}abcdef{OFF}"), 3), format!("{RED}abc{OFF}"));
    assert_eq!(clip_styled("ab", 3), "ab");
    assert_eq!(clip_styled("hello superlongword", 14), "hello superlon");
    assert_eq!(clip_styled(&format!("{RED}hello superlongword{OFF}"), 10), format!("{RED}hello supe{OFF}"));
    assert_eq!(clip_styled("abc", 0), "");
    assert_eq!(clip_styled("日本語", 1), "");
    assert_eq!(clip_styled(&format!("{RED}日本語{OFF}"), 1), "");
}

#[test]
fn a_selected_stretch_is_shown_in_reverse_also_across_a_color_change() {
    assert_eq!(reverse_columns("abcdef", 1, 3), "a\u{1b}[7mbc\u{1b}[27mdef");
    assert_eq!(reverse_columns(&format!("a{RED}bc{OFF}def"), 2, 5), format!("a{RED}b\u{1b}[7mc{OFF}\u{1b}[7mde\u{1b}[27mf"));
    assert_eq!(reverse_columns("abc", 1, 9), "a\u{1b}[7mbc\u{1b}[27m");
    assert_eq!(reverse_columns("abc", 2, 2), "abc");
}

#[test]
fn columns_of_text_come_back_without_colors() {
    assert_eq!(plain_columns(&format!("a{RED}bc{OFF}def"), 1, 4), "bcd");
    assert_eq!(plain_columns("日本語", 2, 6), "本語");
}

#[test]
fn the_word_under_a_column_is_found_and_a_space_has_none() {
    assert_eq!(word_at(&format!("one {RED}two{OFF} three"), 5), (4, 7));
    assert_eq!(word_at("one two", 3), (3, 3));
    assert_eq!(word_at("one", 9), (9, 9));
}
