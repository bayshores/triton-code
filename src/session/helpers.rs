//! Helper agents, carried out. A helper is an agent a plugin brings: it does
//! one task in a conversation of its own, in the same engine, and its last
//! answer is its report. The user starts one with `/agent`; the agent starts
//! one with the tool `run_agent`, which Triton Code answers itself.

use serde_json::{Value, json};

use super::{INSTRUCTIONS, Sent, Session};
use crate::custom::Helper;
use crate::feed::changes;
use crate::outcome::count;
use crate::paths::clip_end;
use crate::protocol::{Link, refusal, thread_start, turn_start};
use crate::report::usage_text;
use crate::transcript::{Act, FileChange, Outcome, Step};

/// How `/agent` is used.
const USAGE: &str = "/agent <name> <task>   run a helper agent on one task\n/agents                list the helper agents";
/// The most helpers at work at once; more wait for a free place.
const LIMIT: usize = 3;
/// The tool the agent starts a helper with.
const TOOL: &str = "run_agent";
/// What the model is told about the tool.
const TOOL_ABOUT: &str = "Start a helper agent. It does one task in a conversation of its own, with its own instructions, and its report comes back \
as this tool's result. It does not see this conversation: put everything it needs to know into the task. A helper cannot start helpers.";
/// The most characters of a report that are handed to the agent.
const REPORT_LIMIT: usize = 20_000;
/// Shown on a helper that waits for a free place.
const WAITS: &str = "waits until another helper agent is done";
/// Said once when the engine does not take the tool.
const NO_TOOL: &str = "The engine did not take the tool that lets the agent start helper agents itself. /agent <name> <task> still works.";

/// A helper agent at work, or waiting for a free place.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Run {
    /// The step that shows it in the conversation.
    step: String,
    pub(crate) name: String,
    task: String,
    /// Its instructions.
    text: String,
    /// The engine's request this run answers; none when the user started it.
    call: Option<Value>,
    thread: Option<String>,
    turn: Option<String>,
    /// Its conversation was asked for.
    started: bool,
    stopped: bool,
    /// The turn that called for it is over: nobody waits for its report.
    orphan: bool,
    steps: usize,
    /// Its newest answer; the last one is its report.
    last: String,
    tokens: u64,
    problem: Option<String>,
    /// The change it announced last, for the question whether it may make it.
    change: Option<(String, Vec<FileChange>)>,
}

/// Everything the session knows about helper agents.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Helping {
    pub(crate) runs: Vec<Run>,
    /// Reports of helpers the user ran, for the agent's next message.
    reports: Vec<String>,
    /// Conversations of helpers that are done; what the engine still says about them is ignored.
    gone: Vec<String>,
    /// A helper the user started keeps the session busy.
    own: bool,
    /// The conversation was asked for with the tool.
    pub(crate) tool: bool,
    /// The engine did not take the tool.
    pub(crate) refused: bool,
    count: u64,
    tokens: u64,
}

/// How a helper's work ended.
enum Ended {
    Done(String),
    Stopped,
    Failed(String),
}

impl Ended {
    /// What the tool answers the agent.
    fn answer(&self) -> Value {
        match self {
            Ended::Done(report) => tool_answer(&clip_end(report, REPORT_LIMIT), true),
            Ended::Stopped => tool_answer("The helper agent was stopped before it was done.", false),
            Ended::Failed(reason) => tool_answer(&format!("The helper agent failed: {reason}"), false),
        }
    }
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

/// What a tool that Triton Code answers itself returned.
fn tool_answer(text: &str, success: bool) -> Value {
    json!({ "contentItems": [{ "type": "inputText", "text": text }], "success": success })
}

/// True for the items that are something a helper does.
fn is_step(item: &Value) -> bool {
    matches!(text(item, "type"), "commandExecution" | "fileChange" | "mcpToolCall" | "webSearch")
}

fn new_run(step: &str, helper: &Helper, task: &str, call: Option<Value>) -> Run {
    Run {
        step: step.to_string(),
        name: helper.name.clone(),
        task: task.to_string(),
        text: helper.text.clone(),
        call,
        thread: None,
        turn: None,
        started: false,
        stopped: false,
        orphan: false,
        steps: 0,
        last: String::new(),
        tokens: 0,
        problem: None,
        change: None,
    }
}

impl Session {
    /// /agents: the helper agents the plugins bring.
    pub(crate) fn agents_command(&mut self) {
        let text = self.customs.agents_text();
        self.say(&text);
    }

