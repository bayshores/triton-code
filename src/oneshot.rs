//! One-shot mode: send one message, print the answer, exit. Nobody is there to
//! answer a question, so everything the engine asks is refused.

use std::io::Write;

use serde_json::{Value, json};

use crate::args::Mode;
use crate::protocol::{Incoming, Link, thread_start, turn_start};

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
    answer: Option<String>,
    problem: Option<String>,
    refused: usize,
}

impl OneShot {
    /// Ask the engine for a conversation; the turn starts when it answers.
    pub fn begin(link: &mut dyn Link, cwd: &str, prompt: &str, mode: Mode, model: &str, instructions: &str) -> OneShot {
        let opening = link.request("thread/start", thread_start(cwd, mode, instructions));
        let (prompt, model) = (prompt.to_string(), model.to_string());
        OneShot { prompt, mode, model, opening, answer: None, problem: None, refused: 0 }
    }

    /// Act on one line from the engine; the answer is written to `out` at the end.
    pub fn handle(&mut self, link: &mut dyn Link, incoming: Incoming, out: &mut dyn Write) -> Step {
        match incoming {
            Incoming::Answer { id, outcome: Ok(result) } if id == self.opening => self.send(link, &result),
            Incoming::Answer { outcome: Err(text), .. } => return fail(out, &text),
            Incoming::Ask { id, method, .. } => self.refuse(link, &id, &method),
            Incoming::Notice { method, params } => return self.notice(&method, &params, out),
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

    fn notice(&mut self, method: &str, params: &Value, out: &mut dyn Write) -> Step {
        let item = &params["item"];
        match method {
            "item/completed" if item["type"] == "agentMessage" => self.answer = item["text"].as_str().map(str::to_string),
            "error" => self.problem = params["error"]["message"].as_str().map(str::to_string),
            "turn/completed" => return self.finish(&params["turn"], out),
            _ => {}
        }
        Step::Continue
    }

    fn finish(&mut self, turn: &Value, out: &mut dyn Write) -> Step {
        let _ = writeln!(out, "{}", self.answer.as_deref().unwrap_or_default().trim_end());
        if self.refused > 0 {
            let _ = writeln!(out, "\n{} action(s) needed approval and were refused; --mode sets what is allowed.", self.refused);
        }
        if turn["status"] == "completed" {
            return Step::Done(0);
        }
        let stated = turn["error"]["message"].as_str().map(str::to_string);
        fail(out, &stated.or(self.problem.take()).unwrap_or_else(|| "The turn did not finish.".to_string()))
    }
}

fn fail(out: &mut dyn Write, text: &str) -> Step {
    let _ = writeln!(out, "{text}");
    Step::Done(1)
}
