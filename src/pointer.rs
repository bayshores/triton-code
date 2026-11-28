//! What the mouse does in the full-screen view: the wheel scrolls, a drag
//! selects and copies on release, two clicks take a word and three a row, and
//! one click acts on what is under it.

use crate::ansi::word_at;
use crate::dock::Spot;
use crate::view::{Selection, selected_text};

/// What the mouse did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouse {
    /// The left button went down.
    Down,
    /// The left button came up.
    Up,
    /// The pointer moved with the left button held.
    Drag,
    /// The wheel turned: -1 up, 1 down.
    Wheel(i8),
}

/// What the interface must do after a mouse event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PointerAct {
    /// Nothing.
    None,
    /// Scroll by this many rows; negative is up.
    Scroll(isize),
    /// One click at this place.
    Click(Spot),
    /// Put this text on the clipboard.
    Copy(String),
}

const WHEEL_ROWS: isize = 3;
/// Presses this close together, at the same place, count as a double or triple click.
const MULTI_MS: u64 = 400;
const FAR: usize = 100_000;

/// The pointer's state between events.
#[derive(Clone, Debug, Default)]
pub struct Pointer {
    /// What is selected now.
    pub selection: Option<Selection>,
    last: Option<(Spot, u64, u8)>,
    held: bool,
    dragged: bool,
}

impl Pointer {
    /// Forget the selection, because the rows under it changed.
    pub fn clear(&mut self) {
        self.selection = None;
    }

    /// One mouse event at `at`; `lines` are the rows on screen now.
    pub fn handle(&mut self, mouse: Mouse, at: Spot, lines: &[String], now: u64) -> PointerAct {
        match mouse {
            Mouse::Wheel(delta) => {
                self.clear();
                return PointerAct::Scroll(isize::from(delta) * WHEEL_ROWS);
            }
            Mouse::Down => self.press(at, now),
            Mouse::Drag if self.held => self.drag(at),
            Mouse::Up if self.held => return self.release(at, lines),
            _ => {}
        }
        PointerAct::None
    }

    fn press(&mut self, at: Spot, now: u64) {
        let again = self.last.filter(|(spot, time, count)| *spot == at && now.saturating_sub(*time) < MULTI_MS && *count < 3);
        self.last = Some((at, now, again.map_or(1, |(_, _, count)| count + 1)));
        (self.held, self.dragged, self.selection) = (true, false, None);
    }

    fn drag(&mut self, at: Spot) {
        let Some((from, _, _)) = self.last else { return };
        if !self.dragged && from == at {
            return;
        }
        self.dragged = true;
        self.selection = Some(Selection { from, to: at });
    }

    fn release(&mut self, at: Spot, lines: &[String]) -> PointerAct {
        self.held = false;
        let count = self.last.map_or(1, |(_, _, count)| count);
        if !self.dragged && count == 1 {
            return PointerAct::Click(at);
        }
        if !self.dragged {
            self.selection = if count == 2 { word_selection(lines, at) } else { Some(row_selection(at.row)) };
        }
        let text = self.selection.as_ref().map(|selection| selected_text(lines, selection)).unwrap_or_default();
        if text.trim().is_empty() {
            self.selection = None;
            return PointerAct::None;
        }
        PointerAct::Copy(text)
    }
}

/// The word under a place, or nothing when it is on a space.
fn word_selection(lines: &[String], at: Spot) -> Option<Selection> {
    let (from, to) = word_at(lines.get(at.row).map_or("", String::as_str), at.col);
    (to > from).then(|| Selection { from: Spot { row: at.row, col: from }, to: Spot { row: at.row, col: to - 1 } })
}

fn row_selection(row: usize) -> Selection {
    Selection { from: Spot { row, col: 0 }, to: Spot { row, col: FAR } }
}
