//! Keys and clicks while an interactive management panel is open.

use super::Tui;
use crate::editor::Key;
use crate::protocol::Link;
use crate::session::Session;

impl Tui {
    /// Handle a key while a panel is open. Unlike approval dialogs, panels are
    /// opened intentionally by the user, so keys take effect right away.
    pub(super) fn open_panel_key(&mut self, key: Key, session: &mut Session, link: &mut dyn Link) {
        session.panel_key(link, key);
    }

    /// Handle a click on row `row` of an open panel.
    pub(super) fn open_panel_click(&mut self, row: usize, session: &mut Session, link: &mut dyn Link) {
        session.panel_click(link, row);
    }
}
