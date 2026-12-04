//! One-shot mode: send one message, print the conversation as it happens, exit.
//! Nobody is there to answer a question, so everything the engine asks is refused.

use std::io::Write;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::args::{Mode, OutputFormat};
use crate::feed::{FeedState, feed};
use crate::printer::Printer;
use crate::protocol::{Incoming, Link, add_folders, refusal, thread_start, turn_start};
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
    effort: Option<String>,
    opening: u64,
    log: Transcript,
    state: FeedState,
    printer: Printer,
    refused: usize,
    folders: Vec<String>,
    format: OutputFormat,
    started: u64,
    thread: String,
    home: Option<PathBuf>,
}

impl OneShot {
    /// Ask the engine for a conversation; the turn starts when it answers.
    /// `effort` is the saved one, sent when the model takes it; `word` closes
    /// the turn, e.g. "Surfed".
    pub fn begin(link: &mut dyn Link, cwd: &str, prompt: &str, mode: Mode, model: &str, effort: Option<&str>, word: &str) -> OneShot {
        let instructions = format!("You are running inside {}, a terminal coding agent for UC San Diego's TritonAI gateway.", crate::look::NAME);
        let opening = link.request("thread/start", thread_start(cwd, mode, &instructions));
        let (prompt, model) = (prompt.to_string(), model.to_string());
        let effort = crate::levels::sent(&model, effort).map(str::to_string);
        let mut state = FeedState::default();
        state.word = word.to_string();
        let log = Transcript::new(Collapse::Looks);
        OneShot {
            prompt,
            mode,
            model,
            effort,
            opening,
            log,
            state,
            printer: Printer::default(),
            refused: 0,
            folders: Vec::new(),
            format: OutputFormat::Text,
            started: 0,
            thread: String::new(),
            home: None,
        }
    }

    /// More folders the agent may work in, for the one message; call it before the conversation is open.
    pub fn add_folders(&mut self, folders: Vec<String>) {
        self.folders = folders;
    }

    /// Print as `format` instead of text; `started` is when the run began, in milliseconds.
    pub fn with_output(self, format: OutputFormat, started: u64) -> OneShot {
        OneShot { format, started, ..self }
    }

    /// Where `engine.log` lives, so an unexpected stop can quote its error.
    pub fn with_home(self, home: PathBuf) -> OneShot {
        OneShot { home: Some(home), ..self }
    }

    /// Act on one line from the engine; rows that are final are written to `out`.
    pub fn handle(&mut self, link: &mut dyn Link, incoming: Incoming, ctx: &Ctx, out: &mut dyn Write) -> Step {
        self.log.now = ctx.now;
        match incoming {
            Incoming::Answer { id, outcome: Ok(result) } if id == self.opening => self.send(link, &result),
            Incoming::Answer { outcome: Err(text), .. } => return self.fail(out, &text, ctx),
            Incoming::Ask { id, method, .. } => self.refuse(link, &id, &method),
            Incoming::Notice { method, params } => return self.notice(&method, &params, ctx, out),
            Incoming::Closed => {
                let message = self.stopped_message();
                return self.fail(out, &message, ctx);
            }
            Incoming::Answer { .. } => {}
        }
        Step::Continue
    }

    fn send(&mut self, link: &mut dyn Link, result: &Value) {
        self.thread = result["thread"]["id"].as_str().unwrap_or_default().to_string();
        let mut params = turn_start(&self.thread, &self.prompt, self.mode, &self.model, self.effort.as_deref());
        add_folders(&mut params, &self.folders, true);
        link.request("turn/start", params);
    }

    fn refuse(&mut self, link: &mut dyn Link, id: &Value, method: &str) {
        self.refused += 1;
        link.reply(id, refusal(method));
    }

    fn notice(&mut self, method: &str, params: &Value, ctx: &Ctx, out: &mut dyn Write) -> Step {
        feed(method, params, &mut self.log, &mut self.state);
        if self.format == OutputFormat::StreamJson {
            let _ = writeln!(out, "{}", json!({ "method": method, "params": params }));
        }
        if method != "turn/completed" {
            self.print(ctx, out);
            return Step::Continue;
        }
        let code = i32::from(self.state.failed || params["turn"]["status"] != "completed");
        if self.format != OutputFormat::Text {
            let status = params["turn"]["status"].as_str().unwrap_or("unknown");
            self.result(out, status, None, ctx);
            return Step::Done(code);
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
        Step::Done(code)
    }

    /// Text output: the rows that are final.
    fn print(&mut self, ctx: &Ctx, out: &mut dyn Write) {
        if self.format == OutputFormat::Text {
            self.printer.flush(&self.log, ctx, out);
        }
    }

    /// Why the engine stopped, quoting `engine.log` when it has an error line.
    fn stopped_message(&self) -> String {
        let base = "The engine stopped before it answered.";
        match self.home.as_deref().and_then(crate::engine::last_engine_error) {
            Some(detail) => format!("{base}\n{detail}"),
            None => base.to_string(),
        }
    }

    /// The run failed before its turn ended: why, as text or in the closing object.
    fn fail(&mut self, out: &mut dyn Write, text: &str, ctx: &Ctx) -> Step {
        match self.format {
            OutputFormat::Text => {
                let _ = writeln!(out, "{text}");
            }
            _ => self.result(out, "error", Some(text), ctx),
        }
        Step::Done(1)
    }

    /// The closing object of a JSON run: the last answer and how the run went.
    fn result(&mut self, out: &mut dyn Write, status: &str, error: Option<&str>, ctx: &Ctx) {
        let mut result = json!({
            "type": "result",
            "result": crate::report::last_answer(&self.log.entries).unwrap_or_default(),
            "status": status,
            "duration_ms": ctx.now.saturating_sub(self.started),
            "tokens": self.state.tokens,
            "thread_id": self.thread,
            "refused": self.refused,
        });
        if let Some(error) = error {
            result["error"] = json!(error);
        }
        let _ = writeln!(out, "{result}");
    }
}
