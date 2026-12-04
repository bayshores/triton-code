//! What keys, a paste and clicks do while a dialog is open. A dialog takes no
//! answer in its first moment, and typing that is not meant for it goes to the
//! message box, after which an arrow comes first. So a person who is typing when
//! it appears cannot answer it by accident.

use super::{GUARD_MS, Tui, within};
use crate::approval::Card;
use crate::ask::{Quiz, Row};
use crate::editor::{Edit, Editor, Key, Press};
use crate::images::image_paths;
use crate::protocol::Link;
use crate::session::Session;

/// What the interface holds for the dialog on screen.
#[derive(Debug, Default)]
pub(super) struct Dialog {
    /// Which dialog this is.
    pub(super) serial: u64,
    /// The wait before it takes an answer started here.
    since: u64,
    /// The highlighted answer.
    pub(super) choice: usize,
    /// Typing went to the message box.
    pub(super) locked: bool,
    /// The question shown, of several.
    at: usize,
    /// What is typed in the dialog, one line per question.
    typed: Vec<Editor>,
}

impl Dialog {
    fn waiting(&self, now: u64) -> bool {
        within(Some(self.since), now, GUARD_MS)
    }

    /// The line being typed for the question shown.
    fn editor(&mut self) -> &mut Editor {
        if self.typed.len() <= self.at {
            self.typed.resize_with(self.at + 1, Editor::default);
        }
        &mut self.typed[self.at]
    }

    /// That line and its cursor, for drawing.
    pub(super) fn line(&self) -> (&[char], usize) {
        self.typed.get(self.at).map_or((&[], 0), |editor| (&editor.chars, editor.cursor))
    }

    /// Show the question at `at`, with its earlier answer highlighted.
    fn turn_to(&mut self, quiz: &Quiz) {
        self.at = quiz.at;
        let reply = quiz.replies.get(quiz.at);
        let typed = reply.filter(|reply| reply.picked.is_empty() && !reply.typed.is_empty()).and(quiz.rows().iter().position(|row| *row == Row::Typed));
        self.choice = typed.or_else(|| reply.and_then(|reply| reply.picked.first().copied())).unwrap_or(0);
    }
}

/// The highlighted row of the questions.
fn row_at(quiz: &Quiz, choice: usize) -> Option<Row> {
    let rows = quiz.rows();
    rows.get(choice.min(rows.len().saturating_sub(1))).copied()
}

/// How many rows the arrows go through.
fn count(card: &Card) -> usize {
    match &card.quiz {
        Some(quiz) => quiz.rows().len(),
        None => card.options.len(),
    }
}

impl Tui {
    /// Follow the dialog the session shows: a new one starts its wait again.
    pub(super) fn sync_dialog(&mut self, session: &Session, now: u64) {
        let (Some(serial), Some(card)) = (session.serial(), session.asking()) else { return self.dialog = None };
        let dialog = match self.dialog.take().filter(|dialog| dialog.serial == serial) {
            Some(mut dialog) => {
                if let Some(quiz) = card.quiz.as_ref().filter(|quiz| quiz.at != dialog.at) {
                    dialog.turn_to(quiz);
                }
                dialog
            }
            None => {
                let mut dialog = Dialog { serial, since: now, ..Dialog::default() };
                if let Some(quiz) = &card.quiz {
                    dialog.turn_to(quiz);
                }
                dialog
            }
        };
        self.dialog = Some(dialog);
    }

    /// One key while a dialog is open. The up and down arrows move at once; the
    /// rest answers only after the wait, and only while nothing was typed aside.
    pub(super) fn dialog_key(&mut self, card: &Card, key: Key, session: &mut Session, link: &mut dyn Link, now: u64) {
        let Some(dialog) = self.dialog.as_mut() else { return };
        if matches!(key.press, Press::Up | Press::Down) && !key.ctrl {
            let count = count(card).max(1);
            let step = if key.press == Press::Up { count - 1 } else { 1 };
            (dialog.choice, dialog.locked) = ((dialog.choice.min(count - 1) + step) % count, false);
            return;
        }
        let leaves = key.press == Press::Escape || (key.ctrl && key.press == Press::Char('c'));
        if dialog.waiting(now) && leaves {
            return dialog.since = now;
        }
        if dialog.waiting(now) || (dialog.locked && !leaves) {
            return self.aside(key, now);
        }
        let used = match &card.quiz {
            Some(quiz) => self.quiz_key(quiz, key, session, link),
            None if !card.entry.is_empty() => self.entry_key(key, session, link),
            None => self.approval_key(card, key, session, link),
        };
        if !used {
            self.aside(key, now);
        }
    }

