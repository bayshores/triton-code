//! Teams, carried out. The lead is the user's own conversation; a teammate is a
//! conversation of its own in the same engine that stays open. A message goes
//! to a conversation as a call and its result, so none of it counts as the
//! user's words, followed by a turn that starts it or joins the running one.

use serde_json::{Value, json};

use super::helpers::{LIMIT, is_step, tool_answer};
use super::{Effect, INSTRUCTIONS, Sent, Session};
use crate::custom::Helper;
use crate::feed::{FeedState, feed};
use crate::levels::{self, Pick, Wish};
use crate::protocol::{Link, thread_start, turn_start};
use crate::report::export_text;
use crate::team::{self, Row, State};
use crate::theme::Tone;
use crate::transcript::Transcript;

/// The first message of a teammate: its task is in its instructions.
const GIVEN: &str = "Do the task in your instructions.";
/// Names a delivery when the engine refuses it.
const DELIVERING: &str = "Delivering a team message";
/// How `/tell` is used.
const TELL_USAGE: &str = "/tell <name> <message>   write to a teammate";
/// How `/team stop` is used.
const STOP_USAGE: &str = "/team stop <name>   end a teammate";

/// Something that waits to be given to a teammate.
enum Post {
    /// Its task, which is in its instructions.
    Task,
    /// A message from the lead or another teammate.
    Letter { from: String, words: String },
    /// What the user wrote to it.
    Words(String),
}

/// A teammate.
struct Mate {
    id: u64,
    name: String,
    /// The model and effort it works with.
    pick: Pick,
    /// The engine's request that waits to hear that it started.
    call: Option<Value>,
    thread: Option<String>,
    /// A turn was asked for and has not ended.
    working: bool,
    /// The turn is to be stopped: the user pressed Escape.
    stopped: bool,
    /// The newest answer of its turn.
    last: String,
    problem: Option<String>,
    steps: usize,
    post: Vec<Post>,
    /// What the user wrote to it that the lead has not heard of.
    told: Vec<String>,
    /// Its own conversation, for `/team <name>`.
    log: Transcript,
    feed: FeedState,
}

/// Everything the session knows about its teammates.
#[derive(Default)]
pub(crate) struct Team {
    mates: Vec<Mate>,
    /// Messages for the lead that wait: who from, and what.
    post: Vec<(String, String)>,
    /// Turns that messages started since the user last wrote.
    turns: u32,
    /// The user stopped the work: messages wait until the user writes.
    held: bool,
    /// It was said that too many turns started without the user.
    paused: bool,
    /// The lead's conversation is being summarized: nothing is added to it.
    pub(super) compacting: bool,
    /// How many teammates and how many delivered messages there were, for names the engine has not seen.
    count: u64,
    letters: u64,
    /// The tokens of the teammates that are gone.
    tokens: u64,
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

fn no_tool(tool: &str) -> Value {
    tool_answer(&format!("Triton Code has no tool named {tool}."), false)
}

impl Session {
    /// The tools the user's conversation is given: one that starts helpers, and with a person at the keyboard those of a team.
    pub(crate) fn own_tools(&self) -> Vec<Value> {
        if self.help.refused {
            return Vec::new();
        }
        let mut tools: Vec<Value> = self.helper_tool().into_iter().collect();
        if self.setup.team {
            tools.extend(team::lead_tools(&self.customs.call_names()));
        }
        tools
    }

    /// True while the conversation or a teammate works: there is something Escape stops.
    pub fn working(&self) -> bool {
        self.busy || self.team_counts().0 > 0
    }

    /// How many teammates work (one that is starting counts), and how many are idle.
    pub(crate) fn team_counts(&self) -> (usize, usize) {
        let working = self.team.mates.iter().filter(|mate| mate.working || mate.thread.is_none()).count();
        (working, self.team.mates.len() - working)
    }

    pub(super) fn mates_working(&self) -> usize {
        self.team.mates.iter().filter(|mate| mate.working).count()
    }

    /// A teammate's conversation, for the view that shows it.
    pub fn teammate_log(&self, name: &str) -> Option<&Transcript> {
        self.team.mates.iter().find(|mate| mate.name == name).map(|mate| &mate.log)
    }

