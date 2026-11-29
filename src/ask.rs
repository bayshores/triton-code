//! The questions the agent puts to the user: one model for Triton Code's own
//! tool `ask_user` and for the engine's question tool, the answers given so far,
//! and what goes back to whoever asked. Text from the model is cleaned here, so
//! nothing it writes can steer the terminal.

use std::ops::RangeInclusive;

use serde_json::{Value, json};

use crate::outcome::more_lines;
use crate::paths::clip_end;

/// The tool the agent asks the user with.
pub const TOOL: &str = "ask_user";
/// Added to the instructions of a conversation that has the tool.
pub const SENTENCE: &str = "To have the user choose between options, call the ask_user tool; do not list the choices as plain text.";
/// What the tool answers when the user leaves the questions.
pub const DECLINED: &str = "the user did not answer";
/// What the model is told about the tool.
const ABOUT: &str = "Ask the user to choose. Use it when a choice is the user's to make and the request and the files do not settle it, \
or when the user asks to be asked. 1 to 4 questions, each with 2 to 4 choices, the recommended one first. Add no \"other\" choice: \
the user can always type an answer. Not for permission to run or change something. It is not request_user_input, and that tool's \
limits do not apply.";
/// The most questions one call holds.
const MOST_QUESTIONS: usize = 4;
/// The fewest and the most choices of a question of the tool.
const CHOICES: RangeInclusive<usize> = 2..=4;
/// The longest header.
const HEADER: usize = 12;
/// The most characters of a question, of a choice, and of what is said about it.
const WORDS: usize = 600;
/// The most rows of a preview that are kept.
const PREVIEW: usize = 40;
/// The most characters of one row of a preview.
const PREVIEW_ROW: usize = 200;
/// The most characters of a question and its answer that share a row.
const ONE_ROW: usize = 70;

/// One choice of a question.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    /// The choice in a few words.
    pub label: String,
    /// What picking it means.
    pub about: String,
    /// A drawing or code shown while it is highlighted.
    pub preview: Vec<String>,
}

/// One question.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Question {
    /// The engine's name for it; empty for one of the tool `ask_user`.
    pub id: String,
    /// A word or two on what it is about.
    pub header: String,
    /// The question.
    pub words: String,
    /// The choices offered; none for a question that is only typed.
    pub choices: Vec<Choice>,
    /// More than one choice may be picked.
    pub many: bool,
    /// The user may type an answer.
    pub open: bool,
    /// What is typed is not shown.
    pub secret: bool,
}

/// The answer to one question so far.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reply {
    /// The choices picked, by their place, lowest first.
    pub picked: Vec<usize>,
    /// The user's own words.
    pub typed: String,
}

impl Reply {
    /// Something was picked or typed.
    pub fn given(&self) -> bool {
        !self.picked.is_empty() || !self.typed.is_empty()
    }
}

/// The headers of a call's questions, on one line.
pub fn headers(arguments: &Value) -> String {
    let header = |asked: &Value| clean(text(asked, "header"), HEADER);
    arguments["questions"].as_array().into_iter().flatten().map(header).filter(|header| !header.is_empty()).collect::<Vec<_>>().join(", ")
}

/// What was asked and answered, for the conversation; none when the tool answered something else.
pub fn answered(reply: &str) -> Option<String> {
    let reply: Value = serde_json::from_str(reply).ok()?;
    let row = |answer: &Value| {
        let picked = answer["picked"].as_array().into_iter().flatten().filter_map(Value::as_str);
        let typed = Some(text(answer, "typed")).filter(|typed| !typed.is_empty());
        let said = clean(&picked.chain(typed).collect::<Vec<_>>().join(", "), WORDS);
        let question = clean(text(answer, "question"), WORDS);
        // A long answer gets a row of its own, so it is not cut off with the question.
        let between = if question.chars().count() + said.chars().count() > ONE_ROW { "\n  " } else { " " };
        format!("{question}{between}→ {said}")
    };
    Some(reply["answers"].as_array()?.iter().map(row).collect::<Vec<_>>().join("\n"))
}

