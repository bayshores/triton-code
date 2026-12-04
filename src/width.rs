//! How many terminal columns text takes. An approximation that covers the common
//! cases: CJK and emoji are two columns, combining marks are none.

use crate::look::CUT;
use crate::theme::strip_ansi;

const WIDE: [(u32, u32); 9] = [
    (0x1100, 0x115f),
    (0x2e80, 0xa4cf),
    (0xac00, 0xd7a3),
    (0xf900, 0xfaff),
    (0xfe30, 0xfe4f),
    (0xff00, 0xff60),
    (0xffe0, 0xffe6),
    (0x1f300, 0x1faff),
    (0x20000, 0x3fffd),
];

const ZERO: [(u32, u32); 3] = [(0x0300, 0x036f), (0x200b, 0x200f), (0xfe00, 0xfe0f)];

fn in_ranges(code: u32, ranges: &[(u32, u32)]) -> bool {
    ranges.iter().any(|&(from, to)| code >= from && code <= to)
}

/// Columns for one character.
pub fn char_width(character: char) -> usize {
    let code = character as u32;
    if code < 32 || code == 0x7f || in_ranges(code, &ZERO) {
        return 0;
    }
    if in_ranges(code, &WIDE) { 2 } else { 1 }
}

/// Columns for a string; color codes take none.
pub fn text_width(text: &str) -> usize {
    strip_ansi(text).chars().map(char_width).sum()
}

/// Wrap at spaces so no line is wider than `room` columns; lines after the first
/// start with `indent` spaces. A single word longer than a line is left whole.
pub fn wrap_words(text: &str, room: usize, indent: usize) -> String {
    if text_width(text) <= room {
        return text.to_string();
    }
    let lead = text.len() - text.trim_start_matches(' ').len();
    let mut lines: Vec<String> = Vec::new();
    let mut line = text[..lead].to_string();
    let mut used = lead;
    for word in text[lead..].split(' ') {
        let wide = text_width(word);
        if !line.trim().is_empty() && used + 1 + wide > room {
            lines.push(std::mem::replace(&mut line, " ".repeat(indent)));
            used = indent;
        }
        let gap = if line.trim().is_empty() { "" } else { " " };
        line.push_str(gap);
        line.push_str(word);
        used += gap.len() + wide;
    }
    lines.push(line);
    lines.join("\n")
}

/// Cut text to `room` columns, marking the cut; tabs count as two spaces.
pub fn clip_width(text: &str, room: usize) -> String {
    if room == 0 {
        return String::new();
    }
    let flat = strip_ansi(text).replace('\t', "  ");
    if text_width(&flat) <= room {
        return flat;
    }
    let mut out = String::new();
    let mut used = 0;
    for character in flat.chars() {
        let wide = char_width(character);
        if used + wide + 1 > room {
            break;
        }
        out.push(character);
        used += wide;
    }
    out + CUT
}

/// Break text into rows no wider than `room` columns; line breaks start a new row.
pub fn wrap_text(text: &str, room: usize) -> Vec<String> {
    let mut rows = Vec::new();
    if text.is_empty() {
        return rows;
    }
    for line in text.split('\n') {
        let mut row = String::new();
        let mut used = 0;
        for character in line.chars() {
            let wide = char_width(character);
            if used > 0 && used + wide > room {
                rows.push(std::mem::take(&mut row));
                used = 0;
            }
            row.push(character);
            used += wide;
        }
        rows.push(row);
    }
    rows
}