    /// The conversation and every teammate's: a question is about a step in one of them.
    pub(super) fn logs(&mut self) -> impl Iterator<Item = &mut Transcript> {
        std::iter::once(&mut self.log).chain(self.team.mates.iter_mut().map(|mate| &mut mate.log))
    }

    pub(super) fn mate_logs(&self) -> impl Iterator<Item = &Transcript> {
        self.team.mates.iter().map(|mate| &mate.log)
    }

    /// The teammate whose conversation a notice or a question is about.
    pub(super) fn mate_of(&self, params: &Value) -> Option<usize> {
        let thread = params["threadId"].as_str()?;
        self.team.mates.iter().position(|mate| mate.thread.as_deref() == Some(thread))
    }

    /// The tokens teammates have used.
    pub(super) fn team_tokens(&self) -> u64 {
        self.team.tokens + self.team.mates.iter().map(|mate| mate.feed.tokens).sum::<u64>()
    }

    /// The question just added is a teammate's: its dialog and its step say so. Returns the teammate's name.
    pub(super) fn mate_asks(&mut self, params: &Value) -> Option<String> {
        let index = self.mate_of(params)?;
        let mate = &mut self.team.mates[index];
        mate.log.asking(text(params, "itemId"), true);
        Some(mate.name.clone())
    }

    /// The agent called a tool of a team.
    pub(super) fn team_called(&mut self, link: &mut dyn Link, id: Value, params: &Value) {
        if !self.setup.team {
            return link.reply(&id, tool_answer(team::NOT_HERE, false));
        }
        let (mate, given) = (self.mate_of(params), &params["arguments"]);
        let lead = mate.is_none() && self.run_of(params).is_none();
        match text(params, "tool") {
            team::SEND if lead || mate.is_some() => self.send_called(link, &id, mate, given),
            team::START if lead => self.start_called(link, id, given),
            team::STOP if lead => self.stop_called(link, &id, given),
            tool => link.reply(&id, no_tool(tool)),
        }
    }

    fn start_called(&mut self, link: &mut dyn Link, id: Value, given: &Value) {
        match self.new_mate(given) {
            Err(why) => link.reply(&id, tool_answer(&why, false)),
            Ok((mate, instructions)) => {
                let mut params = thread_start(&self.setup.cwd, self.mode, &instructions);
                params["ephemeral"] = json!(true);
                params["dynamicTools"] = json!([team::send_tool()]);
                self.sent.insert(link.request("thread/start", params), Sent::Mate { id: mate.id, turn: false });
                self.team.mates.push(Mate { call: Some(id), ..mate });
            }
        }
    }

    /// The teammate a call asks for and its instructions, or why it cannot be started.
    fn new_mate(&mut self, given: &Value) -> Result<(Mate, String), String> {
        let there: Vec<&str> = self.team.mates.iter().map(|mate| mate.name.as_str()).collect();
        let name = team::name_for(text(given, "name"), &there)?;
        let task = text(given, "task").trim();
        if task.is_empty() {
            return Err("Not started: give the teammate a task.".to_string());
        }
        let (helper, pick) = self.mate_kind(given)?;
        let instructions = team::instructions(INSTRUCTIONS, helper.as_deref(), &name, task);
        let mut log = Transcript::new(self.setup.collapse);
        (log.model, log.now) = (pick.model.clone(), self.log.now);
        log.note(&format!("Task: {task}"), Some(Tone::Grey), false);
        self.team.count += 1;
        let (id, feed) = (self.team.count, FeedState::default());
        let (post, told, last) = (Vec::new(), Vec::new(), String::new());
        let mate = Mate { id, name, pick, call: None, thread: None, working: false, stopped: false, last, problem: None, steps: 0, post, told, log, feed };
        Ok((mate, instructions))
    }

