//! Cutting styled text by screen columns. A row of the conversation carries
//! color codes; these keep the codes right when a row is wrapped, cut, or has
//! a stretch of it shown as selected.

use crate::theme::strip_ansi;
use crate::width::char_width;

const REVERSE: &str = "\u{1b}[7m";
const REVERSE_OFF: &str = "\u{1b}[27m";
const RESET: &str = "\u{1b}[0m";

/// A color code, or one character and its width in columns.
#[derive(Clone, Debug)]
enum Piece {
    Code(String),
    Char(char, usize),
}

impl Piece {
    fn wide(&self) -> usize {
        match self {
            Piece::Code(_) => 0,
            Piece::Char(_, wide) => *wide,
        }
    }

    fn is_char(&self) -> bool {
        matches!(self, Piece::Char(..))
    }

    fn is_space(&self) -> bool {
        matches!(self, Piece::Char(' ', _))
    }
}

/// How many bytes the color code at the start of `text` takes; 0 when there is none.
fn code_length(text: &str) -> usize {
    let Some(after) = text.strip_prefix("\u{1b}[") else { return 0 };
    let numbers = after.bytes().take_while(|byte| byte.is_ascii_digit() || *byte == b';').count();
    if after[numbers..].starts_with('m') { numbers + 3 } else { 0 }
}

/// The text as color codes and characters, in order.
fn pieces(text: &str) -> Vec<Piece> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let code = code_length(rest);
        if code > 0 {
            found.push(Piece::Code(rest[..code].to_string()));
            rest = &rest[code..];
        } else {
            found.push(Piece::Char(first, char_width(first)));
            rest = &rest[first.len_utf8()..];
        }
    }
    found
}

/// The codes in force after these pieces: everything since the last reset.
fn codes_after(row: &[Piece], before: &[String]) -> Vec<String> {
    let mut active = before.to_vec();
    for piece in row {
        match piece {
            Piece::Code(code) if code == RESET || code == "\u{1b}[m" => active.clear(),
            Piece::Code(code) => active.push(code.clone()),
            Piece::Char(..) => {}
        }
    }
    active
}

/// The pieces as text, after the codes already in force; `closed` ends the colors at the row's end.
fn render(row: &[Piece], before: &[String], closed: bool) -> String {
    let mut text = before.concat();
    for piece in row {
        match piece {
            Piece::Code(code) => text.push_str(code),
            Piece::Char(character, _) => text.push(*character),
        }
    }
    if closed && !codes_after(row, before).is_empty() {
        text.push_str(RESET);
    }
    text
}

/// Where a full row is broken: at its last space that has a word before it, else at its end.
fn break_point(row: &[Piece]) -> usize {
    let first_word = row.iter().position(|piece| piece.is_char() && !piece.is_space());
    let space = row.iter().rposition(Piece::is_space);
    match (first_word, space) {
        (Some(word), Some(space)) if space > word => space,
        _ => row.len(),
    }
}

/// Break a styled line into rows no wider than `width`, between words where a
/// row has a space; each row carries the colors in force.
pub fn wrap_styled(text: &str, width: usize) -> Vec<String> {
    let mut rows = Vec::new();
    let (mut row, mut used, mut before) = (Vec::<Piece>::new(), 0, Vec::<String>::new());
    for piece in pieces(text) {
        if piece.is_char() && used + piece.wide() > width && used > 0 {
            let cut = if piece.is_space() { row.len() } else { break_point(&row) };
            let tail = row.split_off((cut + 1).min(row.len()));
            row.truncate(cut);
            rows.push(render(&row, &before, true));
            before = codes_after(&row, &before);
            row = tail;
            used = row.iter().map(Piece::wide).sum();
            if piece.is_space() {
                continue;
            }
        }
        used += piece.wide();
        row.push(piece);
    }
    rows.push(render(&row, &before, false));
    rows
}

/// The line cut to `width` columns, colors closed.
pub fn clip_styled(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let (mut row, mut used) = (Vec::new(), 0);
    for piece in pieces(text) {
        if piece.is_char() && used + piece.wide() > width {
            break;
        }
        used += piece.wide();
        row.push(piece);
    }
    if row.iter().any(Piece::is_char) { render(&row, &[], true) } else { String::new() }
}

/// The line with columns `from` up to `to` shown in reverse, the way a selection looks.
pub fn reverse_columns(text: &str, from: usize, to: usize) -> String {
    if to <= from {
        return text.to_string();
    }
    let (mut out, mut column, mut on) = (String::new(), 0, false);
    for piece in pieces(text) {
        match piece {
            Piece::Code(code) => {
                out.push_str(&code);
                out.push_str(if on { REVERSE } else { "" });
            }
            Piece::Char(character, wide) => {
                let inside = column >= from && column < to;
                if inside != on {
                    out.push_str(if inside { REVERSE } else { REVERSE_OFF });
                    on = inside;
                }
                out.push(character);
                column += wide;
            }
        }
    }
    out + if on { REVERSE_OFF } else { "" }
}

/// The characters in columns `from` up to `to`, without colors.
pub fn plain_columns(text: &str, from: usize, to: usize) -> String {
    let (mut out, mut column) = (String::new(), 0);
    for character in strip_ansi(text).chars() {
        if column >= from && column < to {
            out.push(character);
        }
        column += char_width(character);
    }
    out
}

/// The columns where the word at `column` starts and ends; an empty stretch when there is none.
pub fn word_at(text: &str, column: usize) -> (usize, usize) {
    let characters: Vec<char> = strip_ansi(text).chars().collect();
    let mut starts = Vec::with_capacity(characters.len());
    let mut used = 0;
    for character in &characters {
        starts.push(used);
        used += char_width(*character);
    }
    let Some(at) = starts.iter().rposition(|start| *start <= column) else { return (column, column) };
    if column >= used || characters[at].is_whitespace() {
        return (column, column);
    }
    let first = (0..=at).rev().take_while(|index| !characters[*index].is_whitespace()).last().unwrap_or(at);
    let last = (at..characters.len()).take_while(|index| !characters[*index].is_whitespace()).last().unwrap_or(at);
    (starts[first], starts[last] + char_width(characters[last]))
}
