//! The full-screen view as one frame: the conversation in the rows on top, the
//! input area on the rows at the bottom. Also what a click lands on, and what a
//! selection covers.

use crate::agent_bar::Spread;
use crate::ansi::{clip_styled, plain_columns, reverse_columns};
use crate::dock::{Area, Dock, Spot};
use crate::rows::Laid;
use crate::theme::{Band, Theme, Tone, strip_ansi};
use crate::width::text_width;

/// Which conversation row is at the top of the screen, and whether the view stays at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scroll {
    /// The first row shown.
    pub top: usize,
    /// The view stays at the end as rows arrive.
    pub follow: bool,
}

impl Default for Scroll {
    fn default() -> Self {
        Scroll { top: 0, follow: true }
    }
}

/// A stretch of the screen, from where the button went down to where the pointer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    /// Where the button went down.
    pub from: Spot,
    /// Where the pointer is.
    pub to: Spot,
}

/// One screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    /// One line per screen row.
    pub lines: Vec<String>,
    /// Where the cursor is shown (row, column); `None` hides it.
    pub cursor: Option<(usize, usize)>,
    /// The conversation row on the first screen row.
    pub top: usize,
    /// How many screen rows show the conversation.
    pub avail: usize,
    /// How many conversation rows there are.
    pub total: usize,
    /// For each conversation row, its item's place in the conversation.
    pub owners: Vec<usize>,
    /// The input area.
    pub dock: Dock,
    /// The screen row of the input area's first line, as if none of it were cut off.
    pub dock_top: isize,
    /// The "back to the end" label is showing, on the last conversation row.
    pub jump: bool,
}

const JUMP: &str = " Back to the end · click here or ctrl+end ";
const FAR: usize = 100_000;

/// Keep `top` inside the conversation; at the end the view follows again.
fn settle(scroll: &mut Scroll, total: usize, avail: usize) {
    let last = total.saturating_sub(avail);
    scroll.top = if scroll.follow { last } else { scroll.top.min(last) };
    scroll.follow |= scroll.top >= last;
}

/// Put the frame together: the conversation from the top row, the input area
/// on the bottom rows. `size` is (columns, rows).
pub fn full_frame(laid: Laid, dock: Dock, scroll: &mut Scroll, size: (usize, usize), theme: &Theme) -> Frame {
    let (width, height) = size;
    let cut = dock.lines.len().saturating_sub(height.saturating_sub(1));
    let avail = height.saturating_sub(dock.lines.len() - cut);
    settle(scroll, laid.rows.len(), avail);
    let mut lines: Vec<String> = laid.rows.iter().skip(scroll.top).take(avail).cloned().collect();
    lines.resize(avail, String::new());
    let jump = !scroll.follow && avail > 0;
    if jump {
        lines[avail - 1] = jump_row(&lines[avail - 1], width, theme);
    }
    let dock_top = avail as isize - cut as isize;
    let cursor = usize::try_from(dock_top + dock.row as isize).ok().filter(|row| *row >= avail).map(|row| (row, dock.col));
    lines.extend(dock.lines.iter().skip(cut).cloned());
    Frame { lines, cursor, top: scroll.top, avail, total: laid.rows.len(), owners: laid.owners, dock, dock_top, jump }
}

/// The last conversation row while the view is scrolled up: the label lies over its middle.
fn jump_row(row: &str, width: usize, theme: &Theme) -> String {
    let wide = text_width(JUMP);
    let left = width.saturating_sub(wide) / 2;
    let head = if left > 0 { clip_styled(row, left) } else { String::new() };
    let pad = " ".repeat(left.saturating_sub(text_width(&strip_ansi(&head))));
    format!("{head}{pad}{}{}", theme.band(Band::Chosen, &theme.paint(Tone::White, JUMP)), plain_columns(row, left + wide, FAR))
}

/// What is under a place on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// A row of the item at this place in the conversation.
    Item(usize),
    /// A row of the open list: the item with this index.
    List(usize),
    /// The input: the cursor position nearest the click.
    Input(usize),
    /// An answer of a dialog.
    Answer(usize),
    /// The "back to the end" label.
    Jump,
    /// A name in the row of agents; none is the main chat.
    Agent(Option<u64>),
}

/// What is at screen row `row`, column `col`.
pub fn hit_test(frame: &Frame, row: usize, col: usize) -> Option<Hit> {
    if row < frame.avail {
        if frame.jump && row == frame.avail - 1 {
            return Some(Hit::Jump);
        }
        return frame.owners.get(frame.top + row).map(|owner| Hit::Item(*owner));
    }
    let at = usize::try_from(row as isize - frame.dock_top).ok()?;
    let dock = &frame.dock;
    if let Some(list) = dock.list.filter(|list| at >= list.top && at < list.top + list.count) {
        return Some(Hit::List(list.start + at - list.top));
    }
    if let Some((_, spread)) = dock.bar.as_ref().filter(|(row, _)| *row == at) {
        return name_hit(spread, col);
    }
    if !dock.answers.is_empty() {
        return answer_hit(&dock.answers, at);
    }
    input_hit(&dock.input, at, col)
}

/// The name drawn at this column of the row of agents.
fn name_hit(spread: &Spread, col: usize) -> Option<Hit> {
    spread.iter().find(|tab| (tab.from..tab.to).contains(&col)).map(|tab| Hit::Agent(tab.id))
}

/// The answer drawn on this row of the input area.
fn answer_hit(answers: &[Area], at: usize) -> Option<Hit> {
    answers.iter().find(|area| (area.top..area.top + area.count).contains(&at)).map(|area| Hit::Answer(area.row))
}

/// The input position nearest the click, on the row clicked.
fn input_hit(input: &(usize, Vec<Spot>), at: usize, col: usize) -> Option<Hit> {
    let row = at.checked_sub(input.0)?;
    let on_row: Vec<(usize, &Spot)> = input.1.iter().enumerate().filter(|(_, spot)| spot.row == row).collect();
    let first = on_row.first()?.0;
    let before = on_row.iter().rfind(|(_, spot)| spot.col <= col).map(|(index, _)| *index);
    Some(Hit::Input(before.unwrap_or(first)))
}

/// For each selected row, the columns the selection covers, in reading order.
fn stretches(selection: &Selection) -> Vec<(usize, usize, usize)> {
    let (from, to) = (selection.from, selection.to);
    let forward = (from.row, from.col) <= (to.row, to.col);
    let (first, last) = if forward { (from, to) } else { (to, from) };
    let columns = |row: usize| (row, if row == first.row { first.col } else { 0 }, if row == last.row { last.col + 1 } else { FAR });
    (first.row..=last.row).map(columns).collect()
}

/// The frame's lines with the selection shown in reverse.
pub fn with_selection(lines: &[String], selection: &Selection) -> Vec<String> {
    let mut shown = lines.to_vec();
    for (row, from, to) in stretches(selection) {
        if let Some(line) = shown.get_mut(row) {
            *line = reverse_columns(line, from, to);
        }
    }
    shown
}

/// The selected text, one line per screen row, without colors or trailing spaces.
pub fn selected_text(lines: &[String], selection: &Selection) -> String {
    let text = |(row, from, to): (usize, usize, usize)| plain_columns(lines.get(row).map_or("", String::as_str), from, to).trim_end().to_string();
    stretches(selection).into_iter().map(text).collect::<Vec<_>>().join("\n")
}
