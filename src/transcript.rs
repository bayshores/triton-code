//! The conversation as a list of items. The session adds to it and a view draws
//! it; nothing here knows about colors or widths, so a view can draw every item
//! again at any width.

use crate::theme::Tone;

/// What happened to one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    /// The file is new.
    Add,
    /// The file was removed.
    Delete,
    /// The file's contents changed.
    Update,
}

/// One file of a change, with the engine's record of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    /// The file.
    pub path: String,
    /// What happened to it.
    pub kind: ChangeKind,
    /// The new contents for a new file, else a diff: lines start with " ", "+" or "-".
    pub diff: String,
}

/// What a step does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// A command the engine could not classify.
    Run,
    /// A command that reads a file.
    Read {
        /// The file.
        path: String,
    },
    /// A command that searches.
    Search {
        /// What is searched for; empty when unknown.
        query: String,
        /// Where; empty when unknown.
        path: String,
    },
    /// A command that lists a folder.
    List {
        /// The folder; empty when unknown.
        path: String,
    },
    /// Files written, changed or removed.
    Change(Vec<FileChange>),
    /// A call to a tool from a connected server.
    Tool {
        /// The server and the tool, as "server.tool".
        name: String,
    },
    /// A web search.
    Web {
        /// What is searched for.
        query: String,
    },
    /// A helper agent at work on a task; the task is the step's `command`.
    Agent {
        /// The helper's name.
        name: String,
    },
    /// Questions put to the user; their headers are the step's `command`.
    Ask,
}

impl Act {
    /// Reading, searching and listing change nothing, so they are gathered into a group.
    pub fn is_look(&self) -> bool {
        matches!(self, Act::Read { .. } | Act::Search { .. } | Act::List { .. })
    }
}

/// What a step returned.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// What it printed.
    pub text: String,
    /// It did not work.
    pub failed: bool,
}

/// One thing the agent did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// The engine's id for it.
    pub id: String,
    /// What it does.
    pub act: Act,
    /// The command line, when it is a command.
    pub command: String,
    /// What it returned, once it has.
    pub outcome: Option<Outcome>,
    /// Shown in full instead of as a short outcome.
    pub open: bool,
    /// When it started, in milliseconds.
    pub since: u64,
    /// The turn ended without a result for it.
    pub dead: bool,
    /// The user said no to it.
    pub denied: bool,
    /// The user is being asked whether it may run.
    pub asking: bool,
    /// How far it is while it runs, when it can say: "4 steps".
    pub progress: String,
    /// The model and effort it runs on, when that is worth saying: a helper agent's.
    pub runs_on: String,
}

impl Step {
    /// A step that has just started.
    pub fn new(id: &str, act: Act, command: &str) -> Step {
        let (id, command) = (id.to_string(), command.to_string());
        Step {
            id,
            act,
            command,
            outcome: None,
            open: false,
            since: 0,
            dead: false,
            denied: false,
            asking: false,
            progress: String::new(),
            runs_on: String::new(),
        }
    }
}

/// A stretch of thinking; `seconds` is `None` while it is still going on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Thought {
    /// What was thought.
    pub text: String,
    /// How long it took.
    pub seconds: Option<u64>,
}

/// One entry of a group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Quiet {
    /// A step that only looked.
    Step(Step),
    /// Thinking.
    Thought(Thought),
}

/// Quiet steps (thinking, reads, searches) shown as one line until opened.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// What the group holds, in order.
    pub steps: Vec<Quiet>,
    /// Every step is shown.
    pub open: bool,
    /// Nothing is added any more.
    pub done: bool,
}

/// Text the agent wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The markdown.
    pub text: String,
    /// It is complete.
    pub done: bool,
    /// When it started, in milliseconds.
    pub at: u64,
    /// The model that wrote it.
    pub model: String,
}

/// Plain text, such as what a command printed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// The text; every line ends with a line break.
    pub text: String,
    /// Its color, when it has one.
    pub tone: Option<Tone>,
    /// It belongs under the item above.
    pub mark: bool,
}

/// What the header shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BannerInfo {
    /// Triton Code's version.
    pub version: String,
    /// The gateway model.
    pub model: String,
    /// The working folder, as shown.
    pub folder: String,
}

