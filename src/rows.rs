//! Each conversation item as rows of styled text, at a given width. This is
//! where Triton Code's own look lives; the symbols come from `look`.

use crate::ansi::{clip_styled, wrap_styled};
use crate::look::{NAME, NOTICE, SENT, STEP_CLOSE, STEP_OPEN, WAVE};
use crate::markdown::style_markdown;
use crate::outcome::{DiffLine, Shown, clock, count, diff_lines, format_span, format_tokens, more_lines, outcome_lines, step_argument, step_name};
use crate::table::is_table_row;
use crate::theme::{Theme, Tone};
use crate::transcript::{Act, Answer, BannerInfo, Entry, FileChange, Item, Note, PlanState, Quiet, Step, Thought, Work, is_settled};
use crate::width::{clip_width, wrap_text};

/// What drawing needs to know.
#[derive(Clone, Copy, Debug)]
pub struct Ctx<'a> {
    /// The colors.
    pub theme: Theme,
    /// The columns of the screen.
    pub width: usize,
    /// The working folder; paths inside it lose it.
    pub cwd: Option<&'a str>,
    /// The home folder, shown as `~`.
    pub home: &'a str,
    /// The detail view: groups are open and results are shown in full.
    pub verbose: bool,
    /// The time, in milliseconds.
    pub now: u64,
    /// How many seconds local time is ahead of UTC.
    pub utc_offset: i64,
}

/// The trident, three rows high.
pub const TRIDENT: [&str; 3] = ["█ █ █", "▀███▀", "  █  "];
/// The most rows of a change shown before it is opened.
const DIFF_ROWS: usize = 12;
const STEP_SIDE: &str = "│";

impl Ctx<'_> {
    fn paint(&self, tone: Tone, text: &str) -> String {
        self.theme.paint(tone, text)
    }

    /// The columns left after an indent of `taken`.
    fn room(&self, taken: usize) -> usize {
        self.width.saturating_sub(taken).max(1)
    }
}

/// The whole conversation as rows.
pub fn layout_rows(entries: &[Entry], ctx: &Ctx) -> Vec<String> {
    (0..entries.len()).flat_map(|index| spaced_rows(entries, index, ctx)).collect()
}

/// The rows of a whole conversation, and for each row the index of the item it belongs to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Laid {
    /// The rows.
    pub rows: Vec<String>,
    /// For each row, its item's place in the conversation.
    pub owners: Vec<usize>,
}

/// Rows that were drawn before, by the item's id, kept until the item or the way it is drawn changes.
pub type RowCache = std::collections::HashMap<u64, ((u64, usize, bool, bool), Vec<String>)>;

/// The whole conversation as rows that know their item. Items that will not
/// change again are laid out once and kept in `cache`.
pub fn layout_owned(entries: &[Entry], ctx: &Ctx, cache: &mut RowCache) -> Laid {
    if cache.len() > entries.len() + 64 {
        cache.retain(|uid, _| entries.iter().any(|entry| entry.uid == *uid));
    }
    let mut laid = Laid::default();
    for (index, entry) in entries.iter().enumerate() {
        let key = (entry.rev, ctx.width, ctx.verbose, index == 0);
        let rows = match cache.get(&entry.uid) {
            Some((kept, rows)) if *kept == key => rows.clone(),
            _ => {
                let rows = spaced(index, &entry.item, ctx);
                if is_settled(&entry.item) {
                    cache.insert(entry.uid, (key, rows.clone()));
                }
                rows
            }
        };
        laid.owners.extend(std::iter::repeat_n(index, rows.len()));
        laid.rows.extend(rows);
    }
    laid
}

/// One item with the empty row above it; the first item has none, and neither
/// has a note that belongs to the item above.
pub fn spaced_rows(entries: &[Entry], index: usize, ctx: &Ctx) -> Vec<String> {
    spaced(index, &entries[index].item, ctx)
}

fn spaced(index: usize, item: &Item, ctx: &Ctx) -> Vec<String> {
    let joined = index == 0 || matches!(item, Item::Note(note) if note.mark);
    let gap = if joined { None } else { Some(String::new()) };
    gap.into_iter().chain(item_rows(item, ctx)).collect()
}

