//! The live interface: what each key does, and what is drawn. It holds the text
//! being typed, the open list and the open dialog; lines and answers go to
//! the session. It draws in one of two ways. Full screen takes the whole
//! screen: the input area stays on the bottom rows and the conversation scrolls
//! above it. Scrollback prints the conversation into the terminal's own
//! scrollback and keeps the input area under it.

mod agents;
mod ask;
mod full;
mod panel;
mod typing;

use std::path::{Path, PathBuf};

use crate::branch::git_branch;
use crate::commands::MenuItem;
use crate::config::read_settings;
use crate::dock::{Dock, DockState, build_dock, list_matches};
use crate::editor::{Edit, Editor, Key, Press};
use crate::files::{file_matches, fill_mention, list_files, mention_at};
use crate::inputlog::{load_inputs, save_input};
use crate::look::NAME;
use crate::notify::{LONG_TURN_MS, notify_codes, notify_setting};
use crate::pager::Pager;
use crate::pointer::Pointer;
use crate::printer::Printer;
use crate::protocol::Link;
use crate::rows::Ctx;
use crate::rows::RowCache;
use crate::screen::Painter;
use crate::screen::Screen;
use crate::search::Search;
use crate::session::Session;
use crate::view::{Frame, Scroll};
use crate::vim::Vim;
use agents::Chats;
use ask::Dialog;

/// A dialog takes no answer this long after it appears, and after any key that is
/// not for it, so typing cannot answer it.
const GUARD_MS: u64 = 500;
/// A second Escape this soon clears the input, or on an empty one goes back to an earlier message;
/// a second Ctrl+C this soon exits.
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
    /// What the look for a newer version found; told at the right of the row under the input.
    pub update: crate::update::Found,
    /// The status line: when its command runs, and the line it printed.
    pub status: crate::statusline::StatusLine,
    /// The text being typed.
    pub editor: Editor,
    keys: bool,
    home: PathBuf,
    cwd: String,
    branch: String,
    menu: usize,
    menu_off: bool,
    help: bool,
    file_list: Option<Vec<String>>,
    esc_at: Option<u64>,
    exit_at: Option<u64>,
    /// The dialog on screen.
    dialog: Option<Dialog>,
    /// Which agent's chat is open, and the row they are chosen in.
    chats: Chats,
    /// The screen's rows when it was last drawn, 0 before that.
    height: usize,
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
    /// How often the conversation was cut back, when it was last drawn.
    cuts: u64,
    /// The search of the earlier inputs, while Ctrl+R has one open.
    search: Option<Search>,
    /// Vim keys, when they are on.
    vim: Option<Vim>,
    /// The text to write in the person's own editor, after Ctrl+G.
    outside: Option<String>,
    /// Whether the window has focus, once the terminal said.
    focused: Option<bool>,
}

/// True when `at` is set and less than `span` milliseconds before `now`.
fn within(at: Option<u64>, now: u64, span: u64) -> bool {
    at.is_some_and(|at| now.saturating_sub(at) < span)
}

impl Tui {
    /// An interface for the folder `cwd`, drawn as `view`; earlier inputs come from Triton's `home`.
    /// `keys` is true when the terminal was asked for the enhanced key codes (Shift+Return told apart).
    pub fn new(home: &Path, cwd: &str, view: View, keys: bool) -> Tui {
        let mut editor = Editor::default();
        editor.set_history(load_inputs(home, cwd, PAST_INPUTS));
        let mut tui = Tui { editor, home: home.to_path_buf(), cwd: cwd.to_string(), branch: git_branch(Path::new(cwd)), view, keys, ..Tui::default() };
        tui.vim = (read_settings(home).get("editorMode").and_then(|mode| mode.as_str()) == Some("vim")).then(Vim::default);
        tui.enter();
        tui
    }

    /// Follow the session: when a turn started, which agents there are, which dialog is open.
    fn sync(&mut self, session: &Session, now: u64) {
        if let Some(since) = self.busy_since.filter(|_| !session.busy) {
            self.branch = git_branch(Path::new(&self.cwd));
            if now.saturating_sub(since) >= LONG_TURN_MS {
                self.alert(&format!("{NAME}: the agent is done ({}s)", now.saturating_sub(since) / 1_000));
            }
        }
        self.busy_since = session.busy.then(|| self.busy_since.unwrap_or(now));
        self.sync_agents(session, now);
        let before = self.dialog.as_ref().map(|dialog| dialog.serial);
        self.sync_dialog(session, now);
        if self.dialog.as_ref().is_some_and(|dialog| Some(dialog.serial) != before) {
            self.alert(&format!("{NAME}: a question waits for your answer"));
        }
        if session.log.cuts != self.cuts {
            self.cuts = session.log.cuts;
            self.after_cut();
        }
    }

    /// The terminal said the window gained (`true`) or lost focus.
    pub fn focus(&mut self, focused: bool) {
        self.focused = Some(focused);
    }

    /// Tell the terminal `text` with the next frame, as the notify setting says; not while the window has focus.
    fn alert(&mut self, text: &str) {
        if self.focused != Some(true) {
            self.pending.push_str(&notify_codes(notify_setting(&self.home), text));
        }
    }

