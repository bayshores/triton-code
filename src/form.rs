//! What an MCP server asks the user while one of its tools runs: a form, shown
//! one field at a time, or a web address to open. The fields come from the
//! description the server sends; the answer goes back in the shape it expects.

use serde_json::{Map, Value, json};

use crate::approval::{Answer, Card, CardKind, card};
use crate::paths::clip_end;

/// One thing a field lets the user pick: what goes back, and what is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    /// What the server gets.
    pub value: Value,
    /// What the user reads.
    pub label: String,
}

/// The kind of answer a field takes.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Typed text.
    Text {
        /// The fewest characters.
        least: u64,
        /// The most characters, when there is a limit.
        most: Option<u64>,
    },
    /// A typed number.
    Number {
        /// It has no fraction.
        whole: bool,
        /// The least it may be, when there is a limit.
        least: Option<f64>,
        /// The most it may be, when there is a limit.
        most: Option<f64>,
    },
    /// Yes or no.
    YesNo,
    /// One of these.
    One(Vec<Choice>),
    /// Any of these.
    Many {
        /// What can be picked.
        choices: Vec<Choice>,
        /// The fewest that must be picked.
        least: u64,
        /// The most that may be picked, when there is a limit.
        most: Option<u64>,
    },
}

/// One field of a form.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// The name the answer goes back under.
    pub name: String,
    /// What the user reads: the field's title, or its name.
    pub label: String,
    /// What the server says about it.
    pub about: String,
    /// It cannot be skipped.
    pub required: bool,
    /// What an empty typed answer stands for.
    pub default: Option<Value>,
    /// The kind of answer.
    pub kind: Kind,
}

/// What picking an answer of a field's dialog did.
#[derive(Clone, Debug, PartialEq)]
pub enum Picked {
    /// The field is done: its value, or nothing when it was skipped.
    Filled(Option<Value>),
    /// This choice of a field that takes several was switched on or off.
    Toggled(usize),
    /// The answer cannot be taken; this says why.
    Trouble(String),
}

/// Where a field stands in its form, and what was done to it so far.
#[derive(Clone, Copy, Debug)]
pub struct Place<'a> {
    /// The MCP server that asks.
    pub server: &'a str,
    /// What the server says about the whole form.
    pub message: &'a str,
    /// The field's number, from 0, and how many fields there are.
    pub at: (usize, usize),
    /// The choices switched on, for a field that takes several.
    pub picked: &'a [usize],
    /// Why the last answer was not taken; empty when there was none.
    pub trouble: &'a str,
}

/// The fields of a form, from the description the server sent: the ones that
/// must be answered first, the others after them, each group by name.
pub fn fields_from(schema: &Value) -> Vec<Field> {
    let required: Vec<&str> = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let field = |(name, about): (&String, &Value)| {
        let text = |key: &str| about[key].as_str().unwrap_or_default().to_string();
        let label = if text("title").is_empty() { name.clone() } else { text("title") };
        let default = about.get("default").filter(|default| !default.is_null()).cloned();
        Field { name: name.clone(), label, about: text("description"), required: required.contains(&name.as_str()), default, kind: kind(about) }
    };
    let mut fields: Vec<Field> = schema["properties"].as_object().into_iter().flatten().map(field).collect();
    fields.sort_by_key(|field| !field.required);
    fields
}

fn kind(about: &Value) -> Kind {
    match about["type"].as_str() {
        Some("boolean") => Kind::YesNo,
        Some(number @ ("integer" | "number")) => Kind::Number { whole: number == "integer", least: about["minimum"].as_f64(), most: about["maximum"].as_f64() },
        Some("array") => Kind::Many { choices: choices(&about["items"]), least: about["minItems"].as_u64().unwrap_or(0), most: about["maxItems"].as_u64() },
        _ if !choices(about).is_empty() => Kind::One(choices(about)),
        _ => Kind::Text { least: about["minLength"].as_u64().unwrap_or(0), most: about["maxLength"].as_u64() },
    }
}