    /// The helper's instructions a teammate also gets, when one is asked for, and the model and effort it works with.
    fn mate_kind(&self, given: &Value) -> Result<(Option<String>, Pick), String> {
        let named = Some(text(given, "agent")).filter(|name| !name.is_empty());
        let known = || self.customs.call_names().join(", ");
        let unknown = |reason: String| format!("Not started: {reason} The helper agents are: {}.", known());
        let helper = named.map(|name| self.customs.helper(name).map_err(unknown)).transpose()?;
        let wanted = Wish { model: given["model"].as_str(), effort: given["effort"].as_str() };
        let file = helper.map_or_else(Wish::default, Helper::wish);
        let pick = levels::pick(wanted, file, &self.model, self.effort.as_deref()).map_err(|why| format!("Not started: {why}"))?;
        Ok((helper.map(|helper| helper.text.clone()), pick))
    }

    /// The engine answered a request made for a teammate: the one that opens its conversation, or (`turn`) one that starts its turn.
    pub(super) fn mate_answered(&mut self, link: &mut dyn Link, id: u64, turn: bool, outcome: Result<Value, String>) {
        let Some(index) = self.team.mates.iter().position(|mate| mate.id == id) else {
            // It was stopped while its conversation was opened.
            self.help.gone.extend(outcome.ok().and_then(|result| result["thread"]["id"].as_str().map(str::to_string)));
            return;
        };
        match (turn, outcome) {
            (true, Ok(_)) => {}
            (true, Err(reason)) => self.mate_turn_ended(link, index, "failed", Some(reason)),
            (false, outcome) => self.mate_opened(link, index, outcome),
        }
    }

    fn mate_opened(&mut self, link: &mut dyn Link, index: usize, outcome: Result<Value, String>) {
        let none = || "the engine opened no conversation".to_string();
        match outcome.and_then(|result| result["thread"]["id"].as_str().map(str::to_string).ok_or_else(none)) {
            Err(reason) => {
                if let Some(call) = self.team.mates.remove(index).call {
                    link.reply(&call, tool_answer(&format!("Not started: {reason}"), false));
                }
            }
            Ok(thread) => {
                let mate = &mut self.team.mates[index];
                mate.thread = Some(thread);
                mate.post.push(Post::Task);
                if let Some(call) = mate.call.take() {
                    link.reply(&call, tool_answer(&team::started(&mate.name), true));
                }
            }
        }
    }

    /// The engine reports something about a teammate's conversation. It goes into that conversation.
    pub(super) fn mate_noticed(&mut self, link: &mut dyn Link, index: usize, method: &str, params: &Value) {
        let now = self.log.now;
        let mate = &mut self.team.mates[index];
        mate.log.now = now;
        feed(method, params, &mut mate.log, &mut mate.feed);
        let item = &params["item"];
        match method {
            "turn/started" => {
                mate.working = true;
                if mate.stopped {
                    self.interrupt_mate(link, index);
                }
            }
            "item/started" if is_step(item) => mate.steps += 1,
            "item/completed" if item["type"] == "agentMessage" => mate.last = text(item, "text").trim().to_string(),
            "error" if params["willRetry"] != true => mate.problem = Some(text(&params["error"], "message").to_string()),
            "turn/completed" => {
                let turn = &params["turn"];
                let reason = turn["error"]["message"].as_str().map(str::to_string);
                self.mate_turn_ended(link, index, text(turn, "status"), reason);
            }
            _ => {}
        }
    }

    /// A teammate's turn is over: the lead hears how, unless the user stopped it.
    fn mate_turn_ended(&mut self, link: &mut dyn Link, index: usize, status: &str, reason: Option<String>) {
        let mate = &mut self.team.mates[index];
        let (last, problem) = (std::mem::take(&mut mate.last), mate.problem.take());
        let words = team::idle_words(status, &last, reason.or(problem).as_deref());
        (mate.working, mate.feed.turn) = (false, None);
        let (name, stopped) = (mate.name.clone(), std::mem::take(&mut mate.stopped));
        self.drop_asks(&name);
        if !stopped {
            self.pass(&name, team::LEAD, &words);
        }
        self.pump(link);
    }

    fn drop_asks(&mut self, name: &str) {
        self.asks.retain(|ask| ask.owner.as_deref() != Some(name));
    }

