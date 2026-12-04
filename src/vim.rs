//! Vim keys for the input (`/vim`). In insert mode the keys type as usual and
//! Escape goes to normal mode; in normal mode letters move the cursor and change
//! the text, and Escape, Return and the Ctrl keys do what they always do.

use crate::editor::{Edit, Editor, Key, Press};

/// How many changes `u` can take back.
const UNDO_STEPS: usize = 100;

/// The state of vim keys: the mode, half of a two-key command, and the changes to take back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vim {
    /// True in normal mode, false in insert mode.
    pub normal: bool,
    /// The first key of `dd`, `dw`, `cc` and the like, while the second is awaited.
    pending: Option<char>,
    /// The text and the cursor before each change, oldest first.
    undo: Vec<(Vec<char>, usize)>,
}

impl Vim {
    /// The mode's name, for the row under the input.
    pub fn word(&self) -> &'static str {
        if self.normal { "NORMAL" } else { "INSERT" }
    }

    /// A new message begins: back to insert mode, with nothing to take back.
    pub fn reset(&mut self) {
        *self = Vim::default();
    }

    /// Keep the editor's cursor valid for the current vim mode after an external edit.
    pub fn sync_cursor(&self, editor: &mut Editor) {
        if self.normal {
            settle(editor);
        }
    }

    /// Apply one key to the editor; returns what the interface must do.
    pub fn apply(&mut self, key: Key, editor: &mut Editor) -> Edit {
        let plain = !key.ctrl && !key.meta;
        if !self.normal {
            if key.press == Press::Escape && plain {
                self.normal = true;
                editor.cursor = left(&editor.chars, editor.cursor);
                return Edit::None;
            }
            return editor.apply_key(key);
        }
        settle(editor);
        let pending = self.pending.take();
        match key.press {
            Press::Char(character) if plain => self.normal_char(pending, character, editor),
            Press::Escape => return Edit::Escape,
            Press::Backspace => editor.cursor = left(&editor.chars, editor.cursor),
            _ => {
                let before = (editor.chars.clone(), editor.cursor);
                let edit = editor.apply_key(key);
                if editor.chars != before.0 {
                    self.keep_snapshot(before);
                }
                settle(editor);
                return edit;
            }
        }
        Edit::None
    }

    /// A letter in normal mode: a move, a change, or the first key of two.
    fn normal_char(&mut self, pending: Option<char>, character: char, editor: &mut Editor) {
        if let Some(first) = pending {
            return self.operator(first, character, editor);
        }
        let (chars, at) = (&editor.chars, editor.cursor);
        let last = chars.len().saturating_sub(1);
        match character {
            'd' | 'c' => self.pending = Some(character),
            'h' => editor.cursor = left(chars, at),
            'l' => editor.cursor = (at + 1).min(last_on_line(chars, at)),
            '0' => editor.cursor = line_start(chars, at),
            '$' => editor.cursor = last_on_line(chars, at),
            'w' => editor.cursor = next_word(chars, at).min(last),
            'b' => editor.cursor = word_back(chars, at),
            'e' => editor.cursor = word_end(chars, at),
            'k' | 'j' => {
                editor.apply_key(Key::plain(if character == 'k' { Press::Up } else { Press::Down }));
                settle(editor);
            }
            'u' => self.take_back(editor),
            _ => self.change_char(character, editor),
        }
    }

    /// A letter that changes the text or starts typing.
    fn change_char(&mut self, character: char, editor: &mut Editor) {
        let (chars, at) = (&editor.chars, editor.cursor);
        let (start, end) = (line_start(chars, at), line_end(chars, at));
        match character {
            'x' => self.cut(editor, at, (at + 1).min(end), false),
            'D' => self.cut(editor, at, end, false),
            'C' => self.cut(editor, at, end, true),
            'i' => self.typing(editor, at),
            'a' => self.typing(editor, (at + 1).min(end)),
            'I' => self.typing(editor, (start..end).find(|index| !chars[*index].is_whitespace()).unwrap_or(end)),
            'A' => self.typing(editor, end),
            'o' => self.open_line(editor, end, true),
            'O' => self.open_line(editor, start, false),
            _ => {}
        }
    }

    /// The second key of a two-key command: `dd`, `cc`, `dw`, `cw`, `d$`, `c$`.
    fn operator(&mut self, first: char, second: char, editor: &mut Editor) {
        let (chars, at) = (&editor.chars, editor.cursor);
        let change = first == 'c';
        match second {
            'd' if !change => self.cut_line(editor),
            'c' if change => {
                let (start, end) = (line_start(chars, at), line_end(chars, at));
                self.cut(editor, start, end, true);
            }
            'w' if change => self.cut(editor, at, run_end(chars, at), true),
            'w' => self.cut(editor, at, next_word(chars, at), false),
            '$' => self.cut(editor, at, line_end(chars, at), change),
            _ => {}
        }
    }

    /// Remove the characters from `from` up to `to`; then type there, or stay in normal mode.
    fn cut(&mut self, editor: &mut Editor, from: usize, to: usize, then_type: bool) {
        let to = to.min(editor.chars.len());
        if from < to || then_type {
            self.keep(editor);
        }
        if from < to {
            editor.chars.drain(from..to);
        }
        editor.cursor = from.min(editor.chars.len());
        if then_type {
            self.normal = false;
        } else {
            settle(editor);
        }
    }

    /// `dd`: remove the line under the cursor with its line break.
    fn cut_line(&mut self, editor: &mut Editor) {
        self.keep(editor);
        let chars = &mut editor.chars;
        let (start, end) = (line_start(chars, editor.cursor), line_end(chars, editor.cursor));
        if end < chars.len() {
            chars.drain(start..=end);
            editor.cursor = start;
        } else if start > 0 {
            chars.drain(start - 1..end);
            editor.cursor = line_start(chars, start - 1);
        } else {
            chars.clear();
            editor.cursor = 0;
        }
        settle(editor);
    }

    /// Start typing at `at`.
    fn typing(&mut self, editor: &mut Editor, at: usize) {
        self.keep(editor);
        editor.cursor = at;
        self.normal = false;
    }

    /// `o` and `O`: a line break at `at`, and typing on the new line below it or above it.
    fn open_line(&mut self, editor: &mut Editor, at: usize, below: bool) {
        self.keep(editor);
        editor.chars.insert(at, '\n');
        editor.cursor = if below { at + 1 } else { at };
        self.normal = false;
    }

    /// Remember the text before a change, so `u` can take it back.
    fn keep(&mut self, editor: &Editor) {
        self.keep_snapshot((editor.chars.clone(), editor.cursor));
    }

    fn keep_snapshot(&mut self, snapshot: (Vec<char>, usize)) {
        if self.undo.len() == UNDO_STEPS {
            self.undo.remove(0);
        }
        self.undo.push(snapshot);
    }

    /// `u`: put back the text as it was before the last change.
    fn take_back(&mut self, editor: &mut Editor) {
        if let Some((chars, cursor)) = self.undo.pop() {
            (editor.chars, editor.cursor) = (chars, cursor);
            settle(editor);
        }
    }
}

