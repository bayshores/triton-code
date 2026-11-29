//! The input area at the bottom of the screen. From the top: messages waiting
//! their turn, the working row while the agent works, a rule, the input, a rule,
//! then the status row and the mode row. The command, skill and file lists open
//! above the top rule; the key list takes the place of the two bottom rows; an
//! approval takes the place of everything.

use crate::approval::{Card, CardKind};
use crate::args::Mode;
use crate::commands::{MenuItem, command_list};
use crate::look::{PROMPT, SENT, WAVE_FRAMES};
use crate::modes::mode_look;
use crate::outcome::{format_tokens, more_lines};
use crate::paths::clip_start;
use crate::rows::{Ctx, change_preview};
use crate::team::summary;
use crate::theme::Tone;
use crate::width::{char_width, clip_width, text_width, wrap_text, wrap_words};

/// What the input area shows.
#[derive(Clone, Copy, Debug)]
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

/// Lines to draw, and where the cursor goes (row within the lines, column).
/// For clicks: where the open list is, where each input position is, and the
/// first row of each approval answer.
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
    /// The input's first row and the place of each character; empty in an approval.
    pub input: (usize, Vec<Spot>),
    /// The first row of each answer of an approval.
    pub answers: Vec<usize>,
}

/// The most rows of preview an approval shows.
const BODY_ROWS: usize = 14;
/// The most list rows shown at once.
const LIST_ROWS: usize = 6;
const POINTER: &str = "▸";
const HELP_COLUMN: usize = 30;
const KEY_HELP: [(&str, &str); 14] = [
    ("/", "commands"),
    ("$", "skills"),
    ("@", "mention a file"),
    ("!", "shell command"),
    ("shift+tab", "next mode"),
    ("esc", "stop the turn"),
    ("\\ + enter", "new line"),
    ("↑ ↓", "history"),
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
        return approval_dock(card, state, room, ctx);
    }
    let shell = state.chars.first() == Some(&'!');
    let mut lines = queued_rows(state.queued, room, ctx);
    lines.extend(working_rows(state, room, ctx));
    lines.push(String::new());
    let items = list_items(state, room);
    let list = (!items.is_empty()).then(|| list_window(lines.len(), items.len(), state.menu));
    lines.extend(list.iter().flat_map(|span| list_rows(&items, span, state.menu, room, ctx)));
    let rule = ctx.theme.paint(if shell { Tone::Shell } else { Tone::Rule }, &"─".repeat(room));
    let (rows, spots) = layout_input(state.chars, room, usize::from(shell));
    let prompt = if shell { ctx.theme.paint(Tone::Shell, "!") } else { ctx.theme.paint(Tone::Accent, PROMPT) };
    let top = lines.len() + 1;
    lines.push(rule.clone());
    lines.extend(prompted(&rows, &prompt));
    lines.push(rule);
    lines.extend(below_rows(state, room, ctx));
    let at = spots[state.cursor.min(state.chars.len())];
    Dock { lines, row: top + at.row, col: at.col, list, input: (top, spots), answers: Vec::new() }
}

/// The rows of the input, the first with the prompt in its color.
fn prompted(rows: &[String], prompt: &str) -> Vec<String> {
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
    rows.push(ctx.theme.paint(Tone::Grey, "  queued · sends when this turn ends"));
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
    let status = ctx.theme.paint(Tone::Grey, &clip_width(&format!("  {}", facts.join(" · ")), room));
    vec![status, mode_row(state, room, ctx)]
}

/// The mode in its color and what the keys do now; a notice or the shell hint takes its place.
fn mode_row(state: &DockState, room: usize, ctx: &Ctx) -> String {
    if !state.notice.is_empty() {
        return ctx.theme.paint(Tone::Grey, &clip_width(&format!("  {}", state.notice), room));
    }
    if state.chars.first() == Some(&'!') {
        return ctx.theme.paint(Tone::Shell, &clip_width(&format!("  {SHELL_HINT}"), room));
    }
    let word = state.mode.word();
    let rest = clip_width(&key_words(state), room.saturating_sub(2 + word.len()));
    format!("  {}{}", ctx.theme.paint(mode_look(state.mode).tone, word), ctx.theme.paint(Tone::Grey, &rest))
}

