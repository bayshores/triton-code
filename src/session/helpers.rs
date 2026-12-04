//! Helper agents, carried out. A helper (the built-in one, or one a plugin
//! brings) does one task in a conversation of its own, in the same engine, and
//! its last answer is its report. The user starts one with `/agent`; the agent
//! starts one with the tool `run_agent`, which Triton Code answers itself.

use serde_json::{Value, json};

use super::agents::Role;
use super::{INSTRUCTIONS, Sent, Session};
use crate::ask;
use crate::custom::Helper;
use crate::levels::{self, LEVELS, Pick, Wish, helper_models, models_line};
use crate::outcome::count;
use crate::paths::clip_end;
use crate::protocol::{Link, add_folders, refusal, thread_start, turn_start};
use crate::report::usage_text;
use crate::team::{self, State, is_tool};
use crate::transcript::{Act, Outcome, Step};

/// How `/agent` is used.
const USAGE: &str = "/agent <name> <task>   run a helper agent on one task\n/agents                list the helper agents";
/// The most helpers and teammates at work at once; more wait for a free place.
pub(super) const LIMIT: usize = 3;
/// The tool the agent starts a helper with.
const TOOL: &str = "run_agent";
/// What the model is told about the tool.
const TOOL_ABOUT: &str = "Start a helper agent. It does one task in a conversation of its own, with its own instructions, and its report comes back \
as this tool's result. It does not see this conversation: put everything it needs to know into the task. A helper cannot start helpers.";
/// The most characters of a report that are handed to the agent.
const REPORT_LIMIT: usize = 20_000;
/// Shown on a helper that waits for a free place.
const WAITS: &str = "waits for a free place";
/// The first message of a helper the agent started: its task is in its instructions.
const GIVEN: &str = "Do the task in your instructions.";
/// Said once when the engine does not take the tool.
const NO_TOOL: &str = "The engine did not take the tools that let the agent start helpers and teammates itself, or ask you to choose. \
/agent <name> <task> still works.";

/// A helper agent at work, or waiting for a free place.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Run {
    /// The step that shows it in the conversation.
    step: String,
    pub(crate) name: String,
    task: String,
    /// Its instructions.
    text: String,
    /// The model and effort it works with.
    pick: Pick,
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
    problem: Option<String>,
}

/// Everything the session knows about helper agents.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Helping {
    pub(crate) runs: Vec<Run>,
    /// Reports of helpers the user ran, to be added to the conversation before the next message.
    pub(super) reports: Vec<Value>,
    /// Conversations of helpers that are done; what the engine still says about them is ignored.
    pub(super) gone: Vec<String>,
    /// A helper the user started keeps the session busy.
    pub(super) own: bool,
    /// The conversation was asked for with the tool.
    pub(crate) tool: bool,
    /// The engine did not take the tool.
    pub(crate) refused: bool,
    count: u64,
    /// The user's background commands (`/bg`); what they printed also goes along with the next message.
    pub(super) jobs: super::jobs::Jobs,
}

/// How a helper's work ended.
enum Ended {
    Done(String),
    Stopped,
    Failed(String),
}

impl Ended {
    /// How the helper's chat shows it.
    fn state(&self) -> State {
        match self {
            Ended::Done(_) => State::Done,
            Ended::Stopped => State::Stopped,
            Ended::Failed(_) => State::Failed,
        }
    }

