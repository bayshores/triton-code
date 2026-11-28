//! What an approval shows: what kind of action it is, a preview, the question
//! and the numbered answers. Built from what the engine sends, so the user sees
//! what will happen before saying yes.

use serde_json::{Value, json};

use crate::args::Mode;
use crate::feed::unwrap_command;
use crate::outcome::{Shown, count, step_argument, step_name};
use crate::paths::{clip_end, display_path};
use crate::transcript::{Act, FileChange, Step};

/// What an answer does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Allow this one action.
    Once,
    /// Allow it, and every action like it until the session ends.
    Session,
    /// Allow it, and never ask again for commands that start the same way.
    Always,
    /// Carry out the plan, in this mode.
    Start(Mode),
    /// Pick this option of a question.
    Pick,
    /// Refuse; the agent goes on without it.
    No,
}

/// The kind of thing being asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    /// Files written, changed or removed.
    Change,
    /// A command.
    Command,
    /// A plan the agent wants to carry out.
    Plan,
    /// A question from the agent.
    Question,
}

/// An approval dialog.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// One line naming the action, for plain output.
    pub summary: String,
    /// What is being asked about.
    pub kind: CardKind,
    /// The heading, e.g. "Create file".
    pub title: String,
    /// The grey line under the heading: the file, or why a command asks.
    pub note: String,
    /// Preview rows: a command, or a plan.
    pub body: Vec<String>,
    /// For a change: the files, with their lines.
    pub files: Vec<FileChange>,
    /// The question.
    pub question: String,
    /// The part of the question shown bold (a file name), or empty.
    pub subject: String,
    /// The answers as shown.
    pub options: Vec<String>,
    /// What each answer does.
    pub answers: Vec<Answer>,
    /// A grey line under each answer that has more to say; empty for none.
    pub details: Vec<String>,
    /// What the engine wants back for `Answer::Always`.
    pub always: Option<Value>,
}

const PREVIEW_ROWS: usize = 10;

