//! The questions waiting for the user: approvals the engine asks for, the
//! agent's own questions, and a plan that is ready. One is shown at a time.

use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};

use super::fill::Filling;
use super::helpers::tool_answer;
use super::{Session, shell_command};
use crate::approval::{Answer, Card, change_card, command_card, decision_reply, plan_card, quiz_card, tool_reply};
use crate::ask::{self, Quiz};
use crate::protocol::{Link, refusal};
use crate::transcript::{Act, FileChange, Item, PlanState, Quiet, Step};

/// What is answered, and how the answer goes back.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Wanted {
    /// A decision about the step with this id, answered to the engine's request.
    Decision { id: Value, item: String },
    /// Questions the card holds, answered to the engine's request; `item` is their step, and `own` says
    /// they came from Triton Code's tool, not the engine's.
    Questions { id: Value, item: String, own: bool },
    /// A decision about a tool of an MCP server, answered to the engine's request; `item` is its step.
    Tool { id: Value, item: String },
    /// A form an MCP server sent, at one of its fields.
    Form(Filling),
    /// A yes or a no for an MCP server; `item` is its tool's step, and a yes opens `address` when there is one.
    Agree { id: Value, item: String, address: Option<String> },
    /// Whether to carry out the plan; nothing waits for it in the engine.
    Plan,
    /// A step of going back to an earlier message; nothing waits for it in the engine.
    Rewind(super::rewinding::Rewinding),
}

/// One question for the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// What the dialog shows.
    pub card: Card,
    pub(super) wanted: Wanted,
    /// The agent that asks; none when the conversation does.
    pub(super) owner: Option<u64>,
    /// No other question has this number, so a key or a click meant for one cannot answer another.
    pub(super) serial: u64,
}

/// The number the next question gets; 0 is never one.
static SERIAL: AtomicU64 = AtomicU64::new(1);

impl Ask {
    /// A question of the conversation, until it is said to be an agent's.
    pub(super) fn new(card: Card, wanted: Wanted) -> Ask {
        Ask { card, wanted, owner: None, serial: SERIAL.fetch_add(1, Ordering::Relaxed) }
    }
}

/// What the tool that asks the user says to a conversation that may not use it.
const NOT_HERE: &str = "Only the main conversation can ask the user, and only while a person is at the keyboard.";
/// Stands between a dialog's heading and the name of the helper agent that asks.
const AGENT_MARK: &str = " · agent ";