    fn send_called(&mut self, link: &mut dyn Link, id: &Value, sender: Option<usize>, given: &Value) {
        let words = text(given, "message").trim();
        if words.is_empty() {
            return link.reply(id, tool_answer(team::EMPTY, false));
        }
        let from = sender.map_or_else(|| team::LEAD.to_string(), |index| self.team.mates[index].name.clone());
        let to = text(given, "to").trim().to_lowercase();
        let lead = (from != team::LEAD).then_some(team::LEAD);
        let mates = self.team.mates.iter().map(|mate| mate.name.as_str()).filter(|name| *name != from);
        let others: Vec<&str> = lead.into_iter().chain(mates).collect();
        if !others.contains(&to.as_str()) {
            return link.reply(id, tool_answer(&team::not_sent(&others), false));
        }
        link.reply(id, tool_answer(team::SENT, true));
        self.pass(&from, &to, words);
    }

    /// Put a message on its way, and show it passing.
    fn pass(&mut self, from: &str, to: &str, words: &str) {
        let row = team::passed(from, to, words);
        if from != team::LEAD {
            self.note(&row);
        }
        if to == team::LEAD {
            let words = self.with_told(from, words);
            self.team.post.push((from.to_string(), words));
        } else if let Some(mate) = self.team.mates.iter_mut().find(|mate| mate.name == to) {
            mate.log.note(&row, Some(Tone::Grey), false);
            mate.post.push(Post::Letter { from: from.to_string(), words: words.to_string() });
        }
    }

    /// A message to the lead begins with what the user wrote to its sender: the lead did not see that.
    fn with_told(&mut self, name: &str, words: &str) -> String {
        let mate = self.team.mates.iter_mut().find(|mate| mate.name == name);
        team::with_told(&mate.map(|mate| std::mem::take(&mut mate.told)).unwrap_or_default(), words)
    }

    fn stop_called(&mut self, link: &mut dyn Link, id: &Value, given: &Value) {
        let ended = self.end_mate(link, &text(given, "name").trim().to_lowercase());
        link.reply(id, tool_answer(if ended { team::STOPPED } else { team::NO_SUCH }, ended));
    }

    /// End a teammate for good. False when there is none of that name.
    fn end_mate(&mut self, link: &mut dyn Link, name: &str) -> bool {
        let Some(index) = self.team.mates.iter().position(|mate| mate.name == name) else { return false };
        self.interrupt_mate(link, index);
        let mate = self.team.mates.remove(index);
        self.team.tokens += mate.feed.tokens;
        self.help.gone.extend(mate.thread);
        self.drop_asks(name);
        if let Some(call) = mate.call {
            link.reply(&call, tool_answer("Not started: it was stopped.", false));
        }
        self.pump(link);
        true
    }

    /// Stop a teammate's turn, once the engine has said which turn it is.
    fn interrupt_mate(&mut self, link: &mut dyn Link, index: usize) {
        let mate = &self.team.mates[index];
        let Some((thread, turn)) = mate.thread.clone().zip(mate.feed.turn.clone()) else { return };
        self.interrupt_left(link, &thread, &turn);
    }

    /// Stop a turn of a conversation that may be gone already.
    pub(super) fn interrupt_left(&mut self, link: &mut dyn Link, thread: &str, turn: &str) {
        let asked = link.request("turn/interrupt", json!({ "threadId": thread, "turnId": turn }));
        self.sent.insert(asked, Sent::Team("Stopping a teammate"));
    }

    /// The user left a teammate's question: its turn stops, and the lead hears of it.
    pub(super) fn leave_mate(&mut self, link: &mut dyn Link, name: &str) {
        if let Some(index) = self.team.mates.iter().position(|mate| mate.name == name) {
            self.interrupt_mate(link, index);
        }
    }

    /// Escape: stop what the teammates do now; they stay, and messages wait for the user. True when this stopped something.
    pub(super) fn halt_team(&mut self, link: &mut dyn Link) -> bool {
        let working: Vec<usize> = (0..self.team.mates.len()).filter(|index| self.team.mates[*index].working).collect();
        for &index in &working {
            self.team.mates[index].stopped = true;
            self.interrupt_mate(link, index);
        }
        let waits = !self.team.post.is_empty() || self.team.mates.iter().any(|mate| !mate.post.is_empty() || mate.thread.is_none());
        if working.is_empty() && !waits {
            return false;
        }
        let newly = !std::mem::replace(&mut self.team.held, true);
        if newly {
            self.note(team::TEAM_WAITS);
        }
        newly || !working.is_empty()
    }

