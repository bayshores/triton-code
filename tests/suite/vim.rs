//! Vim keys for the input: the two modes, the normal-mode keys, and /vim.

use serde_json::json;
use triton_code::args::Mode;
use triton_code::config::read_settings;
use triton_code::editor::{Edit, Editor, Key, Press};
use triton_code::session::Session;
use triton_code::tui::{Tui, View};
use triton_code::vim::Vim;

use crate::session::{said, setup};
use crate::tui::{ctx, rig_view};

/// An editor holding `text` with the cursor at `cursor`, and vim keys in normal mode.
fn normal(text: &str, cursor: usize) -> (Editor, Vim) {
    let mut editor = Editor::default();
    editor.set_text(text);
    editor.cursor = cursor;
    let mut vim = Vim::default();
    vim.normal = true;
    (editor, vim)
}

/// Press each character as a plain key; returns what the last one asked for.
fn keys(vim: &mut Vim, editor: &mut Editor, typed: &str) -> Edit {
    typed.chars().map(|character| vim.apply(Key::plain(Press::Char(character)), editor)).last().unwrap_or(Edit::None)
}

fn state(editor: &Editor) -> (String, usize) {
    (editor.text(), editor.cursor)
}

#[test]
fn it_starts_in_insert_mode_and_escape_goes_to_normal_mode_one_step_left() {
    let (mut editor, mut vim) = (Editor::default(), Vim::default());
    assert_eq!(vim.word(), "INSERT");
    keys(&mut vim, &mut editor, "hello");
    assert_eq!(vim.apply(Key::plain(Press::Escape), &mut editor), Edit::None);
    assert_eq!((vim.word(), state(&editor)), ("NORMAL", ("hello".to_string(), 4)));
    // In normal mode Escape is the interface's again.
    assert_eq!(vim.apply(Key::plain(Press::Escape), &mut editor), Edit::Escape);
}

#[test]
fn h_l_0_and_dollar_move_within_the_line() {
    let (mut editor, mut vim) = normal("one two", 3);
    keys(&mut vim, &mut editor, "h");
    assert_eq!(editor.cursor, 2);
    keys(&mut vim, &mut editor, "0");
    assert_eq!(editor.cursor, 0);
    keys(&mut vim, &mut editor, "h");
    assert_eq!(editor.cursor, 0);
    keys(&mut vim, &mut editor, "$");
    assert_eq!(editor.cursor, 6);
    keys(&mut vim, &mut editor, "l");
    assert_eq!(editor.cursor, 6, "the cursor stays on the last character");
}

#[test]
fn w_b_and_e_move_by_words() {
    let (mut editor, mut vim) = normal("say hi, now", 0);
    keys(&mut vim, &mut editor, "w");
    assert_eq!(editor.cursor, 4);
    keys(&mut vim, &mut editor, "w");
    assert_eq!(editor.cursor, 6, "a comma is a word of its own");
    keys(&mut vim, &mut editor, "w");
    assert_eq!(editor.cursor, 8);
    keys(&mut vim, &mut editor, "e");
    assert_eq!(editor.cursor, 10);
    keys(&mut vim, &mut editor, "b");
    assert_eq!(editor.cursor, 8);
    keys(&mut vim, &mut editor, "bb");
    assert_eq!(editor.cursor, 4);
    keys(&mut vim, &mut editor, "e");
    assert_eq!(editor.cursor, 5);
}

#[test]
fn x_d_and_dd_delete() {
    let (mut editor, mut vim) = normal("abc def", 0);
    keys(&mut vim, &mut editor, "x");
    assert_eq!(state(&editor), ("bc def".to_string(), 0));
    keys(&mut vim, &mut editor, "lD");
    assert_eq!(state(&editor), ("b".to_string(), 0));
    let (mut editor, mut vim) = normal("first\nsecond\nthird", 8);
    keys(&mut vim, &mut editor, "dd");
    assert_eq!(state(&editor), ("first\nthird".to_string(), 6));
    keys(&mut vim, &mut editor, "dd");
    assert_eq!(editor.text(), "first");
    keys(&mut vim, &mut editor, "dd");
    assert_eq!(state(&editor), (String::new(), 0));
}