/// The choices a description lists: values with titles, or plain values with names beside them.
fn choices(about: &Value) -> Vec<Choice> {
    let shown = |title: Option<&Value>, value: &Value| {
        let plain = value.as_str().map_or_else(|| value.to_string(), str::to_string);
        title.and_then(Value::as_str).map_or(plain, str::to_string)
    };
    if let Some(titled) = about["oneOf"].as_array().or(about["anyOf"].as_array()) {
        return titled.iter().map(|option| Choice { value: option["const"].clone(), label: shown(option.get("title"), &option["const"]) }).collect();
    }
    let names = about["enumNames"].as_array();
    let named = |(index, value): (usize, &Value)| Choice { value: value.clone(), label: shown(names.and_then(|names| names.get(index)), value) };
    about["enum"].as_array().into_iter().flatten().enumerate().map(named).collect()
}

/// The dialog for one field: its choices by number, or what to type.
pub fn field_card(field: &Field, place: &Place) -> Card {
    let optional = if field.required { "" } else { " (optional)" };
    let again = if place.trouble.is_empty() { String::new() } else { format!("{} Again: ", place.trouble) };
    let mut made = card(CardKind::Form, &format!("{} asks", place.server), &format!("{again}{}{optional}", field.label));
    made.summary = clip_end(&place.message.split_whitespace().collect::<Vec<_>>().join(" "), 200);
    made.note = if place.at.1 > 1 { format!("Field {} of {}", place.at.0 + 1, place.at.1) } else { String::new() };
    made.body = place.message.lines().chain(field.about.lines()).map(str::to_string).collect();
    made.options = offers(field, place.picked);
    if made.options.is_empty() {
        made.entry = hint(field);
    } else if !field.required {
        made.options.push("Skip this field".to_string());
    }
    made.answers = vec![Answer::Pick; made.options.len()];
    if made.entry.is_empty() {
        made.options.push("Cancel the form".to_string());
    }
    made.answers.push(Answer::No);
    made
}

/// The answers a field offers by number; none for one that is typed.
fn offers(field: &Field, picked: &[usize]) -> Vec<String> {
    match &field.kind {
        Kind::YesNo => vec!["Yes".to_string(), "No".to_string()],
        Kind::One(choices) => choices.iter().map(|choice| choice.label.clone()).collect(),
        Kind::Many { choices, .. } => {
            let marked = |(index, choice): (usize, &Choice)| format!("[{}] {}", if picked.contains(&index) { "x" } else { " " }, choice.label);
            choices.iter().enumerate().map(marked).chain(["Done".to_string()]).collect()
        }
        Kind::Text { .. } | Kind::Number { .. } => Vec::new(),
    }
}

/// What to type for a typed field, and what an empty answer does.
fn hint(field: &Field) -> String {
    let what = match &field.kind {
        Kind::Number { whole, least, most } => {
            let range = match (least, most) {
                (Some(least), Some(most)) => format!(" from {least} to {most}"),
                (Some(least), None) => format!(", {least} or more"),
                (None, Some(most)) => format!(", {most} or less"),
                (None, None) => String::new(),
            };
            format!("Type a {}number{range}", if *whole { "whole " } else { "" })
        }
        Kind::Text { most: Some(most), .. } => format!("Type the answer, {most} characters at most"),
        _ => "Type the answer".to_string(),
    };
    let empty = match (&field.default, field.required) {
        (Some(default), _) => format!(" Enter alone takes {}.", default.as_str().map_or_else(|| default.to_string(), str::to_string)),
        (None, false) => " Enter alone skips this field.".to_string(),
        (None, true) => String::new(),
    };
    format!("{what}, then press enter.{empty}")
}

