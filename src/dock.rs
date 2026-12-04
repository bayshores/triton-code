//! The input area at the bottom of the screen. From the top: messages waiting
//! their turn, the working row while the agent works, a rule, the input, a rule,
//! then the status row and the mode row. The command, skill and file lists open
//! above the top rule; the key list takes the place of the two bottom rows; a
//! dialog takes the place of everything.

use crate::agent_bar::{Bar, Spread, bar_row};
use crate::ansi::clip_styled;
use crate::approval::Card;
use crate::args::Mode;
use crate::commands::{MenuItem, command_list};
use crate::dialog::dialog_dock;
use crate::look::{PROMPT, SENT, WAVE_FRAMES};
use crate::modes::mode_look;
use crate::outcome::format_tokens;
use crate::panel::Panel;
use crate::panel_view::panel_dock;
use crate::paths::clip_start;
use crate::rows::Ctx;
use crate::team::summary;
use crate::theme::{Tone, strip_ansi};
use crate::update::{Found, footer_text};
use crate::width::{char_width, clip_width, text_width};

/// What the input area shows.
#[derive(Clone, Copy, Debug, Default)]
pub struct DockState<'a> {
    /// The mode the next message is sent under.
    pub mode: Mode,
    /// The gateway model.
    pub model: &'a str,
    /// The effort level that is sent with a message, "" when none is.
    pub effort: &'a str,
    /// The git branch, "" when there is none.
    pub branch: &'a str,
    /// How full the conversation is, in percent, once known.
    pub context: Option<u64>,
    /// A turn or a shell command is running.
    pub busy: bool,
    /// How long it has run.
    pub seconds: u64,
    /// The tokens this turn has used so far.
    pub tokens: u64,
    /// The animation step.
    pub frame: usize,
    /// This turn's working word, for example "Surfing".
    pub word: &'a str,
    /// What runs is the user's own shell command.
    pub shell: bool,
    /// The question being asked, which takes the whole area.
    pub asking: Option<&'a Card>,
    /// The open management panel, which takes the whole area when no approval waits.
    pub panel: Option<&'a Panel>,
    /// Which answer is selected.
    pub choice: usize,
    /// The text being typed.
    pub chars: &'a [char],
    /// Where the next character goes.
    pub cursor: usize,
    /// Messages typed during a turn, sent when it ends.
    pub queued: &'a [String],
    /// Which row of the open list is selected.
    pub menu: usize,
    /// The list was put away with Escape.
    pub menu_off: bool,
    /// The key list is open.
    pub help: bool,
    /// How many teammates work, and how many are idle.
    pub team: (usize, usize),
    /// A one-line message that takes the mode row's place.
    pub notice: &'a str,
    /// The installed skills, offered after a `$`, and the plugins' commands, offered after a `/`.
    pub skills: &'a [MenuItem],
    /// Files offered for the "@" mention being typed; empty when there is none.
    pub files: &'a [String],
    /// The most rows a dialog may take; 0 for no limit.
    pub rows: usize,
    /// Typing went to the message box, so an arrow comes before the dialog takes an answer.
    pub locked: bool,
    /// The row of agents above the input; nothing is drawn without an agent.
    pub bar: Bar<'a>,
    /// In an agent's chat: its name, and whether ctrl+c stops it.
    pub talk: Option<(&'a str, bool)>,
    /// What the look for a newer version found, told at the right of the status row.
    pub update: Option<&'a Found>,
    /// With vim keys on, the vim mode ("NORMAL" or "INSERT") shown first on the mode row; "" when off.
    pub vim: &'a str,
    /// A search of the earlier inputs (Ctrl+R): what is searched for, and whether something matches.
    pub search: Option<(&'a str, bool)>,
    /// The first line the user's status line command printed, colors kept; "" for none.
    pub status_line: &'a str,
    /// How many background commands run.
    pub background: usize,
}

/// Where a character of the input is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spot {
    /// The row, counted from the input's first row.
    pub row: usize,
    /// The column.
    pub col: usize,
}

/// The rows of the open list: where they start, and which items they show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListSpan {
    /// The row of the first item shown.
    pub top: usize,
    /// The index of the first item shown.
    pub start: usize,
    /// How many items are shown.
    pub count: usize,
}