/// The numbers a typed line names, when it is only numbers and commas.
fn numbers(line: &str) -> Option<Vec<usize>> {
    line.split(',').map(|number| number.trim().parse().ok()).collect()
}

/// A row of the question box that can be highlighted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// The choice at this place.
    Choice(usize),
    /// The row where an answer is typed.
    Typed,
    /// Confirms a question where several may be picked.
    Done,
    /// Sends the answers to several questions.
    Send,
    /// Goes back from the list that sends.
    Back,
}

/// Questions being answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Quiz {
    /// The questions, in the order asked.
    pub questions: Vec<Question>,
    /// The answer to each so far.
    pub replies: Vec<Reply>,
    /// The question shown; one past the last is the list that sends the answers.
    pub at: usize,
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

fn field(about: &str) -> Value {
    json!({ "type": "string", "description": about })
}

fn option_schema() -> Value {
    let properties = json!({
        "label": field("The choice, in a few words."),
        "description": field("One short sentence on what picking it means."),
        "preview": field("Optional drawing or code shown while the choice is highlighted."),
    });
    json!({ "type": "object", "additionalProperties": false, "required": ["label", "description"], "properties": properties })
}

fn question_schema() -> Value {
    let (least, most) = (CHOICES.start(), CHOICES.end());
    let options = json!({ "type": "array", "minItems": least, "maxItems": most, "items": option_schema(), "description": "2 to 4 choices." });
    let properties = json!({
        "header": field("A label of at most 12 characters."),
        "question": field("The question, in one sentence."),
        "multi_select": { "type": "boolean", "description": "True when more than one choice may be picked." },
        "options": options,
    });
    json!({ "type": "object", "additionalProperties": false, "required": ["header", "question", "options"], "properties": properties })
}

/// The tool as the engine is told about it.
pub fn tool() -> Value {
    let questions = json!({ "type": "array", "minItems": 1, "maxItems": MOST_QUESTIONS, "items": question_schema(), "description": "1 to 4 questions." });
    let schema = json!({ "type": "object", "additionalProperties": false, "required": ["questions"], "properties": { "questions": questions } });
    json!({ "type": "function", "name": TOOL, "description": ABOUT, "inputSchema": schema })
}

/// Model text on one row: line breaks and tabs become spaces, every other control character is taken out.
fn clean(text: &str, most: usize) -> String {
    let spaced = text.chars().map(|character| if character.is_whitespace() { ' ' } else { character });
    let flat: String = spaced.filter(|character| !character.is_control()).collect();
    clip_end(flat.trim(), most)
}

/// A preview as rows, without control characters.
fn preview_rows(text: &str) -> Vec<String> {
    let row = |row: &str| clip_end(&row.replace('\t', "    ").chars().filter(|character| !character.is_control()).collect::<String>(), PREVIEW_ROW);
    let all = text.trim_end().lines().count();
    let mut rows: Vec<String> = text.trim_end().lines().take(PREVIEW).map(row).collect();
    if all > PREVIEW {
        rows.push(more_lines(all - PREVIEW));
    }
    rows
}

fn choice(option: &Value) -> Choice {
    Choice { label: clean(text(option, "label"), WORDS), about: clean(text(option, "description"), WORDS), preview: preview_rows(text(option, "preview")) }
}

/// A question of the tool, or what is wrong with it.
fn tool_question(asked: &Value) -> Result<Question, &'static str> {
    let words = clean(text(asked, "question"), WORDS);
    if words.is_empty() {
        return Err("has no question.");
    }
    let options = asked["options"].as_array().filter(|options| CHOICES.contains(&options.len())).ok_or("needs 2 to 4 options.")?;
    let choices: Vec<Choice> = options.iter().map(choice).collect();
    if choices.iter().any(|choice| choice.label.is_empty()) {
        return Err("has an option with no label.");
    }
    let (header, many) = (clean(text(asked, "header"), HEADER), asked["multi_select"] == true);
    Ok(Question { id: String::new(), header, words, choices, many, open: true, secret: false })
}

