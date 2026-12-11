//! The line editor behind the input: what each key does to the text being typed.
//! Text is kept as characters so an emoji is one step, not several.

use crate::images::tag_before;

/// A key, without its modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// A character key.
    Char(char),
    /// The Return key.
    Return,
    /// A key that always means a new line (Ctrl+J, Shift+Return where the terminal tells them apart).
    Newline,
    /// The Tab key.
    Tab,
    /// The Escape key.
    Escape,
    /// The left arrow.
    Left,
    /// The right arrow.
    Right,
    /// The up arrow.
    Up,
    /// The down arrow.
    Down,
    /// The Home key.
    Home,
    /// The End key.
    End,
    /// The key that deletes before the cursor.
    Backspace,
    /// The key that deletes under the cursor.
    Delete,
    /// Page Up.
    PageUp,
    /// Page Down.
    PageDown,
    /// Any other key.
    Other,
}

/// A key as it was pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    /// Which key.
    pub press: Press,
    /// Ctrl was held.
    pub ctrl: bool,
    /// Alt (Option) was held.
    pub meta: bool,
    /// Shift was held.
    pub shift: bool,
}

impl Key {
    /// A key with no modifier.
    pub fn plain(press: Press) -> Key {
        Key { press, ctrl: false, meta: false, shift: false }
    }

    /// A character key with Ctrl held.
    pub fn ctrl(character: char) -> Key {
        Key { ctrl: true, ..Key::plain(Press::Char(character)) }
    }
}

/// What the caller must do after a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    /// Nothing.
    None,
    /// Send the text.
    Submit,
    /// Stop what is running (Ctrl+C).
    Interrupt,
    /// End the program (Ctrl+D on an empty line).
    Eof,
    /// Complete what is being typed (Tab).
    Complete,
    /// Switch mode (Shift+Tab).
    Cycle,
    /// Handle Escape.
    Escape,
    /// Attach the picture on the clipboard (Ctrl+V).
    PasteImage,
    /// Search the earlier inputs (Ctrl+R).
    Search,
    /// Write the text in the person's own editor (Ctrl+G).
    Outside,
}

/// The text being typed, and what was sent before.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Editor {
    /// The text.
    pub chars: Vec<char>,
    /// Where the next character goes.
    pub cursor: usize,
    /// Earlier inputs, oldest first.
    pub history: Vec<String>,
    recall: usize,
    draft: Vec<char>,
}

impl Editor {
    /// The typed text.
    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    /// Replace the text; the cursor goes to its end.
    pub fn set_text(&mut self, text: &str) {
        self.chars = text.chars().collect();
        self.cursor = self.chars.len();
    }

    /// Empty the line; the arrows start again after the newest earlier input.
    pub fn clear(&mut self) {
        self.put_draft((Vec::new(), 0));
    }

    /// Start with these earlier inputs, oldest first.
    pub fn set_history(&mut self, history: Vec<String>) {
        self.recall = history.len();
        self.history = history;
    }

    /// True when the arrows are not going through earlier inputs.
    pub fn at_newest(&self) -> bool {
        self.recall == self.history.len()
    }

    /// Take what is typed off the line, with the cursor's place.
    pub fn take_draft(&mut self) -> (Vec<char>, usize) {
        let taken = (std::mem::take(&mut self.chars), std::mem::take(&mut self.cursor));
        self.put_draft((Vec::new(), 0));
        taken
    }

    /// Put an earlier draft on the line, away from the earlier inputs.
    pub fn put_draft(&mut self, (chars, cursor): (Vec<char>, usize)) {
        self.recall = self.history.len();
        let cursor = cursor.min(chars.len());
        (self.chars, self.cursor) = (chars, cursor);
    }

    /// Take the typed text for sending: remember it and clear the line.
    pub fn take_submit(&mut self) -> String {
        let text = self.text();
        if !text.trim().is_empty() && self.history.last() != Some(&text) {
            self.history.push(text.clone());
        }
        self.clear();
        text
    }

    /// Tab on a shell line: fill in the newest earlier line that starts the same. True when one was found.
    pub fn complete_shell(&mut self) -> bool {
        let text = self.text();
        if !text.starts_with('!') {
            return false;
        }
        let found = self.history.iter().rev().find(|line| line.starts_with(&text) && line.len() > text.len()).cloned();
        found.is_some_and(|line| {
            self.set_text(&line);
            true
        })
    }

