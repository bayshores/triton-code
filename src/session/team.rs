//! Teams, carried out. The lead is the user's own conversation; a teammate is
//! an agent that stays, takes messages and sends them. A message goes to a
//! conversation as a call and its result, so none of it counts as the user's
//! words, followed by a turn that starts it or joins the running one.

use serde_json::{Value, json};

use super::agents::{Agent, DELIVERING, Post, Role, Stop};
use super::helpers::tool_answer;
use super::{Effect, INSTRUCTIONS, Sent, Session};
use crate::ask;
use crate::custom::Helper;
use crate::levels::{self, Pick, Wish};
use crate::protocol::{Link, thread_start, turn_start};
use crate::report::export_text;
use crate::team::{self, Row};
use crate::theme::Tone;
use crate::transcript::Transcript;

/// How `/tell` is used.
const TELL_USAGE: &str = "/tell <name> <message>   write to a helper or a teammate";
/// How `/team stop` is used.
const STOP_USAGE: &str = "/team stop <name>   end a teammate";

/// What the session knows about the team as a whole.
#[derive(Default)]
pub(crate) struct Team {
    /// Messages for the lead that wait: who from, and what.
    post: Vec<(String, String)>,
    /// Turns that messages started since the user last wrote.
    turns: u32,
    /// The user stopped the work: messages for the lead wait until the user writes.
    held: bool,
    /// It was said that too many turns started without the user.
    pub(super) paused: bool,
    /// The lead's conversation is being summarized: nothing is added to it.
    pub(super) compacting: bool,
    /// How many messages were delivered, for names the engine has not seen.
    letters: u64,
    /// The tokens of the teammates that are gone.
    pub(super) tokens: u64,
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

fn no_tool(tool: &str) -> Value {
    tool_answer(&format!("Triton Code has no tool named {tool}."), false)
}

impl Session {
    /// The tools the user's conversation is given: one that starts helpers, and with a person at the keyboard
    /// those of a team and the one that asks.
    pub(crate) fn own_tools(&self) -> Vec<Value> {
        if self.help.refused {
            return Vec::new();
        }
        let mut tools: Vec<Value> = self.helper_tool().into_iter().collect();
        if self.setup.team {
            tools.extend(team::lead_tools(&self.customs.call_names()));
            tools.push(ask::tool());
        }
        tools
    }

    /// True while the conversation or an agent works: there is something Escape stops.
    pub fn working(&self) -> bool {
        let alone = |agent: &Agent| agent.run.is_none() && (agent.working || agent.thread.is_none());
        self.busy || self.agents.list.iter().any(alone)
    }

    fn mates(&self) -> impl Iterator<Item = &Agent> {
        self.agents.list.iter().filter(|agent| agent.role == Role::Teammate)
    }

    /// The place of the teammate of this name in the list of agents.
    fn mate_called(&self, name: &str) -> Option<usize> {
        self.agents.list.iter().position(|agent| agent.role == Role::Teammate && agent.name == name)
    }

    /// How many teammates work (one that is starting counts), and how many are idle.
    pub(crate) fn team_counts(&self) -> (usize, usize) {
        let working = self.mates().filter(|mate| mate.working || mate.thread.is_none()).count();
        (working, self.mates().count() - working)
    }

    /// How many agents work that no helper's task counts.
    pub(super) fn agents_working(&self) -> usize {
        self.agents.list.iter().filter(|agent| agent.working && agent.run.is_none()).count()
    }

    /// An agent's conversation, by its name.
    pub fn teammate_log(&self, name: &str) -> Option<&Transcript> {
        self.agents.list.iter().find(|agent| agent.name == name).map(|agent| &agent.log)
    }

    /// The tokens teammates have used.
    pub(super) fn team_tokens(&self) -> u64 {
        self.team.tokens + self.agent_tokens(Role::Teammate)
    }

    /// The agent called a tool of a team.
    pub(super) fn team_called(&mut self, link: &mut dyn Link, id: Value, params: &Value) {
        if !self.setup.team {
            return link.reply(&id, tool_answer(team::NOT_HERE, false));
        }
        let (from, given) = (self.agent_of(params), &params["arguments"]);
        let lead = from.is_none();
        let mate = from.filter(|index| self.agents.list[*index].role == Role::Teammate);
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
            Ok((index, instructions)) => {
                let mut params = thread_start(&self.setup.cwd, self.mode, &instructions);
                params["ephemeral"] = json!(true);
                params["dynamicTools"] = json!([team::send_tool()]);
                let mate = &mut self.agents.list[index];
                mate.call = Some(id);
                self.sent.insert(link.request("thread/start", params), Sent::Mate { id: mate.id });
            }
        }
    }