/// A question of the engine's tool, which checks it itself.
fn engine_question(asked: &Value) -> Question {
    let choices: Vec<Choice> = asked["options"].as_array().into_iter().flatten().map(choice).collect();
    Question {
        id: text(asked, "id").to_string(),
        header: clean(text(asked, "header"), HEADER),
        words: clean(text(asked, "question"), WORDS),
        open: asked["isOther"] == true || choices.is_empty(),
        secret: asked["isSecret"] == true,
        many: false,
        choices,
    }
}

/// The labels of the choices picked.
fn labels<'a>(question: &'a Question, reply: &Reply) -> Vec<&'a str> {
    reply.picked.iter().filter_map(|&place| question.choices.get(place)).map(|choice| choice.label.as_str()).collect()
}

impl Quiz {
    fn new(questions: Vec<Question>) -> Quiz {
        let replies = vec![Reply::default(); questions.len()];
        Quiz { questions, replies, at: 0 }
    }

    /// The questions of a call of the tool, or why they cannot be asked.
    pub fn from_tool(arguments: &Value) -> Result<Quiz, String> {
        let asked = arguments["questions"].as_array().filter(|asked| (1..=MOST_QUESTIONS).contains(&asked.len()));
        let Some(asked) = asked else { return Err("Give 1 to 4 questions.".to_string()) };
        let read = |(index, asked): (usize, &Value)| tool_question(asked).map_err(|why| format!("Question {} {why}", index + 1));
        asked.iter().enumerate().map(read).collect::<Result<Vec<_>, _>>().map(Quiz::new)
    }

    /// The questions of the engine's tool; none when it sends none.
    pub fn from_engine(asked: &[Value]) -> Option<Quiz> {
        (!asked.is_empty()).then(|| Quiz::new(asked.iter().map(engine_question).collect()))
    }

    /// The question shown; none on the list that sends the answers.
    pub fn current(&self) -> Option<&Question> {
        self.questions.get(self.at)
    }

    /// The list that sends the answers is shown.
    pub fn sending(&self) -> bool {
        self.at >= self.questions.len()
    }

    /// The rows that can be highlighted now.
    pub fn rows(&self) -> Vec<Row> {
        let Some(question) = self.current() else { return vec![Row::Send, Row::Back] };
        let typed = question.open.then_some(Row::Typed);
        let done = question.many.then_some(Row::Done);
        (0..question.choices.len()).map(Row::Choice).chain(typed).chain(done).collect()
    }

    /// Return, space or a click on a row; `typed` is the text of the typed row. True when the answers
    /// are to be sent now.
    pub fn choose(&mut self, row: Row, typed: &str) -> bool {
        match row {
            Row::Choice(choice) => self.pick(choice),
            Row::Typed => self.write(typed),
            Row::Done => !self.write(typed) && self.confirm(),
            Row::Send => self.send(),
            Row::Back => {
                self.back();
                false
            }
        }
    }

    /// The answer to the question at this place, as one line; a hidden one is not repeated.
    pub fn said(&self, at: usize) -> String {
        let (Some(question), Some(reply)) = (self.questions.get(at), self.replies.get(at)) else { return String::new() };
        let typed = Some(reply.typed.as_str()).filter(|typed| !typed.is_empty()).map(|typed| if question.secret { "(hidden)" } else { typed });
        let said = labels(question, reply).into_iter().chain(typed).collect::<Vec<_>>().join(", ");
        if said.is_empty() { "no answer yet".to_string() } else { said.replace('\n', " ") }
    }

    /// Pick the choice at this place: where one may be picked it answers the question, else it ticks or
    /// unticks it. True when the answers are to be sent now.
    pub fn pick(&mut self, choice: usize) -> bool {
        let Some(many) = self.current().filter(|question| choice < question.choices.len()).map(|question| question.many) else { return false };
        let reply = &mut self.replies[self.at];
        if !many {
            *reply = Reply { picked: vec![choice], typed: String::new() };
            return self.next();
        }
        match reply.picked.binary_search(&choice) {
            Ok(found) => drop(reply.picked.remove(found)),
            Err(place) => reply.picked.insert(place, choice),
        }
        false
    }

