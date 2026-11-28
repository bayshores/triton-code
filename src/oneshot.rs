//! One-shot mode: send one message, print the conversation as it happens, exit.
//! Nobody is there to answer a question, so everything the engine asks is refused.

use std::io::Write;

use serde_json::{Value, json};

use crate::args::Mode;
use crate::feed::{FeedState, feed};
use crate::printer::Printer;
use crate::protocol::{Incoming, Link, thread_start, turn_start};
use crate::rows::Ctx;
use crate::transcript::{Collapse, Transcript};

/// What to do after a line from the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Keep reading.
    Continue,
    /// Exit with this code.
    Done(i32),
}

/// The state of a one-shot run.
pub struct OneShot {
    prompt: String,
    mode: Mode,
    model: String,
    opening: u64,
    log: Transcript,
    state: FeedState,
    printer: Printer,
    refused: usize,
}

impl OneShot {
    /// Ask the engine for a conversation; the turn starts when it answers.
    /// `word` closes the turn, e.g. "Surfed".
    pub fn begin(link: &mut dyn Link, cwd: &str, prompt: &str, mode: Mode, model: &str, word: &str) -> OneShot {
        let instructions = format!("You are running inside {}, a terminal coding agent for UC San Diego's TritonAI gateway.", crate::look::NAME);
        let opening = link.request("thread/start", thread_start(cwd, mode, &instructions));
        let (prompt, model) = (prompt.to_string(), model.to_string());
        let mut state = FeedState::default();
        state.word = word.to_string();
        let log = Transcript::new(Collapse::Looks);
        OneShot { prompt, mode, model, opening, log, state, printer: Printer::default(), refused: 0 }
    }

    /// Act on one line from the engine; rows that are final are written to `out`.
    pub fn handle(&mut self, link: &mut dyn Link, incoming: Incoming, ctx: &Ctx, out: &mut dyn Write) -> Step {
        self.log.now = ctx.now;
        match incoming {
            Incoming::Answer { id, outcome: Ok(result) } if id == self.opening => self.send(link, &result),
            Incoming::Answer { outcome: Err(text), .. } => return fail(out, &text),
            Incoming::Ask { id, method, .. } => self.refuse(link, &id, &method),
            Incoming::Notice { method, params } => return self.notice(&method, &params, ctx, out),
            Incoming::Closed => return fail(out, "The engine stopped before it answered."),
            Incoming::Answer { .. } => {}
        }
        Step::Continue
    }

    fn send(&mut self, link: &mut dyn Link, result: &Value) {
        let thread = result["thread"]["id"].as_str().unwrap_or_default();
        link.request("turn/start", turn_start(thread, &self.prompt, self.mode, &self.model));
    }

    fn refuse(&mut self, link: &mut dyn Link, id: &Value, method: &str) {
        self.refused += 1;
        let answer = if method.ends_with("requestUserInput") { json!({ "answers": {} }) } else { json!({ "decision": "decline" }) };
        link.reply(id, answer);
    }

    fn notice(&mut self, method: &str, params: &Value, ctx: &Ctx, out: &mut dyn Write) -> Step {
        feed(method, params, &mut self.log, &mut self.state);
        if method != "turn/completed" {
            self.printer.flush(&self.log, ctx, out);
            return Step::Continue;
        }
        if params["turn"]["status"] == "interrupted" {
            self.log.note("Interrupted.", None, false);
        }
        if self.refused > 0 {
            let actions = crate::outcome::count(self.refused, "action");
            self.log.note(&format!("{actions} needed approval and got none: a one-shot run cannot ask you. --mode sets what is allowed."), None, false);
        }
        let left = self.printer.flush(&self.log, ctx, out);
        if !left.is_empty() {
            let _ = writeln!(out, "{}", left.join("\n"));
        }
        Step::Done(i32::from(self.state.failed || params["turn"]["status"] != "completed"))
    }
}

fn fail(out: &mut dyn Write, text: &str) -> Step {
    let _ = writeln!(out, "{text}");
    Step::Done(1)
}