    /// /agent with nothing after it.
    pub(crate) fn agent_usage(&mut self) {
        self.say(USAGE);
    }

    /// /agent <name> <task>: run a helper. The session is busy until it reports.
    pub(crate) fn agent_line(&mut self, link: &mut dyn Link, line: &str, arg: &str) {
        self.log.user(line);
        let (name, task) = arg.split_once(char::is_whitespace).map_or((arg, ""), |(name, task)| (name, task.trim()));
        if task.is_empty() {
            return self.say(USAGE);
        }
        let helper = match self.customs.helper(name) {
            Ok(helper) => helper.clone(),
            Err(reason) => return self.say(&reason),
        };
        self.help.count += 1;
        let step = format!("helper-{}", self.help.count);
        self.log.call(Step::new(&step, Act::Agent { name: helper.name.clone() }, task));
        self.help.runs.push(new_run(&step, &helper, task, None));
        (self.busy, self.help.own) = (true, true);
        self.pump(link);
    }

    /// The tool the conversation is given so the agent can start helpers; none when there are no helpers.
    pub(crate) fn helper_tool(&self) -> Option<Value> {
        let names = self.customs.call_names();
        if names.is_empty() {
            return None;
        }
        let about: Vec<String> = names.iter().zip(&self.customs.helpers).map(|(name, helper)| format!("{name}: {}", helper.about)).collect();
        let schema = json!({
            "type": "object",
            "properties": {
                "agent": { "type": "string", "enum": names, "description": "The helper agent's name." },
                "task": { "type": "string", "description": "What it is to do, with everything it needs to know." },
            },
            "required": ["agent", "task"],
            "additionalProperties": false,
        });
        let description = format!("{TOOL_ABOUT}\nThe helper agents:\n{}", about.join("\n"));
        Some(json!({ "type": "function", "name": TOOL, "description": description, "inputSchema": schema }))
    }

    /// The engine did not open a conversation that was asked for with the tool: ask again without it.
    pub(crate) fn without_tool(&mut self, link: &mut dyn Link) {
        self.help.refused = true;
        self.note(NO_TOOL);
        self.fresh(link);
    }

    /// The engine asks something and waits: a call of Triton Code's own tool,
    /// or a question for the user, which names the helper when a helper asks.
    pub(crate) fn asked(&mut self, link: &mut dyn Link, id: Value, method: &str, params: &Value) {
        if method == "item/tool/call" {
            return self.tool_called(link, id, params);
        }
        if self.is_gone(params) {
            return link.reply(&id, refusal(method));
        }
        let before = self.asks.len();
        self.put_question(link, id, method, params);
        let name = self.run_of(params).map(|index| self.help.runs[index].name.clone());
        let grew = self.asks.len() > before;
        if let Some((name, ask)) = name.zip(self.asks.back_mut().filter(|_| grew)) {
            super::asks::name_card(&mut ask.card, &name);
        }
    }

    /// The agent called the tool: start the helper it names, or say why not.
    fn tool_called(&mut self, link: &mut dyn Link, id: Value, params: &Value) {
        let (given, tool) = (&params["arguments"], text(params, "tool"));
        let (name, task) = (text(given, "agent"), text(given, "task").trim());
        if tool != TOOL {
            return link.reply(&id, tool_answer(&format!("Triton Code has no tool named {tool}."), false));
        }
        if task.is_empty() {
            return link.reply(&id, tool_answer("Give the helper agent a task.", false));
        }
        let helper = match self.customs.helper(name) {
            Ok(helper) => helper.clone(),
            Err(reason) => {
                let why = format!("{reason} The helper agents are: {}.", self.customs.call_names().join(", "));
                return link.reply(&id, tool_answer(&why, false));
            }
        };
        self.help.runs.push(new_run(text(params, "callId"), &helper, task, Some(id)));
        self.pump(link);
    }

