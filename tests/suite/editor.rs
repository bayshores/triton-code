//! The line editor: what each key does to the text.

use triton_code::editor::{Edit, Editor, Key, Press};

fn typed(text: &str) -> Editor {
    let mut editor = Editor::default();
    for character in text.chars() {
        assert_eq!(editor.apply_key(Key::plain(Press::Char(character))), Edit::None);
    }
    editor
}

fn press(editor: &mut Editor, press: Press) -> Edit {
    editor.apply_key(Key::plain(press))
}

#[test]
fn typing_puts_characters_at_the_cursor_and_an_emoji_is_one_step() {
    let mut editor = typed("héllo 🌊");
    assert_eq!((editor.text(), editor.cursor), ("héllo 🌊".to_string(), 7));
    press(&mut editor, Press::Backspace);
    press(&mut editor, Press::Home);
    press(&mut editor, Press::Delete);
    assert_eq!(editor.text(), "éllo ");
    press(&mut editor, Press::End);
    press(&mut editor, Press::Left);
    press(&mut editor, Press::Char('!'));
    assert_eq!(editor.text(), "éllo! ");
}

#[test]
fn return_sends_and_a_backslash_before_it_makes_a_new_line() {
    let mut editor = typed("one\\");
    assert_eq!(press(&mut editor, Press::Return), Edit::None);
    assert_eq!(editor.text(), "one\n");
    assert_eq!(press(&mut editor, Press::Return), Edit::Submit);
    assert_eq!(editor.apply_key(Key { shift: true, ..Key::plain(Press::Return) }), Edit::None);
    assert_eq!(editor.apply_key(Key::ctrl('j')), Edit::None);
    assert_eq!(editor.text(), "one\n\n\n");
}

#[test]
fn control_keys_move_and_delete() {
    let mut editor = typed("alpha beta gamma");
    editor.apply_key(Key::ctrl('w'));
    assert_eq!(editor.text(), "alpha beta ");
    editor.apply_key(Key::ctrl('a'));
    editor.apply_key(Key::ctrl('f'));
    editor.apply_key(Key::ctrl('k'));
    assert_eq!(editor.text(), "a");
    editor.apply_key(Key::ctrl('e'));
    editor.apply_key(Key::ctrl('u'));
    assert_eq!((editor.text(), editor.cursor), (String::new(), 0));
}

#[test]
fn control_c_interrupts_and_control_d_ends_only_on_an_empty_line() {
    let mut editor = typed("ab");
    assert_eq!(editor.apply_key(Key::ctrl('c')), Edit::Interrupt);
    editor.apply_key(Key::ctrl('a'));
    assert_eq!(editor.apply_key(Key::ctrl('d')), Edit::None);
    assert_eq!(editor.text(), "b");
    editor.apply_key(Key::ctrl('d'));
    assert_eq!(editor.apply_key(Key::ctrl('d')), Edit::Eof);
}

#[test]
fn tab_completes_shift_tab_switches_mode_and_escape_is_passed_on() {
    let mut editor = Editor::default();
    assert_eq!(press(&mut editor, Press::Tab), Edit::Complete);
    assert_eq!(editor.apply_key(Key { shift: true, ..Key::plain(Press::Tab) }), Edit::Cycle);
    assert_eq!(press(&mut editor, Press::Escape), Edit::Escape);
    assert_eq!(editor.apply_key(Key { meta: true, ..Key::plain(Press::Char('x')) }), Edit::None);
    assert_eq!(editor.text(), "");
}

#[test]
fn sending_remembers_the_text_once_and_the_arrows_step_through_earlier_inputs() {
    let mut editor = typed("first");
    assert_eq!(editor.take_submit(), "first");
    editor.set_text("first");
    editor.take_submit();
    editor.set_text("second");
    editor.take_submit();
    assert_eq!(editor.history, ["first", "second"]);
    editor.set_text("draft");
    press(&mut editor, Press::Up);
    press(&mut editor, Press::Up);
    press(&mut editor, Press::Up);
    assert_eq!(editor.text(), "first");
    press(&mut editor, Press::Down);
    press(&mut editor, Press::Down);
    assert_eq!(editor.text(), "draft");
}

#[test]
fn tab_on_a_shell_line_fills_in_the_newest_earlier_line_that_starts_the_same() {
    let mut editor = Editor::default();
    editor.set_history(vec!["!git status".to_string(), "!git log -3".to_string(), "hello".to_string()]);
    editor.set_text("!git");
    assert!(editor.complete_shell());
    assert_eq!(editor.text(), "!git log -3");
    assert!(!editor.complete_shell());
    editor.set_text("hel");
    assert!(!editor.complete_shell());
}

#[test]
fn pasted_text_keeps_its_line_breaks_and_loses_control_characters() {
    let mut editor = typed("a");
    editor.paste("one\r\ntwo\tx\u{1b}[0m");
    assert_eq!(editor.text(), "aone\ntwo  x[0m");
}

#[test]
fn ctrl_v_asks_for_the_clipboard_picture_and_backspace_takes_a_whole_tag() {
    let mut editor = typed("see ");
    assert_eq!(editor.apply_key(Key::ctrl('v')), Edit::PasteImage);
    editor.paste("[Image #1]");
    press(&mut editor, Press::Backspace);
    assert_eq!(editor.text(), "see ");
    press(&mut editor, Press::Backspace);
    assert_eq!(editor.text(), "see");
}

#[test]
fn ctrl_r_asks_for_a_search_and_ctrl_g_for_the_editor_and_neither_changes_the_text() {
    let mut editor = typed("hi");
    assert_eq!(editor.apply_key(Key::ctrl('r')), Edit::Search);
    assert_eq!(editor.apply_key(Key::ctrl('g')), Edit::Outside);
    assert_eq!(editor.text(), "hi");
}

#[test]
fn an_out_of_bounds_cursor_is_clamped_before_editing() {
    let mut editor = Editor::default();
    editor.put_draft((vec!['a', 'b'], 99));
    assert_eq!(editor.cursor, 2);
    editor.cursor = 50;
    assert_eq!(editor.apply_key(Key::plain(Press::Char('c'))), Edit::None);
    assert_eq!((editor.text(), editor.cursor), ("abc".to_string(), 3));
    editor.cursor = 50;
    editor.paste("d");
    assert_eq!((editor.text(), editor.cursor), ("abcd".to_string(), 4));
}