/// How many of an item's spaced rows will not change any more. An answer that
/// is still streaming is final up to its last complete line; a table at its end
/// is held back, because another row can change its column widths.
pub fn stable_count(entries: &[Entry], index: usize, ctx: &Ctx) -> usize {
    let item = &entries[index].item;
    let Item::Answer(answer) = item else {
        return if is_settled(item) || matches!(item, Item::Note(_)) { spaced(index, item, ctx).len() } else { 0 };
    };
    if answer.done {
        return spaced(index, item, ctx).len();
    }
    let mut lines: Vec<&str> = answer.text[..answer.text.rfind('\n').map_or(0, |at| at + 1)].split('\n').collect();
    while lines.last().is_some_and(|line| line.is_empty() || is_table_row(line)) {
        lines.pop();
    }
    if lines.is_empty() {
        return 0;
    }
    let whole = Item::Answer(Answer { text: lines.join("\n"), ..answer.clone() });
    spaced(index, &whole, ctx).len()
}

/// One item as rows.
pub fn item_rows(item: &Item, ctx: &Ctx) -> Vec<String> {
    match item {
        Item::Banner(info) => banner_rows(info, ctx),
        Item::User(text) => user_rows(text, ctx),
        Item::Answer(answer) => answer_rows(&answer.text, ctx),
        Item::Step(step) => step_rows(step, ctx),
        Item::Work(work) => work_rows(work, ctx),
        Item::Note(note) => note_rows(note, ctx),
        Item::Plan { text, state } => plan_rows(text, *state, ctx),
        Item::End { word, ms, tokens, at } => vec![end_row(word, *ms, *tokens, *at, ctx)],
    }
}

/// The header: the trident beside the name, the model and the folder, then the notice.
fn banner_rows(info: &BannerInfo, ctx: &Ctx) -> Vec<String> {
    let room = ctx.room(7);
    let name = clip_styled(&format!("{} {}", ctx.paint(Tone::Bold, NAME), ctx.paint(Tone::Grey, &info.version)), room);
    let beside = [name, ctx.paint(Tone::Info, &clip_width(&info.model, room)), ctx.paint(Tone::Grey, &clip_width(&info.folder, room))];
    let mut rows: Vec<String> = TRIDENT.iter().zip(beside).map(|(part, text)| format!("{}  {text}", ctx.paint(Tone::Accent, part))).collect();
    rows.extend(wrap_styled(NOTICE, ctx.room(0)).iter().map(|row| ctx.paint(Tone::Faint, row)));
    rows
}

/// What the user sent: a gold bar beside every row.
fn user_rows(text: &str, ctx: &Ctx) -> Vec<String> {
    let bar = ctx.paint(Tone::Accent, SENT);
    let row = |row: String| if row.is_empty() { bar.clone() } else { format!("{bar} {row}") };
    text.split('\n').flat_map(|line| if line.is_empty() { vec![String::new()] } else { wrap_text(line, ctx.room(2)) }).map(row).collect()
}

/// Markdown, two columns in, with no mark.
fn answer_rows(text: &str, ctx: &Ctx) -> Vec<String> {
    let room = ctx.room(2);
    let styled = style_markdown(text.trim_end().trim_start_matches('\n'), ctx.theme, Some(room));
    let indent = |row: String| if row.is_empty() { row } else { format!("  {row}") };
    styled.split('\n').flat_map(|line| if line.is_empty() { vec![String::new()] } else { wrap_styled(line, room) }).map(indent).collect()
}

/// The color of a step's bracket: grey while it runs, green when it worked, red when it failed.
fn step_tone(step: &Step) -> Tone {
    match &step.outcome {
        _ if step.denied || step.asking => Tone::Warn,
        Some(outcome) if outcome.failed => Tone::Bad,
        Some(_) => Tone::Ok,
        None => Tone::Grey,
    }
}

/// A step: `┌ Run cargo test`, what it returned beside `│`, and `└` on its last row.
fn step_rows(step: &Step, ctx: &Ctx) -> Vec<String> {
    let (tone, name) = (step_tone(step), step_name(&step.act));
    let all = ctx.verbose || step.open;
    let shown = Shown { cwd: ctx.cwd, home: ctx.home, room: ctx.room(name.len() + 3), all };
    let head = format!("{} {} {}", ctx.paint(tone, STEP_OPEN), ctx.paint(Tone::Bold, name), step_argument(step, &shown));
    let mut body = runs_on_rows(step, ctx);
    body.extend(change_rows(step, all, ctx));
    let text_tone = if tone == Tone::Ok { Tone::Grey } else { tone };
    let under = Shown { room: ctx.room(2), ..shown };
    body.extend(state_lines(step, &under, ctx.now).iter().map(|line| ctx.paint(text_tone, line)));
    let last = body.len().saturating_sub(1);
    let side = |(index, row): (usize, String)| format!("{} {row}", ctx.paint(tone, if index == last { STEP_CLOSE } else { STEP_SIDE }));
    std::iter::once(head.trim_end().to_string()).chain(body.into_iter().enumerate().map(side)).collect()
}