    /// Open a conversation for each helper that waits, while fewer than three are at work.
    fn pump(&mut self, link: &mut dyn Link) {
        let (cwd, mode) = (self.setup.cwd.clone(), self.mode);
        let mut working = self.help.runs.iter().filter(|run| run.started).count();
        for run in self.help.runs.iter_mut().filter(|run| !run.started && !run.stopped) {
            if working >= LIMIT {
                self.log.change(&run.step, |shown| shown.progress = WAITS.to_string());
                continue;
            }
            let mut params = thread_start(&cwd, mode, &format!("{INSTRUCTIONS}\n\n{}", run.text));
            params["ephemeral"] = json!(true);
            self.sent.insert(link.request("thread/start", params), Sent::Helper { step: run.step.clone(), turn: false });
            self.log.change(&run.step, |shown| shown.progress.clear());
            (run.started, working) = (true, working + 1);
        }
    }

    /// The engine answered a request made for a helper: the one that opens its
    /// conversation, or (`turn`) one about its turn, where only a refusal matters.
    pub(crate) fn helper_answered(&mut self, link: &mut dyn Link, step: &str, turn: bool, outcome: Result<Value, String>) {
        let Some(index) = self.help.runs.iter().position(|run| run.step == step) else { return };
        match outcome {
            Err(reason) => self.end_run(link, index, Ended::Failed(reason)),
            Ok(_) if turn => {}
            Ok(result) => self.helper_opened(link, index, &result),
        }
    }

    /// A helper's conversation is open: give it its task, in the mode the session is in.
    fn helper_opened(&mut self, link: &mut dyn Link, index: usize, result: &Value) {
        if self.help.runs[index].stopped {
            return self.end_run(link, index, Ended::Stopped);
        }
        let Some(thread) = result["thread"]["id"].as_str() else {
            return self.end_run(link, index, Ended::Failed("the engine opened no conversation".to_string()));
        };
        let run = &mut self.help.runs[index];
        run.thread = Some(thread.to_string());
        let mut params = turn_start(thread, &run.task, self.mode, &self.model);
        // A helper answers with a report, also in plan mode, where it can only read.
        params["collaborationMode"]["mode"] = json!("default");
        self.sent.insert(link.request("turn/start", params), Sent::Helper { step: run.step.clone(), turn: true });
    }

    /// The helper whose conversation a notice or a question is about.
    pub(crate) fn run_of(&self, params: &Value) -> Option<usize> {
        let thread = params["threadId"].as_str()?;
        self.help.runs.iter().position(|run| run.thread.as_deref() == Some(thread))
    }

    /// True for a notice about the conversation of a helper that is done.
    pub(crate) fn is_gone(&self, params: &Value) -> bool {
        params["threadId"].as_str().is_some_and(|thread| self.help.gone.iter().any(|gone| gone == thread))
    }

    /// The engine reports something about a helper's conversation. None of it goes into the user's conversation as it is.
    pub(crate) fn helper_noticed(&mut self, link: &mut dyn Link, index: usize, method: &str, params: &Value) {
        let (item, run) = (&params["item"], &mut self.help.runs[index]);
        match method {
            "turn/started" => {
                run.turn = params["turn"]["id"].as_str().map(str::to_string);
                if run.stopped {
                    self.interrupt_run(link, index);
                }
            }
            "item/started" if is_step(item) => self.run_stepped(index, item),
            "item/completed" if item["type"] == "agentMessage" => run.last = text(item, "text").trim().to_string(),
            "thread/tokenUsage/updated" => run.tokens = params["tokenUsage"]["total"]["totalTokens"].as_u64().unwrap_or(run.tokens),
            "error" if params["willRetry"] != true => run.problem = Some(text(&params["error"], "message").to_string()),
            "turn/completed" => self.run_turn_ended(link, index, &params["turn"]),
            _ => {}
        }
    }

    /// A helper started a step: count it, and keep a change for the question about it.
    fn run_stepped(&mut self, index: usize, item: &Value) {
        let run = &mut self.help.runs[index];
        run.steps += 1;
        if item["type"] == "fileChange" {
            run.change = Some((text(item, "id").to_string(), changes(item)));
        }
        let progress = count(run.steps, "step");
        self.log.change(&run.step, |shown| shown.progress = progress);
    }