    /// What the tool answers the agent; `told` is what the user wrote to the helper.
    fn answer(&self, told: &[String]) -> Value {
        match self {
            Ended::Done(report) => tool_answer(&clip_end(&team::with_told(told, report), REPORT_LIMIT), true),
            Ended::Stopped => tool_answer("The helper agent was stopped before it was done.", false),
            Ended::Failed(reason) => tool_answer(&format!("The helper agent failed: {reason}"), false),
        }
    }
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

/// What a tool that Triton Code answers itself returned.
pub(super) fn tool_answer(text: &str, success: bool) -> Value {
    json!({ "contentItems": [{ "type": "inputText", "text": text }], "success": success })
}

/// True for the items that are something a helper or a teammate does.
pub(super) fn is_step(item: &Value) -> bool {
    matches!(text(item, "type"), "commandExecution" | "fileChange" | "mcpToolCall" | "webSearch")
}

/// A report as a call of the tool and its result: none of it counts as the user's words.
fn report_items(call: &str, run: &Run, report: &str) -> [Value; 2] {
    let arguments = json!({ "agent": run.name, "task": run.task }).to_string();
    let output = format!("The user ran the helper agent {}. Its report:\n{}", run.name, clip_end(report, REPORT_LIMIT));
    [
        json!({ "type": "function_call", "name": TOOL, "call_id": call, "arguments": arguments }),
        json!({ "type": "function_call_output", "call_id": call, "output": output }),
    ]
}

/// What the tool is given: the helper's name and task, and, when asked for, its model and effort.
fn tool_schema(names: &[String]) -> Value {
    let model_about = "The helper's model. Leave out unless the user asks for one; it then uses yours.";
    json!({
        "type": "object",
        "properties": {
            "agent": { "type": "string", "enum": names, "description": "The helper agent's name." },
            "task": { "type": "string", "description": "What it is to do, with everything it needs to know." },
            "model": { "type": "string", "enum": helper_models(), "description": model_about },
            "effort": { "type": "string", "enum": LEVELS, "description": "How long the helper thinks. Leave out unless the user asks for one." },
        },
        "required": ["agent", "task"],
        "additionalProperties": false,
    })
}

impl Run {
    /// The instructions of its conversation. A task the agent wrote goes in
    /// here: sent as a message, the engine's reviewer in auto mode would take
    /// it for the user's own words.
    fn instructions(&self) -> String {
        let own = format!("{INSTRUCTIONS}\n\n{}", self.text);
        if self.call.is_none() { own } else { format!("{own}\n\nYour task:\n{}", self.task) }
    }

    /// Its first message: the task the user typed, or a fixed line that points at its instructions.
    fn first_message(&self) -> &str {
        if self.call.is_none() { &self.task } else { GIVEN }
    }
}

fn new_run(step: &str, helper: &Helper, task: &str, pick: Pick, call: Option<Value>) -> Run {
    Run {
        step: step.to_string(),
        name: helper.name.clone(),
        task: task.to_string(),
        text: helper.text.clone(),
        pick,
        call,
        thread: None,
        turn: None,
        started: false,
        stopped: false,
        orphan: false,
        steps: 0,
        last: String::new(),
        problem: None,
    }
}

impl Session {
    /// /agents: the helper agents, and what each would run on.
    pub(crate) fn agents_command(&mut self) {
        let text = self.customs.agents_text(&self.model, self.effort.as_deref());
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
        let chosen = levels::unasked(helper.wish(), &self.model, self.effort.as_deref());
        let mut shown = Step::new(&step, Act::Agent { name: helper.name.clone() }, task);
        shown.runs_on = chosen.words();
        self.log.call(shown);
        self.add_helper(&step, &helper.name, chosen.clone(), (task, true));
        self.help.runs.push(new_run(&step, &helper, task, chosen, None));
        (self.busy, self.help.own) = (true, true);
        self.pump(link);
    }

    /// The tool the conversation is given so the agent can start helpers; none before the helpers are read.
    pub(crate) fn helper_tool(&self) -> Option<Value> {
        let names = self.customs.call_names();
        if names.is_empty() {
            return None;
        }
        let about: Vec<String> = names.iter().zip(&self.customs.helpers).map(|(name, helper)| format!("{name}: {}", helper.about)).collect();
        let description = format!("{TOOL_ABOUT}\nThe helper agents:\n{}\n{}", about.join("\n"), models_line());
        Some(json!({ "type": "function", "name": TOOL, "description": description, "inputSchema": tool_schema(&names) }))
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
        if self.asks.len() > before {
            self.name_asker(params);
        }
    }

