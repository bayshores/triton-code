//! Keyboard and click handling for an open `Panel`.

use super::{KeyOutcome, McpView, Panel, PanelAction, PanelKind, PluginTab, PluginView};
use crate::editor::{Key, Press};
use crate::levels;

/// Rows skipped by PageUp / PageDown.
const PAGE_STEP: usize = 8;

impl Panel {
    /// Handle one key press while this panel is open.
    pub fn handle_key(&mut self, key: Key) -> KeyOutcome {
        if key.ctrl && key.press == Press::Char('c') {
            return KeyOutcome::Close;
        }
        if self.searching {
            return self.search_key(key);
        }
        match key.press {
            Press::Escape => self.escape(),
            Press::Up | Press::Char('k') if !key.ctrl => self.move_by(-1),
            Press::Down | Press::Char('j') if !key.ctrl => self.move_by(1),
            Press::PageUp => self.jump(-(PAGE_STEP as isize)),
            Press::PageDown => self.jump(PAGE_STEP as isize),
            Press::Char('/') if !key.ctrl && self.searchable() => self.start_search(),
            Press::Tab => self.cycle_horizontal(if key.shift { -1 } else { 1 }),
            Press::Left => self.cycle_horizontal(-1),
            Press::Right => self.cycle_horizontal(1),
            Press::Char(' ') if !key.ctrl => self.trigger(true),
            Press::Return => self.trigger(false),
            _ => KeyOutcome::Stay,
        }
    }

    /// Handle a mouse click on visible row `index`.
    pub fn click_row(&mut self, index: usize) -> KeyOutcome {
        let count = self.rows().len();
        if index >= count {
            return KeyOutcome::Stay;
        }
        self.selected = index;
        self.searching = false;
        self.trigger(false)
    }

    /// Key handling while typing in the search bar.
    fn search_key(&mut self, key: Key) -> KeyOutcome {
        match key.press {
            Press::Escape => {
                self.searching = false;
                self.query.clear();
                self.selected = 0;
                KeyOutcome::Stay
            }
            Press::Up => self.move_by(-1),
            Press::Down => self.move_by(1),
            Press::Return => self.trigger(false),
            Press::Backspace => {
                self.query.pop();
                self.selected = 0;
                KeyOutcome::Stay
            }
            Press::Char(ch) if !key.ctrl && !key.meta => {
                self.query.push(ch);
                self.selected = 0;
                KeyOutcome::Stay
            }
            _ => KeyOutcome::Stay,
        }
    }

    fn start_search(&mut self) -> KeyOutcome {
        self.searching = true;
        KeyOutcome::Stay
    }

    /// Escape clears a search filter first, then steps out of a sub-view, then closes.
    fn escape(&mut self) -> KeyOutcome {
        if !self.query.is_empty() {
            self.query.clear();
            self.selected = 0;
            return KeyOutcome::Stay;
        }
        if self.step_back() { KeyOutcome::Stay } else { KeyOutcome::Close }
    }

    /// Step back from a detail or tools sub-view; false when already at the top level.
    fn step_back(&mut self) -> bool {
        let stepped = match &mut self.kind {
            PanelKind::Mcp { view: view @ McpView::Tools(_), .. } => {
                let McpView::Tools(name) = view.clone() else { return false };
                *view = McpView::Detail(name);
                true
            }
            PanelKind::Mcp { view: view @ McpView::Detail(_), .. } => {
                *view = McpView::List;
                true
            }
            PanelKind::Plugins { view: view @ (PluginView::Detail(_) | PluginView::MarketDetail(_)), .. } => {
                *view = PluginView::List;
                true
            }
            _ => false,
        };
        if stepped {
            self.query.clear();
            self.searching = false;
            self.selected = 0;
        }
        stepped
    }

    /// Move selection up or down, wrapping around the list.
    fn move_by(&mut self, delta: isize) -> KeyOutcome {
        let count = self.rows().len();
        if count == 0 {
            return KeyOutcome::Stay;
        }
        let step = if delta < 0 { count - 1 } else { 1 };
        self.selected = (self.selected.min(count - 1) + step) % count;
        KeyOutcome::Stay
    }

