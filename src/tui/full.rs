//! The two views, the detail view over them, and the mouse.

use super::{Tui, View};
use crate::dock::{Spot, list_matches};
use crate::editor::{Key, Press};
use crate::files::fill_mention;
use crate::pager::{Pager, pager_frame, pager_key, pager_page, pager_scroll};
use crate::pointer::{Mouse, PointerAct};
use crate::printer::Printer;
use crate::protocol::Link;
use crate::rows::{Ctx, layout_owned};
use crate::screen::Screen;
use crate::session::{Effect, Session};
use crate::transcript::{Collapse, Item, Transcript};
use crate::view::{Hit, Scroll, full_frame, hit_test, with_selection};

/// A screen of the program's own; leaving it brings back what the terminal showed before.
const ALT_ON: &str = "\u{1b}[?1049h";
const ALT_OFF: &str = "\u{1b}[?1049l";
/// The enhanced key codes (Shift+Return told apart from Return). The program's own
/// screen keeps its own setting, so they are asked for again on it.
const KEYS_ON: &str = "\u{1b}[>1u";
const KEYS_OFF: &str = "\u{1b}[<u";

/// Go to the program's own screen, keeping the enhanced key codes when they are on.
fn alt_on(keys: bool) -> String {
    if keys { format!("{ALT_ON}{KEYS_ON}") } else { ALT_ON.to_string() }
}

/// Leave the program's own screen.
fn alt_off(keys: bool) -> String {
    if keys { format!("{KEYS_OFF}{ALT_OFF}") } else { ALT_OFF.to_string() }
}
/// Click, drag and wheel reports, in the form that has no column limit.
const MOUSE_ON: &str = "\u{1b}[?1000h\u{1b}[?1002h\u{1b}[?1006h";
const MOUSE_OFF: &str = "\u{1b}[?1006l\u{1b}[?1002l\u{1b}[?1000l";
const SHOW_CURSOR: &str = "\u{1b}[?25h";
/// Clear the screen and the terminal's scrollback, and go to the top.
const CLEAR_ALL: &str = "\u{1b}[H\u{1b}[2J\u{1b}[3J";

impl Tui {
    /// How the conversation is drawn now.
    pub fn view(&self) -> View {
        self.view
    }

    /// The rows on the screen now, in full screen and in the detail view.
    pub fn on_screen(&self) -> &[String] {
        &self.shown
    }

    /// Which steps the conversation gathers into groups for this view: full
    /// screen has clicks to open a group, so commands are gathered too.
    pub fn collapse(&self) -> Collapse {
        if self.view == View::Fullscreen { Collapse::All } else { Collapse::Looks }
    }

    /// Start drawing the current way.
    pub(super) fn enter(&mut self) {
        if self.view == View::Fullscreen {
            self.pending.push_str(&format!("{}{MOUSE_ON}", alt_on(self.keys)));
            self.painter.reset();
        } else {
            self.screen = Screen::default();
        }
        (self.frame, self.drawn) = (None, None);
    }

    /// Stop drawing the current way and give the terminal back as it was.
    fn leave(&mut self) {
        let codes = if self.view == View::Fullscreen { format!("{MOUSE_OFF}{SHOW_CURSOR}{}", alt_off(self.keys)) } else { self.screen.close() };
        self.pending.push_str(&codes);
        (self.frame, self.drawn) = (None, None);
    }

    /// Give the terminal to another program for a while (the editor of Ctrl+G): the codes that put
    /// it back as it was before the program drew. `resume` takes it again.
    pub fn suspend(&mut self) -> String {
        let codes = if self.owns_screen() { format!("{MOUSE_OFF}{SHOW_CURSOR}{}", alt_off(self.keys)) } else { self.screen.close() };
        self.pending.push_str(&codes);
        (self.frame, self.drawn) = (None, None);
        std::mem::take(&mut self.pending)
    }