fn card(kind: CardKind, title: &str, question: &str) -> Card {
    let (summary, title, question) = (String::new(), title.to_string(), question.to_string());
    let (body, files, options, answers, details) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    Card { summary, kind, title, note: String::new(), body, files, question, subject: String::new(), options, answers, details, always: None }
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

/// The dialog for a command the engine asks about. `params` is the request as it came.
pub fn command_card(params: &Value) -> Card {
    let command = unwrap_command(text(params, "command"));
    let mut made = card(CardKind::Command, "Run command", "Run this command?");
    made.summary = format!("Run {}", clip_end(&command.split_whitespace().collect::<Vec<_>>().join(" "), 400));
    made.note = clip_end(text(params, "reason"), 200);
    made.body = capped(command.lines().map(str::to_string).collect());
    let offered = params["availableDecisions"].as_array().cloned().unwrap_or_else(|| vec![json!("accept")]);
    for decision in &offered {
        let (option, answer) = match decision.as_str() {
            Some("accept") => ("Yes".to_string(), Answer::Once),
            Some("acceptForSession") => ("Yes, and don't ask again for this command in this session".to_string(), Answer::Session),
            Some(_) => continue,
            None if decision.get("acceptWithExecpolicyAmendment").is_none() => continue,
            None => (format!("Yes, and don't ask again for commands that start with {}", amendment_text(decision)), Answer::Always),
        };
        made.always = if answer == Answer::Always { Some(decision.clone()) } else { made.always };
        made.options.push(option);
        made.answers.push(answer);
    }
    made.options.push("No".to_string());
    made.answers.push(Answer::No);
    made
}

/// The start of a command the engine offers to allow from now on, without the shell around it.
fn amendment_text(decision: &Value) -> String {
    let empty = Vec::new();
    let words = decision["acceptWithExecpolicyAmendment"]["execpolicy_amendment"].as_array().unwrap_or(&empty);
    let words: Vec<&str> = words.iter().filter_map(Value::as_str).collect();
    let shown = match words.as_slice() {
        [shell, flag, script] if shell.ends_with("sh") && flag.starts_with('-') => script.to_string(),
        _ => words.join(" "),
    };
    clip_end(&shown.split_whitespace().collect::<Vec<_>>().join(" "), 60)
}

/// The dialog for a change to files. `files` come from the step the engine announced before asking.
pub fn change_card(files: &[FileChange], params: &Value, cwd: Option<&str>, home: &str) -> Card {
    let act = Act::Change(files.to_vec());
    let name = step_name(&act);
    let shown = Shown { cwd, home, room: 400, all: false };
    let target = step_argument(&Step::new("", act, ""), &shown);
    let subject = match files {
        [only] => only.path.rsplit('/').next().unwrap_or_default().to_string(),
        _ => count(files.len(), "file"),
    };
    let title = if files.len() == 1 { format!("{name} file") } else { "Change files".to_string() };
    let mut made = card(CardKind::Change, &title, &format!("{name} {subject}?"));
    made.summary = format!("{name} {target}");
    let paths: Vec<String> = files.iter().map(|file| display_path(&file.path, cwd, home)).collect();
    made.note = if text(params, "reason").is_empty() { paths.join(", ") } else { clip_end(text(params, "reason"), 200) };
    made.files = files.to_vec();
    made.subject = subject;
    made.options = ["Yes", "Yes, and don't ask again for file changes in this session", "No"].map(String::from).to_vec();
    made.answers = vec![Answer::Once, Answer::Session, Answer::No];
    made
}

/// The dialog for a plan the agent wrote in plan mode.
pub fn plan_card(plan: &str) -> Card {
    let mut made = card(CardKind::Plan, "Plan ready", "Start on this plan?");
    made.summary = "Plan ready".to_string();
    made.body = if plan.trim().is_empty() { vec!["(the plan is empty)".to_string()] } else { plan.trim().lines().map(str::to_string).collect() };
    made.options = ["Yes, in auto mode", "Yes, in edits mode", "No, keep planning"].map(String::from).to_vec();
    made.answers = vec![Answer::Start(Mode::Auto), Answer::Start(Mode::Edits), Answer::No];
    made
}

/// One question from the agent as a dialog: its options by number, and a way to answer freely.
pub fn question_card(question: &Value, index: usize, total: usize) -> Card {
    let empty = Vec::new();
    let options = question["options"].as_array().unwrap_or(&empty);
    let header = text(question, "header");
    let mut made = card(CardKind::Question, if header.is_empty() { "Question" } else { header }, text(question, "question"));
    made.summary = made.question.clone();
    made.note = if total > 1 { format!("Question {} of {total}", index + 1) } else { String::new() };
    made.options = options.iter().map(|option| text(option, "label").to_string()).collect();
    made.details = options.iter().map(|option| text(option, "description").to_string()).collect();
    made.answers = vec![Answer::Pick; options.len()];
    made.options.push("None of these (say it in your own words next)".to_string());
    made.details.push(String::new());
    made.answers.push(Answer::No);
    made
}

/// What the engine is sent for an answer to a command or a change. `None` for an
/// answer that is not sent as a decision (a plan's, a question's).
pub fn decision_reply(made: &Card, answer: Answer) -> Option<Value> {
    let decision = match answer {
        Answer::Once => json!("accept"),
        Answer::Session => json!("acceptForSession"),
        Answer::Always => made.always.clone()?,
        Answer::No => json!("decline"),
        Answer::Start(_) | Answer::Pick => return None,
    };
    Some(json!({ "decision": decision }))
}

/// What the engine is sent when the user leaves a dialog with Escape: the turn stops.
pub fn cancel_reply() -> Value {
    json!({ "decision": "cancel" })
}

/// What the engine is sent for answered questions: each question's id with the label picked.
pub fn question_reply(picked: &[(String, String)]) -> Value {
    let answers: serde_json::Map<String, Value> = picked.iter().map(|(id, label)| (id.clone(), json!({ "answers": [label] }))).collect();
    json!({ "answers": answers })
}

/// Keep a preview short; say how much was left out.
fn capped(mut lines: Vec<String>) -> Vec<String> {
    let more = lines.len().saturating_sub(PREVIEW_ROWS);
    if more > 0 {
        lines.truncate(PREVIEW_ROWS);
        lines.push(crate::outcome::more_lines(more));
    }
    lines
}
