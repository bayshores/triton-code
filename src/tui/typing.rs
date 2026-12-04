//! More ways to type a message: searching the earlier inputs (Ctrl+R), writing
//! it in one's own text editor (Ctrl+G), and vim keys (`/vim`).

use serde_json::json;

use super::Tui;
use crate::editor::{Edit, Key};
use crate::search::{Search, Step};
use crate::session::Session;
use crate::vim::Vim;

impl Tui {
    /// A key while a search of the earlier inputs is open; false when none is.
    pub(super) fn search_key(&mut self, key: Key) -> bool {
        let Some(search) = self.search.as_mut() else { return false };
        match search.key(key, &self.editor.history) {
            Step::Stay => {}
            Step::Take(text) => {
                self.search = None;
                self.editor.set_text(&text);
                self.sync_vim();
            }
            Step::Leave => self.search = None,
        }
        true
    }

    /// Ctrl+R: open a search of the earlier inputs; what is typed stays until a match is taken.
    pub(super) fn start_search(&mut self) {
        self.search = Some(Search::new(&self.editor.history));
    }

    /// Keep vim cursor state valid after the editor buffer changed outside vim.
    pub(super) fn sync_vim(&mut self) {
        if let Some(vim) = self.vim.as_ref() {
            vim.sync_cursor(&mut self.editor);
        }
    }

    /// A key for the input: through vim keys when they are on, else straight to the editor.
    pub(super) fn input_key(&mut self, key: Key) -> Edit {
        let edit = match self.vim.as_mut() {
            Some(vim) => vim.apply(key, &mut self.editor),
            None => self.editor.apply_key(key),
        };
        if edit == Edit::Submit {
            self.vim.iter_mut().for_each(Vim::reset);
        }
        edit
    }

    /// /vim: switch vim keys on or off; the choice is kept in triton.json for the next start.
    pub(super) fn vim_command(&mut self, session: &mut Session) {
        self.vim = if self.vim.is_some() { None } else { Some(Vim::default()) };
        session.log.user("/vim");
        session.remember("editorMode", json!(if self.vim.is_some() { "vim" } else { "normal" }));
        session.say(if self.vim.is_some() { "vim keys: on · esc goes to normal mode, i goes back to typing" } else { "vim keys: off" });
    }

    /// The text and the cursor the input area shows: the dialog's, the match of a search, or what is typed.
    pub(super) fn typed(&self) -> (&[char], usize) {
        match (&self.dialog, &self.search) {
            (Some(dialog), _) => dialog.line(),
            (None, Some(search)) => (search.shown.as_slice(), search.shown.len()),
            (None, None) => (self.editor.chars.as_slice(), self.editor.cursor),
        }
    }

    /// Ctrl+G was pressed: the text to write in the person's own editor, once. The caller hands the
    /// terminal over, runs the editor, then calls `outside_done`.
    pub fn take_outside(&mut self) -> Option<String> {
        self.outside.take()
    }

    /// The editor ended: its text goes in the input, or a short note says why it did not.
    pub fn outside_done(&mut self, outcome: Result<String, String>, session: &mut Session) {
        match outcome {
            Ok(text) => {
                self.editor.set_text(&text);
                self.sync_vim();
            }
            Err(why) => session.note(&why),
        }
    }
}