/// In normal mode the cursor sits on a character, not after the last one of its line.
fn settle(editor: &mut Editor) {
    editor.cursor = editor.cursor.min(last_on_line(&editor.chars, editor.cursor));
}

/// One step left, not past the start of the line.
fn left(chars: &[char], at: usize) -> usize {
    at.saturating_sub(1).max(line_start(chars, at))
}

/// Where the line holding `at` starts.
fn line_start(chars: &[char], at: usize) -> usize {
    chars[..at.min(chars.len())].iter().rposition(|character| *character == '\n').map_or(0, |index| index + 1)
}

/// Where the line holding `at` ends: its line break, or the end of the text.
fn line_end(chars: &[char], at: usize) -> usize {
    let at = at.min(chars.len());
    chars[at..].iter().position(|character| *character == '\n').map_or(chars.len(), |index| at + index)
}

/// The last character of the line holding `at`; its start when it is empty.
fn last_on_line(chars: &[char], at: usize) -> usize {
    line_end(chars, at).saturating_sub(1).max(line_start(chars, at))
}

/// The kind of a character for word moves: a space, a letter or digit, or a sign.
fn kind(character: char) -> u8 {
    if character.is_whitespace() {
        0
    } else if character.is_alphanumeric() || character == '_' {
        1
    } else {
        2
    }
}

/// Where the run of characters of the same kind as the one at `at` ends.
fn run_end(chars: &[char], at: usize) -> usize {
    let Some(&first) = chars.get(at) else { return chars.len() };
    (at..chars.len()).find(|index| kind(chars[*index]) != kind(first)).unwrap_or(chars.len())
}

/// `w`: the start of the next word.
fn next_word(chars: &[char], at: usize) -> usize {
    let after = if chars.get(at).is_some_and(|character| kind(*character) != 0) { run_end(chars, at) } else { at };
    (after..chars.len()).find(|index| kind(chars[*index]) != 0).unwrap_or(chars.len())
}

/// `b`: the start of this word, or of the one before.
fn word_back(chars: &[char], at: usize) -> usize {
    let mut index = at.min(chars.len());
    while index > 0 && kind(chars[index - 1]) == 0 {
        index -= 1;
    }
    let Some(&first) = index.checked_sub(1).and_then(|before| chars.get(before)) else { return 0 };
    while index > 0 && kind(chars[index - 1]) == kind(first) {
        index -= 1;
    }
    index
}

/// `e`: the end of this word, or of the next one.
fn word_end(chars: &[char], at: usize) -> usize {
    let Some(start) = (at + 1..chars.len()).find(|index| kind(chars[*index]) != 0) else { return at };
    run_end(chars, start) - 1
}