/// The rows one answer of a dialog is drawn on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    /// The first row.
    pub top: usize,
    /// How many rows.
    pub count: usize,
    /// Which answer, counted from the first.
    pub row: usize,
}

/// Lines to draw, and where the cursor goes (row within the lines, column).
/// For clicks: where the open list is, where each input position is, and the
/// rows of each answer of a dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dock {
    /// The rows, top to bottom.
    pub lines: Vec<String>,
    /// The cursor's row.
    pub row: usize,
    /// The cursor's column.
    pub col: usize,
    /// The open list, when there is one.
    pub list: Option<ListSpan>,
    /// The input's first row and the place of each character; empty in a dialog where nothing is typed.
    pub input: (usize, Vec<Spot>),
    /// The rows of each answer of a dialog.
    pub answers: Vec<Area>,
    /// Which dialog this is, so a click cannot answer one that took its place; 0 when there is none.
    pub serial: u64,
    /// The row of agents and where each name is on it.
    pub bar: Option<(usize, Spread)>,
}

/// The most list rows shown at once.
const LIST_ROWS: usize = 6;
pub(crate) const POINTER: &str = "▸";
const HELP_COLUMN: usize = 30;
const KEY_HELP: [(&str, &str); 17] = [
    ("/", "commands"),
    ("$", "skills"),
    ("@", "mention a file"),
    ("!", "shell command"),
    ("shift+tab", "next mode"),
    ("esc", "stop the turn"),
    ("shift+enter", "new line"),
    ("↑ ↓", "history"),
    ("ctrl+r", "search earlier inputs"),
    ("ctrl+g", "write in your editor"),
    ("↓ enter", "open an agent"),
    ("esc esc", "clear the input"),
    ("tab", "fill in from the list"),
    ("ctrl+o", "everything in full"),
    ("pgup pgdn", "scroll (full screen)"),
    ("ctrl+c ×2", "exit"),
    ("ctrl+d", "exit"),
];
/// Shown under an input that starts with "!".
const SHELL_HINT: &str = "shell command · runs here · the agent sees the output";

/// What the list offers for the text typed: after a slash the commands that
/// start with it (Triton Code's, then those in `extras`, which plugins bring),
/// after a dollar sign the skills in `extras` with it anywhere in their name.
/// An exact match comes first; nothing is offered once an argument has begun.
pub fn list_matches(text: &str, extras: &[MenuItem]) -> Vec<MenuItem> {
    if text.contains(char::is_whitespace) {
        return Vec::new();
    }
    let mut found: Vec<MenuItem> = match text.chars().next() {
        Some('/') => command_list().into_iter().chain(extras.iter().cloned()).filter(|item| item.name.starts_with(text)).collect(),
        Some('$') => extras.iter().filter(|skill| skill.name.starts_with('$') && skill.name[1..].contains(&text[1..])).cloned().collect(),
        _ => Vec::new(),
    };
    found.sort_by_key(|item| (item.name != text, !item.name.starts_with(text)));
    found
}

/// The whole input area for the state given.
pub fn build_dock(state: &DockState, ctx: &Ctx) -> Dock {
    let room = ctx.width.max(20);
    if let Some(card) = state.asking {
        return dialog_dock(card, state, room, ctx);
    }
    if let Some(panel) = state.panel {
        return panel_dock(panel, state.rows, room, ctx);
    }
    let shell = state.chars.first() == Some(&'!');
    let mut lines = queued_rows(state.queued, room, ctx);
    lines.extend(working_rows(state, room, ctx));
    lines.push(String::new());
    let bar = push_bar(&mut lines, state, room, ctx);
    let items = list_items(state, room);
    let list = (!items.is_empty()).then(|| list_window(lines.len(), items.len(), state.menu));
    lines.extend(list.iter().flat_map(|span| list_rows(&items, span, state.menu, room, ctx)));
    let tone = if shell { Tone::Shell } else { Tone::Rule };
    let rule = ctx.theme.paint(tone, &"─".repeat(room));
    let (rows, spots) = layout_input(state.chars, room, usize::from(shell));
    let prompt = if shell { ctx.theme.paint(Tone::Shell, "!") } else { ctx.theme.paint(Tone::Accent, PROMPT) };
    let top = lines.len() + 1;
    lines.push(state.talk.map_or_else(|| rule.clone(), |(name, _)| named_rule(name, tone, room, ctx)));
    lines.extend(prompted(&rows, &prompt));
    lines.push(rule);
    lines.extend(below_rows(state, room, ctx));
    let at = spots[state.cursor.min(state.chars.len())];
    Dock { lines, row: top + at.row, col: at.col, list, input: (top, spots), answers: Vec::new(), serial: 0, bar }
}

