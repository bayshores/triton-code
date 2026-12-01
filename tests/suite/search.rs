//! Ctrl+R: searching the earlier inputs, alone and in the live interface.

use triton_code::editor::{Key, Press};
use triton_code::search::{Search, Step, matches};
use triton_code::tui::View;

use crate::tui::{ctx, rig_view};

fn history() -> Vec<String> {
    ["fix the build", "add tests", "Fix docs", "add tests", "read me"].iter().map(|text| text.to_string()).collect()
}

fn kind(search: &mut Search, text: &str, history: &[String]) {
    for character in text.chars() {
        assert_eq!(search.key(Key::plain(Press::Char(character)), history), Step::Stay);
    }
}

fn shown(search: &Search) -> String {
    search.shown.iter().collect()
}

#[test]
fn matches_are_newest_first_without_repeats_and_ignore_capitals() {
    let history = history();
    assert_eq!(matches(&history, "FIX"), ["Fix docs", "fix the build"]);
    assert_eq!(matches(&history, ""), ["read me", "add tests", "Fix docs", "fix the build"]);
    assert!(matches(&history, "nothing").is_empty());
}

#[test]
fn typing_narrows_ctrl_r_goes_older_and_return_takes_the_match() {
    let history = history();
    let mut search = Search::new(&history);
    assert_eq!(shown(&search), "read me");
    kind(&mut search, "fix", &history);
    assert_eq!((search.query.as_str(), shown(&search).as_str(), search.found), ("fix", "Fix docs", true));
    assert_eq!(search.key(Key::ctrl('r'), &history), Step::Stay);
    assert_eq!(shown(&search), "fix the build");
    // There is nothing older: the oldest match stays.
    assert_eq!(search.key(Key::ctrl('r'), &history), Step::Stay);
    assert_eq!(shown(&search), "fix the build");
    assert_eq!(search.key(Key::plain(Press::Return), &history), Step::Take("fix the build".to_string()));
}

#[test]
fn typing_again_starts_from_the_newest_and_backspace_widens() {
    let history = history();
    let mut search = Search::new(&history);
    kind(&mut search, "f", &history);
    search.key(Key::ctrl('r'), &history);
    assert_eq!(shown(&search), "fix the build");
    kind(&mut search, "i", &history);
    assert_eq!(shown(&search), "Fix docs");
    search.key(Key::plain(Press::Backspace), &history);
    search.key(Key::plain(Press::Backspace), &history);
    assert_eq!((search.query.as_str(), shown(&search).as_str()), ("", "read me"));
}

#[test]
fn nothing_found_leaves_the_input_alone_and_escape_or_ctrl_c_leave() {
    let history = history();
    let mut search = Search::new(&history);
    kind(&mut search, "zz", &history);
    assert!(!search.found && search.shown.is_empty());
    assert_eq!(search.key(Key::plain(Press::Tab), &history), Step::Leave);
    assert_eq!(Search::new(&history).key(Key::plain(Press::Escape), &history), Step::Leave);
    assert_eq!(Search::new(&history).key(Key::ctrl('c'), &history), Step::Leave);
    assert_eq!(Search::new(&[]).key(Key::plain(Press::Return), &[]), Step::Leave);
}

#[test]
fn tab_or_an_arrow_takes_the_match_too() {
    let history = history();
    assert_eq!(Search::new(&history).key(Key::plain(Press::Tab), &history), Step::Take("read me".to_string()));
    assert_eq!(Search::new(&history).key(Key::plain(Press::Left), &history), Step::Take("read me".to_string()));
}

#[test]
fn in_the_interface_the_match_shows_in_the_input_and_escape_brings_back_the_draft() {
    let mut rig = rig_view("search-tui", View::Scrollback);
    rig.tui.editor.set_history(history());
    rig.kind("draft");
    rig.key(Key::ctrl('r'));
    rig.kind("add");
    let lines = rig.tui.dock(&rig.session, &ctx(rig.now)).lines;
    assert_eq!(lines[2], "ψ add tests");
    assert_eq!(lines.last().map(String::as_str), Some("  search earlier: add · ctrl+r older · enter takes it"));
    rig.press(Press::Escape);
    assert_eq!(rig.tui.editor.text(), "draft");
    assert!(rig.tui.dock(&rig.session, &ctx(rig.now)).lines.last().is_some_and(|row| !row.contains("search earlier")));
}

#[test]
fn in_the_interface_return_puts_the_match_in_the_input_without_sending_it() {
    let mut rig = rig_view("search-take", View::Scrollback);
    rig.tui.editor.set_history(history());
    rig.key(Key::ctrl('r'));
    rig.kind("fix");
    rig.key(Key::ctrl('r'));
    rig.press(Press::Return);
    assert_eq!(rig.tui.editor.text(), "fix the build");
    assert_eq!(rig.link.requests.len(), 2, "nothing was sent");
    let lines = rig.tui.dock(&rig.session, &ctx(rig.now)).lines;
    assert_eq!(lines[2], "ψ fix the build");
    assert!(lines.last().is_some_and(|row| !row.contains("search earlier")));
}

#[test]
fn in_the_interface_a_search_that_finds_nothing_says_so() {
    let mut rig = rig_view("search-none", View::Scrollback);
    rig.tui.editor.set_history(history());
    rig.key(Key::ctrl('r'));
    rig.kind("zz");
    let lines = rig.tui.dock(&rig.session, &ctx(rig.now)).lines;
    assert_eq!(lines[2], "ψ ");
    assert!(lines.last().is_some_and(|row| row.starts_with("  search earlier: zz · nothing found")), "{lines:?}");
}
