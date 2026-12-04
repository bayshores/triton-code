//! The detail view's paging. The view takes the whole screen: rows of the
//! conversation drawn in full, a rule, then one line saying what the view is.
//! It opens at the end and follows new rows until the reader scrolls up.
//! "/" searches; n and N step through the matches.

use crate::editor::{Key, Press};
use crate::theme::{Theme, Tone, strip_ansi};
use crate::width::{clip_width, text_width};

/// Where the view is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pager {
    /// The first row shown.
    pub top: usize,
    /// The view stays at the end as rows arrive.
    pub follow: bool,
    /// The search text while it is being typed.
    pub typing: Option<String>,
    /// The search in force; empty for none.
    pub query: String,
    /// The row of the match the reader is on.
    pub hit: Option<usize>,
    /// The agent whose conversation is shown; empty for the user's own.
    pub watched: String,
}

impl Default for Pager {
    fn default() -> Self {
        Pager { top: 0, follow: true, typing: None, query: String::new(), hit: None, watched: String::new() }
    }
}

/// Rows kept above a match, so it is read with what came before it.
const LEAD_ROWS: usize = 2;
/// The rule and the line under it.
const FOOT_ROWS: usize = 2;

/// How many conversation rows fit on a screen of this height.
pub fn pager_page(height: usize) -> usize {
    height.saturating_sub(FOOT_ROWS).max(1)
}

/// Keep `top` inside the rows; while following, it is the last full screen.
fn settle(pager: &mut Pager, total: usize, page: usize) {
    let last = total.saturating_sub(page);
    pager.top = if pager.follow { last } else { pager.top.min(last) };
}

/// The screen: rows from `top`, a rule, then the line of keys. The match is in
/// the accent color. `size` is (columns, rows).
pub fn pager_frame(rows: &[String], pager: &mut Pager, size: (usize, usize), theme: &Theme) -> Vec<String> {
    if size.1 == 0 {
        return Vec::new();
    }
    let page = pager_page(size.1);
    settle(pager, rows.len(), page);
    let shown = |(index, row): (usize, &String)| if Some(pager.top + index) == pager.hit { theme.paint(Tone::Accent, &strip_ansi(row)) } else { row.clone() };
    let body = size.1.saturating_sub(FOOT_ROWS);
    let mut lines: Vec<String> = rows.iter().skip(pager.top).take(body).enumerate().map(shown).collect();
    lines.resize(body, String::new());
    let width = size.0.max(20);
    if size.1 >= FOOT_ROWS {
        lines.push(theme.paint(Tone::Rule, &"─".repeat(width)));
    }
    lines.push(theme.paint(Tone::Grey, &foot_line(rows, pager, width)));
    lines
}

/// The last line: what the view is on the left, and on the right the search count or how to leave.
fn foot_line(rows: &[String], pager: &Pager, width: usize) -> String {
    let about = match pager.watched.as_str() {
        "" => "  Everything in full · ctrl+o or q closes · / searches".to_string(),
        name => format!("  Agent {name} · q closes · / searches"),
    };
    let query = pager.typing.as_deref().unwrap_or(&pager.query);
    let left = match &pager.typing {
        Some(typed) => format!("  / {typed}"),
        None if !query.is_empty() => format!("{about} · n/N next match"),
        None => about,
    };
    let keys = if pager.typing.is_some() { "enter keeps · esc cancels" } else { "" };
    let found = if query.is_empty() { String::new() } else { place(rows, pager, query) };
    let right = [found.as_str(), keys].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
    let shown = clip_width(&left, width.saturating_sub(text_width(&right) + 2));
    if right.is_empty() {
        return shown;
    }
    let gap = width.saturating_sub(1 + text_width(&shown) + text_width(&right)).max(1);
    format!("{shown}{}{right}", " ".repeat(gap))
}

/// "3 of 12", or that the text is nowhere.
fn place(rows: &[String], pager: &Pager, query: &str) -> String {
    let matches: Vec<usize> = (0..rows.len()).filter(|index| matches_query(&rows[*index], query)).collect();
    match pager.hit.and_then(|hit| matches.iter().position(|index| *index == hit)) {
        Some(at) => format!("{} of {}", at + 1, matches.len()),
        None => "not found".to_string(),
    }
}

fn matches_query(row: &str, query: &str) -> bool {
    strip_ansi(row).to_lowercase().contains(&query.to_lowercase())
}