/// What picking answer number `choice` (from 0) of a field's dialog does; `picked` are the choices switched on so far.
pub fn pick(field: &Field, choice: usize, picked: &[usize]) -> Picked {
    match &field.kind {
        Kind::YesNo if choice < 2 => Picked::Filled(Some(json!(choice == 0))),
        Kind::One(choices) if choice < choices.len() => Picked::Filled(Some(choices[choice].value.clone())),
        Kind::Many { choices, .. } if choice < choices.len() => Picked::Toggled(choice),
        Kind::Many { choices, least, most } if choice == choices.len() => {
            let count = picked.len() as u64;
            match most {
                _ if count < *least => Picked::Trouble(format!("Pick {least} or more.")),
                Some(most) if count > *most => Picked::Trouble(format!("Pick {most} at most.")),
                _ => Picked::Filled(Some(
                    choices.iter().enumerate().filter(|(index, _)| picked.contains(index)).map(|(_, choice)| choice.value.clone()).collect(),
                )),
            }
        }
        _ => Picked::Filled(None),
    }
}

/// The value of a typed answer: nothing when the field was skipped, or why the text cannot be taken.
pub fn typed(field: &Field, text: &str) -> Result<Option<Value>, String> {
    let text = text.trim();
    if text.is_empty() {
        return match (&field.default, field.required) {
            (Some(default), _) => Ok(Some(default.clone())),
            (None, false) => Ok(None),
            (None, true) => Err("This field cannot stay empty.".to_string()),
        };
    }
    let count = text.chars().count() as u64;
    match &field.kind {
        Kind::Number { whole, least, most } => number(text, *whole, (*least, *most)).map(Some),
        Kind::Text { least, .. } if count < *least => Err(format!("That is shorter than {least} characters.")),
        Kind::Text { most: Some(most), .. } if count > *most => Err(format!("That is longer than {most} characters.")),
        _ => Ok(Some(json!(text))),
    }
}

fn number(text: &str, whole: bool, (least, most): (Option<f64>, Option<f64>)) -> Result<Value, String> {
    let not_one = || format!("\"{}\" is not a {}number.", clip_end(text, 30), if whole { "whole " } else { "" });
    let value: f64 = text.parse().ok().filter(|value: &f64| value.is_finite()).ok_or_else(not_one)?;
    match (least, most) {
        (Some(least), _) if value < least => return Err(format!("That is less than {least}.")),
        (_, Some(most)) if value > most => return Err(format!("That is more than {most}.")),
        _ => {}
    }
    if whole { text.parse::<i64>().map(Value::from).map_err(|_| not_one()) } else { Ok(json!(value)) }
}

/// What the engine is sent for a filled-in form: each answered field by its name.
pub fn form_reply(filled: &[(String, Value)]) -> Value {
    let content: Map<String, Value> = filled.iter().cloned().collect();
    json!({ "action": "accept", "content": content })
}

/// The dialog for a form without fields: the server only wants a yes or a no.
pub fn agree_card(server: &str, message: &str) -> Card {
    let mut made = card(CardKind::Form, &format!("{server} asks"), "Agree?");
    made.summary = clip_end(&message.split_whitespace().collect::<Vec<_>>().join(" "), 200);
    made.body = message.lines().map(str::to_string).collect();
    made.options = vec!["Yes".to_string(), "No".to_string()];
    made.answers = vec![Answer::Once, Answer::No];
    made
}

/// The dialog for a web address a server asks the user to open. With `opens`
/// a yes opens the browser; without, the user opens the address themselves.
pub fn link_card(server: &str, message: &str, address: &str, opens: bool) -> Card {
    let question = if opens { "Open this address in your browser?" } else { "Open this address in a browser yourself, then answer. Go on?" };
    let mut made = card(CardKind::Link, &format!("{server} asks"), question);
    made.summary = format!("Open {address}");
    made.body = message.lines().map(str::to_string).chain([address.to_string()]).collect();
    made.options = vec![if opens { "Yes, open it" } else { "Yes" }.to_string(), "No".to_string()];
    made.answers = vec![Answer::Once, Answer::No];
    made
}