    /// The dialog just added names the helper or the teammate that asks, and is its to take along.
    fn name_asker(&mut self, params: &Value) {
        let Some(index) = self.agent_of(params) else { return };
        let agent = &mut self.agents.list[index];
        agent.log.asking(text(params, "itemId"), true);
        let Some(ask) = self.asks.back_mut() else { return };
        super::asks::name_card(&mut ask.card, &agent.name);
        ask.owner = Some(agent.id);
    }

    /// The agent called the tool: start the helper it names, or say why not.
    fn tool_called(&mut self, link: &mut dyn Link, id: Value, params: &Value) {
        if self.is_gone(params) {
            return link.reply(&id, tool_answer("This agent was stopped.", false));
        }
        let tool = text(params, "tool");
        if is_tool(tool) {
            return self.team_called(link, id, params);
        }
        if tool == ask::TOOL {
            return self.ask_called(link, id, params);
        }
        if tool != TOOL || self.agent_of(params).is_some() {
            return link.reply(&id, tool_answer(&format!("Triton Code has no tool named {tool}."), false));
        }
        match self.called_run(params) {
            Err(why) => link.reply(&id, tool_answer(&why, false)),
            Ok(run) => {
                let runs_on = run.pick.words();
                self.log.change(&run.step, |shown| shown.runs_on = runs_on);
                self.add_helper(&run.step, &run.name, run.pick.clone(), (&run.task, false));
                self.help.runs.push(Run { call: Some(id), ..run });
                self.pump(link);
            }
        }
    }

    /// The helper a call of the tool asks for, or why it cannot be started.
    fn called_run(&self, params: &Value) -> Result<Run, String> {
        let given = &params["arguments"];
        let task = text(given, "task").trim();
        if task.is_empty() {
            return Err("Give the helper agent a task.".to_string());
        }
        let known = || self.customs.call_names().join(", ");
        let helper = self.customs.helper(text(given, "agent")).map_err(|reason| format!("{reason} The helper agents are: {}.", known()))?;
        let wanted = Wish { model: given["model"].as_str(), effort: given["effort"].as_str() };
        let chosen = levels::pick(wanted, helper.wish(), &self.model, self.effort.as_deref())?;
        Ok(new_run(text(params, "callId"), helper, task, chosen, None))
    }

    /// How many helpers and teammates are at work.
    pub(super) fn working_agents(&self) -> usize {
        self.help.runs.iter().filter(|run| run.started).count() + self.agents_working()
    }

    /// True while the task shown by `step` waits for a free place.
    pub(super) fn run_waits(&self, step: &str) -> bool {
        self.help.runs.iter().any(|run| run.step == step && !run.started)
    }

