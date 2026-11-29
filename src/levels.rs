//! The effort each gateway model takes, and the model and effort a helper
//! agent works with. The table is what the gateway did on 2026-11-28: it
//! refuses `max`, DeepSeek also refuses `medium`, and Muse ignores the setting.

/// Every effort level that some model of the table takes.
pub const LEVELS: [&str; 2] = ["low", "high"];

/// The model that thinks longest when no effort is sent.
const LONGEST_UNSAID: &str = "api-glm-5.3-flash";

/// A model whose effort levels are known.
pub struct Known {
    /// The gateway's name for it.
    pub name: &'static str,
    /// What it is called in words.
    pub called: &'static str,
    /// The effort levels it takes; none when the setting changes nothing.
    pub levels: &'static [&'static str],
    /// A helper agent may be given it.
    pub helper: bool,
}

const MODELS: [Known; 4] = [
    Known { name: "api-deepseek-4.1-flash", called: "DeepSeek", levels: &LEVELS, helper: true },
    Known { name: "api-glm-5.3", called: "GLM 5.3", levels: &LEVELS, helper: false },
    Known { name: LONGEST_UNSAID, called: "GLM Flash", levels: &LEVELS, helper: true },
    Known { name: "api-muse-glimmer-30b", called: "Muse", levels: &[], helper: true },
];

/// What is known about a model.
pub fn known(model: &str) -> Option<&'static Known> {
    MODELS.iter().find(|known| known.name == model)
}

/// True when the model takes this effort level.
pub fn takes(model: &str, level: &str) -> bool {
    known(model).is_some_and(|known| known.levels.contains(&level))
}

/// The effort to send with a message for this model: the given one, when the model takes it.
pub fn sent<'a>(model: &str, effort: Option<&'a str>) -> Option<&'a str> {
    effort.filter(|level| takes(model, level))
}

/// The saved effort in words, for a conversation on this model.
pub fn shown(model: &str, effort: Option<&str>) -> String {
    match effort {
        None => "default (none is sent)".to_string(),
        Some(level) if takes(model, level) => level.to_string(),
        Some(level) => format!("{level}, saved but not sent: {model} does not take it"),
    }
}

/// What `/effort` can be set to on this model.
pub fn choices(model: &str) -> String {
    let levels = known(model).map_or(&[][..], |known| known.levels);
    if levels.is_empty() {
        return format!("{model} takes no effort level.");
    }
    let note = if model == LONGEST_UNSAID { "\nOn this model, default thinks the longest, longer than high." } else { "" };
    format!("{model} takes: {}. Change it: /effort low | high | default{note}", levels.join(", "))
}

fn offered() -> impl Iterator<Item = &'static Known> {
    MODELS.iter().filter(|known| known.helper)
}

/// The models a helper agent may be given.
pub fn helper_models() -> Vec<&'static str> {
    offered().map(|known| known.name).collect()
}

/// The same models with their names in words and their effort levels, for the agent to read.
pub fn models_line() -> String {
    let one = |known: &Known| {
        let levels = if known.levels.is_empty() { "none".to_string() } else { known.levels.join(", ") };
        format!("{}, called {} ({levels})", known.name, known.called)
    };
    let all: Vec<String> = offered().map(one).collect();
    format!("Models (and the effort values each takes): {}.", all.join("; "))
}

/// A model and an effort somebody asked for; an empty one counts as not asked.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wish<'a> {
    /// The model's name.
    pub model: Option<&'a str>,
    /// The effort level.
    pub effort: Option<&'a str>,
}

/// The model and effort a helper agent works with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    /// The model's name.
    pub model: String,
    /// The effort level; none when none is sent.
    pub effort: Option<String>,
}

impl Pick {
    /// Both in words: `api-glm-5.3-flash, effort low`.
    pub fn words(&self) -> String {
        match &self.effort {
            Some(level) => format!("{}, effort {level}", self.model),
            None => self.model.clone(),
        }
    }
}

fn filled(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

/// What a helper works with when nobody asked for anything: the model and
/// effort of its own file where the table knows them, else the conversation's.
/// The conversation's effort goes only with the conversation's model.
pub fn unasked(file: Wish, model: &str, effort: Option<&str>) -> Pick {
    let named = filled(file.model).filter(|name| known(name).is_some_and(|known| known.helper));
    let chosen = named.unwrap_or(model);
    let own = sent(chosen, filled(file.effort));
    let kept = sent(chosen, effort).filter(|_| chosen == model);
    Pick { model: chosen.to_string(), effort: own.or(kept).map(str::to_string) }
}

/// What a helper works with when the agent asked: what it asked for wins, and
/// what it left out is decided as in `unasked`. A wrong wish is answered with
/// the right ones.
pub fn pick(wanted: Wish, file: Wish, model: &str, effort: Option<&str>) -> Result<Pick, String> {
    let (named, level) = (filled(wanted.model), filled(wanted.effort));
    if let Some(name) = named.filter(|name| *name != model && !helper_models().contains(name)) {
        let all = helper_models().join(", ");
        return Err(format!("A helper agent cannot be given the model {name}. The models are: {all}."));
    }
    let mut chosen = unasked(Wish { model: named.or(file.model), ..file }, model, effort);
    match level {
        Some(level) if !takes(&chosen.model, level) => return Err(not_taken(&chosen.model, level)),
        Some(level) => chosen.effort = Some(level.to_string()),
        None => {}
    }
    Ok(chosen)
}

fn not_taken(model: &str, level: &str) -> String {
    match known(model).filter(|known| !known.levels.is_empty()) {
        Some(known) => format!("{model} takes the effort {}, not {level}.", known.levels.join(" or ")),
        None => format!("{model} takes no effort level: leave effort out."),
    }
}
