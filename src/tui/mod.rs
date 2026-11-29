//! The live interface: what each key does, and what is drawn. It holds the text
//! being typed, the open list and the selected answer; lines and answers go to
//! the session. It draws in one of two ways. Full screen takes the whole
//! screen: the input area stays on the bottom rows and the conversation scrolls
//! above it. Scrollback prints the conversation into the terminal's own
//! scrollback and keeps the input area under it.

mod full;

use std::path::{Path, PathBuf};

use crate::approval::Card;
use crate::branch::git_branch;
use crate::commands::MenuItem;
use crate::dock::{Dock, DockState, build_dock, list_matches};
use crate::editor::{Edit, Editor, Key, Press};
use crate::files::{file_matches, fill_mention, list_files, mention_at};
use crate::inputlog::{load_inputs, save_input};
use crate::pager::Pager;
use crate::pointer::Pointer;
use crate::printer::Printer;
use crate::protocol::Link;
use crate::rows::Ctx;
use crate::rows::RowCache;
use crate::screen::Painter;
use crate::screen::Screen;
use crate::session::Session;
use crate::view::{Frame, Scroll};

/// Answer keys are ignored this long after an approval appears, and after any key
/// pressed too soon, so typing cannot answer it.
const GUARD_MS: u64 = 500;
/// A second Escape this soon clears the input; a second Ctrl+C this soon exits.
const DOUBLE_ESC_MS: u64 = 800;
const EXIT_MS: u64 = 2_000;
/// The most files offered for one "@" mention, and the most files read for it.
const FILE_OFFERS: usize = 50;
const FILE_LIMIT: usize = 5_000;
/// How many earlier inputs the up arrow reaches.
const PAST_INPUTS: usize = 500;

/// How the conversation is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    /// The whole screen is the program's: the conversation scrolls above the input area.
    #[default]
    Fullscreen,
    /// The conversation goes into the terminal's own scrollback.
    Scrollback,
}

impl View {
    /// The view for the `tui` setting: "default" is the terminal's scrollback, anything else full screen.
    pub fn from_setting(setting: Option<&str>) -> View {
        if setting == Some("default") { View::Scrollback } else { View::Fullscreen }
    }
}

/// The interface's own state.
#[derive(Debug, Default)]
pub struct Tui {
    /// The text being typed.
    pub editor: Editor,
    home: PathBuf,
    cwd: String,
    branch: String,
    choice: usize,
    menu: usize,
    menu_off: bool,
    help: bool,
    file_list: Option<Vec<String>>,
    esc_at: Option<u64>,
    exit_at: Option<u64>,
    asked_at: Option<u64>,
    /// What was being typed when a field with a typed answer took the input; put back afterwards.
    stash: Option<String>,
    busy_since: Option<u64>,
    ticks: usize,
    printer: Printer,
    screen: Screen,
    drawn: Option<(Vec<String>, usize, usize)>,
    view: View,
    painter: Painter,
    pointer: Pointer,
    scroll: Scroll,
    frame: Option<Frame>,
    /// The rows on screen now, before a selection is marked on them.
    shown: Vec<String>,
    pager: Option<Pager>,
    /// Keys pressed in the detail view since its last frame.
    pager_keys: Vec<Key>,
    /// The detail view's rows and page size when it was last drawn, for the wheel.
    paged: (usize, usize),
    cache: RowCache,
    /// Codes that switch the terminal between views, written with the next frame.
    pending: String,
}

/// True when `at` is set and less than `span` milliseconds before `now`.
fn within(at: Option<u64>, now: u64, span: u64) -> bool {
    at.is_some_and(|at| now.saturating_sub(at) < span)
}

impl Tui {
    /// An interface for the folder `cwd`, drawn as `view`; earlier inputs come from Triton's `home`.
    pub fn new(home: &Path, cwd: &str, view: View) -> Tui {
        let mut editor = Editor::default();
        editor.set_history(load_inputs(home, cwd, PAST_INPUTS));
        let mut tui = Tui { editor, home: home.to_path_buf(), cwd: cwd.to_string(), branch: git_branch(Path::new(cwd)), view, ..Tui::default() };
        tui.enter();
        tui
    }

    /// Follow the session: when a turn started, when a question appeared.
    fn sync(&mut self, session: &Session, now: u64) {
        if !session.busy && self.busy_since.is_some() {
            self.branch = git_branch(Path::new(&self.cwd));
        }
        self.busy_since = session.busy.then(|| self.busy_since.unwrap_or(now));
        if session.asking().is_none() {
            (self.asked_at, self.choice) = (None, 0);
        } else if self.asked_at.is_none() {
            (self.asked_at, self.choice) = (Some(now), 0);
        }
        let typed = session.asking().is_some_and(|card| !card.entry.is_empty());
        if typed && self.stash.is_none() {
            self.stash = Some(self.editor.text());
            self.editor.set_text("");
        } else if !typed && self.stash.is_some() {
            self.editor.set_text(&self.stash.take().unwrap_or_default());
        }
    }

    /// One step of the animation.
    pub fn tick(&mut self) {
        self.ticks += 1;
    }

