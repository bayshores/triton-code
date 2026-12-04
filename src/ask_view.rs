//! The agent's questions as a dialog: tabs when there are several, the choices
//! with what they mean, tick boxes, the row where an answer is typed, the
//! highlighted choice's preview, and the list that sends several answers.

use crate::approval::Card;
use crate::ask::{Question, Quiz, Row};
use crate::dialog::{Parts, answer_rows, foot_rows, head_rows};
use crate::dock::{DockState, POINTER, layout_input};
use crate::rows::Ctx;
use crate::theme::Tone;
use crate::width::{clip_width, wrap_words};

/// A dialog's title when no agent is named on it.
const PLAIN_TITLE: &str = "Question";
/// What the typed row says while it is empty, under choices and alone.
const OWN: &str = "Type your own answer";
const ONLY: &str = "Type the answer";
/// Stands for each character of a hidden answer.
const DOT: char = '•';

/// The parts of the dialog for the questions as they are now.
pub(crate) fn quiz_parts(card: &Card, quiz: &Quiz, state: &DockState, room: usize, ctx: &Ctx) -> Parts {
    let rows = quiz.rows();
    let chosen = state.choice.min(rows.len().saturating_sub(1));
    let mut parts = Parts { head: head(card, quiz, room, ctx), question: asked(quiz, room, ctx), ..Parts::default() };
    for (index, row) in rows.iter().enumerate() {
        let (answer, cursor) = drawn(quiz, *row, (index, index == chosen), state, room, ctx);
        if index == chosen {
            parts.cursor = cursor;
        }
        parts.answers.push(answer);
    }
    parts.below = preview(quiz, rows.get(chosen).copied(), room);
    parts.foot = foot_rows(&keys(quiz, rows.get(chosen).copied()), state.locked, room, ctx);
    parts
}

/// The rule, the name of an agent that asks, and the tabs.
fn head(card: &Card, quiz: &Quiz, room: usize, ctx: &Ctx) -> Vec<String> {
    let mut head = head_rows("question", room, ctx);
    if card.title != PLAIN_TITLE {
        head.push(format!(" {}", ctx.theme.paint(Tone::Bold, &clip_width(&card.title, room - 2))));
    }
    if quiz.questions.len() > 1 {
        head.push(tabs(quiz, room, ctx));
    }
    head
}

/// The question's header, or its number when it has none.
pub(crate) fn name(quiz: &Quiz, at: usize) -> String {
    let header = quiz.questions.get(at).map(|question| question.header.as_str()).unwrap_or_default();
    if header.is_empty() { format!("Question {}", at + 1) } else { header.to_string() }
}

/// One tab per question and one for sending; the one shown is in brackets, an answered one has a tick.
fn tabs(quiz: &Quiz, room: usize, ctx: &Ctx) -> String {
    let tab = |at: usize| {
        let tick = if quiz.replies[at].given() { " ✓" } else { "" };
        (at, format!("{}{tick}", name(quiz, at)))
    };
    let all = (0..quiz.questions.len()).map(tab).chain(std::iter::once((quiz.questions.len(), "Send".to_string())));
    let shown: Vec<String> = all.map(|(at, text)| if at == quiz.at { format!("[{text}]") } else { text }).collect();
    ctx.theme.paint(Tone::Info, &clip_width(&format!(" {}", shown.join("  ")), room))
}

/// What is asked: the question, or on the last list the answers that will go.
fn asked(quiz: &Quiz, room: usize, ctx: &Ctx) -> Vec<String> {
    let wrapped = |text: &str| wrap_words(text, room.saturating_sub(2).max(10), 0).split('\n').map(|row| format!(" {row}")).collect::<Vec<_>>();
    let Some(question) = quiz.current() else {
        let answer = |at: usize| clip_width(&format!("   {}: {}", name(quiz, at), quiz.said(at)), room);
        return std::iter::once(" Send these answers?".to_string()).chain((0..quiz.questions.len()).map(answer)).collect();
    };
    wrapped(&question.words).iter().map(|row| ctx.theme.paint(Tone::Bold, row)).collect()
}

