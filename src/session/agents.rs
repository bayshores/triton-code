//! The agents of a conversation: helpers and teammates. Each has a
//! conversation of its own that stays, so the user can open it, read it and
//! write to it, also after its task. What the user writes goes as the user's
//! words; what the lead or a teammate writes goes as a call and its result.

use serde_json::{Value, json};

use super::helpers::{LIMIT, is_step};
use super::{Sent, Session};
use crate::feed::{FeedState, feed};
use crate::levels::Pick;
use crate::protocol::{Link, add_folders, turn_start};
use crate::team::{self, Listed, State};
use crate::theme::Tone;
use crate::transcript::{Collapse, Transcript};

/// The first message of a teammate: its task is in its instructions.
const GIVEN: &str = "Do the task in your instructions.";
/// Names a delivery when the engine refuses it.
pub(super) const DELIVERING: &str = "Delivering a team message";

/// Something that waits to be given to an agent.
pub(super) enum Post {
    /// A teammate's task, which is in its instructions.
    Task,
    /// A message from the lead or a teammate.
    Letter { from: String, words: String },
    /// What the user wrote to it.
    Words(String),
}

/// What an agent was started as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    Teammate,
    Helper,
}

/// What the interface shows of an agent whose chat is open.
#[derive(Clone, Copy, Debug)]
pub struct Chat<'a> {
    /// What it is called.
    pub name: &'a str,
    /// What it does now.
    pub state: State,
    /// The model and effort it works with.
    pub pick: &'a Pick,
    /// Its turn's tokens and context.
    pub feed: &'a FeedState,
}

/// Why an agent's turn is to be stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stop {
    /// All work was stopped: nobody hears how the turn ended.
    All,
    /// The user stopped this agent: the lead hears of it with the user's next message.
    One,
}

/// A helper or a teammate.
pub(super) struct Agent {
    pub(super) id: u64,
    /// No other agent has it.
    pub(super) name: String,
    pub(super) role: Role,
    /// The model and effort it works with.
    pub(super) pick: Pick,
    /// The engine's request that waits to hear that a teammate started.
    pub(super) call: Option<Value>,
    pub(super) thread: Option<String>,
    /// The step of the task a helper was started with, until it has reported.
    pub(super) run: Option<String>,
    /// A turn was asked for and has not ended.
    pub(super) working: bool,
    pub(super) stopped: Option<Stop>,
    /// What waits for it stays until the user writes.
    pub(super) held: bool,
    /// The lead or a teammate gave the turn in progress work: the lead hears how it ends.
    owes: bool,
    /// The newest answer of its turn.
    last: String,
    problem: Option<String>,
    pub(super) steps: usize,
    pub(super) post: Vec<Post>,
    /// What the user wrote to it that the lead has not heard of.
    pub(super) told: Vec<String>,
    /// How a helper's last turn ended.
    ended: State,
    /// Its conversation.
    pub(super) log: Transcript,
    pub(super) feed: FeedState,
}

impl Agent {
    fn new(id: u64, name: String, role: Role, pick: Pick, collapse: Collapse) -> Agent {
        let mut log = Transcript::new(collapse);
        log.model = pick.model.clone();
        Agent {
            id,
            name,
            role,
            pick,
            call: None,
            thread: None,
            run: None,
            working: false,
            stopped: None,
            held: false,
            owes: false,
            last: String::new(),
            problem: None,
            steps: 0,
            post: Vec::new(),
            told: Vec::new(),
            ended: State::Done,
            log,
            feed: FeedState::default(),
        }
    }
}

/// Every agent of the conversation.
#[derive(Default)]
pub(crate) struct Agents {
    /// Oldest first.
    pub(super) list: Vec<Agent>,
    /// How many there ever were, so that no number is used twice.
    count: u64,
    /// What the lead hears of with the user's next message: who from, and what.
    pub(super) aside: Vec<(String, String)>,
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

/// What follows the name at the start of the line; none when the line starts otherwise.
fn after_name<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let end = line.char_indices().map(|(at, _)| at).nth(name.chars().count()).unwrap_or(line.len());
    let (start, rest) = line.split_at(end);
    let whole = rest.is_empty() || rest.starts_with(char::is_whitespace);
    (whole && start.to_lowercase() == name.to_lowercase()).then(|| rest.trim())
}

