//! Drawing, two ways. `Screen` is for the terminal's own scrollback: the
//! conversation scrolls in the terminal's history and the input area is a few
//! lines kept under it, erased and redrawn around every write. `Painter` is for
//! a screen the program owns: it is given every row, and writes the ones that
//! changed. Both return what to write, so they can be tested without a terminal.

use crate::ansi::clip_styled;

/// The input area under the terminal's own scrollback.
#[derive(Debug, Default)]
pub struct Screen {
    lines: Vec<String>,
    row: usize,
    col: usize,
    drawn_rows: usize,
    cursor_row: usize,
    carry: String,
    closed: bool,
}

/// A raw terminal does not return to column 0 on a line feed, so say it.
fn raw(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

impl Screen {
    /// Add text to the conversation. An unfinished last line waits for its line end.
    pub fn print(&mut self, text: &str) -> String {
        self.carry.push_str(text);
        let Some(cut) = self.carry.rfind('\n') else { return String::new() };
        let ready: String = self.carry.drain(..=cut).collect();
        raw(&format!("{}{ready}{}", self.erase(), self.paint()))
    }

    /// Replace the lines kept under the conversation; the cursor goes to `row`, `col` within them.
    pub fn draw(&mut self, lines: Vec<String>, row: usize, col: usize) -> String {
        self.update("", lines, row, col)
    }

    /// Add text to the conversation and replace the lines under it, in one write.
    pub fn update(&mut self, text: &str, lines: Vec<String>, row: usize, col: usize) -> String {
        if self.closed {
            return String::new();
        }
        self.carry.push_str(text);
        let ready: String = self.carry.rfind('\n').map(|cut| self.carry.drain(..=cut).collect()).unwrap_or_default();
        let erase = self.erase();
        (self.lines, self.row, self.col) = (lines, row, col);
        raw(&format!("{erase}{ready}{}", self.paint()))
    }

    /// Remove the input area for good and print anything still held.
    pub fn close(&mut self) -> String {
        if std::mem::replace(&mut self.closed, true) {
            return String::new();
        }
        let erase = self.erase();
        self.lines.clear();
        let held = std::mem::take(&mut self.carry);
        raw(&format!("{erase}{held}{}", if held.is_empty() { "" } else { "\n" }))
    }

    /// Move to the input area's first line and clear from there down.
    fn erase(&mut self) -> String {
        if std::mem::take(&mut self.drawn_rows) == 0 {
            return String::new();
        }
        let up = if self.cursor_row > 0 { format!("\u{1b}[{}A", self.cursor_row) } else { String::new() };
        format!("\r{up}\u{1b}[J")
    }

    /// Draw the input area and leave the cursor at its input position.
    fn paint(&mut self) -> String {
        if self.lines.is_empty() {
            return String::new();
        }
        let clamped = self.row.min(self.lines.len() - 1);
        self.drawn_rows = self.lines.len();
        self.cursor_row = clamped;
        let back = self.lines.len() - 1 - clamped;
        let up = if back > 0 { format!("\u{1b}[{back}A") } else { String::new() };
        let right = if self.col > 0 { format!("\u{1b}[{}C", self.col) } else { String::new() };
        format!("{}\r{up}{right}", self.lines.join("\n"))
    }
}

const HIDE: &str = "\u{1b}[?25l";
const SHOW: &str = "\u{1b}[?25h";
/// Ask the terminal to show a frame all at once, where it knows how.
const BEGIN: &str = "\u{1b}[?2026h";
const END: &str = "\u{1b}[?2026l";

/// A whole screen, of which only the changed rows are written.
#[derive(Debug, Default)]
pub struct Painter {
    rows: Vec<String>,
    cursor: String,
    width: usize,
}

impl Painter {
    /// Forget what is on screen, so the next frame is written whole.
    pub fn reset(&mut self) {
        self.rows.clear();
        self.cursor.clear();
        self.width = 0;
    }

    /// Show a frame: one line per screen row, from the top; the cursor at
    /// (row, column), or hidden. Lines wider than the screen are cut.
    pub fn paint(&mut self, lines: &[String], cursor: Option<(usize, usize)>, width: usize) -> String {
        let resized = !self.rows.is_empty() && self.width != width;
        let fresh = if self.rows.is_empty() || resized { "\u{1b}[2J" } else { "" };
        let mut changed = String::new();
        for row in 0..lines.len().max(self.rows.len()) {
            let line = lines.get(row).map_or("", String::as_str);
            if !resized && self.rows.get(row).is_some_and(|old| old == line) {
                continue;
            }
            changed.push_str(&format!("\u{1b}[{};1H{}\u{1b}[0m\u{1b}[K", row + 1, clip_styled(line, width)));
        }
        let place = cursor.map_or(HIDE.to_string(), |(row, col)| format!("\u{1b}[{};{}H{SHOW}", row + 1, col + 1));
        if changed.is_empty() && fresh.is_empty() && place == self.cursor {
            return String::new();
        }
        self.rows = lines.to_vec();
        self.width = width;
        self.cursor.clone_from(&place);
        format!("{BEGIN}{HIDE}{fresh}{changed}{place}{END}")
    }
}