#[test]
fn dw_deletes_to_the_next_word() {
    let (mut editor, mut vim) = normal("one two three", 4);
    keys(&mut vim, &mut editor, "dw");
    assert_eq!(state(&editor), ("one three".to_string(), 4));
}

#[test]
fn c_and_cc_change_and_go_to_insert_mode() {
    let (mut editor, mut vim) = normal("keep this", 5);
    keys(&mut vim, &mut editor, "C");
    assert_eq!((vim.word(), state(&editor)), ("INSERT", ("keep ".to_string(), 5)));
    let (mut editor, mut vim) = normal("one\ntwo", 5);
    keys(&mut vim, &mut editor, "cc");
    assert_eq!((vim.word(), state(&editor)), ("INSERT", ("one\n".to_string(), 4)));
}

#[test]
fn i_a_capital_i_capital_a_and_o_start_typing_at_their_places() {
    let (mut editor, mut vim) = normal("mid", 1);
    keys(&mut vim, &mut editor, "a");
    assert_eq!((vim.word(), editor.cursor), ("INSERT", 2));
    let (mut editor, mut vim) = normal("  mid", 4);
    keys(&mut vim, &mut editor, "I");
    assert_eq!(editor.cursor, 2, "before the first character that is not a space");
    let (mut editor, mut vim) = normal("mid", 0);
    keys(&mut vim, &mut editor, "A");
    assert_eq!(editor.cursor, 3);
    let (mut editor, mut vim) = normal("mid", 1);
    keys(&mut vim, &mut editor, "i");
    assert_eq!((vim.word(), editor.cursor), ("INSERT", 1));
    keys(&mut vim, &mut editor, "x");
    assert_eq!(editor.text(), "mxid", "in insert mode a letter is typed");
    let (mut editor, mut vim) = normal("one\ntwo", 1);
    keys(&mut vim, &mut editor, "oz");
    assert_eq!(state(&editor), ("one\nz\ntwo".to_string(), 5));
}

#[test]
fn u_takes_back_the_last_change() {
    let (mut editor, mut vim) = normal("abc", 0);
    keys(&mut vim, &mut editor, "xx");
    assert_eq!(editor.text(), "c");
    keys(&mut vim, &mut editor, "u");
    assert_eq!(state(&editor), ("bc".to_string(), 0));
    keys(&mut vim, &mut editor, "uu");
    assert_eq!(editor.text(), "abc");
}

#[test]
fn return_sends_and_ctrl_keys_work_in_normal_mode() {
    let (mut editor, mut vim) = normal("go", 0);
    assert_eq!(vim.apply(Key::plain(Press::Return), &mut editor), Edit::Submit);
    assert_eq!(vim.apply(Key::ctrl('c'), &mut editor), Edit::Interrupt);
    assert_eq!(vim.apply(Key::ctrl('r'), &mut editor), Edit::Search);
    assert_eq!(keys(&mut vim, &mut editor, "q"), Edit::None);
    assert_eq!(editor.text(), "go", "a key normal mode does not know changes nothing");
}

#[test]
fn k_and_j_walk_the_earlier_inputs() {
    let (mut editor, mut vim) = normal("", 0);
    editor.set_history(vec!["older".to_string(), "newer".to_string()]);
    keys(&mut vim, &mut editor, "k");
    assert_eq!(editor.text(), "newer");
    keys(&mut vim, &mut editor, "kj");
    assert_eq!(editor.text(), "newer");
}