    /// A key that is not for the dialog edits the message box, and the wait starts again.
    fn aside(&mut self, key: Key, now: u64) {
        // What the key would do there, such as sending, is left out.
        self.editor.apply_key(key);
        self.hold(now);
    }

    /// Start the wait again and ask for an arrow.
    fn hold(&mut self, now: u64) {
        if let Some(dialog) = self.dialog.as_mut() {
            (dialog.since, dialog.locked) = (now, true);
        }
    }

    /// An approval: Return or a number picks, Escape and Ctrl+C say no. False for any other key.
    fn approval_key(&mut self, card: &Card, key: Key, session: &mut Session, link: &mut dyn Link) -> bool {
        let choice = self.dialog.as_ref().map_or(0, |dialog| dialog.choice);
        match key.press {
            Press::Char('c') if key.ctrl => session.refuse(link),
            Press::Escape => session.refuse(link),
            Press::Return => session.answer(link, choice),
            Press::Char(digit @ '1'..='9') if !key.ctrl && (digit as usize - '1' as usize) < card.options.len() => {
                session.answer(link, digit as usize - '1' as usize);
            }
            _ => return false,
        }
        true
    }

    /// A field whose answer is typed: the keys edit its line, Return sends it, Escape and Ctrl+C cancel the form.
    fn entry_key(&mut self, key: Key, session: &mut Session, link: &mut dyn Link) -> bool {
        let Some(editor) = self.dialog.as_mut().map(Dialog::editor) else { return false };
        match editor.apply_key(key) {
            Edit::Submit => {
                let text = editor.take_submit();
                session.line(link, &text);
            }
            Edit::Interrupt | Edit::Escape => session.refuse(link),
            _ => {}
        }
        true
    }

    /// The questions: Return picks, space ticks, numbers only highlight, left and right change question.
    fn quiz_key(&mut self, quiz: &Quiz, key: Key, session: &mut Session, link: &mut dyn Link) -> bool {
        let Some(dialog) = self.dialog.as_mut() else { return false };
        let Some(row) = row_at(quiz, dialog.choice) else { return false };
        if row == Row::Typed {
            return self.typed_key(key, session, link);
        }
        let numbered = quiz.rows().iter().filter(|row| **row != Row::Done).count();
        match key.press {
            Press::Char('c') if key.ctrl => session.refuse(link),
            Press::Escape => session.refuse(link),
            Press::Return if !key.shift && !key.meta => self.act(row, session, link),
            Press::Left => session.quiz(link, |quiz| turn(quiz, Quiz::back)),
            Press::Right => session.quiz(link, |quiz| turn(quiz, Quiz::forward)),
            Press::Char(' ') if !key.ctrl => {
                if quiz.current().is_some_and(|question| question.many) {
                    self.act(row, session, link);
                }
            }
            Press::Char(digit @ '1'..='9') if !key.ctrl && (digit as usize - '1' as usize) < numbered => dialog.choice = digit as usize - '1' as usize,
            _ => return false,
        }
        true
    }

    /// On the typed row every key edits the answer; Escape clears it first and leaves the questions when it is empty.
    fn typed_key(&mut self, key: Key, session: &mut Session, link: &mut dyn Link) -> bool {
        let Some(editor) = self.dialog.as_mut().map(Dialog::editor) else { return false };
        match editor.apply_key(key) {
            Edit::Submit => self.act(Row::Typed, session, link),
            Edit::Escape | Edit::Interrupt if editor.chars.is_empty() => session.refuse(link),
            Edit::Escape | Edit::Interrupt => editor.set_text(""),
            _ => {}
        }
        true
    }

