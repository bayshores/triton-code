//! Keys as the terminal library reports them, turned into the editor's keys.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::editor::{Key, Press};

/// A key the interface handles before the editor: scrolling and the detail view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extra {
    /// Page Up.
    PageUp,
    /// Page Down.
    PageDown,
}

/// The editor's key for a key event; `None` for a key being let go.
pub fn editor_key(event: &KeyEvent) -> Option<Key> {
    if event.kind == KeyEventKind::Release {
        return None;
    }
    let held = |modifier: KeyModifiers| event.modifiers.contains(modifier);
    let (ctrl, meta, shift) = (held(KeyModifiers::CONTROL), held(KeyModifiers::ALT), held(KeyModifiers::SHIFT));
    let press = match event.code {
        KeyCode::Char('j') if ctrl => return Some(Key::plain(Press::Newline)),
        KeyCode::Enter if shift => return Some(Key::plain(Press::Newline)),
        KeyCode::BackTab => return Some(Key { shift: true, ..Key::plain(Press::Tab) }),
        KeyCode::Char(character) => Press::Char(character),
        KeyCode::Enter => Press::Return,
        KeyCode::Tab => Press::Tab,
        KeyCode::Esc => Press::Escape,
        KeyCode::Left => Press::Left,
        KeyCode::Right => Press::Right,
        KeyCode::Up => Press::Up,
        KeyCode::Down => Press::Down,
        KeyCode::Home => Press::Home,
        KeyCode::End => Press::End,
        KeyCode::Backspace => Press::Backspace,
        KeyCode::Delete => Press::Delete,
        _ => Press::Other,
    };
    // A capital letter arrives with Shift held; the letter already says so.
    let shift = shift && !matches!(press, Press::Char(_));
    Some(Key { press, ctrl, meta, shift })
}

/// The scrolling key of a key event, when it is one.
pub fn extra_key(event: &KeyEvent) -> Option<Extra> {
    match event.code {
        KeyCode::PageUp if event.kind != KeyEventKind::Release => Some(Extra::PageUp),
        KeyCode::PageDown if event.kind != KeyEventKind::Release => Some(Extra::PageDown),
        _ => None,
    }
}
