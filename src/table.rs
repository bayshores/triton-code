//! Markdown tables, drawn as a grid of boxes with a rule between every two rows.

use crate::theme::strip_ansi;
use crate::width::{clip_width, text_width};

/// The narrowest a column is cut to when a table does not fit.
const NARROWEST: usize = 4;

/// A line that could be a table row: it starts and ends with a pipe.
pub fn is_table_row(line: &str) -> bool {
    let line = line.trim();
    line.len() >= 2 && line.starts_with('|') && line.ends_with('|')
}

/// The row under a table's header: only dashes, colons and pipes.
fn is_divider(line: &str) -> bool {
    let Some(inner) = line.trim().strip_prefix('|').and_then(|rest| rest.strip_suffix('|')) else { return false };
    inner.split('|').all(|cell| {
        let cell = cell.trim();
        let dashes = cell.strip_prefix(':').unwrap_or(cell);
        let dashes = dashes.strip_suffix(':').unwrap_or(dashes);
        !dashes.is_empty() && dashes.chars().all(|character| character == '-')
    })
}

/// True when the lines are a table: a header, the divider row, then any rows.
pub fn is_table(rows: &[String]) -> bool {
    rows.len() >= 2 && is_divider(&rows[1])
}

struct Cell {
    styled: String,
    plain: String,
}

/// Split `| a | b |` into its cells; `\|` is a pipe inside a cell.
fn split_row(row: &str, style: &dyn Fn(&str) -> String) -> Vec<Cell> {
    let row = row.trim();
    let inner = row.strip_prefix('|').unwrap_or(row);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    let mut cells = vec![String::new()];
    let mut escaped = false;
    for character in inner.chars() {
        match (character, escaped) {
            ('|', false) => cells.push(String::new()),
            _ => cells.last_mut().expect("one cell").push(character),
        }
        escaped = !escaped && character == '\\';
    }
    let cell = |raw: &String| {
        let styled = style(&unescape_pipe(raw.trim()));
        Cell { plain: strip_ansi(&styled), styled }
    };
    cells.iter().map(cell).collect()
}

/// Turn `\|` into `|` while preserving escaped backslashes `\\`.
fn unescape_pipe(text: &str) -> String {
    let (mut out, mut chars) = (String::with_capacity(text.len()), text.chars().peekable());
    while let Some(character) = chars.next() {
        if character == '\\' && chars.peek() == Some(&'|') {
            out.push(chars.next().unwrap_or('|'));
        } else if character == '\\' && chars.peek() == Some(&'\\') {
            out.push(character);
            out.push(chars.next().unwrap_or('\\'));
        } else {
            out.push(character);
        }
    }
    out
}

/// Take columns off the widest column until the table fits in `room`.
fn fit_widths(mut widths: Vec<usize>, room: usize) -> Vec<usize> {
    let total = |widths: &[usize]| widths.iter().sum::<usize>() + 3 * widths.len() + 1;
    loop {
        let widest = widths.iter().copied().max().unwrap_or(0);
        let over = total(&widths).saturating_sub(room);
        if over == 0 || widest <= NARROWEST {
            return widths;
        }
        let at = widths.iter().position(|size| *size == widest).unwrap_or(0);
        widths[at] = NARROWEST.max(widest.saturating_sub(over));
    }
}

/// A cell filled out to its column; one that is too long is cut and loses its styling.
fn pad_cell(cell: Option<&Cell>, size: usize) -> String {
    let (styled, plain) = cell.map(|cell| (cell.styled.as_str(), cell.plain.as_str())).unwrap_or(("", ""));
    let used = text_width(plain);
    if used > size {
        return clip_width(plain, size);
    }
    format!("{styled}{}", " ".repeat(size - used))
}

fn rule(widths: &[usize], left: &str, middle: &str, right: &str) -> String {
    let bars: Vec<String> = widths.iter().map(|size| "─".repeat(size + 2)).collect();
    format!("{left}{}{right}", bars.join(middle))
}

/// The table as lines for the terminal. `style` turns a cell's markdown into
/// styled text. A table too wide for `width` has its widest columns cut.
pub fn table_lines(rows: &[String], style: &dyn Fn(&str) -> String, width: usize) -> Vec<String> {
    let kept = rows.iter().enumerate().filter(|(index, _)| *index != 1);
    let table: Vec<Vec<Cell>> = kept.map(|(_, row)| split_row(row, style)).collect();
    let count = table.iter().map(Vec::len).max().unwrap_or(0);
    let widest = |column: usize| table.iter().filter_map(|row| row.get(column)).map(|cell| text_width(&cell.plain)).max();
    let widths = fit_widths((0..count).map(|column| widest(column).unwrap_or(0).max(1)).collect(), width.saturating_sub(1));
    let mut lines = vec![rule(&widths, "┌", "┬", "┐")];
    for (index, row) in table.iter().enumerate() {
        if index > 0 {
            lines.push(rule(&widths, "├", "┼", "┤"));
        }
        let cells: Vec<String> = widths.iter().enumerate().map(|(column, size)| pad_cell(row.get(column), *size)).collect();
        lines.push(format!("│ {} │", cells.join(" │ ")));
    }
    lines.push(rule(&widths, "└", "┴", "┘"));
    lines
}