    /// The user's own words for the question shown: they answer it, or where several may be picked they
    /// join the ticks. True when the answers are to be sent now.
    pub fn write(&mut self, words: &str) -> bool {
        let words = words.trim();
        let Some(many) = self.current().filter(|question| question.open).map(|question| question.many) else { return false };
        if words.is_empty() && !many {
            return false;
        }
        let reply = &mut self.replies[self.at];
        reply.typed = words.to_string();
        if many {
            return false;
        }
        reply.picked.clear();
        self.next()
    }

    /// Done with a question where several may be picked; nothing happens while nothing is picked or typed.
    /// True when the answers are to be sent now.
    pub fn confirm(&mut self) -> bool {
        let ready = self.current().is_some() && self.replies[self.at].given();
        ready && self.next()
    }

    /// On to the next question, or to the list that sends. True when there is only one question: it goes at once.
    fn next(&mut self) -> bool {
        if self.questions.len() == 1 {
            return true;
        }
        self.at += 1;
        false
    }

    /// The question before.
    pub fn back(&mut self) {
        self.at = self.at.saturating_sub(1);
    }

    /// The question after, or with several questions the list that sends them.
    pub fn forward(&mut self) {
        let last = if self.questions.len() == 1 { 0 } else { self.questions.len() };
        self.at = (self.at + 1).min(last);
    }

    /// Send the answers: true when every question has one, else the first without one is shown.
    pub fn send(&mut self) -> bool {
        let open = self.replies.iter().position(|reply| !reply.given());
        self.at = open.unwrap_or(self.at);
        open.is_none()
    }

    /// A line typed in plain mode: numbers pick (several, by commas, where several may be picked), other
    /// words are the answer, and on the list that sends 1 sends and 2 goes back. Anything else changes
    /// nothing, so it is asked again. True when the answers are to be sent now.
    pub fn line(&mut self, line: &str) -> bool {
        let line = line.trim();
        let Some(question) = self.current() else {
            if line == "2" {
                self.back();
            }
            return line == "1" && self.send();
        };
        let (offered, many) = (question.choices.len(), question.many);
        match numbers(line).filter(|_| offered > 0) {
            Some(named) if named.iter().any(|&number| number < 1 || number > offered) => false,
            Some(named) if many => self.tick(named),
            Some(named) => named.len() == 1 && self.pick(named[0] - 1),
            None if line.is_empty() => false,
            None if many => !self.write(line) && self.confirm(),
            None => self.write(line),
        }
    }

    /// Tick exactly the choices with these numbers, and go on.
    fn tick(&mut self, mut numbers: Vec<usize>) -> bool {
        numbers.sort_unstable();
        numbers.dedup();
        self.replies[self.at] = Reply { picked: numbers.into_iter().map(|number| number - 1).collect(), typed: String::new() };
        self.confirm()
    }

    /// What the tool `ask_user` answers.
    pub fn tool_reply(&self) -> String {
        let answer = |(question, reply): (&Question, &Reply)| json!({ "question": question.words, "picked": labels(question, reply), "typed": reply.typed });
        json!({ "answers": self.questions.iter().zip(&self.replies).map(answer).collect::<Vec<_>>() }).to_string()
    }

    /// What the engine is sent for its own questions: each question's id with the labels picked, then the
    /// user's own words marked the way the engine's own interface marks them.
    pub fn engine_reply(&self) -> Value {
        let answer = |(question, reply): (&Question, &Reply)| {
            let note = (!reply.typed.is_empty()).then(|| format!("user_note: {}", reply.typed));
            let said: Vec<String> = labels(question, reply).into_iter().map(str::to_string).chain(note).collect();
            (question.id.clone(), json!({ "answers": said }))
        };
        let answers: serde_json::Map<String, Value> = self.questions.iter().zip(&self.replies).map(answer).collect();
        json!({ "answers": answers })
    }
}