    /// Do what a row does. After typing where several may be picked, the highlight goes to "Done".
    fn act(&mut self, row: Row, session: &mut Session, link: &mut dyn Link) {
        let Some(dialog) = self.dialog.as_mut() else { return };
        let text = dialog.editor().text();
        let done = session.asking().and_then(|card| card.quiz.as_ref()).and_then(|quiz| quiz.rows().iter().position(|row| *row == Row::Done));
        if let Some(done) = done.filter(|_| row == Row::Typed) {
            dialog.choice = done;
        }
        session.quiz(link, |quiz| quiz.choose(row, &text));
    }

    /// The line a paste or a click in the input goes to: the dialog's when its typed line is highlighted and
    /// takes answers, else none.
    fn typed_line(&mut self, session: &Session, now: u64) -> Option<&mut Editor> {
        let card = session.asking()?;
        let dialog = self.dialog.as_mut().filter(|dialog| !dialog.locked && !dialog.waiting(now))?;
        let typed = match &card.quiz {
            Some(quiz) => row_at(quiz, dialog.choice) == Some(Row::Typed),
            None => !card.entry.is_empty(),
        };
        typed.then(|| dialog.editor())
    }

    /// Pasted text goes into the input as it is; during a dialog it goes into the answer being typed, or
    /// aside into the message box.
    /// Image files, dragged in or pasted as paths, are attached as pictures; an empty paste (a
    /// clipboard that holds only a picture) attaches that picture.
    pub fn paste(&mut self, text: &str, session: &mut Session, now: u64) {
        self.sync(session, now);
        if self.pager.is_some() {
            return;
        }
        self.search = None;
        (self.menu, self.menu_off) = (0, false);
        if session.asking().is_none() && session.panel().is_some_and(|panel| panel.searching) {
            return session.panel_paste(text);
        }
        if let Some(editor) = self.typed_line(session, now) {
            return editor.paste(text);
        }
        let images = image_paths(text);
        if text.trim().is_empty() {
            return self.paste_image(session, now);
        }
        if images.is_empty() {
            self.editor.paste(text);
        }
        for path in images {
            self.editor.paste(&session.attach_image(path));
        }
        self.sync_vim();
        self.hold(now);
    }

    /// Ctrl+V: the picture on the clipboard is attached, or the session says there is none.
    pub(super) fn paste_image(&mut self, session: &mut Session, now: u64) {
        if let Some(tag) = session.paste_clipboard_image() {
            self.editor.paste(&tag);
            self.sync_vim();
            self.hold(now);
        }
    }

    /// A click in an input: the cursor goes there.
    pub(super) fn place_cursor(&mut self, cursor: usize) {
        if let Some(dialog) = self.dialog.as_mut() {
            let editor = dialog.editor();
            editor.cursor = cursor.min(editor.chars.len());
        } else if self.search.is_none() {
            self.editor.cursor = cursor.min(self.editor.chars.len());
            self.sync_vim();
        }
    }

    /// A click on an answer of the dialog drawn as `serial`; it counts only while that dialog is still the
    /// one asked and its wait is over.
    pub(super) fn dialog_click(&mut self, (serial, row): (u64, usize), session: &mut Session, link: &mut dyn Link, now: u64) {
        let Some(dialog) = self.dialog.as_mut().filter(|dialog| dialog.serial == serial) else { return };
        if dialog.waiting(now) {
            return dialog.since = now;
        }
        (dialog.choice, dialog.locked) = (row, false);
        let Some(card) = session.asking() else { return };
        match card.quiz.as_ref().map(|quiz| row_at(quiz, row)) {
            Some(Some(Row::Typed) | None) => {}
            Some(Some(row)) => self.act(row, session, link),
            None => session.answer(link, row),
        }
    }
}

/// Change question; nothing is sent by that.
fn turn(quiz: &mut Quiz, way: fn(&mut Quiz)) -> bool {
    way(quiz);
    false
}