/// Where a plan stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanState {
    /// The user has not answered yet.
    Ready,
    /// The user approved it.
    Approved,
    /// The user wants changes.
    Refused,
}

/// One thing in the conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// The header.
    Banner(BannerInfo),
    /// What the user sent.
    User(String),
    /// What the agent wrote.
    Answer(Answer),
    /// Something the agent did, shown on its own.
    Step(Step),
    /// A group of quiet steps.
    Work(Work),
    /// Plain text.
    Note(Note),
    /// A plan the agent handed over.
    Plan {
        /// The plan, as markdown.
        text: String,
        /// Where it stands.
        state: PlanState,
    },
    /// The closing line of a turn.
    End {
        /// The working word in its past form, e.g. "Surfed".
        word: String,
        /// How long the turn took.
        ms: u64,
        /// How many tokens it used.
        tokens: u64,
        /// When it ended, in milliseconds.
        at: u64,
    },
}

/// An item with its number and how often it changed, so drawn rows can be kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Never reused within a transcript.
    pub uid: u64,
    /// Goes up each time the item changes.
    pub rev: u64,
    /// The item.
    pub item: Item,
}

/// Which steps are gathered into a group: none, the looking ones, or commands too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collapse {
    /// Every step is shown on its own.
    None,
    /// Reads, searches and listings are gathered.
    Looks,
    /// Commands are gathered too.
    All,
}

/// True when the item will not change by itself any more.
pub fn is_settled(item: &Item) -> bool {
    match item {
        Item::Answer(answer) => answer.done,
        Item::Work(work) => work.done,
        Item::Step(step) => step.outcome.is_some() || step.dead,
        _ => true,
    }
}

/// The conversation.
pub struct Transcript {
    /// The items, oldest first.
    pub entries: Vec<Entry>,
    /// Goes up with every change.
    pub version: u64,
    /// Goes up when the conversation is cleared or cut back.
    pub epoch: u64,
    /// Goes up when the conversation is cut back to an earlier message.
    pub cuts: u64,
    /// How many entries the last clear or cut kept; they were shown already.
    pub kept: usize,
    /// The messages sent, to go back to, with the files their turns changed.
    pub points: crate::rewind::Checkpoints,
    /// Named on each answer in the detail view.
    pub model: String,
    /// Which steps are gathered into groups from now on.
    pub collapse: Collapse,
    /// The time, in milliseconds; whoever feeds the transcript keeps it current.
    pub now: u64,
    streamed: bool,
    next_uid: u64,
}

/// Where a step is: its entry, and its place in that entry's group when it is in one.
type Place = (usize, Option<usize>);

impl Transcript {
    /// An empty conversation.
    pub fn new(collapse: Collapse) -> Transcript {
        let (entries, model) = (Vec::new(), String::new());
        let points = crate::rewind::Checkpoints::default();
        Transcript { entries, version: 0, epoch: 0, cuts: 0, kept: 0, points, model, collapse, now: 0, streamed: false, next_uid: 1 }
    }

    /// Show a step or a group of quiet steps in full, or short again. False when the item is neither.
    pub fn toggle(&mut self, index: usize) -> bool {
        match self.entries.get_mut(index).map(|entry| &mut entry.item) {
            Some(Item::Step(step)) => step.open = !step.open,
            Some(Item::Work(work)) => work.open = !work.open,
            _ => return false,
        }
        self.touch(index);
        true
    }

    /// Say that the entry at `index` changed.
    pub fn touch(&mut self, index: usize) {
        self.entries[index].rev += 1;
        self.version += 1;
    }

    fn add(&mut self, item: Item) -> usize {
        self.entries.push(Entry { uid: self.next_uid, rev: 0, item });
        self.next_uid += 1;
        self.touch(self.entries.len() - 1);
        self.entries.len() - 1
    }

    fn last(&mut self) -> Option<&mut Item> {
        self.entries.last_mut().map(|entry| &mut entry.item)
    }

    fn touch_last(&mut self) {
        self.touch(self.entries.len() - 1);
    }

    /// Add the header.
    pub fn banner(&mut self, info: BannerInfo) {
        self.add(Item::Banner(info));
    }