    /// Add the teammate a call asks for: its place in the list and its instructions, or why it cannot be started.
    fn new_mate(&mut self, given: &Value) -> Result<(usize, String), String> {
        let there: Vec<&str> = self.mates().map(|mate| mate.name.as_str()).collect();
        let name = team::name_for(text(given, "name"), &there)?;
        if self.named(&name).is_some() {
            return Err(team::NOT_STARTED.to_string());
        }
        let task = text(given, "task").trim();
        if task.is_empty() {
            return Err("Not started: give the teammate a task.".to_string());
        }
        let (helper, pick) = self.mate_kind(given)?;
        let instructions = team::instructions(INSTRUCTIONS, helper.as_deref(), &name, task);
        let index = self.add_agent(&name, Role::Teammate, pick);
        self.agents.list[index].log.note(&format!("Task: {task}"), Some(Tone::Grey), false);
        Ok((index, instructions))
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

    /// The engine answered the request that opens a teammate's conversation.
    pub(super) fn mate_opened(&mut self, link: &mut dyn Link, id: u64, outcome: Result<Value, String>) {
        let Some(index) = self.index_of(id) else {
            // It was stopped while its conversation was opened.
            self.help.gone.extend(outcome.ok().and_then(|result| result["thread"]["id"].as_str().map(str::to_string)));
            return;
        };
        let none = || "the engine opened no conversation".to_string();
        match outcome.and_then(|result| result["thread"]["id"].as_str().map(str::to_string).ok_or_else(none)) {
            Err(reason) => {
                if let Some(call) = self.agents.list.remove(index).call {
                    link.reply(&call, tool_answer(&format!("Not started: {reason}"), false));
                }
            }
            Ok(thread) => {
                let mate = &mut self.agents.list[index];
                mate.thread = Some(thread);
                mate.post.insert(0, Post::Task);
                if let Some(call) = mate.call.take() {
                    link.reply(&call, tool_answer(&team::started(&mate.name), true));
                }
            }
        }
    }

    fn send_called(&mut self, link: &mut dyn Link, id: &Value, sender: Option<usize>, given: &Value) {
        let words = text(given, "message").trim();
        if words.is_empty() {
            return link.reply(id, tool_answer(team::EMPTY, false));
        }
        let from = sender.map_or_else(|| team::LEAD.to_string(), |index| self.agents.list[index].name.clone());
        let to = text(given, "to").trim().to_lowercase();
        let lead = (from != team::LEAD).then_some(team::LEAD);
        let mates = self.mates().map(|mate| mate.name.as_str()).filter(|name| *name != from);
        let others: Vec<&str> = lead.into_iter().chain(mates).collect();
        if !others.contains(&to.as_str()) {
            return link.reply(id, tool_answer(&team::not_sent(&others), false));
        }
        link.reply(id, tool_answer(team::SENT, true));
        self.pass(&from, &to, words);
    }

    /// Put a message on its way, and show it passing.
    pub(super) fn pass(&mut self, from: &str, to: &str, words: &str) {
        let row = team::passed(from, to, words);
        if from != team::LEAD {
            self.note(&row);
        }
        if to == team::LEAD {
            let words = self.with_told(from, words);
            self.team.post.push((from.to_string(), words));
        } else if let Some(index) = self.mate_called(to) {
            let mate = &mut self.agents.list[index];
            mate.log.note(&row, Some(Tone::Grey), false);
            mate.post.push(Post::Letter { from: from.to_string(), words: words.to_string() });
        }
    }

    /// A message to the lead begins with what the user wrote to its sender: the lead did not see that.
    fn with_told(&mut self, name: &str, words: &str) -> String {
        let mate = self.mate_called(name).map(|index| &mut self.agents.list[index]);
        team::with_told(&mate.map(|mate| std::mem::take(&mut mate.told)).unwrap_or_default(), words)
    }

    fn stop_called(&mut self, link: &mut dyn Link, id: &Value, given: &Value) {
        let ended = self.end_mate(link, &text(given, "name").trim().to_lowercase());
        link.reply(id, tool_answer(if ended { team::STOPPED } else { team::NO_SUCH }, ended));
    }

    /// End a teammate for good. False when there is none of that name.
    fn end_mate(&mut self, link: &mut dyn Link, name: &str) -> bool {
        let Some(index) = self.mate_called(name) else { return false };
        self.remove_agent(link, index);
        true
    }

    /// Escape: stop what the agents do now; they stay, and messages wait for the user. True when this stopped something.
    pub(super) fn halt_team(&mut self, link: &mut dyn Link) -> bool {
        let alone = |agent: &Agent| agent.working && agent.run.is_none();
        let working: Vec<usize> = (0..self.agents.list.len()).filter(|index| alone(&self.agents.list[*index])).collect();
        for &index in &working {
            self.agents.list[index].stopped = Some(Stop::All);
            self.interrupt_agent(link, index);
        }
        let starting = |agent: &Agent| !agent.post.is_empty() || (agent.thread.is_none() && agent.run.is_none());
        let waits = !self.team.post.is_empty() || self.agents.list.iter().any(starting);
        if working.is_empty() && !waits {
            return false;
        }
        let newly = self.hold_team();
        newly || !working.is_empty()
    }

    /// What waits for the lead and the agents stays until the user writes. True when it did not already.
    pub(super) fn hold_team(&mut self) -> bool {
        self.agents.list.iter_mut().for_each(|agent| agent.held = true);
        let newly = !std::mem::replace(&mut self.team.held, true);
        if newly && self.mates().next().is_some() {
            self.note(team::TEAM_WAITS);
        }
        newly
    }

    /// No message waits for the lead.
    pub(super) fn forget_team(&mut self) {
        self.team = Team::default();
    }

    /// The user wrote to the lead: messages may start turns again.
    pub(super) fn heard(&mut self) {
        (self.team.turns, self.team.held, self.team.paused) = (0, false, false);
        self.agents.list.iter_mut().for_each(|agent| agent.held = false);
    }

    /// Give out what waits, to the agents first, then to the lead.
    pub(super) fn team_pump(&mut self, link: &mut dyn Link) {
        if self.done {
            return;
        }
        for index in 0..self.agents.list.len() {
            self.deliver_to_agent(link, index);
        }
        self.deliver_to_lead(link);
    }

    /// Count a turn that messages start. After twenty without a word from the user, say so once and start none.
    pub(super) fn counted(&mut self) -> bool {
        if self.team.turns < team::AUTO_TURNS {
            self.team.turns += 1;
            return true;
        }
        if !std::mem::replace(&mut self.team.paused, true) {
            self.note(team::PAUSED);
        }
        false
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
    pub(super) fn inject(&mut self, link: &mut dyn Link, thread: &str, letters: &[(String, String)]) {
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

    /// /team: the list, one agent's conversation, or the end of a teammate.
    pub(crate) fn team_command(&mut self, link: &mut dyn Link, arg: &str) {
        if !self.setup.team {
            return self.say(team::UNAVAILABLE);
        }
        let mut words = arg.split_whitespace().map(str::to_lowercase);
        match (words.next().as_deref(), words.next()) {
            (None, _) => {
                let rows: Vec<Row> = self.mates().map(|mate| self.row(mate)).collect();
                self.say(&team::list_text(&rows));
            }
            (Some("stop"), None) => self.say(STOP_USAGE),
            (Some("stop"), Some(name)) if self.end_mate(link, &name) => self.say(&format!("Stopped {name}.")),
            (Some("stop"), Some(name)) => self.nobody(&name),
            (Some(first), _) => self.show_agent(arg.trim(), first),
        }
    }

    fn row(&self, mate: &Agent) -> Row {
        let state = self.state_of(mate);
        Row { name: mate.name.clone(), runs_on: mate.pick.words(), state, steps: mate.steps, tokens: mate.feed.tokens }
    }

    fn nobody(&mut self, name: &str) {
        self.say(&format!("No teammate is called {name}."));
    }

    /// Show an agent's conversation: live where there is a view for it, else as text.
    fn show_agent(&mut self, line: &str, first: &str) {
        let Some((index, _)) = self.named(line) else { return self.nobody(first) };
        let agent = &self.agents.list[index];
        if self.setup.live {
            let name = agent.name.clone();
            return self.effects.push(Effect::Watch(name));
        }
        let text = export_text(&agent.log.entries, &self.setup.cwd, &self.setup.home, self.setup.utc_offset);
        self.say(&text);
    }

    /// /tell <name> <message>: the user's own words to an agent.
    pub(crate) fn tell_command(&mut self, arg: &str) {
        if !self.setup.team {
            return self.say(team::UNAVAILABLE);
        }
        match self.named(arg) {
            Some((index, words)) if !words.is_empty() => self.give_words(index, words),
            None if arg.split_whitespace().nth(1).is_some() => {
                let name = arg.split_whitespace().next().unwrap_or_default().to_lowercase();
                self.nobody(&name);
            }
            _ => self.say(TELL_USAGE),
        }
    }
}