    /// Put pasted text in: nothing in it is a command, and line breaks stay.
    pub fn paste(&mut self, text: &str) {
        self.cursor = self.cursor.min(self.chars.len());
        let clean = text.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "  ");
        self.insert(&clean.chars().filter(|character| *character == '\n' || is_printable(*character)).collect::<String>());
    }

    /// Apply one key.
    pub fn apply_key(&mut self, key: Key) -> Edit {
        self.cursor = self.cursor.min(self.chars.len());
        if key.ctrl {
            return self.control_key(key.press);
        }
        match key.press {
            Press::Return if key.meta || key.shift => self.insert("\n"),
            Press::Return => return self.enter_key(),
            Press::Newline => self.insert("\n"),
            Press::Tab => return if key.shift { Edit::Cycle } else { Edit::Complete },
            Press::Escape => return Edit::Escape,
            Press::Char(character) if !key.meta && is_printable(character) => self.insert(&character.to_string()),
            press => self.move_key(press),
        }
        Edit::None
    }

    /// Return sends the text, unless a backslash sits before the cursor: then it is a new line.
    fn enter_key(&mut self) -> Edit {
        if self.cursor == 0 || self.chars[self.cursor - 1] != '\\' {
            return Edit::Submit;
        }
        self.remove(self.cursor - 1, 1);
        self.insert("\n");
        Edit::None
    }

    fn insert(&mut self, text: &str) {
        let added: Vec<char> = text.chars().collect();
        let at = self.cursor;
        self.cursor += added.len();
        self.chars.splice(at..at, added);
    }

    fn control_key(&mut self, press: Press) -> Edit {
        let end = self.chars.len();
        match press {
            Press::Char('c') => return Edit::Interrupt,
            Press::Char('v') => return Edit::PasteImage,
            Press::Char('r') => return Edit::Search,
            Press::Char('g') => return Edit::Outside,
            Press::Char('d') if self.chars.is_empty() => return Edit::Eof,
            Press::Char('d') => self.remove(self.cursor, 1),
            Press::Char('j') => self.insert("\n"),
            Press::Char('a') => self.cursor = 0,
            Press::Char('e') => self.cursor = end,
            Press::Char('b') | Press::Left => self.move_key(Press::Left),
            Press::Char('f') | Press::Right => self.move_key(Press::Right),
            Press::Char('u') => self.remove(0, self.cursor),
            Press::Char('k') => self.remove(self.cursor, end - self.cursor),
            Press::Char('w') => self.remove(self.word_start(), self.cursor - self.word_start()),
            _ => {}
        }
        Edit::None
    }

    /// Cursor and deletion keys; other keys do nothing.
    fn move_key(&mut self, press: Press) {
        match press {
            Press::Left => self.cursor = self.cursor.saturating_sub(1),
            Press::Right => self.cursor = (self.cursor + 1).min(self.chars.len()),
            Press::Home => self.cursor = 0,
            Press::End => self.cursor = self.chars.len(),
            Press::Backspace if self.cursor > 0 => {
                let size = tag_before(&self.chars, self.cursor).max(1);
                self.remove(self.cursor - size, size);
            }
            Press::Delete => self.remove(self.cursor, 1),
            Press::Up => self.recall(false),
            Press::Down => self.recall(true),
            _ => {}
        }
    }

    fn remove(&mut self, from: usize, count: usize) {
        let to = (from + count).min(self.chars.len());
        if from >= to {
            return;
        }
        self.chars.drain(from..to);
        self.cursor = from.min(self.chars.len());
    }

    /// Where the word before the cursor starts, skipping the spaces right before it.
    fn word_start(&self) -> usize {
        let mut index = self.cursor;
        while index > 0 && self.chars[index - 1].is_whitespace() {
            index -= 1;
        }
        while index > 0 && !self.chars[index - 1].is_whitespace() {
            index -= 1;
        }
        index
    }

    /// Step through earlier inputs; the unsent draft comes back at the end.
    fn recall(&mut self, forward: bool) {
        let size = self.history.len();
        let next = if forward { self.recall + 1 } else { self.recall.wrapping_sub(1) };
        if next > size {
            return;
        }
        if self.recall == size {
            self.draft = self.chars.clone();
        }
        self.recall = next;
        let text = if next == size { self.draft.iter().collect() } else { self.history[next].clone() };
        self.set_text(&text);
    }
}

fn is_printable(character: char) -> bool {
    character >= ' ' && character != '\u{7f}'
}