/// What the keys do now, after the team's count when there is one.
fn key_words(state: &DockState) -> String {
    let (working, idle) = state.team;
    let keys = match (state.busy, working) {
        (true, 0) => "esc stops the turn · enter queues a message",
        (true, _) => "esc stops all · enter queues a message",
        (false, 0) => "shift+tab switches · / commands · ? keys",
        (false, _) => "esc stops the team",
    };
    let team = summary(working, idle);
    let gap = if team.is_empty() { "" } else { " · " };
    format!(" · {team}{gap}{keys}")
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
        rows.push(ctx.theme.paint(Tone::Grey, &format!("    {hidden} more · ↑↓ to move, or keep typing")));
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

/// The approval: a rule, what the action is, a preview between dashed rules, the question and the answers.
fn approval_dock(card: &Card, state: &DockState, room: usize, ctx: &Ctx) -> Dock {
    let (theme, choice) = (&ctx.theme, state.choice);
    let mut lines = approval_head(card, room, ctx);
    lines.extend(question_rows(card, room, ctx));
    if !card.entry.is_empty() {
        return entry_dock(card, state, lines, room, ctx);
    }
    let mut answers = Vec::new();
    for (index, label) in card.options.iter().enumerate() {
        answers.push(lines.len());
        let detail = card.details.get(index).map_or("", String::as_str);
        lines.extend(answer_rows(label, detail, index, index == choice, room, ctx));
    }
    lines.push(String::new());
    lines.push(theme.paint(Tone::Grey, &clip_width(" ↑↓ choose · enter confirm · 1-9 pick · esc says no", room)));
    let row = answers.get(choice.min(answers.len().saturating_sub(1))).copied().unwrap_or(0);
    Dock { lines, row, col: 0, list: None, input: (0, Vec::new()), answers }
}

/// A field whose answer is typed: what to type, the line being typed, and the keys.
fn entry_dock(card: &Card, state: &DockState, mut lines: Vec<String>, room: usize, ctx: &Ctx) -> Dock {
    let grey = |text: &str| ctx.theme.paint(Tone::Grey, text);
    lines.extend(wrap_words(&card.entry, room.saturating_sub(2).max(10), 0).split('\n').map(|row| grey(&format!(" {row}"))));
    let (rows, spots) = layout_input(state.chars, room, 0);
    let top = lines.len();
    lines.extend(prompted(&rows, &ctx.theme.paint(Tone::Accent, PROMPT)));
    lines.push(String::new());
    lines.push(grey(&clip_width(" enter confirm · esc cancels the form", room)));
    let at = spots[state.cursor.min(state.chars.len())];
    Dock { lines, row: top + at.row, col: at.col, list: None, input: (top, spots), answers: Vec::new() }
}

/// The top of an approval: a rule, the heading, the grey line under it, and the preview between dashed rules.
fn approval_head(card: &Card, room: usize, ctx: &Ctx) -> Vec<String> {
    let theme = &ctx.theme;
    let word = if card.kind == CardKind::Form { "answer" } else { "approve" };
    let rule = format!("── {word} {}", "─".repeat(room.saturating_sub(word.len() + 4)));
    let mut lines = vec![String::new(), theme.paint(Tone::Warn, &rule), format!(" {}", theme.paint(Tone::Bold, &clip_width(&card.title, room - 2)))];
    if !card.note.is_empty() {
        lines.push(format!(" {}", theme.paint(Tone::Grey, &clip_width(&card.note, room - 2))));
    }
    let preview = preview_rows(card, room, ctx);
    if !preview.is_empty() {
        let dashes = theme.paint(Tone::Faint, &"╌".repeat(room));
        lines.push(dashes.clone());
        lines.extend(preview);
        lines.push(dashes);
    }
    lines
}

/// The question, wrapped, with the file it names in bold.
fn question_rows(card: &Card, room: usize, ctx: &Ctx) -> Vec<String> {
    let bold = |row: &str| match row.rfind(&card.subject) {
        Some(at) if !card.subject.is_empty() => format!(" {}{}{}", &row[..at], ctx.theme.paint(Tone::Bold, &card.subject), &row[at + card.subject.len()..]),
        _ => format!(" {row}"),
    };
    wrap_words(&card.question, room.saturating_sub(2).max(10), 0).split('\n').map(bold).collect()
}

/// What the action will do: the lines of a change, or the rows the card holds.
/// A plan is not repeated: the conversation above shows it whole.
fn preview_rows(card: &Card, room: usize, ctx: &Ctx) -> Vec<String> {
    let rows: Vec<String> = match card.kind {
        CardKind::Plan => Vec::new(),
        CardKind::Change => change_preview(&card.files, ctx),
        _ => card.body.iter().flat_map(|row| body_rows(row, room)).collect(),
    };
    let more = rows.len().saturating_sub(BODY_ROWS);
    let cut = (more > 0).then(|| ctx.theme.paint(Tone::Grey, &more_lines(more)));
    rows.into_iter().take(BODY_ROWS).chain(cut).map(|row| format!(" {row}")).collect()
}

/// A preview row; a long one wraps and continues further in.
fn body_rows(row: &str, room: usize) -> Vec<String> {
    let pieces = wrap_text(&row.replace('\t', "  "), room.saturating_sub(6).max(10));
    pieces.into_iter().enumerate().map(|(index, piece)| format!("{}{piece}", if index == 0 { " " } else { "   " })).collect()
}

/// One numbered answer; a long one wraps under its own text, and what there is
/// to say about it follows in grey. The chosen one has the pointer.
fn answer_rows(label: &str, detail: &str, index: usize, chosen: bool, room: usize, ctx: &Ctx) -> Vec<String> {
    let theme = &ctx.theme;
    let wide = room.saturating_sub(7).max(10);
    let lit = |text: &str| if chosen { theme.paint(Tone::Info, text) } else { text.to_string() };
    let number = theme.paint(Tone::Grey, &format!("{}.", index + 1));
    let first = |text: &str| format!(" {} {number} {}", lit(if chosen { POINTER } else { " " }), lit(text));
    let label = wrap_words(label, wide, 0);
    let mut rows: Vec<String> = label.split('\n').enumerate().map(|(row, text)| if row == 0 { first(text) } else { format!("      {}", lit(text)) }).collect();
    if !detail.is_empty() {
        rows.extend(wrap_words(detail, wide, 0).split('\n').map(|text| format!("      {}", theme.paint(Tone::Grey, text))));
    }
    rows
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
            col = wrap_row(chars, index, space.take(), &mut rows, &mut spots);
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
fn wrap_row(chars: &[char], index: usize, space: Option<usize>, rows: &mut Vec<String>, spots: &mut [Spot]) -> usize {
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
    col
}
