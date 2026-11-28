//! Terminal key events as editor keys.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use triton_code::editor::{Key, Press};
use triton_code::keys::{Extra, editor_key, extra_key};

fn key(code: KeyCode, modifiers: KeyModifiers) -> Option<Key> {
    editor_key(&KeyEvent::new(code, modifiers))
}

#[test]
fn keys_keep_their_modifiers_and_the_special_ones_are_named() {
    assert_eq!(key(KeyCode::Char('a'), KeyModifiers::NONE), Some(Key::plain(Press::Char('a'))));
    assert_eq!(key(KeyCode::Char('A'), KeyModifiers::SHIFT), Some(Key::plain(Press::Char('A'))));
    assert_eq!(key(KeyCode::Char('c'), KeyModifiers::CONTROL), Some(Key::ctrl('c')));
    assert_eq!(key(KeyCode::Enter, KeyModifiers::ALT), Some(Key { meta: true, ..Key::plain(Press::Return) }));
    assert_eq!(key(KeyCode::BackTab, KeyModifiers::SHIFT), Some(Key { shift: true, ..Key::plain(Press::Tab) }));
    assert_eq!(key(KeyCode::F(5), KeyModifiers::NONE), Some(Key::plain(Press::Other)));
}

#[test]
fn ctrl_j_and_shift_return_mean_a_new_line_and_a_released_key_is_nothing() {
    assert_eq!(key(KeyCode::Char('j'), KeyModifiers::CONTROL), Some(Key::plain(Press::Newline)));
    assert_eq!(key(KeyCode::Enter, KeyModifiers::SHIFT), Some(Key::plain(Press::Newline)));
    let released = KeyEvent::new_with_kind(KeyCode::Char('a'), KeyModifiers::NONE, KeyEventKind::Release);
    assert_eq!(editor_key(&released), None);
    assert_eq!(extra_key(&KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE)), Some(Extra::PageUp));
    assert_eq!(extra_key(&KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE)), None);
}