/// Apply a key to the view. False means the key closes it. `marks` are the rows
/// where a message from the user starts, for the { and } keys.
pub fn pager_key(pager: &mut Pager, key: Key, rows: &[String], page: usize, marks: &[usize]) -> bool {
    if pager.typing.is_some() {
        type_query(pager, key, rows);
        return true;
    }
    let letter = match key.press {
        Press::Char(letter) if !key.meta => Some(letter),
        _ => None,
    };
    match (letter, key.ctrl) {
        (Some('c' | 'o'), true) | (Some('q'), false) => return false,
        _ if key.press == Press::Escape => return false,
        (Some('/'), false) => (pager.typing, pager.query, pager.hit) = (Some(String::new()), String::new(), None),
        (Some('n'), false) if !pager.query.is_empty() => find(pager, rows, 1),
        (Some('N'), false) if !pager.query.is_empty() => find(pager, rows, -1),
        (Some('}'), false) => jump(pager, marks, true, rows.len(), page),
        (Some('{'), false) => jump(pager, marks, false, rows.len(), page),
        _ => step(pager, key, rows.len(), page),
    }
    true
}

/// Keys while a search is typed: the matches follow the text, Return keeps it, Escape gives it up.
fn type_query(pager: &mut Pager, key: Key, rows: &[String]) {
    let mut typed = pager.typing.clone().unwrap_or_default();
    match key.press {
        Press::Escape => return (pager.typing, pager.query, pager.hit) = (None, String::new(), None),
        Press::Char('c') if key.ctrl => return (pager.typing, pager.query, pager.hit) = (None, String::new(), None),
        Press::Return => return (pager.query, pager.typing) = (typed, None),
        Press::Backspace => {
            typed.pop();
        }
        Press::Char(letter) if !key.ctrl && !key.meta && letter >= ' ' => typed.push(letter),
        _ => return,
    }
    (pager.typing, pager.query, pager.hit) = (Some(typed.clone()), typed.clone(), None);
    if !typed.is_empty() {
        find(pager, rows, 1);
    }
}

/// Go to the next match after the current one (or from the top of the screen), wrapping around.
fn find(pager: &mut Pager, rows: &[String], direction: isize) {
    let total = rows.len() as isize;
    let start = pager.hit.map_or(pager.top as isize - direction, |hit| hit as isize);
    let found = (1..=total).map(|count| (start + direction * count).rem_euclid(total) as usize).find(|index| matches_query(&rows[*index], &pager.query));
    pager.hit = found;
    if let Some(index) = found {
        (pager.top, pager.follow) = (index.saturating_sub(LEAD_ROWS), false);
    }
}

/// Go to the message from the user after or before the top of the screen.
fn jump(pager: &mut Pager, marks: &[usize], forward: bool, total: usize, page: usize) {
    settle(pager, total, page);
    let target = if forward { marks.iter().find(|row| **row > pager.top) } else { marks.iter().rfind(|row| **row < pager.top) };
    let Some(target) = target else { return };
    (pager.top, pager.follow) = (*target, false);
    settle(pager, total, page);
    pager.follow = pager.top >= total.saturating_sub(page);
}

/// Scroll: arrows one row, page keys a screen, Ctrl+U and Ctrl+D half of one, g and G to the ends.
fn step(pager: &mut Pager, key: Key, total: usize, page: usize) {
    settle(pager, total, page);
    let top = match key.press {
        Press::Char('g') | Press::Home if !key.ctrl => 0,
        Press::Char('G') | Press::End if !key.ctrl => total as isize,
        _ => match step_for(key, page as isize) {
            0 => return,
            rows => pager.top as isize + rows,
        },
    };
    pager.top = top.max(0) as usize;
    pager.follow = pager.top >= total.saturating_sub(page);
    settle(pager, total, page);
}

/// The wheel: move by `rows` (negative is up) in a view of `total` rows, `page` to a screen.
pub fn pager_scroll(pager: &mut Pager, rows: isize, total: usize, page: usize) {
    settle(pager, total, page);
    pager.top = (pager.top as isize + rows).max(0) as usize;
    pager.follow = pager.top >= total.saturating_sub(page);
    settle(pager, total, page);
}

/// How many rows a key moves the view.
fn step_for(key: Key, page: isize) -> isize {
    let half = (page / 2).max(1);
    match key.press {
        Press::Char('u') if key.ctrl => -half,
        Press::Char('d') if key.ctrl => half,
        Press::Char('b') if key.ctrl => -page,
        Press::Char('f') if key.ctrl => page,
        _ if key.ctrl => 0,
        Press::Up | Press::Char('k') => -1,
        Press::Down | Press::Char('j') | Press::Return => 1,
        Press::PageUp | Press::Char('b') => -page,
        Press::PageDown | Press::Char(' ') => page,
        _ => 0,
    }
}
