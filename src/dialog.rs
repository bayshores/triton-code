//! Dialogs, which take the input area's place: an approval, a field that is
//! typed, or the agent's questions. On a short screen what is asked stays, the
//! answers scroll around the highlighted one, and a preview is cut.

use crate::approval::{Card, CardKind};
use crate::ask_view::quiz_parts;
use crate::dock::{Area, Dock, DockState, POINTER, Spot, layout_input, prompted};
use crate::look::PROMPT;
use crate::outcome::more_lines;
use crate::rows::{Ctx, change_preview};
use crate::theme::Tone;
use crate::width::{clip_width, wrap_text, wrap_words};

/// The most rows of preview a dialog shows.
const BODY_ROWS: usize = 14;
/// The fewest rows a cut preview keeps while there is room for them.
const PREVIEW_FLOOR: usize = 3;
/// The keys row while typing is kept aside.
pub(crate) const LOCKED: &str = " press ↑ or ↓ first · your typing is in the message box";

/// A dialog's parts, top to bottom.
#[derive(Clone, Debug, Default)]
pub(crate) struct Parts {
    /// An empty row, the rule and the headings.
    pub head: Vec<String>,
    /// A preview before the question.
    pub above: Vec<String>,
    /// How many lines the card left out of that preview.
    pub left_out: usize,
    /// What is asked.
    pub question: Vec<String>,
    /// The rows of each answer.
    pub answers: Vec<Vec<String>>,
    /// A preview after the answers.
    pub below: Vec<String>,
    /// An empty row and the keys.
    pub foot: Vec<String>,
    /// Where the cursor is within the highlighted answer: row, column.
    pub cursor: (usize, usize),
    /// For a field that is typed: where each character is within its rows, which are then not answers to click.
    pub input: Option<Vec<Spot>>,
}

/// The dialog for a card.
pub(crate) fn dialog_dock(card: &Card, state: &DockState, room: usize, ctx: &Ctx) -> Dock {
    let (parts, chosen) = match &card.quiz {
        Some(quiz) => (quiz_parts(card, quiz, state, room, ctx), state.choice),
        None if !card.entry.is_empty() => (entry_parts(card, state, room, ctx), 0),
        None => (approval_parts(card, state, room, ctx), state.choice),
    };
    fit(parts, chosen, state.rows, ctx)
}

/// The rule a dialog starts with, after an empty row.
pub(crate) fn head_rows(word: &str, room: usize, ctx: &Ctx) -> Vec<String> {
    let rule = format!("── {word} {}", "─".repeat(room.saturating_sub(word.len() + 4)));
    vec![String::new(), ctx.theme.paint(Tone::Warn, &rule)]
}

/// An empty row and the keys, or how to get answering again.
pub(crate) fn foot_rows(keys: &str, locked: bool, room: usize, ctx: &Ctx) -> Vec<String> {
    let keys = if locked { LOCKED } else { keys };
    vec![String::new(), ctx.theme.paint(Tone::Grey, &clip_width(keys, room))]
}

/// A rule, the heading, the grey line under it, and what the action will do.
fn card_parts(card: &Card, word: &str, room: usize, ctx: &Ctx) -> Parts {
    let theme = &ctx.theme;
    let mut head = head_rows(word, room, ctx);
    head.push(format!(" {}", theme.paint(Tone::Bold, &clip_width(&card.title, room - 2))));
    if !card.note.is_empty() {
        head.push(format!(" {}", theme.paint(Tone::Grey, &clip_width(&card.note, room - 2))));
    }
    let (above, left_out) = (preview_rows(card, room, ctx), card.left_out);
    Parts { head, above, left_out, question: question_rows(card, room, ctx), ..Parts::default() }
}

/// An approval: the question and its numbered answers.
fn approval_parts(card: &Card, state: &DockState, room: usize, ctx: &Ctx) -> Parts {
    let answer = |(index, label): (usize, &String)| {
        let detail = card.details.get(index).map_or("", String::as_str);
        answer_rows(("", label), detail, index, index == state.choice, room, ctx)
    };
    let word = match card.kind {
        CardKind::Form => "answer",
        CardKind::Rewind => "rewind",
        _ => "approve",
    };
    let keys = if card.kind == CardKind::Rewind {
        " ↑↓ choose · enter confirm · 1-9 pick · esc cancels"
    } else {
        " ↑↓ choose · enter confirm · 1-9 pick · esc says no"
    };
    let foot = foot_rows(keys, state.locked, room, ctx);
    Parts { answers: card.options.iter().enumerate().map(answer).collect(), foot, ..card_parts(card, word, room, ctx) }
}