/// What a helper agent runs on, as the first row under its step.
fn runs_on_rows(step: &Step, ctx: &Ctx) -> Vec<String> {
    let said = (!step.runs_on.is_empty()).then(|| ctx.paint(Tone::Grey, &clip_width(&step.runs_on, ctx.room(2))));
    said.into_iter().collect()
}

/// Where a step stands, in words: refused, waiting, its result, stopped, or still running.
fn state_lines(step: &Step, shown: &Shown, now: u64) -> Vec<String> {
    if step.denied {
        return vec!["refused".to_string()];
    }
    if step.asking {
        return vec!["waiting for your answer".to_string()];
    }
    if step.outcome.is_some() {
        return outcome_lines(step, shown);
    }
    if step.dead {
        return vec!["stopped".to_string()];
    }
    let seconds = now.saturating_sub(step.since) / 1_000;
    let running = if seconds == 0 { "running…".to_string() } else { format!("running… {seconds}s") };
    let line = if step.progress.is_empty() { running } else { format!("{running} · {}", step.progress) };
    vec![clip_width(&line, shown.room)]
}

/// The lines of a change that worked: numbered, put-in rows green, taken-out rows red.
fn change_rows(step: &Step, all: bool, ctx: &Ctx) -> Vec<String> {
    let Act::Change(files) = &step.act else { return Vec::new() };
    if step.denied || step.outcome.as_ref().is_some_and(|outcome| outcome.failed) {
        return Vec::new();
    }
    let mut rows: Vec<String> = files.iter().flat_map(|file| file_rows(file, files.len() > 1, ctx)).collect();
    let more = rows.len().saturating_sub(DIFF_ROWS);
    if !all && more > 0 {
        rows.truncate(DIFF_ROWS);
        rows.push(ctx.paint(Tone::Grey, &more_lines(more)));
    }
    rows
}

/// The lines of a change that is asked about, every file named.
pub fn change_preview(files: &[FileChange], ctx: &Ctx) -> Vec<String> {
    files.iter().flat_map(|file| file_rows(file, true, ctx)).collect()
}

fn file_rows(file: &FileChange, named: bool, ctx: &Ctx) -> Vec<String> {
    let lines = diff_lines(file);
    let digits = lines.iter().filter_map(|line| line.number).max().unwrap_or(1).to_string().len();
    let name = named.then(|| ctx.paint(Tone::Bold, &clip_width(&crate::paths::display_path(&file.path, ctx.cwd, ctx.home), ctx.room(2))));
    name.into_iter().chain(lines.iter().map(|line| diff_row(line, digits, ctx))).collect()
}

fn diff_row(line: &DiffLine, digits: usize, ctx: &Ctx) -> String {
    let number = line.number.map(|number| number.to_string()).unwrap_or_default();
    let row = clip_width(&format!("{number:>digits$} {}{}", line.sign, line.text), ctx.room(2));
    match line.sign {
        '+' => ctx.paint(Tone::AddedText, &row),
        '-' => ctx.paint(Tone::RemovedText, &row),
        _ => ctx.paint(Tone::Grey, &row),
    }
}

/// A group of quiet steps: one grey line, or every step when it is opened.
fn work_rows(work: &Work, ctx: &Ctx) -> Vec<String> {
    if !(ctx.verbose || work.open) {
        let going = if work.done { "" } else { "…" };
        return vec![ctx.paint(Tone::Grey, &clip_width(&format!("· {}{going}", work_summary(work)), ctx.room(0)))];
    }
    let rows = |quiet: &Quiet| match quiet {
        Quiet::Step(step) => step_rows(step, ctx),
        Quiet::Thought(thought) => thought_rows(thought, ctx),
    };
    work.steps.iter().flat_map(rows).collect()
}

