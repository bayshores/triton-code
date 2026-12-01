//! Keys and the mouse as the terminal library reports them, turned into the interface's own.

use std::sync::atomic::{AtomicBool, Ordering};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use crate::dock::Spot;
use crate::editor::{Key, Press};
use crate::pointer::Mouse;

/// True once the terminal was asked to report Shift+Return as itself.
static ENHANCED: AtomicBool = AtomicBool::new(false);

/// Note whether the terminal reports Shift+Return as itself.
pub fn set_enhanced_keys(on: bool) {
    ENHANCED.store(on, Ordering::Relaxed);
}

/// True when the terminal reports Shift+Return as itself.
pub fn enhanced_keys() -> bool {
    ENHANCED.load(Ordering::Relaxed)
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
        KeyCode::PageUp => Press::PageUp,
        KeyCode::PageDown => Press::PageDown,
        _ => Press::Other,
    };
    // A capital letter arrives with Shift held; the letter already says so.
    let shift = shift && !matches!(press, Press::Char(_));
    Some(Key { press, ctrl, meta, shift })
}

/// What the mouse did and where; `None` for what the interface does not use (other buttons, moving without a button).
pub fn mouse_event(event: &MouseEvent) -> Option<(Mouse, Spot)> {
    let mouse = match event.kind {
        MouseEventKind::Down(MouseButton::Left) => Mouse::Down,
        MouseEventKind::Up(MouseButton::Left) => Mouse::Up,
        MouseEventKind::Drag(MouseButton::Left) => Mouse::Drag,
        MouseEventKind::ScrollUp => Mouse::Wheel(-1),
        MouseEventKind::ScrollDown => Mouse::Wheel(1),
        _ => return None,
    };
    Some((mouse, Spot { row: usize::from(event.row), col: usize::from(event.column) }))
}