    /// Open a conversation for each helper that waits, while fewer than three helpers and teammates are at work.
    pub(super) fn pump(&mut self, link: &mut dyn Link) {
        let (cwd, mode, blind) = (self.setup.cwd.clone(), self.mode, self.blind_models());
        let mut working = self.working_agents();
        for run in self.help.runs.iter_mut().filter(|run| !run.started && !run.stopped) {
            if working >= LIMIT {
                self.log.change(&run.step, |shown| shown.progress = WAITS.to_string());
                continue;
            }
            let mut params = thread_start(&cwd, mode, &run.instructions());
            params["ephemeral"] = json!(true);
            if blind.contains(&run.pick.model) {
                params["config"] = super::pictures::without_tool();
            }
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

    /// A helper's conversation is open: set it to work, in the mode the session is in.
    fn helper_opened(&mut self, link: &mut dyn Link, index: usize, result: &Value) {
        if self.help.runs[index].stopped {
            return self.end_run(link, index, Ended::Stopped);
        }
        let Some(thread) = result["thread"]["id"].as_str() else {
            return self.end_run(link, index, Ended::Failed("the engine opened no conversation".to_string()));
        };
        let run = &mut self.help.runs[index];
        run.thread = Some(thread.to_string());
        let (own, first, step) = (run.call.is_none(), run.first_message().to_string(), run.step.clone());
        let mut params = turn_start(thread, &first, self.mode, &run.pick.model, run.pick.effort.as_deref());
        // A helper answers with a report, also in plan mode, where it can only read.
        params["collaborationMode"]["mode"] = json!("default");
        add_folders(&mut params, &self.threads.folders, false);
        if own {
            self.attach_images(&mut params, &first);
        }
        self.sent.insert(link.request("turn/start", params), Sent::Helper { step: step.clone(), turn: true });
        self.helper_began(&step, thread);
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

    /// The engine reports something about a helper at work on its task. It goes into the helper's own chat.
    pub(crate) fn helper_noticed(&mut self, link: &mut dyn Link, index: usize, method: &str, params: &Value) {
        if let Some(agent) = self.agent_of(params) {
            self.feed_agent(agent, method, params);
        }
        let (item, run) = (&params["item"], &mut self.help.runs[index]);
        match method {
            "turn/started" => {
                run.turn = params["turn"]["id"].as_str().map(str::to_string);
                if run.stopped {
                    self.interrupt_run(link, index);
                }
            }
            "item/started" if is_step(item) => self.run_stepped(index),
            "item/completed" if item["type"] == "agentMessage" => run.last = text(item, "text").trim().to_string(),
            "error" if params["willRetry"] != true => run.problem = Some(text(&params["error"], "message").to_string()),
            "turn/completed" => self.run_turn_ended(link, index, &params["turn"]),
            _ => {}
        }
    }

    /// A helper started a step: count it.
    fn run_stepped(&mut self, index: usize) {
        let run = &mut self.help.runs[index];
        run.steps += 1;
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
        let told = self.helper_over(&run.step, ended.state());
        match (&run.call, run.orphan) {
            (_, true) => {}
            (Some(id), false) => link.reply(id, ended.answer(&told)),
            (None, false) => self.report_run(&run, &ended, &told),
        }
        self.pump(link);
        if self.help.own && !self.help.runs.iter().any(|run| run.call.is_none()) {
            (self.help.own, self.busy) = (false, false);
            self.asks.retain(|ask| ask.owner.is_some());
            self.release(link);
        }
    }

    /// Show how the helper the user started ended; its report is kept for the conversation.
    fn report_run(&mut self, run: &Run, ended: &Ended, told: &[String]) {
        let steps = count(run.steps, "step");
        match ended {
            Ended::Done(report) => {
                self.log.result(&run.step, Outcome { text: format!("done, {steps}"), failed: false });
                self.log.answer(report);
                let call = format!("triton-{}-{}", self.log.now, run.step);
                self.help.reports.extend(report_items(&call, run, &team::with_told(told, report)));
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
            self.end_or_interrupt(link, index);
        }
        any
    }

    /// Stop one helper's task; whoever started it still hears that it was stopped. False when it was stopping already.
    pub(super) fn halt_run(&mut self, link: &mut dyn Link, step: &str) -> bool {
        let Some(index) = self.help.runs.iter().position(|run| run.step == step && !run.stopped) else { return false };
        self.help.runs[index].stopped = true;
        self.end_or_interrupt(link, index);
        true
    }

    /// End a stopped helper that never started, or stop its turn.
    fn end_or_interrupt(&mut self, link: &mut dyn Link, index: usize) {
        let run = &self.help.runs[index];
        if !run.started {
            return self.end_run(link, index, Ended::Stopped);
        }
        let step = run.step.clone();
        self.helper_stopping(&step);
        self.interrupt_run(link, index);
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

    /// Add the reports of the helpers the user ran since the last message to
    /// the conversation. Sent right before the next message; the engine takes a
    /// conversation's requests in order.
    pub(crate) fn hand_over_reports(&mut self, link: &mut dyn Link, thread: &str) {
        if self.help.reports.is_empty() {
            return;
        }
        let items = std::mem::take(&mut self.help.reports);
        let asked = link.request("thread/inject_items", json!({ "threadId": thread, "items": items }));
        self.sent.insert(asked, Sent::Reports);
    }

    /// /usage: the tokens of the conversation, of the helpers, and of the teammates.
    pub(crate) fn usage(&self) -> String {
        usage_text(self.feed.tokens, self.feed.context, self.agent_tokens(Role::Helper), self.team_tokens())
    }
}