/// A field whose answer is typed: what to type, and the line being typed.
fn entry_parts(card: &Card, state: &DockState, room: usize, ctx: &Ctx) -> Parts {
    let mut parts = card_parts(card, "answer", room, ctx);
    let wanted = wrap_words(&card.entry, room.saturating_sub(2).max(10), 0);
    parts.question.extend(wanted.split('\n').map(|row| ctx.theme.paint(Tone::Grey, &format!(" {row}"))));
    let (rows, spots) = layout_input(state.chars, room, 0);
    let at = spots[state.cursor.min(state.chars.len())];
    parts.answers = vec![prompted(&rows, &ctx.theme.paint(Tone::Accent, PROMPT))];
    parts.foot = foot_rows(" enter confirm · esc cancels the form", state.locked, room, ctx);
    Parts { cursor: (at.row, at.col), input: Some(spots), ..parts }
}

/// The question, wrapped, with the file it names in bold.
fn question_rows(card: &Card, room: usize, ctx: &Ctx) -> Vec<String> {
    let bold = |row: &str| match row.rfind(&card.subject) {
        Some(at) if !card.subject.is_empty() => format!(" {}{}{}", &row[..at], ctx.theme.paint(Tone::Bold, &card.subject), &row[at + card.subject.len()..]),
        _ => format!(" {row}"),
    };
    wrap_words(&card.question, room.saturating_sub(2).max(10), 0).split('\n').map(bold).collect()
}

/// What the action will do: the lines of a change, or the rows the card holds,
/// without the one that says how many it left out. A plan is not repeated: the
/// conversation above shows it whole.
fn preview_rows(card: &Card, room: usize, ctx: &Ctx) -> Vec<String> {
    let rows: Vec<String> = match card.kind {
        CardKind::Plan => Vec::new(),
        CardKind::Change => change_preview(&card.files, ctx),
        _ => card.body.iter().take(card.body.len().saturating_sub(usize::from(card.left_out > 0))).flat_map(|row| body_rows(row, room)).collect(),
    };
    rows.into_iter().map(|row| format!(" {row}")).collect()
}

/// A preview row; a long one wraps and continues further in.
fn body_rows(row: &str, room: usize) -> Vec<String> {
    let pieces = wrap_text(&row.replace('\t', "  "), room.saturating_sub(6).max(10));
    pieces.into_iter().enumerate().map(|(index, piece)| format!("{}{piece}", if index == 0 { " " } else { "   " })).collect()
}

/// One numbered answer, with `mark` (a tick box, or nothing) before its words; a long
/// one wraps under its own text, and what there is to say about it follows in grey.
pub(crate) fn answer_rows((mark, label): (&str, &str), detail: &str, index: usize, chosen: bool, room: usize, ctx: &Ctx) -> Vec<String> {
    let theme = &ctx.theme;
    let digits = (index + 1).to_string().len();
    let indent = " ".repeat(5 + digits + mark.len());
    let wide = room.saturating_sub(6 + digits + mark.len()).max(10);
    let lit = |text: &str| if chosen { theme.paint(Tone::Info, text) } else { text.to_string() };
    let number = theme.paint(Tone::Grey, &format!("{}.", index + 1));
    let first = |text: &str| format!(" {} {number} {}", lit(if chosen { POINTER } else { " " }), lit(&format!("{mark}{text}")));
    let label = wrap_words(label, wide, 0);
    let mut rows: Vec<String> =
        label.split('\n').enumerate().map(|(row, text)| if row == 0 { first(text) } else { format!("{indent}{}", lit(text)) }).collect();
    if !detail.is_empty() {
        rows.extend(wrap_words(detail, wide, 0).split('\n').map(|text| format!("{indent}{}", theme.paint(Tone::Grey, text))));
    }
    rows
}

/// The dialog in at most `rows` rows (0 for no limit), with the answer `chosen` in view.
fn fit(mut parts: Parts, chosen: usize, rows: usize, ctx: &Ctx) -> Dock {
    let limit = if rows == 0 { usize::MAX } else { rows };
    let chosen = chosen.min(parts.answers.len().saturating_sub(1));
    let sizes: Vec<usize> = parts.answers.iter().map(Vec::len).collect();
    let first = sizes.get(chosen).copied().unwrap_or(0);
    let need: usize = sizes.iter().sum();
    let keep = first + usize::from(need > first);
    tighten(&mut parts, limit, keep);
    let space = limit.saturating_sub(parts.head.len() + parts.question.len() + parts.foot.len());
    let lines = parts.above.len() + parts.below.len() + usize::from(parts.left_out > 0);
    let (answers, preview) = share(space, need, keep, lines);
    assemble(parts, chosen, window(&sizes, chosen, answers), (answers, preview), ctx)
}

/// On a very small screen the empty rows go first, then the keys, the headings and
/// the end of a long question, so the highlighted answer can be seen.
fn tighten(parts: &mut Parts, limit: usize, keep: usize) {
    let over = |parts: &Parts| parts.head.len() + parts.question.len() + parts.foot.len() + keep > limit;
    if over(parts) {
        parts.head.retain(|row| !row.is_empty());
        parts.foot.retain(|row| !row.is_empty());
    }
    if over(parts) {
        parts.foot.clear();
    }
    if over(parts) {
        parts.head.truncate(1);
        parts.question.truncate(limit.saturating_sub(keep + parts.head.len()).max(1));
    }
    if over(parts) {
        parts.head.clear();
    }
}