    /// The window changed size: draw everything again.
    pub fn resized(&mut self) {
        self.drawn = None;
        self.painter.reset();
    }

    /// Pasted text goes into the input as it is.
    pub fn paste(&mut self, text: &str) {
        self.editor.paste(text);
        (self.menu, self.menu_off) = (0, false);
    }

    /// One key.
    pub fn key(&mut self, key: Key, session: &mut Session, link: &mut dyn Link, now: u64) {
        self.sync(session, now);
        self.pointer.clear();
        if self.detail_key(key, session) || self.scroll_key(key) {
            return;
        }
        let before = self.editor.text();
        if let Some(card) = session.asking().cloned() {
            self.approval_key(&card, key, session, link, now);
        } else if !self.panel_key(key, session) {
            self.edit_key(key, session, link, now);
        }
        if self.editor.text() != before {
            (self.menu, self.menu_off) = (0, false);
        }
    }

    /// Arrows move between the answers; the other keys pick one, once the guard time has passed.
    fn approval_key(&mut self, card: &Card, key: Key, session: &mut Session, link: &mut dyn Link, now: u64) {
        if !card.entry.is_empty() {
            return self.entry_key(key, session, link, now);
        }
        let count = card.options.len().max(1);
        match key.press {
            Press::Up => return self.choice = (self.choice + count - 1) % count,
            Press::Down => return self.choice = (self.choice + 1) % count,
            // A key that comes too soon is not an answer, and the wait starts again:
            // someone still typing a message cannot answer by accident.
            _ if within(self.asked_at, now, GUARD_MS) => return self.asked_at = Some(now),
            Press::Char('c') if key.ctrl => session.refuse(link),
            Press::Escape => session.refuse(link),
            Press::Return => session.answer(link, self.choice),
            Press::Char(digit @ '1'..='9') if (digit as usize - '1' as usize) < count => session.answer(link, digit as usize - '1' as usize),
            _ => return,
        }
        self.asked_at = None;
    }

    /// A field whose answer is typed: the keys edit the line, Return sends it once the guard
    /// time has passed, Escape and Ctrl+C cancel the form.
    fn entry_key(&mut self, key: Key, session: &mut Session, link: &mut dyn Link, now: u64) {
        match self.editor.apply_key(key) {
            Edit::Submit if within(self.asked_at, now, GUARD_MS) => return self.asked_at = Some(now),
            Edit::Submit => {
                let text = self.editor.take_submit();
                session.line(link, &text);
            }
            Edit::Interrupt | Edit::Escape => session.refuse(link),
            _ => return,
        }
        self.asked_at = None;
    }

    /// Keys the key list and the open list take before the editor sees them.
    fn panel_key(&mut self, key: Key, session: &Session) -> bool {
        if std::mem::take(&mut self.help) {
            return matches!(key.press, Press::Char('?') | Press::Escape | Press::Backspace);
        }
        if key.press == Press::Char('?') && !key.ctrl && !key.meta && self.editor.chars.is_empty() {
            self.help = true;
            return true;
        }
        if self.menu_off {
            return false;
        }
        let matches = list_matches(&self.editor.text(), &skill_items(session));
        if !matches.is_empty() {
            return self.menu_key(&matches, key);
        }
        let files = self.file_offers();
        !files.is_empty() && self.file_key(&files, key)
    }

    /// Arrows pick a row, Tab fills it in, Return fills it in and sends it, Escape hides the list.
    fn menu_key(&mut self, matches: &[MenuItem], key: Key) -> bool {
        if self.move_menu(matches.len(), key) {
            return true;
        }
        let picked = &matches[self.menu.min(matches.len() - 1)].name;
        let tab = key.press == Press::Tab && !key.shift;
        if tab || (key.press == Press::Return && !key.meta) {
            self.editor.set_text(picked);
        }
        tab
    }

    /// Arrows pick a file, Tab or Return puts its path in the text, Escape hides the list.
    fn file_key(&mut self, files: &[String], key: Key) -> bool {
        if self.move_menu(files.len(), key) {
            return true;
        }
        let choose = (key.press == Press::Tab && !key.shift) || (key.press == Press::Return && !key.meta);
        if choose {
            let picked = &files[self.menu.min(files.len() - 1)];
            (self.editor.chars, self.editor.cursor) = fill_mention(&self.editor.chars, self.editor.cursor, picked);
        }
        choose
    }

    /// Up and Down step through a list and wrap around; Escape puts it away.
    fn move_menu(&mut self, count: usize, key: Key) -> bool {
        let at = self.menu.min(count - 1);
        match key.press {
            Press::Escape => self.menu_off = true,
            Press::Up => self.menu = (at + count - 1) % count,
            Press::Down => self.menu = (at + 1) % count,
            _ => return false,
        }
        true
    }

    /// The files that fit the "@" word at the cursor. The folder is read once
    /// per mention, when it starts, so files made during the session show up.
    fn file_offers(&mut self) -> Vec<String> {
        let Some(mention) = mention_at(&self.editor.chars, self.editor.cursor) else {
            self.file_list = None;
            return Vec::new();
        };
        if self.menu_off {
            return Vec::new();
        }
        let cwd = &self.cwd;
        let files = self.file_list.get_or_insert_with(|| list_files(Path::new(cwd), FILE_LIMIT));
        file_matches(files, &mention.query).into_iter().take(FILE_OFFERS).collect()
    }

