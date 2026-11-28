//! The session without a live interface: finished rows are printed once, a
//! prompt is written before each line that is read, and an approval is a
//! numbered question. Used for piped input and for `--plain`.

use std::io::Write;

use crate::approval::{Card, CardKind};
use crate::args::Mode;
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
    let title = theme.paint(Tone::Info, &theme.paint(Tone::Bold, &card.title));
    let own = matches!(card.kind, CardKind::Plan | CardKind::Question);
    let about = if own { &card.note } else { &card.summary };
    let head = if about.is_empty() { format!(" {title}") } else { format!(" {title} {} {about}", theme.paint(Tone::Grey, "·")) };
    let mut rows = vec![head, format!(" {}", card.question)];
    rows.extend(card.options.iter().enumerate().map(|(index, option)| format!("   {}. {option}", index + 1)));
    let ask = theme.paint(Tone::Grey, &format!("answer 1-{} ›", card.options.len()));
    format!("\n{}\n {ask} ", rows.join("\n"))
}

/// What has been written so far.
#[derive(Debug, Default)]
pub struct Plain {
    printer: Printer,
    prompt: Option<String>,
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
        // A prompt nobody answered is left behind: what comes next starts on its own line.
        if self.prompt.is_some() && (!rows.is_empty() || wanted != self.prompt) {
            let _ = writeln!(out);
            self.prompt = None;
        }
        let _ = out.write_all(&rows);
        if wanted != self.prompt {
            let _ = out.write_all(wanted.as_deref().unwrap_or_default().as_bytes());
            self.prompt = wanted;
        }
        let _ = out.flush();
    }
}