/// Add the row of agents, when there is one. Returns its row and where the names are.
fn push_bar(lines: &mut Vec<String>, state: &DockState, room: usize, ctx: &Ctx) -> Option<(usize, Spread)> {
    let (row, spread) = bar_row(&state.bar, room, &ctx.theme);
    if spread.is_empty() {
        return None;
    }
    lines.push(row);
    Some((lines.len() - 1, spread))
}

/// The rule above the input in an agent's chat: whom the message goes to.
fn named_rule(name: &str, tone: Tone, room: usize, ctx: &Ctx) -> String {
    let words = clip_width(&format!("to {name}"), room.saturating_sub(6));
    let rest = room.saturating_sub(4 + text_width(&words));
    let paint = |tone, text: &str| ctx.theme.paint(tone, text);
    format!("{} {} {}", paint(tone, "──"), paint(Tone::Accent, &words), paint(tone, &"─".repeat(rest)))
}

/// The rows of the input, the first with the prompt in its color.
pub(crate) fn prompted(rows: &[String], prompt: &str) -> Vec<String> {
    rows.iter().enumerate().map(|(index, row)| if index == 0 { format!("{prompt}{}", row.trim_start_matches(PROMPT)) } else { row.clone() }).collect()
}

/// Messages typed during the turn, then when they will be sent.
fn queued_rows(queued: &[String], room: usize, ctx: &Ctx) -> Vec<String> {
    if queued.is_empty() {
        return Vec::new();
    }
    let one_line = |text: &String| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let row = |text: &String| ctx.theme.paint(Tone::Grey, &clip_width(&format!("{SENT} {}", one_line(text)), room));
    let mut rows: Vec<String> = std::iter::once(String::new()).chain(queued.iter().map(row)).collect();
    rows.push(ctx.theme.paint(Tone::Grey, &clip_width("  queued · sends when this turn ends", room)));
    rows
}

/// While the agent works: a moving wave, the turn's word, how long, and the tokens so far.
fn working_rows(state: &DockState, room: usize, ctx: &Ctx) -> Vec<String> {
    if !state.busy {
        return Vec::new();
    }
    let word = if state.shell {
        "Running"
    } else if state.word.is_empty() {
        "Working"
    } else {
        state.word
    };
    let head = format!("{} {word}…", WAVE_FRAMES[state.frame % WAVE_FRAMES.len()]);
    let mut facts = vec![format!("{}s", state.seconds)];
    if state.tokens > 0 {
        facts.push(format!("{} tokens", format_tokens(state.tokens)));
    }
    let detail = if state.seconds < 1 && facts.len() == 1 { String::new() } else { format!(" {}", facts.join(" · ")) };
    let detail = clip_width(&detail, room.saturating_sub(text_width(&head)));
    vec![String::new(), format!("{}{}", ctx.theme.paint(Tone::Accent, &head), ctx.theme.paint(Tone::Grey, &detail))]
}

/// Under the input: the key list, or the status row and the mode row.
fn below_rows(state: &DockState, room: usize, ctx: &Ctx) -> Vec<String> {
    if state.help {
        return help_rows(room, ctx);
    }
    let context = state.context.map(|percent| format!("{percent}% context")).unwrap_or_default();
    let effort = if state.effort.is_empty() { String::new() } else { format!("effort {}", state.effort) };
    let facts: Vec<&str> = [state.model, &effort, state.branch, &context].into_iter().filter(|fact| !fact.is_empty()).collect();
    let status = status_row(&format!("  {}", facts.join(" · ")), state, room, ctx);
    vec![status, mode_row(state, room, ctx)]
}