    /// Take the terminal back after `suspend`; the next frame draws everything again.
    pub fn resume(&mut self) {
        if self.owns_screen() {
            self.pending.push_str(&format!("{}{MOUSE_ON}", alt_on(self.keys)));
            self.painter.reset();
        } else {
            self.screen = Screen::default();
        }
        (self.frame, self.drawn) = (None, None);
    }

    /// Change how the conversation is drawn, while running.
    pub fn set_view(&mut self, view: View, session: &mut Session) {
        if view == self.view {
            return;
        }
        self.open_chat(None, session);
        self.close_pager();
        self.leave();
        self.view = view;
        session.set_collapse(self.collapse());
        self.enter();
    }

    /// The conversation was cut back to an earlier message. In scrollback what was printed cannot be
    /// taken back, so the terminal is cleared and the conversation printed again.
    pub(super) fn after_cut(&mut self) {
        self.close_pager();
        self.scroll.follow = true;
        if self.view == View::Scrollback {
            let erase = self.screen.close();
            self.pending.push_str(&format!("{erase}{CLEAR_ALL}"));
            (self.screen, self.printer, self.drawn) = (Screen::default(), Printer::default(), None);
        }
    }

    /// Take a screen of the program's own with the mouse, or give it back: for an agent's chat in scrollback.
    /// A screen that is taken is empty, so what was painted on it before no longer counts.
    pub(super) fn take_screen(&mut self, take: bool) {
        if take {
            self.painter.reset();
        }
        let codes = if take { format!("{}{MOUSE_ON}", alt_on(self.keys)) } else { format!("{MOUSE_OFF}{SHOW_CURSOR}{}", alt_off(self.keys)) };
        self.pending.push_str(&codes);
    }

