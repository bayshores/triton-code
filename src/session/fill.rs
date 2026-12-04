//! What an MCP server asks the user while one of its tools runs: whether the
//! tool may run at all, a form to fill in field by field, or a web address to open.

use serde_json::{Value, json};

use super::asks::{Ask, Wanted};
use super::{Effect, Session};
use crate::approval::{Answer, tool_card};
use crate::browser::is_web;
use crate::form::{Field, Picked, Place, agree_card, field_card, fields_from, form_reply, link_card, pick, typed};
use crate::protocol::Link;

const METHOD: &str = "mcpServer/elicitation/request";

/// A form that is being filled in.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Filling {
    id: Value,
    item: String,
    server: String,
    message: String,
    fields: Vec<Field>,
    filled: Vec<(String, Value)>,
    at: usize,
    picked: Vec<usize>,
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

/// The dialog for the field a form is at. `trouble` says why the last answer was not taken.
fn field_ask(filling: Filling, trouble: &str) -> Ask {
    let place = Place { server: &filling.server, message: &filling.message, at: (filling.at, filling.fields.len()), picked: &filling.picked, trouble };
    Ask::new(field_card(&filling.fields[filling.at], &place), Wanted::Form(filling))
}

impl Session {
    /// An MCP server asks the user something through the engine.
    pub(crate) fn server_asks(&mut self, link: &mut dyn Link, id: Value, params: &Value) {
        let (server, message) = (text(params, "serverName"), text(params, "message"));
        if params["_meta"]["codex_approval_kind"] == "mcp_tool_call" {
            let tool = format!("{server}.{}", text(&params["_meta"], "tool_name"));
            let item = self.running_tool(|name| name == tool);
            return self.ask_about(&item.clone(), Ask::new(tool_card(params), Wanted::Tool { id, item }));
        }
        let item = self.running_tool(|name| name.strip_prefix(server).is_some_and(|rest| rest.starts_with('.')));
        match params["mode"].as_str() {
            Some("form") => {
                let fields = fields_from(&params["requestedSchema"]);
                let agree = Ask::new(agree_card(server, message), Wanted::Agree { id: id.clone(), item: item.clone(), address: None });
                let (server, message, filled, picked) = (server.to_string(), message.to_string(), Vec::new(), Vec::new());
                let filling = Filling { id, item: item.clone(), server, message, fields, filled, at: 0, picked };
                self.ask_about(&item, if filling.fields.is_empty() { agree } else { field_ask(filling, "") });
            }
            Some("url") => self.link_asked(link, id, item, params),
            _ => self.cannot_show(link, &id, METHOD),
        }
    }

    fn ask_about(&mut self, item: &str, ask: Ask) {
        self.log.asking(item, true);
        self.asks.push_back(ask);
    }

    /// A server asks to open an address. Only a web address is offered; anything else is refused.
    fn link_asked(&mut self, link: &mut dyn Link, id: Value, item: String, params: &Value) {
        let (server, address) = (text(params, "serverName"), text(params, "url"));
        if !is_web(address) {
            link.reply(&id, json!({ "action": "decline" }));
            return self.note(&format!("The MCP server {server} asked to open an address that is not a web address; it was refused:\n{address}"));
        }
        let card = link_card(server, text(params, "message"), address, self.setup.live);
        self.ask_about(&item.clone(), Ask::new(card, Wanted::Agree { id, item, address: Some(address.to_string()) }));
    }

    /// The answer to a yes-or-no question of a server; a yes to an address opens it for a person.
    pub(crate) fn agree(&mut self, link: &mut dyn Link, (id, item): (&Value, &str), address: Option<String>, answer: Answer) {
        self.logs().for_each(|log| log.asking(item, false));
        match (answer, address) {
            (Answer::No, _) => link.reply(id, json!({ "action": "decline" })),
            (_, None) => link.reply(id, form_reply(&[])),
            (_, Some(address)) => {
                if self.setup.live {
                    self.effects.push(Effect::Open(address));
                }
                link.reply(id, json!({ "action": "accept" }));
            }
        }
    }

    /// Put the form's current field back at the front, keeping its agent owner and label.
    fn push_field(&mut self, filling: Filling, owner: Option<u64>, trouble: &str) {
        let mut ask = field_ask(filling, trouble);
        if let Some(name) = owner.and_then(|id| self.index_of(id)).map(|index| self.agents.list[index].name.clone()) {
            super::asks::name_card(&mut ask.card, &name);
            ask.owner = owner;
        }
        self.asks.push_front(ask);
    }

    /// An answer picked by number for the field a form is at.
    pub(crate) fn fill(&mut self, link: &mut dyn Link, mut filling: Filling, owner: Option<u64>, answer: Answer, choice: usize) {
        if answer == Answer::No {
            return self.form_done(link, &filling, json!({ "action": "cancel" }));
        }
        match pick(&filling.fields[filling.at], choice, &filling.picked) {
            Picked::Filled(value) => self.filled(link, filling, owner, value),
            Picked::Trouble(trouble) => self.push_field(filling, owner, &trouble),
            Picked::Toggled(index) => {
                match filling.picked.iter().position(|picked| *picked == index) {
                    Some(at) => drop(filling.picked.remove(at)),
                    None => filling.picked.push(index),
                }
                self.push_field(filling, owner, "");
            }
        }
    }

    /// A typed answer for the field a form is at; one that cannot be taken is asked for again.
    pub(crate) fn typed_answer(&mut self, link: &mut dyn Link, line: &str) {
        let Some(ask) = self.asks.pop_front() else { return };
        let owner = ask.owner;
        let filling = match ask.wanted {
            Wanted::Form(filling) => filling,
            wanted => return self.asks.push_front(Ask { wanted, ..ask }),
        };
        match typed(&filling.fields[filling.at], line) {
            Ok(value) => self.filled(link, filling, owner, value),
            Err(trouble) => self.push_field(filling, owner, &trouble),
        }
        self.after_answer(link);
    }

    /// A field is done: ask for the next, or send the form back.
    fn filled(&mut self, link: &mut dyn Link, mut filling: Filling, owner: Option<u64>, value: Option<Value>) {
        if let Some(value) = value {
            filling.filled.push((filling.fields[filling.at].name.clone(), value));
        }
        filling.at += 1;
        filling.picked.clear();
        if filling.at < filling.fields.len() {
            return self.push_field(filling, owner, "");
        }
        let reply = form_reply(&filling.filled);
        self.form_done(link, &filling, reply);
    }

    fn form_done(&mut self, link: &mut dyn Link, filling: &Filling, reply: Value) {
        self.logs().for_each(|log| log.asking(&filling.item, false));
        link.reply(&filling.id, reply);
    }
}