    /// Add what the user sent.
    pub fn user(&mut self, text: &str) {
        self.close();
        self.add(Item::User(text.to_string()));
    }

    /// Plain text; `mark` puts it under the item above. Text written right after
    /// a note of the same kind joins it.
    pub fn note(&mut self, text: &str, tone: Option<Tone>, mark: bool) {
        let whole = if text.ends_with('\n') { text.to_string() } else { format!("{text}\n") };
        if let Some(Item::Note(last)) = self.last().filter(|item| matches!(item, Item::Note(note) if note.tone == tone && note.mark == mark)) {
            last.text.push_str(&whole);
            return self.touch_last();
        }
        self.close();
        self.add(Item::Note(Note { text: whole, tone, mark }));
    }

    /// A piece of an answer that is streaming in.
    pub fn delta(&mut self, text: &str) {
        self.streamed = true;
        if let Some(Item::Answer(last)) = self.last().filter(|item| matches!(item, Item::Answer(answer) if !answer.done)) {
            last.text.push_str(text);
            return self.touch_last();
        }
        self.close_work();
        self.add(Item::Answer(Answer { text: text.to_string(), done: false, at: self.now, model: self.model.clone() }));
    }

    /// An answer that arrived whole.
    pub fn answer(&mut self, text: &str) {
        self.close();
        self.add(Item::Answer(Answer { text: text.to_string(), done: true, at: self.now, model: self.model.clone() }));
    }

    /// The streaming answer is complete. True when any text had streamed since the last call.
    pub fn end_answer(&mut self) -> bool {
        self.close_answers();
        std::mem::take(&mut self.streamed)
    }

    /// Thinking has started; `thought` ends it. Not kept when nothing is collapsed.
    pub fn think(&mut self) {
        if self.collapse == Collapse::None {
            return;
        }
        let index = self.work();
        if let Item::Work(work) = &mut self.entries[index].item {
            work.steps.push(Quiet::Thought(Thought::default()));
        }
        self.touch(index);
    }

    /// The newest thinking still going on took `seconds` and held `text`.
    pub fn thought(&mut self, seconds: u64, text: &str) {
        for index in (0..self.entries.len()).rev() {
            let Item::Work(work) = &mut self.entries[index].item else { continue };
            let open = work.steps.iter_mut().rev().find_map(|step| match step {
                Quiet::Thought(thought) if thought.seconds.is_none() => Some(thought),
                _ => None,
            });
            if let Some(thought) = open {
                *thought = Thought { text: text.trim().to_string(), seconds: Some(seconds) };
                return self.touch(index);
            }
        }
    }

    fn is_quiet(&self, act: &Act) -> bool {
        match self.collapse {
            Collapse::None => false,
            Collapse::Looks => act.is_look(),
            Collapse::All => act.is_look() || *act == Act::Run,
        }
    }

    /// A step has started.
    pub fn call(&mut self, mut step: Step) {
        step.since = self.now;
        if !self.is_quiet(&step.act) {
            self.close();
            self.add(Item::Step(step));
            return;
        }
        let index = self.work();
        if let Item::Work(work) = &mut self.entries[index].item {
            work.steps.push(Quiet::Step(step));
        }
        self.touch(index);
    }

