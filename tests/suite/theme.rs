//! Colors: on for a terminal, off for pipes and NO_COLOR, and never in the text itself.

use triton_code::env::Env;
use triton_code::theme::{Band, ColorDepth, PLAIN, Theme, Tone, color_support, strip_ansi};

#[test]
fn the_plain_theme_leaves_text_untouched() {
    assert_eq!(PLAIN.paint(Tone::Accent, "hi"), "hi");
}

#[test]
fn a_color_theme_wraps_text_in_codes_that_strip_back_to_the_same_text() {
    let painted = Theme::new(ColorDepth::TrueColor).paint(Tone::Accent, "hi");
    assert_ne!(painted, "hi");
    assert_eq!(strip_ansi(&painted), "hi");
    assert!(painted.contains("38;2;255;205;0"));
}

#[test]
fn a_256_color_terminal_gets_the_nearest_palette_color() {
    let painted = Theme::new(ColorDepth::Indexed).paint(Tone::Accent, "hi");
    assert!(painted.contains("38;5;"));
    assert!(!painted.contains("38;2;"));
}

#[test]
fn color_is_off_for_pipes_and_for_no_color_and_on_for_a_terminal() {
    let none = Env::of(&[]);
    assert_eq!(color_support(false, &none), ColorDepth::None);
    assert_eq!(color_support(true, &Env::of(&[("WT_SESSION", "1")])), ColorDepth::TrueColor, "Windows Terminal");
    assert_eq!(color_support(true, &Env::of(&[("NO_COLOR", "1"), ("COLORTERM", "truecolor")])), ColorDepth::None);
    assert_eq!(color_support(true, &Env::of(&[("TERM", "dumb")])), ColorDepth::None);
    assert_eq!(color_support(true, &Env::of(&[("TERM", "xterm-256color")])), ColorDepth::Indexed);
    assert_eq!(color_support(true, &Env::of(&[("COLORTERM", "truecolor")])), ColorDepth::TrueColor);
    assert_eq!(color_support(false, &Env::of(&[("FORCE_COLOR", "1")])), ColorDepth::Indexed);
}

#[test]
fn a_diff_tone_sets_the_text_color_and_the_color_behind_it() {
    let theme = Theme::new(ColorDepth::TrueColor);
    assert_eq!(theme.paint(Tone::Added, "+"), "\u{1b}[38;2;110;190;90;48;2;14;44;30m+\u{1b}[0m");
    assert_eq!(Theme::new(ColorDepth::Indexed).paint(Tone::Removed, "-"), "\u{1b}[38;5;203;48;5;52m-\u{1b}[0m");
}

#[test]
fn a_band_colors_behind_a_whole_row_through_the_colors_inside_it() {
    let theme = Theme::new(ColorDepth::TrueColor);
    let row = theme.band(Band::Shell, &format!("{} ls", theme.paint(Tone::Shell, "!")));
    let behind = "\u{1b}[48;2;24;43;73m";
    assert_eq!(row, format!("{behind}\u{1b}[38;2;0;156;190m!\u{1b}[0m{behind} ls\u{1b}[0m"));
    assert_eq!(PLAIN.band(Band::Shell, "hi"), "hi");
}

#[test]
fn only_color_codes_are_stripped() {
    assert_eq!(strip_ansi("a\u{1b}[1mb\u{1b}[0mc"), "abc");
    assert_eq!(strip_ansi("a\u{1b}[2Kb"), "a\u{1b}[2Kb");
}