    /// The conversation on screen: the open agent's, else the user's own.
    fn shown_log<'a>(&self, session: &'a Session) -> &'a Transcript {
        self.chats.shown.and_then(|id| session.agent_log(id)).unwrap_or(&session.log)
    }

    /// What to write now, so the terminal shows the session as it is.
    pub fn draw(&mut self, session: &Session, ctx: &Ctx, height: usize) -> String {
        self.height = height;
        self.sync(session, ctx.now);
        if session.asking().is_some() || session.panel().is_some() {
            self.close_pager();
        }
        self.feed_pager(session, ctx, height);
        let frame = match (self.pager.is_some(), self.owns_screen()) {
            (true, _) => self.draw_pager(session, ctx, height),
            (false, true) => self.draw_full(session, ctx, height),
            (false, false) => self.draw_scrollback(session, ctx, height),
        };
        format!("{}{frame}", std::mem::take(&mut self.pending))
    }

    /// Leave for good: the terminal gets back what it showed, and in scrollback the rest of the conversation.
    pub fn close(&mut self, session: &Session, ctx: &Ctx) -> String {
        self.open_chat(None, session);
        self.close_pager();
        let last = if self.view == View::Scrollback { self.close_scrollback(session, ctx) } else { String::new() };
        self.leave();
        format!("{}{last}", std::mem::take(&mut self.pending))
    }

    /// Full screen: the conversation in the rows on top, the input area on the bottom rows.
    fn draw_full(&mut self, session: &Session, ctx: &Ctx, height: usize) -> String {
        let dock = self.dock(session, ctx);
        let laid = layout_owned(&self.shown_log(session).entries, ctx, &mut self.cache);
        let frame = full_frame(laid, dock, &mut self.scroll, (ctx.width, height), &ctx.theme);
        if self.frame.as_ref().is_some_and(|old| old.top != frame.top) {
            self.pointer.clear();
        }
        let out = self.show(frame.lines.clone(), frame.cursor, ctx.width);
        self.frame = Some(frame);
        out
    }

    /// Paint a whole screen, with the selection marked on it.
    fn show(&mut self, lines: Vec<String>, cursor: Option<(usize, usize)>, width: usize) -> String {
        let marked = self.pointer.selection.as_ref().map(|selection| with_selection(&lines, selection));
        let out = self.painter.paint(marked.as_ref().unwrap_or(&lines), cursor, width);
        self.shown = lines;
        out
    }

    /// The conversation the detail view shows, in full, and the rows where each message from the user starts.
    fn verbose_rows(&mut self, session: &Session, ctx: &Ctx) -> (Vec<String>, Vec<usize>) {
        let log = self.shown_log(session);
        let laid = layout_owned(&log.entries, &Ctx { verbose: true, ..*ctx }, &mut self.cache);
        let starts = |row: &usize| *row > 0 && laid.owners[*row] != laid.owners[*row - 1] && matches!(log.entries[laid.owners[*row]].item, Item::User(_));
        let marks = (0..laid.rows.len()).filter(starts).map(|row| row + 1).collect();
        (laid.rows, marks)
    }

    fn draw_pager(&mut self, session: &Session, ctx: &Ctx, height: usize) -> String {
        let (rows, _) = self.verbose_rows(session, ctx);
        let Some(pager) = self.pager.as_mut() else { return String::new() };
        let frame = pager_frame(&rows, pager, (ctx.width, height), &ctx.theme);
        self.paged = (rows.len(), pager_page(height));
        self.show(frame, None, ctx.width)
    }

    /// Ctrl+O opens the detail view, unless a question is waiting. While open it takes every key.
    pub(super) fn detail_key(&mut self, key: Key, session: &Session) -> bool {
        if self.pager.is_none() {
            let opens = key.ctrl && key.press == Press::Char('o') && session.asking().is_none() && session.panel().is_none();
            if opens {
                self.open_pager(session);
            }
            return opens;
        }
        // The rows are laid out again at the next frame; the key only needs their count and the marks.
        self.pager_keys.push(key);
        true
    }

    /// Give the detail view the keys pressed since its last frame.
    fn feed_pager(&mut self, session: &Session, ctx: &Ctx, height: usize) {
        if self.pager_keys.is_empty() {
            return;
        }
        let (rows, marks) = self.verbose_rows(session, ctx);
        for key in std::mem::take(&mut self.pager_keys) {
            let Some(pager) = self.pager.as_mut() else { return };
            if key.press == Press::Char('[') && pager.typing.is_none() {
                return self.dump(&rows);
            }
            if !pager_key(pager, key, &rows, pager_page(height), &marks) {
                return self.close_pager();
            }
        }
    }

    /// The detail view has a screen of its own; in scrollback, the conversation's screen waits untouched.
    /// It shows the chat that is open.
    fn open_pager(&mut self, session: &Session) {
        if !self.owns_screen() {
            self.pending.push_str(&alt_on(self.keys));
        }
        self.painter.reset();
        self.pointer.clear();
        // Rows are kept by an item's number, and each conversation numbers its own.
        self.cache.clear();
        let watched = self.chats.shown.and_then(|id| session.chat(id)).map_or_else(String::new, |chat| chat.name.to_string());
        self.pager = Some(Pager { watched, ..Pager::default() });
    }

    pub(super) fn close_pager(&mut self) {
        if self.pager.take().is_none() {
            return;
        }
        self.pager_keys.clear();
        self.cache.clear();
        self.painter.reset();
        if !self.owns_screen() {
            self.pending.push_str(&format!("{SHOW_CURSOR}{}", alt_off(self.keys)));
        }
    }

    /// "[": write the conversation in full into the terminal's own scrollback, and close the detail view.
    fn dump(&mut self, rows: &[String]) {
        let text: String = rows.iter().map(|row| format!("{row}\n")).collect();
        self.close_pager();
        if self.view == View::Fullscreen {
            let rows = text.replace('\n', "\r\n");
            return self.pending.push_str(&format!("{MOUSE_OFF}{}{rows}{}{MOUSE_ON}", alt_off(self.keys), alt_on(self.keys)));
        }
        // In scrollback an open agent's chat has the screen: step off it to print, and back.
        let away = self.chats.shown.is_some();
        if away {
            self.take_screen(false);
        }
        let printed = self.screen.print(&text);
        self.pending.push_str(&printed);
        if away {
            self.take_screen(true);
        }
    }

    /// On a screen of its own: PgUp and PgDn move half a screen, Ctrl+Home goes to the start, Ctrl+End to the end.
    pub(super) fn scroll_key(&mut self, key: Key) -> bool {
        let Some(frame) = self.frame.as_ref().filter(|_| self.owns_screen()) else { return false };
        let half = (frame.avail / 2).max(1) as isize;
        match key.press {
            Press::PageUp => self.scroll_by(-half),
            Press::PageDown => self.scroll_by(half),
            Press::Home if key.ctrl => self.scroll_by(-(frame.total as isize)),
            Press::End if key.ctrl => self.scroll.follow = true,
            _ => return false,
        }
        true
    }

    /// Move the conversation by rows. Away from the end it stops following; back at the end it follows again.
    fn scroll_by(&mut self, rows: isize) {
        // Each frame leaves the row it started at in `scroll.top`, so several moves between two frames add up.
        self.scroll = Scroll { top: (self.scroll.top as isize + rows).max(0) as usize, follow: false };
    }

    /// One mouse event at a place on the screen.
    pub fn mouse(&mut self, mouse: Mouse, at: Spot, session: &mut Session, link: &mut dyn Link, now: u64) {
        if !self.owns_screen() && self.pager.is_none() {
            return;
        }
        self.sync(session, now);
        match self.pointer.handle(mouse, at, &self.shown, now) {
            PointerAct::Scroll(rows) => match self.pager.as_mut() {
                Some(pager) => pager_scroll(pager, rows, self.paged.0, self.paged.1),
                None => self.scroll_by(rows),
            },
            PointerAct::Click(at) => self.click(at, session, link, now),
            PointerAct::Copy(text) => session.effects.push(Effect::Copy(text)),
            PointerAct::None => {}
        }
    }

    /// One click: open or close a result, place the cursor, pick a list row, an answer or a chat, or go to the end.
    fn click(&mut self, at: Spot, session: &mut Session, link: &mut dyn Link, now: u64) {
        let Some(frame) = self.frame.as_ref().filter(|_| self.pager.is_none()) else { return };
        let (top, serial) = (frame.top, frame.dock.serial);
        match hit_test(frame, at.row, at.col) {
            Some(Hit::Jump) => self.scroll.follow = true,
            // The clicked row stays where it is while the item under it grows or shrinks.
            Some(Hit::Item(index)) if session.toggle(self.chats.shown, index) => self.scroll = Scroll { top, follow: false },
            Some(Hit::Input(cursor)) => self.place_cursor(cursor),
            Some(Hit::List(index)) => self.pick(index, session),
            Some(Hit::Answer(row)) if session.asking().is_some() => self.dialog_click((serial, row), session, link, now),
            Some(Hit::Answer(row)) if session.panel().is_some() => self.open_panel_click(row, session, link),
            Some(Hit::Agent(chat)) => self.open_chat(chat, session),
            _ => {}
        }
    }

    /// Take a row of the open list: a command or a skill goes into the input, a file into the "@" mention.
    fn pick(&mut self, index: usize, session: &Session) {
        let matches = list_matches(&self.editor.text(), &super::skill_items(session));
        if let Some(item) = matches.get(index) {
            self.editor.set_text(&item.name);
            return self.sync_vim();
        }
        if let Some(file) = self.file_offers().get(index) {
            (self.editor.chars, self.editor.cursor) = fill_mention(&self.editor.chars, self.editor.cursor, file);
            self.sync_vim();
        }
    }
}