    /// A fresh conversation starts: the team ends.
    pub(super) fn end_team(&mut self, link: &mut dyn Link) {
        let names: Vec<String> = self.team.mates.iter().map(|mate| mate.name.clone()).collect();
        for name in names {
            self.end_mate(link, &name);
        }
        self.forget_team();
    }

    /// No team is left, and no message waits.
    pub(super) fn forget_team(&mut self) {
        let count = self.team.count;
        self.team = Team { count, ..Team::default() };
    }

    /// The user wrote something: messages may start turns again.
    pub(super) fn heard(&mut self) {
        (self.team.turns, self.team.held, self.team.paused) = (0, false, false);
    }

    /// Give out what waits, to teammates first, then to the lead.
    pub(super) fn team_pump(&mut self, link: &mut dyn Link) {
        if self.done {
            return;
        }
        for index in 0..self.team.mates.len() {
            self.deliver_to_mate(link, index);
        }
        self.deliver_to_lead(link);
    }

    /// Count a turn that messages start. After twenty without a word from the user, say so once and start none.
    fn counted(&mut self) -> bool {
        if self.team.turns < team::AUTO_TURNS {
            self.team.turns += 1;
            return true;
        }
        if !std::mem::replace(&mut self.team.paused, true) {
            self.note(team::PAUSED);
        }
        false
    }

    /// Give a teammate what waits for it. While it works this joins its turn; an idle one is set to work when a place is free.
    fn deliver_to_mate(&mut self, link: &mut dyn Link, index: usize) {
        let mate = &self.team.mates[index];
        let ready = !self.team.held && !mate.stopped && !mate.post.is_empty();
        let Some(thread) = mate.thread.clone().filter(|_| ready) else { return };
        let (id, working) = (mate.id, mate.working);
        let from_user = mate.post.iter().any(|post| !matches!(post, Post::Letter { .. }));
        if !working && (self.working_agents() >= LIMIT || !(from_user || self.counted())) {
            return;
        }
        let (mut letters, mut said) = (Vec::new(), Vec::new());
        for post in std::mem::take(&mut self.team.mates[index].post) {
            match post {
                Post::Task => said.push(GIVEN.to_string()),
                Post::Letter { from, words } => letters.push((from, words)),
                Post::Words(words) => {
                    self.team.mates[index].told.push(words.clone());
                    said.push(words);
                }
            }
        }
        self.inject(link, &thread, &letters);
        if said.is_empty() {
            said.push(team::ARRIVED.to_string());
        }
        let sent = if working { Sent::Team(DELIVERING) } else { Sent::Mate { id, turn: true } };
        self.mate_turn(link, index, (&thread, &said.join("\n\n")), sent);
    }

    /// Send a teammate's turn. It answers also in plan mode, where it can only read.
    fn mate_turn(&mut self, link: &mut dyn Link, index: usize, (thread, said): (&str, &str), sent: Sent) {
        let word = self.word.done.clone();
        let mate = &mut self.team.mates[index];
        let mut params = turn_start(thread, said, self.mode, &mate.pick.model, mate.pick.effort.as_deref());
        params["collaborationMode"]["mode"] = json!("default");
        (mate.working, mate.feed.word) = (true, word);
        self.sent.insert(link.request("turn/start", params), sent);
    }

    /// True while nothing is added to the user's conversation: the user is asked or has typed something that
    /// goes first, or the engine does something of the user's own.
    fn lead_waits(&self) -> bool {
        let user = !self.asks.is_empty() || !self.waiting.is_empty() || self.shell || self.help.own;
        let engine = self.stopping || self.team.compacting || self.extending() || self.sent.values().any(|sent| *sent == Sent::Threads);
        user || engine || self.team.held
    }

