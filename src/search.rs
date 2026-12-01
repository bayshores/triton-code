//! Ctrl+R: a search through the earlier inputs. Typing narrows it, Ctrl+R again
//! goes to an older match, Return or Tab puts the match in the input to change.
//! The input itself is left alone until a match is taken.

use crate::editor::{Key, Press};

/// What the caller does after a key of the search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The search goes on.
    Stay,
    /// The search ends: put this text in the input.
    Take(String),
    /// The search ends; the input stays as it was.
    Leave,
}

/// A search being typed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Search {
    /// What is searched for.
    pub query: String,
    /// The match shown, as characters for the input area; empty when nothing matches.
    pub shown: Vec<char>,
    /// True when something matches.
    pub found: bool,
    /// How many matches back from the newest the shown one is.
    older: usize,
}

/// The earlier inputs that hold `query`, newest first, each text once; capitals do not count.
pub fn matches<'a>(history: &'a [String], query: &str) -> Vec<&'a String> {
    let query = query.to_lowercase();
    let mut found: Vec<&String> = Vec::new();
    for text in history.iter().rev() {
        if text.to_lowercase().contains(&query) && !found.contains(&text) {
            found.push(text);
        }
    }
    found
}

impl Search {
    /// A search with nothing typed yet: the newest earlier input is shown.
    pub fn new(history: &[String]) -> Search {
        let mut search = Search::default();
        search.find(history);
        search
    }

    /// Apply one key.
    pub fn key(&mut self, key: Key, history: &[String]) -> Step {
        match key.press {
            Press::Char('c') if key.ctrl => return Step::Leave,
            Press::Char('r') if key.ctrl => self.older += 1,
            Press::Escape => return Step::Leave,
            Press::Backspace => {
                self.query.pop();
                self.older = 0;
            }
            Press::Char(character) if !key.ctrl && !key.meta => {
                self.query.push(character);
                self.older = 0;
            }
            _ => return self.take(),
        }
        self.find(history);
        Step::Stay
    }

    /// End with the match in the input, or with nothing when there is none.
    fn take(&self) -> Step {
        if self.found { Step::Take(self.shown.iter().collect()) } else { Step::Leave }
    }

    /// Show the match `older` steps back; past the oldest the oldest stays.
    fn find(&mut self, history: &[String]) {
        let found = matches(history, &self.query);
        self.older = self.older.min(found.len().saturating_sub(1));
        self.found = !found.is_empty();
        self.shown = found.get(self.older).map(|text| text.chars().collect()).unwrap_or_default();
    }
}
