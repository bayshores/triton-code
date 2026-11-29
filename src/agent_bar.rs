//! The row of agents above the message box: `[main]   ada: working   bo: idle`.
//! The chat on screen is in brackets, and the name the arrows are on is pointed
//! at. Names that do not fit are counted; the chosen one is always there.

use crate::dock::POINTER;
use crate::team::{Listed, State};
use crate::theme::{Theme, Tone};
use crate::width::{clip_width, text_width};

/// What the row shows.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bar<'a> {
    /// Every helper and teammate, oldest first.
    pub agents: &'a [Listed],
    /// The agent whose chat is on screen; none for the main one.
    pub shown: Option<u64>,
    /// Where the arrows are: nothing when they are not in the row, else an agent, or none for main.
    pub focus: Option<Option<u64>>,
}

/// Where one name is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tab {
    /// The agent; none for the main chat.
    pub id: Option<u64>,
    /// The first column of the name.
    pub from: usize,
    /// The column after it.
    pub to: usize,
}

/// The names that are drawn, left to right.
pub type Spread = Vec<Tab>;

/// The space between two names.
const GAP: usize = 3;
/// The space before the first name.
const LEAD: usize = 2;
/// The fewest columns a cut name keeps.
const NAME_FLOOR: usize = 4;
/// What the keys do, after the names, where there is room.
const AWAY: &str = "↓ choose";
const HERE: &str = "← → · enter opens";

/// A state in one short word or two.
fn short(state: State) -> &'static str {
    match state {
        State::Asking => "asking",
        State::Queued => "queued",
        State::Held => "held",
        other => other.word(),
    }
}

/// One name as it is drawn, the one on screen in brackets, cut to `room` columns.
fn label(agent: Option<&Listed>, shown: bool, room: usize) -> String {
    let tail = agent.map(|agent| format!(": {}", short(agent.state))).unwrap_or_default();
    let name = agent.map_or("main", |agent| agent.name.as_str());
    let spare = room.saturating_sub(text_width(&tail) + 2 * usize::from(shown)).max(NAME_FLOOR);
    let name = clip_width(name, spare);
    if shown { format!("[{name}{tail}]") } else { format!("{name}{tail}") }
}

/// The columns the names at `kept` take, with the count of those left out.
fn taken(widths: &[usize], kept: &[usize]) -> usize {
    let names: usize = kept.iter().map(|index| widths[*index]).sum();
    let hidden = widths.len() - kept.len();
    let more = if hidden > 0 { GAP + text_width(&more_words(hidden)) } else { 0 };
    LEAD + names + GAP * kept.len().saturating_sub(1) + more
}

fn more_words(hidden: usize) -> String {
    format!("+{hidden} more")
}

/// Which names fit: main and the chosen one always, then the others from the left.
fn fitting(widths: &[usize], chosen: usize, room: usize) -> Vec<usize> {
    let mut kept = vec![0];
    if chosen > 0 {
        kept.push(chosen);
    }
    for index in (1..widths.len()).filter(|index| *index != chosen) {
        let mut more = kept.clone();
        more.push(index);
        if taken(widths, &more) > room {
            break;
        }
        kept = more;
    }
    kept.sort_unstable();
    kept
}

/// The names in order, main first, each with its agent's number and the words drawn.
/// Only the chosen one is cut; another that is too wide is left out instead.
fn labels(bar: &Bar, chosen: usize, room: usize) -> Vec<(Option<u64>, String)> {
    let count = if bar.agents.len() > 1 { GAP + text_width(&more_words(bar.agents.len())) } else { 0 };
    let left = room.saturating_sub(LEAD + "[main]".len() + GAP + count);
    let all = std::iter::once(None).chain(bar.agents.iter().map(Some));
    let drawn = |(index, agent): (usize, Option<&Listed>)| {
        let id = agent.map(|agent| agent.id);
        (id, label(agent, id == bar.shown, if index == chosen { left } else { usize::MAX }))
    };
    all.enumerate().map(drawn).collect()
}

/// The place of the chosen name in the list that has main first.
fn chosen_index(bar: &Bar) -> usize {
    let wanted = bar.focus.unwrap_or(bar.shown);
    wanted.and_then(|id| bar.agents.iter().position(|agent| agent.id == id)).map_or(0, |index| index + 1)
}

/// The row, and where each name in it is; nothing when there is no agent.
pub fn bar_row(bar: &Bar, room: usize, theme: &Theme) -> (String, Spread) {
    if bar.agents.is_empty() {
        return (String::new(), Spread::new());
    }
    let chosen = chosen_index(bar);
    let labels = labels(bar, chosen, room);
    let widths: Vec<usize> = labels.iter().map(|(_, words)| text_width(words)).collect();
    let kept = fitting(&widths, chosen, room);
    let (mut row, mut spread, mut col) = (String::new(), Spread::new(), 0);
    for (place, index) in kept.iter().enumerate() {
        let (id, words) = &labels[*index];
        let pointed = bar.focus == Some(*id);
        row.push_str(&before(place, pointed, theme));
        col += if place == 0 { LEAD } else { GAP };
        let usual = if *id == bar.shown { Tone::Accent } else { Tone::Grey };
        row.push_str(&theme.paint(if pointed { Tone::Info } else { usual }, words));
        let to = col + widths[*index];
        spread.push(Tab { id: *id, from: col.min(room), to: to.min(room) });
        col = to;
    }
    let row = after(row, col, (labels.len() - kept.len(), bar.focus.is_some()), room, theme);
    (row, spread)
}

/// The space before the name at `place`, with the pointer when the arrows are on it.
fn before(place: usize, pointed: bool, theme: &Theme) -> String {
    let wide = if place == 0 { LEAD } else { GAP };
    if !pointed {
        return " ".repeat(wide);
    }
    format!("{}{} ", " ".repeat(wide - 2), theme.paint(Tone::Info, POINTER))
}

/// The count of names left out, then what the keys do where there is room.
fn after(mut row: String, mut col: usize, (hidden, focused): (usize, bool), room: usize, theme: &Theme) -> String {
    if hidden > 0 {
        let more = more_words(hidden);
        col += GAP + text_width(&more);
        row.push_str(&format!("{}{}", " ".repeat(GAP), theme.paint(Tone::Grey, &more)));
    }
    let keys = if focused { HERE } else { AWAY };
    if col + GAP + text_width(keys) <= room {
        row.push_str(&format!("{}{}", " ".repeat(GAP), theme.paint(Tone::Faint, keys)));
    }
    crate::ansi::clip_styled(&row, room)
}