#[test]
fn slash_vim_switches_the_keys_saves_the_choice_and_a_new_interface_starts_with_it() {
    let mut rig = rig_view("vim-command", View::Scrollback);
    rig.kind("/vim");
    rig.press(Press::Return);
    assert_eq!(read_settings(&rig.home)["editorMode"], json!("vim"));
    assert!(said(&rig.session).contains("vim keys: on"), "{}", said(&rig.session));
    assert_eq!(rig.link.requests.len(), 2, "nothing went to the engine");
    let mut again = Tui::new(&rig.home, "/work", View::Scrollback, false);
    let lines = again.dock(&rig.session, &ctx(rig.now)).lines;
    assert!(lines.last().is_some_and(|row| row.starts_with("  INSERT")), "{lines:?}");
    rig.kind("/vim");
    rig.press(Press::Return);
    assert_eq!(read_settings(&rig.home)["editorMode"], json!("normal"));
    assert!(said(&rig.session).contains("vim keys: off"));
}

#[test]
fn slash_vim_needs_the_live_interface() {
    let (mut session, mut link) = (Session::new(setup("vim-plain", Mode::Auto, false)), crate::FakeLink::default());
    session.line(&mut link, "/vim");
    assert!(said(&session).contains("/vim works in the live interface only"));
}

#[test]
fn in_the_interface_the_mode_shows_under_the_input_and_escape_does_not_stop_the_turn_in_insert_mode() {
    let mut rig = rig_view("vim-tui", View::Scrollback);
    let last = |rig: &mut crate::tui::Rig| rig.tui.dock(&rig.session, &ctx(rig.now)).lines.last().cloned().unwrap_or_default();
    assert!(!last(&mut rig).contains("INSERT"));
    rig.kind("/vim");
    rig.press(Press::Return);
    assert!(last(&mut rig).starts_with("  INSERT · auto"), "{}", last(&mut rig));
    rig.start_turn();
    let sent = rig.link.requests.len();
    rig.press(Press::Escape);
    assert!(last(&mut rig).starts_with("  NORMAL"));
    assert_eq!(rig.link.requests.len(), sent, "the turn was not stopped");
    rig.press(Press::Escape);
    assert_eq!(rig.link.requests.last().map(|(method, _)| method.as_str()), Some("turn/interrupt"));
}

#[test]
fn in_the_interface_normal_mode_edits_and_return_sends_then_typing_starts_again() {
    let mut rig = rig_view("vim-send", View::Scrollback);
    rig.kind("/vim");
    rig.press(Press::Return);
    rig.kind("hello");
    rig.press(Press::Escape);
    rig.kind("0x");
    assert_eq!(rig.tui.editor.text(), "ello");
    rig.press(Press::Return);
    assert_eq!(rig.link.requests[2].1["input"][0]["text"], "ello");
    assert_eq!(rig.tui.editor.history.last().map(String::as_str), Some("ello"));
    rig.kind("ab");
    assert_eq!(rig.tui.editor.text(), "ab", "after sending, typing is back in insert mode");
}

#[test]
fn x_on_an_empty_line_keeps_the_line_break_and_normal_mode_edits_can_be_undone() {
    let (mut editor, mut vim) = normal("a\n\nb", 2);
    keys(&mut vim, &mut editor, "x");
    assert_eq!(state(&editor), ("a\n\nb".to_string(), 2));
    let (mut editor, mut vim) = normal("one two", 6);
    vim.apply(Key::ctrl('w'), &mut editor);
    assert_eq!(editor.text(), "one o");
    keys(&mut vim, &mut editor, "u");
    assert_eq!(editor.text(), "one two");
    editor.set_text("hello");
    keys(&mut vim, &mut editor, "h");
    assert_eq!(editor.cursor, 3, "external set_text settles normal-mode cursor");
}

#[test]
fn switching_chats_resets_vim_undo_so_text_does_not_leak_between_chats() {
    let mut rig = rig_view("vim-chat-undo", View::Scrollback);
    rig.kind("/vim");
    rig.press(Press::Return);
    rig.kind("main secret");
    rig.press(Press::Escape);
    rig.kind("x");
    rig.teammate();
    let id = rig.session.agents()[0].id;
    rig.tui.open_chat(Some(id), &rig.session);
    rig.press(Press::Escape);
    rig.kind("u");
    assert_eq!(rig.tui.editor.text(), "");
}