/// The status row: the facts, or the status line in their place, on the left and,
/// when there is one, the update line on the right.
fn status_row(facts: &str, state: &DockState, room: usize, ctx: &Ctx) -> String {
    // The screen leaves the last column empty, so the line ends one before it.
    let room = room - 1;
    let spin = |(line, tone): (String, Tone)| (format!("{} {line}", WAVE_FRAMES[state.frame % WAVE_FRAMES.len()]), tone);
    let moving = state.update.is_some_and(|found| matches!(found, Found::Checking | Found::Installing(_)));
    let right = state.update.and_then(footer_text).map(|right| if moving { spin(right) } else { right }).filter(|(line, _)| text_width(line) + 4 <= room);
    let space = right.as_ref().map_or(room, |(line, _)| room - text_width(line) - 2);
    let left = if state.status_line.is_empty() {
        ctx.theme.paint(Tone::Grey, &clip_width(facts, space))
    } else {
        format!("  {}", clip_styled(state.status_line, space.saturating_sub(2)))
    };
    let Some((line, tone)) = right else { return left };
    let gap = " ".repeat(room.saturating_sub(text_width(&strip_ansi(&left)) + text_width(&line)));
    format!("{left}{gap}{}", ctx.theme.paint(tone, &line))
}

/// The mode in its color and what the keys do now; a search, a notice or the shell hint takes its place.
/// With vim keys on, the vim mode comes first.
fn mode_row(state: &DockState, room: usize, ctx: &Ctx) -> String {
    if let Some((query, found)) = state.search {
        let keys = if found { "ctrl+r older · enter takes it" } else { "nothing found · esc leaves" };
        let row = clip_width(&format!("  search earlier: {query} · {keys}"), room);
        return ctx.theme.paint(Tone::Accent, &row);
    }
    if !state.notice.is_empty() {
        return ctx.theme.paint(Tone::Grey, &clip_width(&format!("  {}", state.notice), room));
    }
    if state.chars.first() == Some(&'!') {
        return ctx.theme.paint(Tone::Shell, &clip_width(&format!("  {SHELL_HINT}"), room));
    }
    let vim = if state.vim.is_empty() { String::new() } else { format!("{} · ", state.vim) };
    let word = state.mode.word();
    let rest = clip_width(&key_words(state), room.saturating_sub(2 + vim.len() + word.len()));
    let vim = if vim.is_empty() { vim } else { ctx.theme.paint(Tone::Accent, &vim) };
    format!("  {vim}{}{}", ctx.theme.paint(mode_look(state.mode).tone, word), ctx.theme.paint(Tone::Grey, &rest))
}

/// What the keys do now, after the team's count when there is one.
fn key_words(state: &DockState) -> String {
    if let Some((name, stops)) = state.talk {
        let stop = if stops { format!(" · ctrl+c stops {name}") } else { String::new() };
        return format!(" · esc goes back{stop}");
    }
    let (working, idle) = state.team;
    let keys = match (state.busy, working) {
        (true, 0) => "esc stops the turn · enter queues a message",
        (true, _) => "esc stops all · enter queues a message",
        (false, 0) => "shift+tab switches · / commands · ? keys",
        (false, _) => "esc stops the team",
    };
    let background = if state.background > 0 { format!("{} in background (/bg)", state.background) } else { String::new() };
    let counts: Vec<String> = [summary(working, idle), background].into_iter().filter(|count| !count.is_empty()).collect();
    let gap = if counts.is_empty() { "" } else { " · " };
    format!(" · {}{gap}{keys}", counts.join(" · "))
}

/// What the open list holds: matching commands or skills, or files for an "@" mention.
fn list_items(state: &DockState, room: usize) -> Vec<MenuItem> {
    if state.menu_off || state.help {
        return Vec::new();
    }
    let typed: String = state.chars.iter().collect();
    let matches = list_matches(&typed, state.skills);
    if !matches.is_empty() {
        return matches;
    }
    let file = |path: &String| MenuItem { name: clip_start(path, room.saturating_sub(6).max(10)), about: String::new() };
    state.files.iter().map(file).collect()
}

