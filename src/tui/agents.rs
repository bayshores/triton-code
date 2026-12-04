//! An agent's chat in the live interface: choosing it in the row above the
//! message box, going to it and back, and what is typed there.

use std::collections::HashMap;

use super::{Tui, View};
use crate::agent_bar::Bar;
use crate::approval::CardKind;
use crate::commands::is_slash_line;
use crate::dock::DockState;
use crate::editor::{Key, Press};
use crate::protocol::Link;
use crate::rows::Ctx;
use crate::session::{Chat, Session, shell_command};
use crate::team::{Listed, State};
use crate::view::Scroll;
use crate::vim::Vim;

/// What the interface holds about the chats.
#[derive(Debug, Default)]
pub(super) struct Chats {
    /// The agent whose chat is on screen; none for the main one.
    pub(super) shown: Option<u64>,
    /// Where the arrows are in the row of agents, when they are there.
    focus: Option<Option<u64>>,
    /// What is typed in the chats that are not on screen, and each cursor's place.
    drafts: HashMap<Option<u64>, (Vec<char>, usize)>,
    /// When each agent at work was first seen at work.
    since: Vec<(u64, u64)>,
}

/// True while an agent's turn runs.
fn runs(state: State) -> bool {
    matches!(state, State::Starting | State::Working)
}

/// True while there is something of an agent to stop.
fn stops(state: State) -> bool {
    runs(state) || matches!(state, State::Asking | State::Queued)
}

impl Tui {
    /// True while the program draws a screen of its own, where the mouse is reported to it.
    pub fn owns_screen(&self) -> bool {
        self.view == View::Fullscreen || self.chats.shown.is_some()
    }

    /// Go to an agent's chat, or back to the main one. An agent that is not there leads to the main chat.
    pub fn open_chat(&mut self, chat: Option<u64>, session: &Session) {
        let chat = chat.filter(|id| session.agent_log(*id).is_some());
        self.chats.focus = None;
        if chat == self.chats.shown {
            return;
        }
        self.close_pager();
        self.keep_draft(chat, session);
        self.vim.iter_mut().for_each(Vim::reset);
        let owned = self.owns_screen();
        self.chats.shown = chat;
        (self.scroll, self.menu, self.menu_off, self.frame) = (Scroll::default(), 0, false, None);
        self.cache.clear();
        self.pointer.clear();
        if owned != self.owns_screen() {
            self.take_screen(!owned);
        }
    }

    /// Put what is typed away with the chat being left, and bring back that of the chat being opened.
    /// What was typed to an agent that is gone goes where the up arrow finds it.
    fn keep_draft(&mut self, next: Option<u64>, session: &Session) {
        let left = self.chats.shown;
        let draft = self.editor.take_draft();
        if left.is_none_or(|id| session.agent_log(id).is_some()) {
            self.chats.drafts.insert(left, draft);
        } else if !draft.0.is_empty() {
            self.editor.history.push(draft.0.into_iter().collect());
        }
        self.editor.put_draft(self.chats.drafts.remove(&next).unwrap_or_default());
    }

    /// Follow the agents: note when each began to work, and leave a chat whose agent is gone. The
    /// question about a plan is asked with the plan in sight, in the main chat.
    pub(super) fn sync_agents(&mut self, session: &Session, now: u64) {
        let agents = session.agents();
        let working = |id: u64| agents.iter().any(|agent| agent.id == id && runs(agent.state));
        self.chats.since.retain(|(id, _)| working(*id));
        for agent in agents.iter().filter(|agent| runs(agent.state)) {
            if !self.chats.since.iter().any(|(id, _)| *id == agent.id) {
                self.chats.since.push((agent.id, now));
            }
        }
        let asking = session.asking();
        let gone = self.chats.shown.is_some_and(|id| session.agent_log(id).is_none());
        if gone || asking.is_some_and(|card| card.kind == CardKind::Plan) {
            self.open_chat(None, session);
        }
        if asking.is_some() || agents.is_empty() {
            self.chats.focus = None;
        }
    }

    /// A key while the arrows are in the row of agents. False for a key that leaves the row and goes on.
    pub(super) fn row_key(&mut self, key: Key, session: &Session) -> bool {
        let Some(focus) = self.chats.focus else { return false };
        match key.press {
            Press::Left => self.move_focus(session, focus, false),
            Press::Right => self.move_focus(session, focus, true),
            Press::Down => {}
            Press::Up | Press::Escape => self.chats.focus = None,
            Press::Return => self.open_chat(focus, session),
            _ => {
                self.chats.focus = None;
                return false;
            }
        }
        true
    }

    /// Go to the name left or right of this one, around the ends.
    fn move_focus(&mut self, session: &Session, focus: Option<u64>, right: bool) {
        let names: Vec<Option<u64>> = std::iter::once(None).chain(session.agents().into_iter().map(|agent| Some(agent.id))).collect();
        let at = names.iter().position(|name| *name == focus).unwrap_or(0);
        let step = if right { 1 } else { names.len() - 1 };
        self.chats.focus = Some(names[(at + step) % names.len()]);
    }

    /// The down arrow, with nothing newer to bring back, goes into the row of agents: to the open
    /// chat's name, or from the main chat to the first agent's.
    pub(super) fn enter_row(&mut self, key: Key, session: &Session) -> bool {
        let down = key.press == Press::Down && !key.ctrl && !key.meta && self.editor.at_newest();
        let Some(first) = session.agents().first().map(|agent| agent.id).filter(|_| down) else { return false };
        self.chats.focus = Some(Some(self.chats.shown.unwrap_or(first)));
        true
    }

    /// Send the line from the chat it was typed in: words go to the open agent; a command or a shell
    /// line runs in the main chat, except those about the open chat.
    pub(super) fn send_line(&mut self, session: &mut Session, link: &mut dyn Link, text: &str) {
        if let Some(id) = self.chats.shown {
            if !is_slash_line(text) && shell_command(text).is_none() {
                return session.tell_agent(link, id, text.trim());
            }
            if session.chat_command(id, text.trim()) {
                return;
            }
            self.open_chat(None, session);
        }
        session.line(link, text);
    }

    /// Ctrl+C or Escape in an agent's chat. Ctrl+C clears what is typed, else stops only this agent;
    /// false when there was nothing to do.
    pub(super) fn stop_chat(&mut self, session: &mut Session, link: &mut dyn Link) -> bool {
        self.chats.shown.is_some_and(|id| session.stop_agent(link, id))
    }

    /// The row of agents as the input area draws it.
    pub(super) fn bar<'a>(&self, agents: &'a [Listed]) -> Bar<'a> {
        Bar { agents, shown: self.chats.shown, focus: self.chats.focus }
    }

    /// The input area of an agent's chat: its work, its model, and whom a message goes to.
    pub(super) fn in_chat<'a>(&self, base: DockState<'a>, chat: Chat<'a>, ctx: &Ctx) -> DockState<'a> {
        let since = self.chats.since.iter().find(|(id, _)| Some(*id) == self.chats.shown).map_or(ctx.now, |(_, since)| *since);
        let (feed, pick) = (chat.feed, chat.pick);
        DockState {
            talk: Some((chat.name, stops(chat.state))),
            busy: runs(chat.state),
            seconds: ctx.now.saturating_sub(since) / 1_000,
            tokens: feed.turn_tokens(),
            shell: false,
            model: &pick.model,
            effort: crate::levels::sent(&pick.model, pick.effort.as_deref()).unwrap_or(""),
            context: feed.context.filter(|(_, window)| *window > 0).map(|(used, window)| used * 100 / window),
            team: (0, 0),
            ..base
        }
    }
}
