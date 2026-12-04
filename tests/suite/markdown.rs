//! Answers are markdown: a color terminal shows it styled, plain output keeps it as written.

use triton_code::markdown::style_markdown;
use triton_code::theme::{ColorDepth, PLAIN, Theme, strip_ansi};

fn color() -> Theme {
    Theme::new(ColorDepth::TrueColor)
}

fn shown(text: &str) -> String {
    strip_ansi(&style_markdown(text, color(), None))
}

#[test]
fn plain_output_keeps_the_markdown_exactly_as_written() {
    let text = "# Title\n- **bold** and `code`";
    assert_eq!(style_markdown(text, PLAIN, None), text);
}

#[test]
fn bold_and_inline_code_lose_their_marks_and_gain_a_style() {
    assert_eq!(shown("run **all** the `npm test` checks"), "run all the npm test checks");
    assert!(style_markdown("**all**", color(), None).contains("\u{1b}[1mall"));
}

#[test]
fn a_heading_drops_its_hashes() {
    assert_eq!(shown("## What changed"), "What changed");
}

#[test]
fn list_items_get_a_dash_and_keep_their_indent() {
    assert_eq!(shown("- one\n  * two\n1. three"), "- one\n  - two\n1. three");
}

#[test]
fn a_code_block_loses_its_fences_and_its_contents_are_left_alone() {
    let text = "before\n```ts\nconst a = `x` + **y**;\n```\nafter";
    assert_eq!(shown(text), "before\nconst a = `x` + **y**;\nafter");
}

#[test]
fn stars_and_backticks_that_are_not_markdown_stay() {
    assert_eq!(shown("glob src/**/*.ts and 2 * 3 * 4"), "glob src/**/*.ts and 2 * 3 * 4");
    assert_eq!(shown("an unclosed `tick"), "an unclosed `tick");
}

#[test]
fn with_a_width_long_lines_wrap_between_words_and_code_blocks_do_not() {
    let text = "- one two three four five\n```\nconst alpha = beta + gamma;\n```";
    let wrapped = strip_ansi(&style_markdown(text, color(), Some(16)));
    assert_eq!(wrapped, "- one two three\n  four five\nconst alpha = beta + gamma;");
}

#[test]
fn emphasis_in_single_stars_or_underscores_is_shown_in_italics() {
    assert_eq!(style_markdown("an *important* note", color(), None), "an \u{1b}[3mimportant\u{1b}[0m note");
    assert_eq!(style_markdown("an _important_ note", color(), None), "an \u{1b}[3mimportant\u{1b}[0m note");
    assert_eq!(shown("**bold** then *soft*"), "bold then soft");
}

#[test]
fn stars_and_underscores_that_are_not_emphasis_are_left_alone() {
    for text in ["2 * 3 * 4", "my_file_name.ts and other_file", "a*b*c", "`*not*`"] {
        assert_eq!(shown(text), text.replace('`', ""));
    }
}

#[test]
fn a_table_is_drawn_as_a_grid_with_a_rule_between_every_two_rows() {
    let text = "| Name | Tokens |\n|------|-------:|\n| System prompt | 1.4k |\n| **Free** | 954k |\nafter";
    let lines = shown(text);
    let expected = [
        "┌───────────────┬────────┐",
        "│ Name          │ Tokens │",
        "├───────────────┼────────┤",
        "│ System prompt │ 1.4k   │",
        "├───────────────┼────────┤",
        "│ Free          │ 954k   │",
        "└───────────────┴────────┘",
        "after",
    ];
    assert_eq!(lines.split('\n').collect::<Vec<_>>(), expected);
    assert!(style_markdown(text, color(), None).contains("\u{1b}[1mFree"));
}

#[test]
fn a_table_at_the_very_end_of_an_answer_is_still_shown() {
    assert_eq!(shown("| a | b |\n|---|---|\n| 1 | 2 |"), "┌───┬───┐\n│ a │ b │\n├───┼───┤\n│ 1 │ 2 │\n└───┴───┘");
}

#[test]
fn lines_with_pipes_that_are_not_a_table_stay_as_written() {
    assert_eq!(shown("| just one line |"), "| just one line |");
    assert_eq!(shown("| one |\n| two |\nafter"), "| one |\n| two |\nafter");
    assert_eq!(shown("```\n| a | b |\n|---|---|\n```"), "| a | b |\n|---|---|");
    assert_eq!(style_markdown("| a |\n|---|\n| 1 |", PLAIN, None), "| a |\n|---|\n| 1 |");
}

#[test]
fn a_table_wider_than_the_terminal_has_its_widest_column_cut_short() {
    let text = format!("| k | v |\n|---|---|\n| a | {} |\n| b | short |", "x".repeat(100));
    let styled = strip_ansi(&style_markdown(&text, color(), Some(40)));
    let lines: Vec<&str> = styled.split('\n').collect();
    assert!(lines.iter().all(|line| line.chars().count() <= 39), "{lines:?}");
    assert!(lines[3].starts_with("│ a │ xxx") && lines[3].ends_with("x… │"), "{}", lines[3]);
    assert!(lines[5].starts_with("│ b │ short ") && lines[5].ends_with(" │"), "{}", lines[5]);
}

#[test]
fn the_first_heading_level_is_bold_and_slanted_and_the_others_bold() {
    assert_eq!(style_markdown("# Title", color(), None), "\u{1b}[3m\u{1b}[1mTitle\u{1b}[0m\u{1b}[0m");
    assert_eq!(style_markdown("### Sub", color(), None), "\u{1b}[1mSub\u{1b}[0m");
}

#[test]
fn a_quote_gets_a_bar_and_a_link_shows_its_address_after_its_text() {
    assert_eq!(shown("> wise words"), "▎ wise words");
    assert_eq!(shown("see [site](https://example.com) now"), "see site (https://example.com) now");
    assert_eq!(shown("[https://a.b](https://a.b)"), "https://a.b");
}

#[test]
fn bold_italic_links_with_underscores_and_styled_headings_keep_their_formatting() {
    let both = style_markdown("**_hello_**", color(), None);
    assert_eq!(strip_ansi(&both), "hello");
    assert!(both.contains("\u{1b}[1m") && both.contains("\u{1b}[3m"), "{both:?}");
    assert_eq!(shown("see [docs](https://example.com/_a_b_) here"), "see docs (https://example.com/_a_b_) here");
    let heading = style_markdown("## Use `foo` now", color(), None);
    assert!(heading.ends_with("\u{1b}[1m now\u{1b}[0m"), "{heading:?}");
    let quote = style_markdown("> Use `foo` now", color(), None);
    assert!(quote.ends_with("\u{1b}[3m now\u{1b}[0m"), "{quote:?}");
}