    /// Jump selection by `delta`, clamped to the ends of the list.
    fn jump(&mut self, delta: isize) -> KeyOutcome {
        let count = self.rows().len();
        if count > 0 {
            self.selected = (self.selected as isize + delta).clamp(0, (count - 1) as isize) as usize;
        }
        KeyOutcome::Stay
    }

    /// Left/Right or Tab: switch plugin tabs or adjust model effort.
    fn cycle_horizontal(&mut self, delta: isize) -> KeyOutcome {
        match &mut self.kind {
            PanelKind::Plugins { tab, view: PluginView::List, .. } => {
                let order = [PluginTab::Installed, PluginTab::Discover, PluginTab::Marketplaces];
                let at = order.iter().position(|item| item == tab).unwrap_or(0);
                let next = (at + if delta < 0 { order.len() - 1 } else { 1 }) % order.len();
                *tab = order[next];
                (self.selected, self.query, self.searching) = (0, String::new(), false);
            }
            PanelKind::Model { models, effort, .. } => cycle_effort(models, self.selected, effort, delta),
            _ => {}
        }
        KeyOutcome::Stay
    }

    /// Run the highlighted row's `toggle` (Space) or `enter` (Return) action.
    fn trigger(&mut self, toggle: bool) -> KeyOutcome {
        let rows = self.rows();
        let Some(row) = rows.get(self.selected) else { return KeyOutcome::Stay };
        let action = if toggle { row.toggle.clone() } else { row.enter.clone().or_else(|| row.toggle.clone()) };
        let Some(action) = action else { return KeyOutcome::Stay };
        self.apply_local_action(action)
    }

    fn apply_local_action(&mut self, action: PanelAction) -> KeyOutcome {
        match action {
            PanelAction::Back => {
                self.step_back();
                KeyOutcome::Stay
            }
            PanelAction::OpenMcp(name) => self.set_mcp_view(McpView::Detail(name)),
            PanelAction::OpenMcpTools(name) => self.set_mcp_view(McpView::Tools(name)),
            PanelAction::OpenPlugin(id) => self.set_plugin_view(PluginView::Detail(id)),
            PanelAction::OpenMarket(name) => self.set_plugin_view(PluginView::MarketDetail(name)),
            PanelAction::Notice(text, tone) => {
                self.status = Some((text, tone));
                KeyOutcome::Stay
            }
            other => KeyOutcome::Act(other),
        }
    }

    fn set_mcp_view(&mut self, next: McpView) -> KeyOutcome {
        self.enter_subview(|kind| {
            if let PanelKind::Mcp { view, .. } = kind {
                *view = next;
            }
        })
    }

    fn set_plugin_view(&mut self, next: PluginView) -> KeyOutcome {
        self.enter_subview(|kind| {
            if let PanelKind::Plugins { view, .. } = kind {
                *view = next;
            }
        })
    }

    fn enter_subview(&mut self, change: impl FnOnce(&mut PanelKind)) -> KeyOutcome {
        change(&mut self.kind);
        (self.selected, self.query, self.searching, self.status) = (0, String::new(), false, None);
        KeyOutcome::Stay
    }
}

/// Cycle `effort` through `[None, low, high]` for the highlighted model.
fn cycle_effort(models: &[String], selected: usize, effort: &mut Option<String>, delta: isize) {
    let Some(model) = models.get(selected) else { return };
    let levels = levels::known(model).map_or(&[][..], |known| known.levels);
    if levels.is_empty() {
        return;
    }
    let mut choices: Vec<Option<String>> = vec![None];
    choices.extend(levels.iter().map(|level| Some((*level).to_string())));
    let at = choices.iter().position(|item| item == effort).unwrap_or(0);
    let next = (at + if delta < 0 { choices.len() - 1 } else { 1 }) % choices.len();
    *effort = choices[next].clone();
}
