//! The session without a live interface: finished rows are printed once, a
//! prompt is written before each line that is read, and an approval or a question
//! of the agent is a numbered list. Used for piped input and for `--plain`.

use std::io::Write;

use crate::approval::{Card, CardKind};
use crate::args::Mode;
use crate::ask::{Question, Quiz};
use crate::ask_view::name;
use crate::look::PROMPT;
use crate::modes::mode_look;
use crate::printer::Printer;
use crate::rows::Ctx;
use crate::session::Session;
use crate::theme::{Theme, Tone};

/// The input prompt: the trident, the mode, the arrow, for example "ψ auto › ".
pub fn prompt_label(mode: Mode, theme: &Theme) -> String {
    let word = theme.paint(mode_look(mode).tone, mode.word());
    format!("{} {word} {} ", theme.paint(Tone::Accent, PROMPT), theme.paint(Tone::Grey, "›"))
}

/// The question before a risky action: what it is, then the answers by number.
/// A plan is not repeated here: the conversation above already shows it whole.
pub fn approval_prompt(card: &Card, theme: &Theme) -> String {
    if let Some(quiz) = &card.quiz {
        return quiz_prompt(&card.title, quiz, theme);
    }
    let title = theme.paint(Tone::Info, &theme.paint(Tone::Bold, &card.title));
    let asked = matches!(card.kind, CardKind::Form | CardKind::Link);
    let about = if asked || matches!(card.kind, CardKind::Plan | CardKind::Question) { &card.note } else { &card.summary };
    let head = if about.is_empty() { format!(" {title}") } else { format!(" {title} {} {about}", theme.paint(Tone::Grey, "·")) };
    let mut rows = vec![head];
    // What an MCP server asks is shown whole: nothing above repeats it.
    rows.extend(card.body.iter().filter(|_| asked).map(|row| format!("  {row}")));
    rows.push(format!(" {}", card.question));
    rows.extend(card.options.iter().enumerate().map(|(index, option)| format!("   {}. {option}", index + 1)));
    let typed = format!("{} ›", card.entry);
    let ask = theme.paint(Tone::Grey, &if card.entry.is_empty() { format!("answer 1-{} ›", card.options.len()) } else { typed });
    format!("\n{}\n {ask} ", rows.join("\n"))
}

/// Make the terminal show nothing of what is typed, and show it again.
const CONCEAL: &str = "\u{1b}[8m";
const REVEAL: &str = "\u{1b}[28m";

/// A question of the agent, or the list that sends several answers.
fn quiz_prompt(title: &str, quiz: &Quiz, theme: &Theme) -> String {
    let grey = |text: &str| theme.paint(Tone::Grey, text);
    let Some(question) = quiz.current() else {
        let answers: String = (0..quiz.questions.len()).map(|at| format!("\n   {}: {}", name(quiz, at), quiz.said(at))).collect();
        return format!("\n Send these answers?{answers}\n   1. Send answers\n   2. Go back\n {} ", grey("type 1 or 2 ›"));
    };
    let several = quiz.questions.len();
    let count = if several > 1 { format!(" {} of {several}", quiz.at + 1) } else { String::new() };
    let title = theme.paint(Tone::Info, &theme.paint(Tone::Bold, &format!("{title}{count}")));
    let header = if question.header.is_empty() { String::new() } else { format!(" {} {}", grey("·"), question.header) };
    let mut rows = vec![format!(" {title}{header}"), format!(" {}", question.words)];
    for (index, choice) in question.choices.iter().enumerate() {
        let about = if choice.about.is_empty() { String::new() } else { format!(" · {}", choice.about) };
        rows.push(format!("   {}. {}{about}", index + 1, choice.label));
        rows.extend(choice.preview.iter().map(|row| format!("        {row}")));
    }
    let hidden = if question.secret { CONCEAL } else { "" };
    format!("\n{}\n {} {hidden}", rows.join("\n"), grey(&format!("{} ›", wanted(question))))
}

/// What can be typed for a question.
fn wanted(question: &Question) -> String {
    let what = match (question.choices.is_empty(), question.many, question.open) {
        (true, ..) => "type the answer",
        (false, true, true) => "type numbers with commas between them, or your own answer",
        (false, true, false) => "type numbers with commas between them",
        (false, false, true) => "type a number, or your own answer",
        (false, false, false) => "type a number",
    };
    format!("{what}{}", if question.secret { " (hidden)" } else { "" })
}

/// What has been written so far.
#[derive(Debug, Default)]
pub struct Plain {
    printer: Printer,
    prompt: Option<String>,
    /// The terminal is not showing what is typed.
    hidden: bool,
}

impl Plain {
    /// The user sent a line: the prompt on screen is used up.
    pub fn typed(&mut self) {
        self.prompt = None;
    }

    /// Print the rows that are final, then the prompt when the session waits for a line.
    pub fn draw(&mut self, session: &Session, ctx: &Ctx, out: &mut dyn Write) {
        let mut rows = Vec::new();
        self.printer.flush(&session.log, ctx, &mut rows);
        let wanted = match session.asking() {
            Some(card) => Some(approval_prompt(card, &ctx.theme)),
            None if session.must_wait() || session.done => None,
            None => Some(prompt_label(session.mode, &ctx.theme)),
        };
        let writes = !rows.is_empty() || wanted != self.prompt;
        if self.hidden && (writes || self.prompt.is_none()) {
            let _ = out.write_all(REVEAL.as_bytes());
            self.hidden = false;
        }
        // A prompt nobody answered is left behind: what comes next starts on its own line.
        if self.prompt.is_some() && writes {
            let _ = writeln!(out);
            self.prompt = None;
        }
        let _ = out.write_all(&rows);
        if wanted != self.prompt {
            let _ = out.write_all(wanted.as_deref().unwrap_or_default().as_bytes());
            self.hidden = wanted.as_deref().is_some_and(|prompt| prompt.ends_with(CONCEAL));
            self.prompt = wanted;
        }
        let _ = out.flush();
    }

    /// Restore terminal text visibility if a hidden prompt is still open.
    pub fn close(&mut self, out: &mut dyn Write) {
        if std::mem::replace(&mut self.hidden, false) {
            let _ = out.write_all(REVEAL.as_bytes());
            let _ = out.flush();
        }
    }
}

impl Drop for Plain {
    fn drop(&mut self) {
        if self.hidden {
            self.close(&mut std::io::stdout());
        }
    }
}