/// Put the name of the helper agent that asks on its dialog.
pub(super) fn name_card(card: &mut Card, name: &str) {
    card.title = format!("{}{AGENT_MARK}{name}", card.title);
    card.summary = format!("{} (agent {name})", card.summary);
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

impl Session {
    /// The question being asked now.
    pub fn asking(&self) -> Option<&Card> {
        self.asks.front().map(|ask| &ask.card)
    }

    /// The number of the question being asked now.
    pub fn serial(&self) -> Option<u64> {
        self.asks.front().map(|ask| ask.serial)
    }

    /// The engine asks the user something and waits: the question joins those that wait for an answer.
    pub(super) fn put_question(&mut self, link: &mut dyn Link, id: Value, method: &str, params: &Value) {
        let item = text(params, "itemId").to_string();
        let ask = match method {
            "item/commandExecution/requestApproval" => Ask::new(command_card(params), Wanted::Decision { id, item: item.clone() }),
            "item/fileChange/requestApproval" => {
                let card = change_card(&self.changes_of(&item), params, Some(&self.setup.cwd), &self.setup.home);
                Ask::new(card, Wanted::Decision { id, item: item.clone() })
            }
            "item/tool/requestUserInput" => match params["questions"].as_array().and_then(|asked| Quiz::from_engine(asked)) {
                Some(quiz) => Ask::new(quiz_card(quiz), Wanted::Questions { id, item: item.clone(), own: false }),
                None => return link.reply(&id, json!({ "answers": {} })),
            },
            "mcpServer/elicitation/request" => return self.server_asks(link, id, params),
            _ => return self.cannot_show(link, &id, method),
        };
        self.log.asking(&item, true);
        self.asks.push_back(ask);
    }

    /// The agent called the tool that asks the user: show the questions, or say why not.
    pub(super) fn ask_called(&mut self, link: &mut dyn Link, id: Value, params: &Value) {
        if !self.setup.team || self.agent_of(params).is_some() {
            return link.reply(&id, tool_answer(NOT_HERE, false));
        }
        match Quiz::from_tool(&params["arguments"]) {
            Err(why) => link.reply(&id, tool_answer(&why, false)),
            Ok(quiz) => {
                let item = text(params, "callId").to_string();
                self.log.asking(&item, true);
                self.asks.push_back(Ask::new(quiz_card(quiz), Wanted::Questions { id, item, own: true }));
            }
        }
    }

    /// A request Triton has no dialog for is refused, and said so.
    pub(super) fn cannot_show(&mut self, link: &mut dyn Link, id: &Value, method: &str) {
        link.reply(id, refusal(method));
        self.note(&format!("The engine asked for something Triton Code cannot show yet ({method}); it was refused."));
    }

    /// The files of the change with this id, from the step the engine announced.
    fn changes_of(&self, id: &str) -> Vec<FileChange> {
        let files = |step: &Step| match &step.act {
            Act::Change(files) if step.id == id => Some(files.clone()),
            _ => None,
        };
        let found = |item: &Item| match item {
            Item::Step(step) => files(step),
            Item::Work(work) => work.steps.iter().find_map(|quiet| if let Quiet::Step(step) = quiet { files(step) } else { None }),
            _ => None,
        };
        let logs = std::iter::once(&self.log).chain(self.agents.list.iter().map(|agent| &agent.log));
        logs.flat_map(|log| log.entries.iter().rev()).find_map(|entry| found(&entry.item)).unwrap_or_default()
    }

    /// A plan arrived in plan mode: ask whether to carry it out.
    pub(crate) fn ask_plan(&mut self) {
        self.asks.push_back(Ask::new(plan_card(&self.plan.text), Wanted::Plan));
    }

    /// Which answer a typed line picks: its number, or yes; anything else refuses. For a field that is typed, the line is the answer.
    pub(crate) fn answer_line(&mut self, link: &mut dyn Link, line: &str) {
        if self.asking().is_some_and(|card| card.quiz.is_some()) {
            return self.quiz_line(link, line);
        }
        if self.asking().is_some_and(|card| !card.entry.is_empty()) {
            return self.typed_answer(link, line);
        }
        let key = line.trim().to_lowercase();
        match key.parse::<usize>() {
            Ok(number) if number >= 1 => self.answer(link, number - 1),
            _ if key == "y" || key == "yes" => self.answer(link, 0),
            _ => self.refuse(link),
        }
    }

    /// A line typed while questions are open: `/quit` and a shell line still do what they say, anything else answers.
    fn quiz_line(&mut self, link: &mut dyn Link, line: &str) {
        let aside = line.trim() == "/quit" || shell_command(line).filter(|_| self.setup.live).is_some();
        if aside {
            return self.route(link, line);
        }
        self.quiz(link, |quiz| quiz.line(line));
    }

    /// Escape on a dialog: the answer that says no, or leaving the questions.
    pub fn refuse(&mut self, link: &mut dyn Link) {
        match self.asking().map(|card| (card.quiz.is_some(), card.answers.len())) {
            Some((true, _)) => self.leave_questions(link),
            Some((false, count)) => self.answer(link, count.saturating_sub(1)),
            None => {}
        }
    }

    /// A key, a click or a line on the questions being asked; they are sent once `change` says so.
    pub fn quiz(&mut self, link: &mut dyn Link, change: impl FnOnce(&mut Quiz) -> bool) {
        if self.asks.front_mut().and_then(|ask| ask.card.quiz.as_mut()).is_some_and(change) {
            self.send_answers(link);
            self.after_answer(link);
        }
    }

    fn send_answers(&mut self, link: &mut dyn Link) {
        let Some(ask) = self.asks.pop_front() else { return };
        let (Some(quiz), Wanted::Questions { id, item, own }) = (ask.card.quiz, ask.wanted) else { return };
        self.answered_step(&item, Answer::Pick);
        link.reply(&id, if own { tool_answer(&quiz.tool_reply(), true) } else { quiz.engine_reply() });
    }

    /// The user leaves the questions: whoever asked hears so and its turn stops, so the user can say what
    /// they mean. After the tool `ask_user`, messages of teammates wait too.
    fn leave_questions(&mut self, link: &mut dyn Link) {
        let Some(ask) = self.asks.pop_front() else { return };
        let Wanted::Questions { id, item, own } = ask.wanted else { return };
        self.answered_step(&item, Answer::Pick);
        link.reply(&id, if own { tool_answer(ask::DECLINED, false) } else { json!({ "answers": {} }) });
        match ask.owner {
            Some(id) => self.leave_agent(link, id),
            None => drop(self.stop_own(link)),
        }
        if own {
            self.hold_team();
        }
        self.after_answer(link);
    }

    /// Pick the option with this index of the dialog; one that is not there refuses, or on a question does nothing.
    pub fn answer(&mut self, link: &mut dyn Link, choice: usize) {
        if self.asking().is_some_and(|card| card.quiz.is_some()) {
            return self.quiz(link, |quiz| quiz.pick(choice));
        }
        let Some(ask) = self.asks.pop_front() else { return };
        let answer = ask.card.answers.get(choice).copied().unwrap_or(Answer::No);
        match ask.wanted {
            Wanted::Decision { ref id, ref item } => self.decide(link, id, item, &ask.card, answer),
            // Questions were answered above.
            Wanted::Questions { .. } => {}
            Wanted::Tool { ref id, ref item } => self.decide_tool(link, id, item, answer),
            Wanted::Form(filling) => self.fill(link, filling, ask.owner, answer, choice),
            Wanted::Agree { id, item, address } => self.agree(link, (&id, &item), address, answer),
            Wanted::Plan => self.start_plan(link, answer),
            Wanted::Rewind(step) => self.rewind_answer(link, step, answer, choice),
        }
        self.after_answer(link);
    }

    /// An answer was given. An agent's question can be answered when no turn of the conversation runs,
    /// so what waited goes now.
    pub(super) fn after_answer(&mut self, link: &mut dyn Link) {
        if self.asks.is_empty() {
            self.release(link);
        }
        self.team_pump(link);
    }

    /// The step a question was about is answered, in whichever conversation shows it.
    fn answered_step(&mut self, item: &str, answer: Answer) {
        for log in self.logs() {
            log.asking(item, false);
            if answer == Answer::No {
                log.deny(item);
            }
        }
    }

    fn decide(&mut self, link: &mut dyn Link, id: &Value, item: &str, card: &Card, answer: Answer) {
        self.answered_step(item, answer);
        link.reply(id, decision_reply(card, answer).unwrap_or_else(|| json!({ "decision": "cancel" })));
    }

    fn decide_tool(&mut self, link: &mut dyn Link, id: &Value, item: &str, answer: Answer) {
        self.answered_step(item, answer);
        link.reply(id, tool_reply(answer));
    }

    /// The id of the newest step that is a tool of an MCP server, has no result yet, and whose
    /// name ("server.tool") `is` the one looked for; "" when there is none.
    pub(super) fn running_tool(&self, is: impl Fn(&str) -> bool) -> String {
        let running = |step: &Step| step.outcome.is_none() && matches!(&step.act, Act::Tool { name } if is(name.split(' ').next().unwrap_or_default()));
        let found = |item: &Item| match item {
            Item::Step(step) if running(step) => Some(step.id.clone()),
            _ => None,
        };
        self.log.entries.iter().rev().find_map(|entry| found(&entry.item)).unwrap_or_default()
    }

    /// The plan's answer: carry it out in the chosen mode, or go on planning.
    fn start_plan(&mut self, link: &mut dyn Link, answer: Answer) {
        let Answer::Start(mode) = answer else {
            self.log.plan_state(PlanState::Refused);
            return self.release(link);
        };
        self.log.plan_state(PlanState::Approved);
        self.set_mode(mode);
        self.send(link, "The plan is approved. Carry it out.", "The plan is approved. Carry it out.");
    }
}
