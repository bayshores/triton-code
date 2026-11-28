//! The word shown while the agent works ("Surfing…") and on the closing line
//! ("Surfed 5s"). One is picked for each turn.

use serde_json::Value;

/// One word in both forms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    /// While the agent works: "Surfing".
    pub doing: String,
    /// When the turn is over: "Surfed".
    pub done: String,
}

const OWN: [(&str, &str); 12] = [
    ("Surfing", "Surfed"),
    ("Diving", "Dove"),
    ("Sailing", "Sailed"),
    ("Charting", "Charted"),
    ("Paddling", "Paddled"),
    ("Drifting", "Drifted"),
    ("Trawling", "Trawled"),
    ("Cresting", "Crested"),
    ("Fathoming", "Fathomed"),
    ("Navigating", "Navigated"),
    ("Snorkeling", "Snorkeled"),
    ("Anchoring", "Anchored"),
];

fn word(doing: &str, done: &str) -> Word {
    Word { doing: doing.to_string(), done: done.to_string() }
}

/// Triton's own set: things done at sea.
pub fn own_words() -> Vec<Word> {
    OWN.iter().map(|(doing, done)| word(doing, done)).collect()
}

/// One entry of the setting: "Surfing" (closes with "Worked") or ["Surfing", "Surfed"].
fn from_entry(entry: &Value) -> Option<Word> {
    let (doing, done) = match entry {
        Value::Array(pair) => (pair.first()?.as_str()?, pair.get(1)?.as_str()?),
        other => (other.as_str()?, "Worked"),
    };
    let usable = !doing.trim().is_empty() && !done.trim().is_empty();
    usable.then(|| word(doing.trim(), done.trim()))
}

/// The words to pick from: the `workingWords` list in triton.json when it holds
/// any usable entry, else Triton's own.
pub fn words_from(setting: Option<&Value>) -> Vec<Word> {
    let listed: Vec<Word> = match setting {
        Some(Value::Array(entries)) => entries.iter().filter_map(from_entry).collect(),
        _ => Vec::new(),
    };
    if listed.is_empty() { own_words() } else { listed }
}

/// One word, chosen by `random` (a number from 0 up to, not including, 1).
pub fn pick_word(words: &[Word], random: f64) -> &Word {
    let index = (random * words.len() as f64).floor() as usize;
    &words[index.min(words.len() - 1)]
}