    fn place(&self, id: &str) -> Option<Place> {
        for (index, entry) in self.entries.iter().enumerate().rev() {
            match &entry.item {
                Item::Step(step) if step.id == id => return Some((index, None)),
                Item::Work(work) => {
                    let inside = work.steps.iter().position(|step| matches!(step, Quiet::Step(step) if step.id == id));
                    if inside.is_some() {
                        return Some((index, inside));
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn step_at(&mut self, (index, inside): Place) -> Option<&mut Step> {
        match (&mut self.entries[index].item, inside) {
            (Item::Step(step), None) => Some(step),
            (Item::Work(work), Some(inside)) => match &mut work.steps[inside] {
                Quiet::Step(step) => Some(step),
                Quiet::Thought(_) => None,
            },
            _ => None,
        }
    }

    /// Change the step with this id; false when it was never shown.
    pub fn change(&mut self, id: &str, apply: impl FnOnce(&mut Step)) -> bool {
        let Some(place) = self.place(id) else { return false };
        if let Some(step) = self.step_at(place) {
            apply(step);
        }
        self.touch(place.0);
        true
    }

    /// Attach a result to its step. False when the step was never shown. A refused step keeps no result.
    pub fn result(&mut self, id: &str, outcome: Outcome) -> bool {
        self.change(id, |step| {
            if !step.denied {
                step.outcome = Some(outcome);
            }
        })
    }

    /// The user said no to this step.
    pub fn deny(&mut self, id: &str) {
        self.change(id, |step| step.denied = true);
    }

    /// The user is being asked about this step, or has answered: its time counts from the answer.
    pub fn asking(&mut self, id: &str, on: bool) {
        let now = self.now;
        self.change(id, |step| {
            step.asking = on;
            if !on {
                step.since = now;
            }
        });
    }

    /// A plan the agent handed over.
    pub fn plan(&mut self, text: &str) {
        self.close();
        self.add(Item::Plan { text: text.to_string(), state: PlanState::Ready });
    }

    /// The user answered the newest plan.
    pub fn plan_state(&mut self, next: PlanState) {
        let found = self.entries.iter().rposition(|entry| matches!(entry.item, Item::Plan { .. }));
        let Some(index) = found else { return };
        if let Item::Plan { state, .. } = &mut self.entries[index].item {
            *state = next;
        }
        self.touch(index);
    }

    /// The turn is over: nothing in it changes any more, and its closing line is added.
    pub fn end(&mut self, word: &str, ms: u64, tokens: u64) {
        self.stop();
        self.add(Item::End { word: word.to_string(), ms, tokens, at: self.now });
    }

    /// The turn stopped: steps still without a result will never get one.
    pub fn stop(&mut self) {
        self.streamed = false;
        self.close();
        for index in 0..self.entries.len() {
            if end_waiting(&mut self.entries[index].item) {
                self.touch(index);
            }
        }
    }

    /// Start over, keeping the header.
    pub fn clear(&mut self) {
        self.streamed = false;
        self.entries.retain(|entry| matches!(entry.item, Item::Banner(_)));
        self.points = crate::rewind::Checkpoints::default();
        (self.kept, self.epoch, self.version) = (self.entries.len(), self.epoch + 1, self.version + 1);
    }

    /// Go back to before the entry at `row`: it and everything after it are taken out.
    pub fn cut(&mut self, row: usize) {
        self.streamed = false;
        self.entries.truncate(row);
        (self.kept, self.epoch, self.cuts, self.version) = (self.entries.len(), self.epoch + 1, self.cuts + 1, self.version + 1);
    }

    /// Whatever is being added to is finished: the next thing starts a new item.
    fn close(&mut self) {
        self.close_answers();
        self.close_work();
    }

    fn close_answers(&mut self) {
        for index in 0..self.entries.len() {
            if let Item::Answer(answer) = &mut self.entries[index].item {
                if !answer.done {
                    answer.done = true;
                    self.touch(index);
                }
            }
        }
    }

    fn close_work(&mut self) {
        if let Some(Item::Work(work)) = self.last().filter(|item| matches!(item, Item::Work(work) if !work.done)) {
            work.done = true;
            self.touch_last();
        }
    }

    /// The group quiet steps are added to: the open one at the end, or a new one.
    fn work(&mut self) -> usize {
        self.close_answers();
        if matches!(self.entries.last().map(|entry| &entry.item), Some(Item::Work(work)) if !work.done) {
            return self.entries.len() - 1;
        }
        self.add(Item::Work(Work::default()))
    }
}

/// Mark every step of the item that still waits for a result as dead; true when any was.
fn end_waiting(item: &mut Item) -> bool {
    let mut steps: Vec<&mut Step> = match item {
        Item::Step(step) => vec![step],
        Item::Work(work) => work.steps.iter_mut().filter_map(|step| if let Quiet::Step(step) = step { Some(step) } else { None }).collect(),
        _ => Vec::new(),
    };
    steps.retain(|step| step.outcome.is_none() && !step.dead);
    steps.iter_mut().for_each(|step| step.dead = true);
    !steps.is_empty()
}