    fn run_turn_ended(&mut self, link: &mut dyn Link, index: usize, turn: &Value) {
        let run = &self.help.runs[index];
        let ended = match text(turn, "status") {
            "completed" if run.last.is_empty() => Ended::Done("It gave no answer.".to_string()),
            "completed" => Ended::Done(run.last.clone()),
            "interrupted" => Ended::Stopped,
            _ => {
                let stated = turn["error"]["message"].as_str().map(str::to_string);
                Ended::Failed(stated.or(run.problem.clone()).unwrap_or_else(|| "the engine gave no reason".to_string()))
            }
        };
        self.end_run(link, index, ended);
    }

    /// A helper is done: its report goes to whoever started it, the next one that waits starts,
    /// and a session that was busy with the user's own helper is free again.
    fn end_run(&mut self, link: &mut dyn Link, index: usize, ended: Ended) {
        let run = self.help.runs.remove(index);
        self.help.tokens += run.tokens;
        self.help.gone.extend(run.thread.clone());
        match (&run.call, run.orphan) {
            (_, true) => {}
            (Some(id), false) => link.reply(id, ended.answer()),
            (None, false) => self.report_run(&run, &ended),
        }
        self.pump(link);
        if self.help.own && !self.help.runs.iter().any(|run| run.call.is_none()) {
            (self.help.own, self.busy) = (false, false);
            self.asks.clear();
            self.release(link);
        }
    }

    /// Show how the helper the user started ended; its report is kept for the agent's next message.
    fn report_run(&mut self, run: &Run, ended: &Ended) {
        let steps = count(run.steps, "step");
        match ended {
            Ended::Done(report) => {
                self.log.result(&run.step, Outcome { text: format!("done, {steps}"), failed: false });
                self.log.answer(report);
                let report = clip_end(report, REPORT_LIMIT);
                self.help.reports.push(format!("The user ran the helper agent {} with the task: {}\nIts report:\n{report}", run.name, run.task));
            }
            Ended::Stopped => {
                self.log.change(&run.step, |shown| shown.dead = true);
            }
            Ended::Failed(reason) => {
                self.log.result(&run.step, Outcome { text: reason.clone(), failed: true });
            }
        }
    }

    /// Stop the helpers: all of them, or only those the agent started. Nobody
    /// waits for the report of one the agent started. True when there was one to stop.
    pub(crate) fn halt_runs(&mut self, link: &mut dyn Link, all: bool) -> bool {
        let mut any = false;
        for index in (0..self.help.runs.len()).rev() {
            let run = &mut self.help.runs[index];
            if !all && run.call.is_none() {
                continue;
            }
            (run.stopped, run.orphan, any) = (true, run.call.is_some(), true);
            if run.started { self.interrupt_run(link, index) } else { self.end_run(link, index, Ended::Stopped) }
        }
        any
    }

    /// Stop a helper's turn, once the engine has said which turn it is.
    fn interrupt_run(&mut self, link: &mut dyn Link, index: usize) {
        let run = &self.help.runs[index];
        let Some((thread, turn)) = run.thread.as_ref().zip(run.turn.as_ref()) else { return };
        let asked = link.request("turn/interrupt", json!({ "threadId": thread, "turnId": turn }));
        self.sent.insert(asked, Sent::Helper { step: run.step.clone(), turn: true });
    }

    /// The engine is gone, or a fresh conversation starts: no helper is at work and no report waits.
    /// What the engine still says about their conversations is ignored.
    pub(crate) fn forget_runs(&mut self) {
        let threads: Vec<String> = self.help.runs.drain(..).filter_map(|run| run.thread).collect();
        self.help.gone.extend(threads);
        self.help.reports.clear();
        self.help.own = false;
    }

    /// A message for the agent, with the reports of the helpers the user ran since the last one before it.
    pub(crate) fn with_reports(&mut self, text: &str) -> String {
        if self.help.reports.is_empty() {
            return text.to_string();
        }
        format!("{}\n\n{text}", std::mem::take(&mut self.help.reports).join("\n\n"))
    }

    /// The files of the change a helper announced under this id.
    pub(crate) fn run_changes(&self, id: &str) -> Vec<FileChange> {
        let of = |run: &Run| run.change.as_ref().filter(|(change, _)| change == id).map(|(_, files)| files.clone());
        self.help.runs.iter().find_map(of).unwrap_or_default()
    }

    /// /usage: the tokens of the conversation, and of the helpers that are done.
    pub(crate) fn usage(&self) -> String {
        usage_text(self.feed.tokens, self.feed.context, self.help.tokens)
    }
}