fn thought_rows(thought: &Thought, ctx: &Ctx) -> Vec<String> {
    let head = thought.seconds.map_or("· thinking…".to_string(), |seconds| format!("· thought {seconds}s"));
    // Thinking is prose, so its lines break between words.
    let lines = thought.text.split('\n').filter(|_| !thought.text.is_empty());
    let text = lines.flat_map(|line| wrap_styled(line, ctx.room(2))).map(|row| ctx.paint(Tone::Italic, &ctx.paint(Tone::Grey, &format!("  {row}"))));
    std::iter::once(ctx.paint(Tone::Grey, &head)).chain(text).collect()
}

/// "thought 3s, read 2 files, searched 1 pattern, listed 1 folder, ran 1 command, 1 failed".
pub fn work_summary(work: &Work) -> String {
    let steps: Vec<&Step> = work.steps.iter().filter_map(|quiet| if let Quiet::Step(step) = quiet { Some(step) } else { None }).collect();
    let with = |wanted: fn(&Act) -> bool| steps.iter().filter(|step| wanted(&step.act)).count();
    let thoughts: Vec<u64> = work.steps.iter().filter_map(|quiet| if let Quiet::Thought(thought) = quiet { thought.seconds } else { None }).collect();
    let thought: u64 = thoughts.iter().sum();
    let failed = steps.iter().filter(|step| step.outcome.as_ref().is_some_and(|outcome| outcome.failed)).count();
    let parts = [
        (with(|act| matches!(act, Act::Read { .. })), "read", "file"),
        (with(|act| matches!(act, Act::Search { .. })), "searched", "pattern"),
        (with(|act| matches!(act, Act::List { .. })), "listed", "folder"),
        (with(|act| matches!(act, Act::Run)), "ran", "command"),
    ];
    let mut said: Vec<String> = match (thoughts.is_empty(), thought) {
        (true, _) => Vec::new(),
        (false, 0) => vec!["thought".to_string()],
        (false, _) => vec![format!("thought {thought}s")],
    };
    said.extend(parts.iter().filter(|(number, ..)| *number > 0).map(|(number, verb, noun)| format!("{verb} {}", count(*number, noun))));
    if failed > 0 {
        said.push(format!("{failed} failed"));
    }
    if said.is_empty() { "thinking".to_string() } else { said.join(", ") }
}

/// Plain text. A note that belongs to the item above hangs under it beside `└`.
fn note_rows(note: &Note, ctx: &Ctx) -> Vec<String> {
    let room = ctx.room(if note.mark { 2 } else { 0 });
    let lines = note.text.trim_end_matches('\n').split('\n');
    let rows = lines.flat_map(|line| if line.is_empty() { vec![String::new()] } else { wrap_styled(line, room) });
    let tone = note.tone.or(note.mark.then_some(Tone::Grey));
    let paint = |row: String| tone.map_or(row.clone(), |tone| ctx.paint(tone, &row));
    let hang = |(index, row): (usize, String)| match (note.mark, index) {
        (false, _) => row,
        (true, 0) => format!("{} {row}", ctx.paint(Tone::Grey, STEP_CLOSE)),
        (true, _) => format!("  {row}"),
    };
    rows.map(paint).enumerate().map(hang).collect()
}

/// A plan the agent handed over: a heading that says where it stands, then the plan.
fn plan_rows(text: &str, state: PlanState, ctx: &Ctx) -> Vec<String> {
    let stands = match state {
        PlanState::Ready => String::new(),
        PlanState::Approved => format!(" · {}", ctx.paint(Tone::Ok, "approved")),
        PlanState::Refused => format!(" · {}", ctx.paint(Tone::Warn, "sent back")),
    };
    let head = format!("{}{stands}", ctx.paint(Tone::Plan, &format!("{WAVE} Plan")));
    std::iter::once(head).chain(answer_rows(text, ctx)).collect()
}

/// A turn's closing line: `≈ Surfed 12s · 1.2k tokens · 4:32 PM`.
fn end_row(word: &str, ms: u64, tokens: u64, at: u64, ctx: &Ctx) -> String {
    let used = if tokens == 0 { String::new() } else { format!(" · {} tokens", format_tokens(tokens)) };
    ctx.paint(Tone::Grey, &format!("{WAVE} {word} {}{used} · {}", format_span(ms), clock(at, ctx.utc_offset)))
}