/// Which items are shown: at most LIST_ROWS, the window following the chosen one.
fn list_window(top: usize, total: usize, chosen: usize) -> ListSpan {
    let chosen = chosen.min(total - 1);
    let start = (chosen + 1).saturating_sub(LIST_ROWS).min(total.saturating_sub(LIST_ROWS));
    ListSpan { top, start, count: LIST_ROWS.min(total - start) }
}

fn list_rows(items: &[MenuItem], span: &ListSpan, chosen: usize, room: usize, ctx: &Ctx) -> Vec<String> {
    let chosen = chosen.min(items.len() - 1);
    let shown = &items[span.start..span.start + span.count];
    let pad = shown.iter().map(|item| item.name.chars().count() + 2).max().unwrap_or(0).max(14);
    let row = |(index, item): (usize, &MenuItem)| {
        let picked = span.start + index == chosen;
        let text = if item.about.is_empty() { item.name.clone() } else { format!("{:<pad$}{}", item.name, item.about) };
        let row = clip_width(&format!("  {} {text}", if picked { POINTER } else { " " }), room);
        ctx.theme.paint(if picked { Tone::Info } else { Tone::Grey }, &row)
    };
    let mut rows: Vec<String> = shown.iter().enumerate().map(row).collect();
    let hidden = items.len() - shown.len();
    if hidden > 0 {
        rows.push(ctx.theme.paint(Tone::Grey, &clip_width(&format!("    {hidden} more · ↑↓ to move, or keep typing"), room)));
    }
    rows
}

/// The keys as "key  what it does", in as many columns as fit, three at most.
fn help_rows(room: usize, ctx: &Ctx) -> Vec<String> {
    let columns = (room.saturating_sub(2) / HELP_COLUMN).clamp(1, 3);
    let cell = |(key, action): &(&str, &str)| format!("{:<width$}", format!("{key:<11}{action}"), width = HELP_COLUMN);
    let cells: Vec<String> = KEY_HELP.iter().map(cell).collect();
    let row = |cells: &[String]| ctx.theme.paint(Tone::Grey, &clip_width(&format!("  {}", cells.concat().trim_end()), room));
    cells.chunks(columns).map(row).collect()
}

/// The input as rows after the two-column prompt, wrapped between words, and
/// the place of every character plus the place after the last. The first
/// `skip` characters are not drawn (the "!" of a shell line, which the prompt shows).
pub fn layout_input(chars: &[char], width: usize, skip: usize) -> (Vec<String>, Vec<Spot>) {
    let room = width.saturating_sub(1).max(4);
    let mut rows = vec![format!("{PROMPT} ")];
    let mut spots: Vec<Spot> = Vec::new();
    let (mut col, mut space) = (2, None);
    for (index, &character) in chars.iter().enumerate() {
        if index < skip {
            spots.push(Spot { row: 0, col: 2 });
            continue;
        }
        let wide = if character == '\n' { 0 } else { char_width(character) };
        if col + wide > room {
            col = wrap_row(chars, (index, wide, room), space.take(), &mut rows, &mut spots);
        }
        spots.push(Spot { row: rows.len() - 1, col });
        match character {
            '\n' => {
                rows.push("  ".to_string());
                (col, space) = (2, None);
                continue;
            }
            ' ' => space = Some(index),
            _ => {}
        }
        rows.last_mut().expect("a row").push(character);
        col += wide;
    }
    spots.push(Spot { row: rows.len() - 1, col });
    (rows, spots)
}

/// The row is full: start a new one. The word being typed moves down with it
/// when the row has a space to break at. Returns the column to go on from.
fn wrap_row(chars: &[char], (index, wide, room): (usize, usize, usize), space: Option<usize>, rows: &mut Vec<String>, spots: &mut [Spot]) -> usize {
    let last = rows.len() - 1;
    let from = space.filter(|space| spots[*space].row == last).map_or(index, |space| space + 1);
    let moved: String = chars[from..index].iter().collect();
    let kept = rows[last].len() - moved.len();
    rows[last].truncate(kept);
    rows.push(format!("  {moved}"));
    let mut col = 2;
    for each in from..index {
        spots[each] = Spot { row: last + 1, col };
        col += char_width(chars[each]);
    }
    if col + wide > room && col > 2 {
        rows.push("  ".to_string());
        return 2;
    }
    col
}