    /// Give the lead the messages that wait: into its running turn, or as the start of a new one.
    fn deliver_to_lead(&mut self, link: &mut dyn Link) {
        let ready = !self.team.post.is_empty() && !self.lead_waits();
        let Some(thread) = self.thread.clone().filter(|_| ready) else { return };
        if !self.busy && !self.counted() {
            return;
        }
        let letters = std::mem::take(&mut self.team.post);
        self.inject(link, &thread, &letters);
        if !self.busy {
            return self.start_turn(link, team::ARRIVED);
        }
        let effort = levels::sent(&self.model, self.effort.as_deref());
        let params = turn_start(&thread, team::ARRIVED, self.mode, &self.model, effort);
        self.sent.insert(link.request("turn/start", params), Sent::Team(DELIVERING));
    }

    /// Add messages to a conversation, each as a call of a tool and its result.
    fn inject(&mut self, link: &mut dyn Link, thread: &str, letters: &[(String, String)]) {
        if letters.is_empty() {
            return;
        }
        let mut items = Vec::new();
        for (from, words) in letters {
            self.team.letters += 1;
            items.extend(team::letter(from, words, &format!("team-{}-{}", self.log.now, self.team.letters)));
        }
        let asked = link.request("thread/inject_items", json!({ "threadId": thread, "items": items }));
        self.sent.insert(asked, Sent::Team(DELIVERING));
    }

    /// /team: the list, one teammate's conversation, or the end of one.
    pub(crate) fn team_command(&mut self, link: &mut dyn Link, arg: &str) {
        if !self.setup.team {
            return self.say(team::UNAVAILABLE);
        }
        let mut words = arg.split_whitespace().map(str::to_lowercase);
        match (words.next().as_deref(), words.next()) {
            (None, _) => {
                let rows: Vec<Row> = self.team.mates.iter().map(|mate| self.row(mate)).collect();
                self.say(&team::list_text(&rows));
            }
            (Some("stop"), None) => self.say(STOP_USAGE),
            (Some("stop"), Some(name)) if self.end_mate(link, &name) => self.say(&format!("Stopped {name}.")),
            (Some("stop"), Some(name)) => self.nobody(&name),
            (Some(name), _) => self.show_mate(name),
        }
    }

    fn row(&self, mate: &Mate) -> Row {
        let asking = self.asks.iter().any(|ask| ask.owner.as_ref() == Some(&mate.name));
        let state = match mate {
            Mate { thread: None, .. } => State::Starting,
            _ if asking => State::Asking,
            Mate { working: true, .. } => State::Working,
            _ if mate.post.is_empty() => State::Idle,
            _ if self.team.held || self.team.paused => State::Held,
            _ => State::Queued,
        };
        Row { name: mate.name.clone(), runs_on: mate.pick.words(), state, steps: mate.steps, tokens: mate.feed.tokens }
    }

    fn nobody(&mut self, name: &str) {
        self.say(&format!("No teammate is called {name}."));
    }

    /// Show a teammate's conversation: live where there is a view for it, else as text.
    fn show_mate(&mut self, name: &str) {
        let Some(log) = self.teammate_log(name) else { return self.nobody(name) };
        if self.setup.live {
            return self.effects.push(Effect::Watch(name.to_string()));
        }
        let text = export_text(&log.entries, &self.setup.cwd, &self.setup.home, self.setup.utc_offset);
        self.say(&text);
    }

    /// /tell <name> <message>: the user's own words to a teammate.
    pub(crate) fn tell_command(&mut self, arg: &str) {
        if !self.setup.team {
            return self.say(team::UNAVAILABLE);
        }
        let (name, words) = arg.split_once(char::is_whitespace).map_or((arg, ""), |(name, words)| (name, words.trim()));
        if words.is_empty() {
            return self.say(TELL_USAGE);
        }
        let (name, now) = (name.to_lowercase(), self.log.now);
        let Some(mate) = self.team.mates.iter_mut().find(|mate| mate.name == name) else { return self.nobody(&name) };
        mate.log.now = now;
        mate.log.user(words);
        mate.post.push(Post::Words(words.to_string()));
        self.heard();
    }
}
