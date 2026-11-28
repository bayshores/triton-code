//! The questions waiting for the user: approvals the engine asks for, the
//! agent's own questions, and a plan that is ready. One is shown at a time.

use serde_json::{Value, json};

use super::Session;
use crate::approval::{Answer, Card, change_card, command_card, decision_reply, plan_card, question_card, question_reply, tool_card, tool_reply};
use crate::protocol::{Link, refusal};
use crate::transcript::{Act, FileChange, Item, PlanState, Quiet, Step};

/// What is answered, and how the answer goes back.
#[derive(Clone, Debug, PartialEq)]
enum Wanted {
    /// A decision about the step with this id, answered to the engine's request.
    Decision { id: Value, item: String },
    /// Questions from the agent, asked one after the other; `picked` holds the answers so far.
    Questions { id: Value, questions: Vec<Value>, picked: Vec<(String, String)> },
    /// A decision about a tool of an MCP server, answered to the engine's request; `item` is its step.
    Tool { id: Value, item: String },
    /// Whether to carry out the plan; nothing waits for it in the engine.
    Plan,
}

/// One question for the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// What the dialog shows.
    pub card: Card,
    wanted: Wanted,
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

impl Session {
    /// The question being asked now.
    pub fn asking(&self) -> Option<&Card> {
        self.asks.front().map(|ask| &ask.card)
    }

    /// The engine asks something and waits.
    pub(crate) fn asked(&mut self, link: &mut dyn Link, id: Value, method: &str, params: &Value) {
        let mut item = text(params, "itemId").to_string();
        let ask = match method {
            "item/commandExecution/requestApproval" => Ask { card: command_card(params), wanted: Wanted::Decision { id, item: item.clone() } },
            "item/fileChange/requestApproval" => {
                let card = change_card(&self.changes_of(&item), params, Some(&self.setup.cwd), &self.setup.home);
                Ask { card, wanted: Wanted::Decision { id, item: item.clone() } }
            }
            "item/tool/requestUserInput" => match questions_ask(id.clone(), params) {
                Some(ask) => ask,
                None => return link.reply(&id, json!({ "answers": {} })),
            },
            "mcpServer/elicitation/request" if params["_meta"]["codex_approval_kind"] == "mcp_tool_call" => {
                item = self.tool_step(&format!("{}.{}", text(params, "serverName"), text(&params["_meta"], "tool_name")));
                Ask { card: tool_card(params), wanted: Wanted::Tool { id, item: item.clone() } }
            }
            _ => return self.cannot_show(link, &id, method),
        };
        self.log.asking(&item, true);
        self.asks.push_back(ask);
    }

    /// A request Triton has no dialog for is refused, and said so.
    fn cannot_show(&mut self, link: &mut dyn Link, id: &Value, method: &str) {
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
        self.log.entries.iter().rev().find_map(|entry| found(&entry.item)).unwrap_or_default()
    }

    /// A plan arrived in plan mode: ask whether to carry it out.
    pub(crate) fn ask_plan(&mut self) {
        self.asks.push_back(Ask { card: plan_card(&self.plan), wanted: Wanted::Plan });
    }

    /// Which answer a typed line picks: its number, or yes; anything else refuses.
    pub(crate) fn answer_line(&mut self, link: &mut dyn Link, line: &str) {
        let key = line.trim().to_lowercase();
        match key.parse::<usize>() {
            Ok(number) if number >= 1 => self.answer(link, number - 1),
            _ if key == "y" || key == "yes" => self.answer(link, 0),
            _ => self.refuse(link),
        }
    }

    /// Escape on a question: the answer that says no.
    pub fn refuse(&mut self, link: &mut dyn Link) {
        let last = self.asking().map(|card| card.answers.len());
        if let Some(count) = last {
            self.answer(link, count.saturating_sub(1));
        }
    }

    /// Pick the option with this index of the question being asked; one that is not there refuses.
    pub fn answer(&mut self, link: &mut dyn Link, choice: usize) {
        let Some(ask) = self.asks.pop_front() else { return };
        let answer = ask.card.answers.get(choice).copied().unwrap_or(Answer::No);
        match ask.wanted {
            Wanted::Decision { ref id, ref item } => self.decide(link, id, item, &ask.card, answer),
            Wanted::Questions { id, questions, picked } => self.pick(link, id, questions, picked, (&ask.card, answer, choice)),
            Wanted::Tool { ref id, ref item } => self.decide_tool(link, id, item, answer),
            Wanted::Plan => self.start_plan(link, answer),
        }
    }

    fn decide(&mut self, link: &mut dyn Link, id: &Value, item: &str, card: &Card, answer: Answer) {
        self.log.asking(item, false);
        if answer == Answer::No {
            self.log.deny(item);
        }
        link.reply(id, decision_reply(card, answer).unwrap_or_else(|| json!({ "decision": "cancel" })));
    }

    fn decide_tool(&mut self, link: &mut dyn Link, id: &Value, item: &str, answer: Answer) {
        self.log.asking(item, false);
        if answer == Answer::No {
            self.log.deny(item);
        }
        link.reply(id, tool_reply(answer));
    }

    /// The id of the newest step that is this tool ("server.tool") and has no result yet; "" when there is none.
    fn tool_step(&self, tool: &str) -> String {
        let running = |step: &Step| step.outcome.is_none() && matches!(&step.act, Act::Tool { name } if name.split(' ').next() == Some(tool));
        let found = |item: &Item| match item {
            Item::Step(step) if running(step) => Some(step.id.clone()),
            _ => None,
        };
        self.log.entries.iter().rev().find_map(|entry| found(&entry.item)).unwrap_or_default()
    }

    /// One question answered: ask the next, or send all the answers. Leaving a
    /// question stops the turn, so the user can answer in their own words.
    fn pick(
        &mut self,
        link: &mut dyn Link,
        id: Value,
        questions: Vec<Value>,
        mut picked: Vec<(String, String)>,
        (card, answer, choice): (&Card, Answer, usize),
    ) {
        if answer != Answer::Pick {
            link.reply(&id, json!({ "answers": {} }));
            self.stop(link);
            return;
        }
        picked.push((text(&questions[picked.len()], "id").to_string(), card.options[choice].clone()));
        if picked.len() == questions.len() {
            return link.reply(&id, question_reply(&picked));
        }
        let card = question_card(&questions[picked.len()], picked.len(), questions.len());
        self.asks.push_front(Ask { card, wanted: Wanted::Questions { id, questions, picked } });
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

fn questions_ask(id: Value, params: &Value) -> Option<Ask> {
    let questions = params["questions"].as_array().filter(|questions| !questions.is_empty())?.clone();
    let card = question_card(&questions[0], 0, questions.len());
    Some(Ask { card, wanted: Wanted::Questions { id, questions, picked: Vec::new() } })
}
