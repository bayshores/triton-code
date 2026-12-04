//! How many terminal columns a piece of text takes.

use triton_code::theme::{ColorDepth, Theme, Tone};
use triton_code::width::{char_width, clip_width, text_width, wrap_text, wrap_words};

#[test]
fn plain_letters_are_one_column_wide_characters_two_marks_none() {
    assert_eq!(char_width('a'), 1);
    assert_eq!(char_width('ψ'), 1);
    assert_eq!(char_width('漢'), 2);
    assert_eq!(char_width('🙂'), 2);
    assert_eq!(char_width('\u{301}'), 0);
}

#[test]
fn color_codes_take_no_columns() {
    assert_eq!(text_width(&Theme::new(ColorDepth::TrueColor).paint(Tone::Accent, "abc")), 3);
    assert_eq!(text_width("a漢b"), 4);
}

#[test]
fn long_text_wraps_between_words_and_keeps_its_indent() {
    assert_eq!(wrap_words("aaa bbb ccc ddd", 8, 0), "aaa bbb\nccc ddd");
    assert_eq!(wrap_words("  • aaa bbb ccc", 10, 4), "  • aaa\n    bbb\n    ccc");
    assert_eq!(wrap_words("short", 8, 0), "short");
}

#[test]
fn wrapping_counts_columns_not_color_codes() {
    let bold = Theme::new(ColorDepth::TrueColor).paint(Tone::Bold, "aaa");
    assert_eq!(wrap_words(&format!("{bold} bbb ccc"), 8, 0), format!("{bold} bbb\nccc"));
}

#[test]
fn text_is_cut_to_a_number_of_columns_counting_wide_characters_as_two() {
    assert_eq!(clip_width("hello", 10), "hello");
    assert_eq!(clip_width("hello world", 6), "hello…");
    assert_eq!(clip_width("日本語のテキスト", 7), "日本語…");
    assert_eq!(clip_width("a\tb", 10), "a  b");
}

#[test]
fn text_breaks_into_rows_of_a_width() {
    assert_eq!(wrap_text("abcdef\ngh", 4), vec!["abcd", "ef", "gh"]);
    assert!(wrap_text("", 4).is_empty());
}

#[test]
fn clipping_handles_zero_width_and_strips_color_codes_and_wrapping_wide_chars_has_no_blank_lead() {
    assert_eq!(clip_width("hello", 0), "");
    let red = Theme::new(ColorDepth::TrueColor).paint(Tone::Bad, "abcdefgh");
    assert_eq!(clip_width(&red, 5), "abcd…");
    assert_eq!(wrap_text("日本語", 1), vec!["日", "本", "語"]);
    assert_eq!(wrap_text("ab", 0), vec!["a", "b"]);
}