/// One row of the list, and where the cursor goes within it.
fn drawn(quiz: &Quiz, row: Row, (index, chosen): (usize, bool), state: &DockState, room: usize, ctx: &Ctx) -> (Vec<String>, (usize, usize)) {
    let plain = |label: &str| (answer_rows(("", label), "", index, chosen, room, ctx), (0, 0));
    let Some(question) = quiz.current() else { return plain(if row == Row::Send { "Send answers" } else { "Go back" }) };
    match row {
        Row::Choice(at) => {
            let choice = &question.choices[at];
            let mark = tick(question, quiz.replies[quiz.at].picked.contains(&at));
            (answer_rows((mark, &choice.label), &choice.about, index, chosen, room, ctx), (0, 0))
        }
        Row::Typed => typed_rows(question, (index, chosen), state, room, ctx),
        _ => (vec![if chosen { format!(" {} Done", ctx.theme.paint(Tone::Info, POINTER)) } else { "   Done".to_string() }], (0, 0)),
    }
}

/// The tick box of a question where several may be picked.
fn tick(question: &Question, ticked: bool) -> &'static str {
    match (question.many, ticked) {
        (false, _) => "",
        (true, true) => "[x] ",
        (true, false) => "[ ] ",
    }
}

/// The row where an answer is typed: what to do while it is empty, else the text, wrapped under itself.
fn typed_rows(question: &Question, (index, chosen): (usize, bool), state: &DockState, room: usize, ctx: &Ctx) -> (Vec<String>, (usize, usize)) {
    let theme = &ctx.theme;
    let alone = question.choices.is_empty();
    let digits = (index + 1).to_string().len();
    let number = if alone { String::new() } else { format!("{} ", theme.paint(Tone::Grey, &format!("{}.", index + 1))) };
    let mark = tick(question, !state.chars.is_empty());
    let indent = if alone { 3 } else { 5 + digits } + mark.len();
    let pointer = if chosen { theme.paint(Tone::Info, POINTER) } else { " ".to_string() };
    let lead = format!(" {pointer} {number}{mark}");
    if state.chars.is_empty() {
        let hint = clip_width(if alone { ONLY } else { OWN }, room.saturating_sub(indent));
        return (vec![format!("{lead}{}", theme.paint(Tone::Grey, &hint))], (0, indent));
    }
    let hidden = |character: &char| if question.secret && *character != '\n' { DOT } else { *character };
    let shown: Vec<char> = state.chars.iter().map(hidden).collect();
    let (rows, spots) = layout_input(&shown, room.saturating_sub(indent) + 2, 0);
    let under = |(row, text): (usize, &String)| {
        let text: String = text.chars().skip(2).collect();
        if row == 0 { format!("{lead}{text}") } else { format!("{}{text}", " ".repeat(indent)) }
    };
    let at = spots[state.cursor.min(shown.len())];
    (rows.iter().enumerate().map(under).collect(), (at.row, indent + at.col - 2))
}

/// The highlighted choice's preview.
fn preview(quiz: &Quiz, row: Option<Row>, room: usize) -> Vec<String> {
    let (Some(question), Some(Row::Choice(at))) = (quiz.current(), row) else { return Vec::new() };
    question.choices[at].preview.iter().map(|row| clip_width(&format!(" {row}"), room)).collect()
}

/// What the keys do on the highlighted row.
fn keys(quiz: &Quiz, row: Option<Row>) -> String {
    if row == Some(Row::Typed) {
        return " enter confirms · esc clears, then declines".to_string();
    }
    let several = quiz.questions.len() > 1;
    let middle = match quiz.current() {
        None => "enter confirm · ← back",
        Some(question) if question.many && several => "space ticks · ←→ questions",
        Some(question) if question.many => "space ticks · Done confirms",
        Some(_) if several => "enter confirm · ←→ questions",
        Some(_) => "enter confirm",
    };
    format!(" ↑↓ choose · {middle} · esc declines")
}