/// How many of `space` rows go to the answers and how many to a preview of `lines` rows.
fn share(space: usize, need: usize, keep: usize, lines: usize) -> (usize, usize) {
    let whole = if lines == 0 { 0 } else { lines.min(BODY_ROWS) + usize::from(lines > BODY_ROWS) + 2 };
    if need.saturating_add(whole) <= space {
        return (need, whole);
    }
    let floor = whole.min(PREVIEW_FLOOR).min(space.saturating_sub(keep));
    let preview = space.saturating_sub(need).max(floor).min(whole);
    (need.min(space - preview), preview)
}

/// The preview in at most `room` rows: between dashed rules where there is room for
/// them, and cut at its end, saying how much is left out, `left_out` lines of it before.
fn preview_block(lines: Vec<String>, left_out: usize, room: usize, ctx: &Ctx) -> Vec<String> {
    let all = lines.len();
    let whole = all + usize::from(left_out > 0);
    if all == 0 || room == 0 {
        return Vec::new();
    }
    let dashed = room >= 4 || room >= whole + 2;
    let inner = if dashed { room - 2 } else { room };
    let fits = whole <= inner && all <= BODY_ROWS;
    let shown = if fits { all } else { inner.saturating_sub(1).min(BODY_ROWS).min(all) };
    let more = all - shown + left_out;
    let cut = (more > 0).then(|| format!(" {}", ctx.theme.paint(Tone::Grey, &more_lines(more))));
    let rows: Vec<String> = lines.into_iter().take(shown).chain(cut).collect();
    if !dashed {
        return rows;
    }
    let dashes = ctx.theme.paint(Tone::Faint, &"╌".repeat(ctx.width.max(20)));
    std::iter::once(dashes.clone()).chain(rows).chain(std::iter::once(dashes)).collect()
}

/// Which answers are shown in `room` rows: the highlighted one, then those after
/// it, then those before. One row is left to say that there are more.
fn window(sizes: &[usize], chosen: usize, room: usize) -> (usize, usize) {
    if sizes.iter().sum::<usize>() <= room {
        return (0, sizes.len());
    }
    let first = sizes.get(chosen).copied().unwrap_or(0);
    let room = if room > first { room - 1 } else { room };
    let (mut start, mut end, mut used) = (chosen, (chosen + 1).min(sizes.len()), first);
    while end < sizes.len() && used + sizes[end] <= room {
        (used, end) = (used + sizes[end], end + 1);
    }
    while start > 0 && used + sizes[start - 1] <= room {
        (used, start) = (used + sizes[start - 1], start - 1);
    }
    (start, end)
}

/// The parts as one block of rows, with the places of the answers and of the cursor.
fn assemble(parts: Parts, chosen: usize, shown: (usize, usize), room: (usize, usize), ctx: &Ctx) -> Dock {
    let mut lines = parts.head;
    let above = preview_block(parts.above, parts.left_out, room.1, ctx);
    let below_room = room.1.saturating_sub(above.len());
    lines.extend(above);
    lines.extend(parts.question);
    let (mut dock, hidden) = (Dock::default(), parts.answers.len() - (shown.1 - shown.0));
    for (row, mut rows) in parts.answers.into_iter().enumerate().take(shown.1).skip(shown.0) {
        let top = lines.len();
        if row == chosen {
            // An answer taller than its room keeps the rows up to the cursor.
            let skip = (parts.cursor.0 + 1).saturating_sub(room.0.max(1));
            rows.drain(..skip.min(rows.len()));
            rows.truncate(room.0.max(1));
            (dock.row, dock.col) = (top + parts.cursor.0 - skip, parts.cursor.1);
            dock.input = parts.input.clone().map_or_else(Default::default, |spots| (top, visible_spots(spots, skip, rows.len())));
        }
        if parts.input.is_none() {
            dock.answers.push(Area { top, count: rows.len(), row });
        }
        lines.extend(rows);
    }
    if hidden > 0 && room.0 > shown_rows(&dock) {
        lines.push(ctx.theme.paint(Tone::Grey, &clip_width(&format!("   {hidden} more · ↑↓ to see them"), ctx.width.max(20))));
    }
    lines.extend(preview_block(parts.below, 0, below_room, ctx));
    lines.extend(parts.foot);
    Dock { lines, ..dock }
}

/// Shift input spots to the visible rows kept after scrolling past `skip` rows.
fn visible_spots(spots: Vec<Spot>, skip: usize, kept: usize) -> Vec<Spot> {
    let map = |spot: Spot| {
        let row = spot.row.checked_sub(skip).filter(|row| *row < kept).unwrap_or(usize::MAX);
        Spot { row, col: spot.col }
    };
    spots.into_iter().map(map).collect()
}

/// How many rows the answers shown take.
fn shown_rows(dock: &Dock) -> usize {
    dock.answers.iter().map(|area| area.count).sum()
}