    fn edit_key(&mut self, key: Key, session: &mut Session, link: &mut dyn Link, now: u64) {
        match self.editor.apply_key(key) {
            Edit::Submit => self.submit(session, link),
            Edit::Interrupt => self.ctrl_c(session, link, now),
            Edit::Eof => session.quit(),
            Edit::Cycle => session.cycle_mode(),
            Edit::Escape => self.escape(session, link, now),
            Edit::Complete => {
                self.editor.complete_shell();
            }
            Edit::None => {}
        }
    }

    /// Send the line. The session shows it at once, or keeps it until the turn ends.
    fn submit(&mut self, session: &mut Session, link: &mut dyn Link) {
        let text = self.editor.take_submit();
        if text.trim().is_empty() {
            return;
        }
        save_input(&self.home, &self.cwd, &text);
        self.scroll.follow = true;
        session.line(link, &text);
    }

    /// Ctrl+C: stop what works; else clear what is typed; else exit on the second press.
    fn ctrl_c(&mut self, session: &mut Session, link: &mut dyn Link, now: u64) {
        if session.working() {
            session.stop(link);
        } else if !self.editor.chars.is_empty() {
            self.editor.set_text("");
        } else if within(self.exit_at, now, EXIT_MS) {
            session.quit();
        } else {
            self.exit_at = Some(now);
        }
    }

    /// Escape: leave shell mode; stop what works; when idle, a second press clears what is typed.
    fn escape(&mut self, session: &mut Session, link: &mut dyn Link, now: u64) {
        if self.editor.text() == "!" {
            return self.editor.set_text("");
        }
        if session.working() {
            session.stop(link);
            return;
        }
        let second = within(self.esc_at, now, DOUBLE_ESC_MS);
        if second {
            self.editor.set_text("");
        }
        self.esc_at = (!second).then_some(now);
    }

    /// The input area for the session as it is now.
    pub fn dock(&mut self, session: &Session, ctx: &Ctx) -> Dock {
        self.sync(session, ctx.now);
        let (skills, files, queued) = (skill_items(session), self.file_offers(), session.waiting_lines());
        let notice = if within(self.exit_at, ctx.now, EXIT_MS) { "Press ctrl+c again to exit" } else { "" };
        let state = DockState {
            mode: session.mode,
            model: &session.model,
            effort: crate::levels::sent(&session.model, session.effort.as_deref()).unwrap_or(""),
            branch: &self.branch,
            context: session.feed.context.filter(|(_, window)| *window > 0).map(|(used, window)| used * 100 / window),
            busy: session.busy,
            seconds: self.busy_since.map_or(0, |since| ctx.now.saturating_sub(since) / 1_000),
            tokens: session.feed.turn_tokens(),
            frame: self.ticks / 2,
            word: &session.word.doing,
            shell: session.shell,
            asking: session.asking(),
            choice: self.choice,
            chars: &self.editor.chars,
            cursor: self.editor.cursor,
            queued: &queued,
            menu: self.menu,
            menu_off: self.menu_off,
            help: self.help,
            team: session.team_counts(),
            notice,
            skills: &skills,
            files: &files,
        };
        build_dock(&state, ctx)
    }

    /// Scrollback: the rows that are final are printed for good; the rows that
    /// can still change and the input area are drawn again when they differ.
    fn draw_scrollback(&mut self, session: &Session, ctx: &Ctx, height: usize) -> String {
        let mut printed = Vec::new();
        let live = self.printer.flush(&session.log, ctx, &mut printed);
        let dock = self.dock(session, ctx);
        let room = height.saturating_sub(dock.lines.len() + 1);
        let kept = &live[live.len().saturating_sub(room)..];
        let frame = (kept.iter().chain(&dock.lines).cloned().collect::<Vec<_>>(), kept.len() + dock.row, dock.col);
        if printed.is_empty() && self.drawn.as_ref() == Some(&frame) {
            return String::new();
        }
        let out = self.screen.update(&String::from_utf8_lossy(&printed), frame.0.clone(), frame.1, frame.2);
        self.drawn = Some(frame);
        out
    }

    /// Print what is left of the conversation and take the input area away.
    fn close_scrollback(&mut self, session: &Session, ctx: &Ctx) -> String {
        let mut printed = Vec::new();
        let live = self.printer.flush(&session.log, ctx, &mut printed);
        let rest: String = live.iter().map(|row| format!("{row}\n")).collect();
        format!("{}{}", self.screen.print(&format!("{}{rest}", String::from_utf8_lossy(&printed))), self.screen.close())
    }
}

/// The skills as list rows (the name after its dollar sign, and what it is for), then the plugins' commands.
fn skill_items(session: &Session) -> Vec<MenuItem> {
    let skills = session.skills.iter().map(|skill| MenuItem { name: format!("${}", skill.name), about: skill.about.replace('\n', " ") });
    skills.chain(session.plugin_commands()).collect()
}