impl Session {
    /// Every helper and teammate, oldest first.
    pub fn agents(&self) -> Vec<Listed> {
        let listed = |agent: &Agent| Listed { id: agent.id, name: agent.name.clone(), state: self.state_of(agent) };
        self.agents.list.iter().map(listed).collect()
    }

    /// An agent's own conversation.
    pub fn agent_log(&self, id: u64) -> Option<&Transcript> {
        self.agents.list.iter().find(|agent| agent.id == id).map(|agent| &agent.log)
    }

    /// What there is to show of an agent besides its conversation.
    pub fn chat(&self, id: u64) -> Option<Chat<'_>> {
        let agent = self.agents.list.iter().find(|agent| agent.id == id)?;
        Some(Chat { name: &agent.name, state: self.state_of(agent), pick: &agent.pick, feed: &agent.feed })
    }

    /// Open or close the result of an item in a chat (none is the main one); false when it has none.
    pub fn toggle(&mut self, chat: Option<u64>, index: usize) -> bool {
        self.log_of(chat).toggle(index)
    }

    /// The conversation of a chat: the main one for none, or for an agent that is gone.
    pub(super) fn log_of(&mut self, chat: Option<u64>) -> &mut Transcript {
        match chat.and_then(|id| self.index_of(id)) {
            Some(index) => &mut self.agents.list[index].log,
            None => &mut self.log,
        }
    }

    /// Group the steps of every conversation the way the view wants them.
    pub fn set_collapse(&mut self, collapse: Collapse) {
        self.setup.collapse = collapse;
        self.logs().for_each(|log| log.collapse = collapse);
    }

    /// The conversation and every agent's.
    pub(super) fn logs(&mut self) -> impl Iterator<Item = &mut Transcript> {
        std::iter::once(&mut self.log).chain(self.agents.list.iter_mut().map(|agent| &mut agent.log))
    }

    pub(super) fn state_of(&self, agent: &Agent) -> State {
        if self.asks.iter().any(|ask| ask.owner == Some(agent.id)) {
            return State::Asking;
        }
        match agent {
            _ if agent.run.as_deref().is_some_and(|step| self.run_waits(step)) => State::Queued,
            Agent { thread: None, .. } => State::Starting,
            Agent { working: true, .. } => State::Working,
            _ if !agent.post.is_empty() && (agent.held || self.team.paused) => State::Held,
            _ if !agent.post.is_empty() => State::Queued,
            Agent { role: Role::Teammate, .. } => State::Idle,
            _ => agent.ended,
        }
    }

    /// A new agent under this name, numbered when another has it. Returns its place in the list.
    pub(super) fn add_agent(&mut self, name: &str, role: Role, pick: Pick) -> usize {
        let taken = |wanted: &str| self.agents.list.iter().any(|agent| agent.name == wanted);
        let numbered = (2..).map(|number| format!("{name} {number}"));
        let free = std::iter::once(name.to_string()).chain(numbered).find(|wanted| !taken(wanted)).unwrap_or_default();
        self.agents.count += 1;
        let mut agent = Agent::new(self.agents.count, free, role, pick, self.setup.collapse);
        agent.log.now = self.log.now;
        self.agents.list.push(agent);
        self.agents.list.len() - 1
    }

    /// The chat of a helper that is about to run the task shown by `step`; `own` when the user typed the task.
    pub(super) fn add_helper(&mut self, step: &str, name: &str, pick: Pick, (task, own): (&str, bool)) {
        let index = self.add_agent(name, Role::Helper, pick);
        let agent = &mut self.agents.list[index];
        agent.run = Some(step.to_string());
        if own {
            agent.log.user(task);
        } else {
            agent.log.note(&format!("Task: {task}"), Some(Tone::Grey), false);
        }
    }

    /// A helper's task runs in this conversation.
    pub(super) fn helper_began(&mut self, step: &str, thread: &str) {
        let Some(agent) = self.agents.list.iter_mut().find(|agent| agent.run.as_deref() == Some(step)) else { return };
        (agent.thread, agent.working) = (Some(thread.to_string()), true);
        agent.feed.word = self.word.done.clone();
    }

    /// A helper's task is being stopped: nothing more joins its turn, and its questions leave the screen.
    pub(super) fn helper_stopping(&mut self, step: &str) {
        let Some(agent) = self.agents.list.iter_mut().find(|agent| agent.run.as_deref() == Some(step)) else { return };
        agent.stopped = Some(Stop::All);
        let id = agent.id;
        self.drop_asks(id);
    }

    /// A helper's task is over: its chat stays, unless its conversation never opened.
    /// Returns what the user wrote to it that the report is to carry.
    pub(super) fn helper_over(&mut self, step: &str, ended: State) -> Vec<String> {
        let Some(index) = self.agents.list.iter().position(|agent| agent.run.as_deref() == Some(step)) else { return Vec::new() };
        if self.agents.list[index].thread.is_none() {
            let agent = self.agents.list.remove(index);
            if !agent.post.is_empty() {
                self.note(&format!("{} never started, so your message to it was not delivered.", agent.name));
            }
            return Vec::new();
        }
        let agent = &mut self.agents.list[index];
        (agent.run, agent.working, agent.feed.turn, agent.stopped, agent.ended) = (None, false, None, None, ended);
        agent.owes = false;
        let id = agent.id;
        self.drop_asks(id);
        if ended == State::Done {
            return std::mem::take(&mut self.agents.list[index].told);
        }
        self.set_aside(index, "My task ended before I could report.", false);
        Vec::new()
    }

    /// The agent whose conversation a notice or a question is about.
    pub(super) fn agent_of(&self, params: &Value) -> Option<usize> {
        let thread = params["threadId"].as_str()?;
        self.agents.list.iter().position(|agent| agent.thread.as_deref() == Some(thread))
    }

    pub(super) fn index_of(&self, id: u64) -> Option<usize> {
        self.agents.list.iter().position(|agent| agent.id == id)
    }

    /// The agent whose name starts the line, the longest such name, and what follows it.
    pub(super) fn named<'a>(&self, line: &'a str) -> Option<(usize, &'a str)> {
        let found = self.agents.list.iter().enumerate().filter_map(|(index, agent)| after_name(line, &agent.name).map(|rest| (index, rest)));
        found.min_by_key(|(_, rest)| rest.len())
    }

    /// The user writes to an agent. It joins the agent's turn, or starts one.
    pub fn tell_agent(&mut self, link: &mut dyn Link, id: u64, words: &str) {
        let Some(index) = self.index_of(id) else { return };
        self.give_words(index, words);
        self.team_pump(link);
    }

    /// Put the user's words in an agent's chat and on their way; what waited for it goes along.
    pub(super) fn give_words(&mut self, index: usize, words: &str) {
        let now = self.log.now;
        let agent = &mut self.agents.list[index];
        agent.log.now = now;
        agent.log.user(words);
        agent.post.push(Post::Words(words.to_string()));
        agent.held = false;
    }

    /// Stop only this agent: its turn, or what waits for it. False when there was nothing to stop.
    pub fn stop_agent(&mut self, link: &mut dyn Link, id: u64) -> bool {
        let Some(index) = self.index_of(id) else { return false };
        let agent = &mut self.agents.list[index];
        if agent.run.is_none() && !agent.working && agent.thread.is_some() && agent.post.is_empty() {
            return false;
        }
        let waits = !std::mem::replace(&mut agent.held, true) && (agent.thread.is_none() || !agent.post.is_empty());
        if let Some(step) = agent.run.clone() {
            let stopped = self.halt_run(link, &step);
            self.release(link);
            return stopped;
        }
        if !agent.working || agent.stopped.is_some() {
            return waits;
        }
        agent.stopped = Some(Stop::One);
        self.interrupt_agent(link, index);
        true
    }

    /// Stop an agent's turn, once the engine has said which turn it is.
    pub(super) fn interrupt_agent(&mut self, link: &mut dyn Link, index: usize) {
        let agent = &self.agents.list[index];
        let Some((thread, turn)) = agent.thread.clone().zip(agent.feed.turn.clone()) else { return };
        self.interrupt_left(link, &thread, &turn);
    }

    /// Stop a turn of a conversation that may be gone already.
    pub(super) fn interrupt_left(&mut self, link: &mut dyn Link, thread: &str, turn: &str) {
        let asked = link.request("turn/interrupt", json!({ "threadId": thread, "turnId": turn }));
        self.sent.insert(asked, Sent::Team("Stopping an agent"));
    }

    /// The user left an agent's question: its turn stops, and the lead hears of it as of any turn.
    pub(super) fn leave_agent(&mut self, link: &mut dyn Link, id: u64) {
        let Some(index) = self.index_of(id) else { return };
        match self.agents.list[index].run.clone() {
            Some(step) => drop(self.halt_run(link, &step)),
            None => self.interrupt_agent(link, index),
        }
    }

    /// Put what the engine reports about an agent into that agent's chat.
    pub(super) fn feed_agent(&mut self, index: usize, method: &str, params: &Value) {
        let now = self.log.now;
        let agent = &mut self.agents.list[index];
        agent.log.now = now;
        feed(method, params, &mut agent.log, &mut agent.feed);
    }

    /// The engine reports something about an agent that has no task of a helper to report on.
    pub(super) fn agent_noticed(&mut self, link: &mut dyn Link, index: usize, method: &str, params: &Value) {
        self.feed_agent(index, method, params);
        let agent = &mut self.agents.list[index];
        let item = &params["item"];
        match method {
            "turn/started" => {
                agent.working = true;
                if agent.stopped.is_some() {
                    self.interrupt_agent(link, index);
                }
            }
            "item/started" if is_step(item) => agent.steps += 1,
            "item/completed" if item["type"] == "agentMessage" => agent.last = text(item, "text").trim().to_string(),
            "error" if params["willRetry"] != true => agent.problem = Some(text(&params["error"], "message").to_string()),
            "turn/completed" => {
                let turn = &params["turn"];
                let reason = turn["error"]["message"].as_str().map(str::to_string);
                self.agent_turn_ended(link, index, text(turn, "status"), reason);
            }
            _ => {}
        }
    }

    /// An agent's turn is over. The lead hears how at once when it gave the work, else with the user's next message.
    fn agent_turn_ended(&mut self, link: &mut dyn Link, index: usize, status: &str, reason: Option<String>) {
        let agent = &mut self.agents.list[index];
        let (last, problem) = (std::mem::take(&mut agent.last), agent.problem.take());
        let words = team::idle_words(status, &last, reason.or(problem).as_deref());
        (agent.working, agent.feed.turn, agent.ended) = (false, None, State::after(status));
        let (id, name) = (agent.id, agent.name.clone());
        let (stop, owed) = (agent.stopped.take(), std::mem::take(&mut agent.owes));
        self.drop_asks(id);
        match stop {
            Some(Stop::All) => {}
            None if owed => self.pass(&name, team::LEAD, &words),
            _ => self.set_aside(index, &words, owed || !last.is_empty()),
        }
        self.pump(link);
    }

    /// Keep how a turn ended for the user's next message, with what the user wrote. Without
    /// anything the user wrote it is kept only when `worth` telling.
    fn set_aside(&mut self, index: usize, words: &str, worth: bool) {
        let agent = &mut self.agents.list[index];
        let told = std::mem::take(&mut agent.told);
        if told.is_empty() && !worth {
            return;
        }
        let letter = (agent.name.clone(), team::with_told(&told, words));
        self.agents.aside.push(letter);
    }

    /// Add what the lead has not heard of agents to its conversation. Sent right before the user's message.
    pub(super) fn hand_over_aside(&mut self, link: &mut dyn Link) {
        let Some(thread) = self.thread.clone() else { return };
        let letters = std::mem::take(&mut self.agents.aside);
        self.inject(link, &thread, &letters);
    }

    /// The engine answered a request that gave an agent words for a turn; only a refusal matters.
    pub(super) fn turn_answered(&mut self, link: &mut dyn Link, id: u64, (words, starts): (Vec<String>, bool), outcome: Result<Value, String>) {
        let (Err(reason), Some(index)) = (outcome, self.index_of(id)) else { return };
        if !words.is_empty() {
            self.not_delivered(index, &words, &reason);
        } else if !starts {
            return self.fail(DELIVERING, &reason);
        }
        // A refusal does not end a helper's task: its own turn goes on.
        if starts && self.agents.list[index].run.is_none() {
            self.agent_turn_ended(link, index, "failed", Some(reason));
        }
    }

    fn not_delivered(&mut self, index: usize, words: &[String], reason: &str) {
        let agent = &mut self.agents.list[index];
        agent.told.retain(|told| !words.contains(told));
        agent.log.note(&format!("Your message was not delivered: {reason}"), Some(Tone::Bad), false);
        let name = agent.name.clone();
        self.note(&format!("Your message to {name} was not delivered: {reason}"));
    }

    /// Give an agent what waits for it. While it works this joins its turn; an idle one is set to work when a place is free.
    pub(super) fn deliver_to_agent(&mut self, link: &mut dyn Link, index: usize) {
        let agent = &self.agents.list[index];
        let ready = !agent.held && agent.stopped.is_none() && !agent.post.is_empty();
        let Some(thread) = agent.thread.clone().filter(|_| ready) else { return };
        let (id, working) = (agent.id, agent.working);
        let from_user = agent.post.iter().any(|post| !matches!(post, Post::Letter { .. }));
        if !working && (self.working_agents() >= LIMIT || !(from_user || self.counted())) {
            return;
        }
        let (letters, said, words) = self.take_post(index);
        self.inject(link, &thread, &letters);
        let said = if said.is_empty() { team::ARRIVED.to_string() } else { said.join("\n\n") };
        self.agent_turn(link, index, (&thread, &said), Sent::Turn { id, words, starts: !working });
    }

    /// Take what waits for an agent: the letters, what its turn says, and the user's own words among that.
    fn take_post(&mut self, index: usize) -> (Vec<(String, String)>, Vec<String>, Vec<String>) {
        let agent = &mut self.agents.list[index];
        let (mut letters, mut said, mut words) = (Vec::new(), Vec::new(), Vec::new());
        let mut owes = agent.working && agent.owes;
        for post in std::mem::take(&mut agent.post) {
            owes |= !matches!(post, Post::Words(_));
            match post {
                Post::Task => said.push(GIVEN.to_string()),
                Post::Letter { from, words } => letters.push((from, words)),
                Post::Words(typed) => {
                    agent.told.push(typed.clone());
                    words.push(typed.clone());
                    said.push(typed);
                }
            }
        }
        // A helper's task reports by itself.
        agent.owes = owes && agent.run.is_none();
        (letters, said, words)
    }

    /// Send an agent's turn. It answers also in plan mode, where it can only read.
    fn agent_turn(&mut self, link: &mut dyn Link, index: usize, (thread, said): (&str, &str), sent: Sent) {
        let word = self.word.done.clone();
        let agent = &mut self.agents.list[index];
        let mut params = turn_start(thread, said, self.mode, &agent.pick.model, agent.pick.effort.as_deref());
        params["collaborationMode"]["mode"] = json!("default");
        add_folders(&mut params, &self.threads.folders, false);
        self.attach_skill(&mut params, said);
        self.attach_images(&mut params, said);
        let agent = &mut self.agents.list[index];
        (agent.working, agent.feed.word) = (true, word);
        self.sent.insert(link.request("turn/start", params), sent);
    }

    /// The questions of an agent that has nothing to answer to any more leave the screen.
    pub(super) fn drop_asks(&mut self, id: u64) {
        self.asks.retain(|ask| ask.owner != Some(id));
    }

    /// End an agent for good: its turn stops and its chat goes.
    pub(super) fn remove_agent(&mut self, link: &mut dyn Link, index: usize) {
        // A helper's task is stopped where the task is kept.
        if self.agents.list[index].run.is_none() {
            self.interrupt_agent(link, index);
        }
        let agent = self.agents.list.remove(index);
        if agent.role == Role::Teammate {
            self.team.tokens += agent.feed.tokens;
        }
        self.help.gone.extend(agent.thread);
        self.drop_asks(agent.id);
        if let Some(call) = agent.call {
            link.reply(&call, super::helpers::tool_answer("Not started: it was stopped.", false));
        }
        self.pump(link);
    }

    /// The tokens the agents of this kind that are there have used.
    pub(super) fn agent_tokens(&self, role: Role) -> u64 {
        self.agents.list.iter().filter(|agent| agent.role == role).map(|agent| agent.feed.tokens).sum()
    }

    /// A fresh conversation starts: every agent ends, and nothing is left to tell about them.
    pub(super) fn end_agents(&mut self, link: &mut dyn Link) {
        for index in (0..self.agents.list.len()).rev() {
            self.remove_agent(link, index);
        }
        self.forget_agents();
    }

    /// No agent is left, and no message to or from one waits.
    pub(super) fn forget_agents(&mut self) {
        self.agents.list.clear();
        self.agents.aside.clear();
        self.forget_team();
    }
}