    /// The git branch of the working folder, "" when there is none.
    pub fn branch(&self) -> &str {
        &self.branch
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

    /// One key.
    pub fn key(&mut self, key: Key, session: &mut Session, link: &mut dyn Link, now: u64) {
        self.sync(session, now);
        self.pointer.clear();
        if self.detail_key(key, session) || self.scroll_key(key) {
            return;
        }
        let before = self.editor.text();
        if let Some(card) = session.asking().cloned() {
            self.dialog_key(&card, key, session, link, now);
        } else if session.panel().is_some() {
            self.open_panel_key(key, session, link);
        } else if !self.search_key(key) && !self.row_key(key, session) && !self.panel_key(key, session) && !self.enter_row(key, session) {
            self.edit_key(key, session, link, now);
        }
        if self.editor.text() != before {
            (self.menu, self.menu_off) = (0, false);
        }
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
            self.sync_vim();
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
            self.sync_vim();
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
        match self.input_key(key) {
            Edit::Submit => self.submit(session, link),
            Edit::Interrupt => self.ctrl_c(session, link, now),
            Edit::Eof => session.quit(),
            Edit::Cycle => session.cycle_mode(),
            Edit::Escape => self.escape(session, link, now),
            Edit::Complete => {
                self.editor.complete_shell();
            }
            Edit::PasteImage => self.paste_image(session, now),
            Edit::Search => self.start_search(),
            Edit::Outside => self.outside = Some(self.editor.text()),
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
        if crate::commands::parse_command(&text).is_some_and(|command| command.name == "vim") {
            return self.vim_command(session);
        }
        self.scroll.follow = true;
        self.send_line(session, link, &text);
    }

    /// Ctrl+C: clear what is typed; else stop what works, in an agent's chat only that agent; else exit on
    /// the second press.
    fn ctrl_c(&mut self, session: &mut Session, link: &mut dyn Link, now: u64) {
        if !self.editor.chars.is_empty() {
            return self.editor.set_text("");
        }
        if self.stop_chat(session, link) {
            return;
        }
        if self.chats.shown.is_none() && session.working() {
            session.stop(link);
        } else if within(self.exit_at, now, EXIT_MS) {
            session.quit();
        } else {
            self.exit_at = Some(now);
        }
    }

    /// Escape: leave shell mode; leave an agent's chat; stop what works; when idle, a second press clears
    /// what is typed, or on an empty input asks which message to go back to.
    fn escape(&mut self, session: &mut Session, link: &mut dyn Link, now: u64) {
        if self.editor.text() == "!" {
            return self.editor.set_text("");
        }
        if self.chats.shown.is_some() {
            return self.open_chat(None, session);
        }
        if session.working() {
            session.stop(link);
            return;
        }
        let second = within(self.esc_at, now, DOUBLE_ESC_MS);
        if second && self.editor.chars.is_empty() {
            session.rewind();
        } else if second {
            self.editor.set_text("");
        }
        self.esc_at = (!second).then_some(now);
    }

    /// The input area for the session as it is now.
    pub fn dock(&mut self, session: &Session, ctx: &Ctx) -> Dock {
        self.sync(session, ctx.now);
        let (skills, files, queued, agents) = (skill_items(session), self.file_offers(), session.waiting_lines(), session.agents());
        let background = session.background_running();
        let mut state =
            DockState { skills: &skills, files: &files, bar: self.bar(&agents), background, status_line: &self.status.text, ..self.state(session, ctx) };
        match self.chats.shown.and_then(|id| session.chat(id)) {
            Some(chat) => state = self.in_chat(state, chat, ctx),
            None => state.queued = &queued,
        }
        let serial = self.dialog.as_ref().map_or(0, |dialog| dialog.serial);
        Dock { serial, ..build_dock(&state, ctx) }
    }

    /// What the input area shows, without the lists made for one drawing. During a
    /// dialog the text and the cursor are the dialog's.
    fn state<'a>(&'a self, session: &'a Session, ctx: &Ctx) -> DockState<'a> {
        let (dialog, (chars, cursor)) = (self.dialog.as_ref(), self.typed());
        DockState {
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
            panel: session.panel(),
            choice: dialog.map_or(0, |dialog| dialog.choice),
            chars,
            cursor,
            rows: self.height.saturating_sub(1),
            locked: dialog.is_some_and(|dialog| dialog.locked),
            menu: self.menu,
            menu_off: self.menu_off || self.search.is_some(),
            help: self.help,
            team: session.team_counts(),
            notice: if within(self.exit_at, ctx.now, EXIT_MS) { "Press ctrl+c again to exit" } else { "" },
            update: Some(&self.update),
            vim: self.vim.as_ref().map_or("", Vim::word),
            search: self.search.as_ref().map(|search| (search.query.as_str(), search.found)),
            ..DockState::default()
        }
    }

    /// Scrollback: the rows that are final are printed for good; the rows that
    /// can still change and the input area are drawn again when they differ.
    fn draw_scrollback(&mut self, session: &Session, ctx: &Ctx, height: usize) -> String {
        let mut printed = Vec::new();
        let live = self.printer.flush(&session.log, ctx, &mut printed);
        let dock = self.dock(session, ctx);
        let room = height.saturating_sub(dock.lines.len() + 1);
        let kept = &live[live.len().saturating_sub(room)..];
        let lines: Vec<String> = kept.iter().chain(&dock.lines).map(|row| crate::ansi::clip_styled(row, ctx.width)).collect();
        let frame = (lines, kept.len() + dock.row, dock.col.min(ctx.width.saturating_sub(1)));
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
