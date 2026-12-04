//! Turning an open `Panel` into its header, tabs, info rows, selectable rows,
//! effort bar, empty hints, and key footer.

use super::manage::{hook_rows, market_info, matches_any, mcp_info, mcp_rows, plugin_info, plugin_rows, skill_rows};
use super::{Badge, MODES, McpEntry, McpView, NOTIFIES, Panel, PanelAction, PanelKind, PanelRow, PluginTab, PluginView, SkillEntry};
use crate::args::Mode;
use crate::levels;
use crate::modes::mode_look;
use crate::notify::Notify;
use crate::outcome::count;
use crate::paths::clip_end;
use crate::plugins::Market;

impl Panel {
    /// The word shown in the top rule (`── <word> ───`).
    pub fn word(&self) -> &'static str {
        match &self.kind {
            PanelKind::Model { .. } => "model",
            PanelKind::Skills { .. } => "skills",
            PanelKind::Mcp { .. } => "mcp",
            PanelKind::Plugins { .. } => "plugins",
            PanelKind::Hooks { .. } => "hooks",
            PanelKind::Mode { .. } => "mode",
            PanelKind::Effort { .. } => "effort",
            PanelKind::Resume { .. } => "resume",
            PanelKind::TuiView { .. } => "tui",
            PanelKind::Notify { .. } => "notify",
        }
    }

    /// The bold heading of the panel.
    pub fn title(&self) -> String {
        match &self.kind {
            PanelKind::Model { .. } => "Select model".to_string(),
            PanelKind::Skills { .. } => "Skills".to_string(),
            PanelKind::Mcp { view: McpView::List, .. } => "MCP servers".to_string(),
            PanelKind::Mcp { view: McpView::Detail(name), .. } => name.clone(),
            PanelKind::Mcp { view: McpView::Tools(name), .. } => format!("{name} · tools"),
            PanelKind::Plugins { view: PluginView::List, .. } => "Plugins".to_string(),
            PanelKind::Plugins { view: PluginView::Detail(id), .. } => id.split('@').next().unwrap_or(id).to_string(),
            PanelKind::Plugins { view: PluginView::MarketDetail(name), .. } => name.clone(),
            PanelKind::Hooks { .. } => "Hooks".to_string(),
            PanelKind::Mode { .. } => "Select mode".to_string(),
            PanelKind::Effort { model, .. } => format!("Effort · {model}"),
            PanelKind::Resume { .. } => "Resume conversation".to_string(),
            PanelKind::TuiView { .. } => "Screen view".to_string(),
            PanelKind::Notify { .. } => "Notifications".to_string(),
        }
    }

    /// Secondary grey line under the heading.
    pub fn subtitle(&self) -> String {
        if self.loading {
            return "Loading…".to_string();
        }
        match &self.kind {
            PanelKind::Model { .. } => "Saved to triton.json for future sessions".to_string(),
            PanelKind::Skills { skills } => skills_subtitle(skills, &self.query),
            PanelKind::Mcp { servers, view: McpView::List } => mcp_subtitle(servers),
            PanelKind::Mcp { view: McpView::Detail(_), .. } => "MCP server".to_string(),
            PanelKind::Mcp { servers, view: McpView::Tools(name) } => {
                let total = servers.iter().find(|s| s.name == *name).map_or(0, |s| s.tools.len());
                count(total, "tool")
            }
            PanelKind::Plugins { markets, view: PluginView::List, .. } => plugins_subtitle(markets),
            PanelKind::Plugins { view: PluginView::Detail(id), .. } => format!("Plugin · {id}"),
            PanelKind::Plugins { view: PluginView::MarketDetail(_), .. } => "Marketplace".to_string(),
            PanelKind::Hooks { hooks } => format!("{} · runs without asking once trusted", count(hooks.len(), "hook")),
            PanelKind::Mode { .. } => "What the agent asks before doing".to_string(),
            PanelKind::Effort { .. } => "How long the model thinks before answering".to_string(),
            PanelKind::Resume { threads } => format!("{} in this folder", count(threads.len(), "conversation")),
            PanelKind::TuiView { .. } => "Saved to triton.json for future sessions".to_string(),
            PanelKind::Notify { .. } => "Told when a long turn ends or a question waits".to_string(),
        }
    }

    /// Tabs shown at the top of the panel: `(label, active)`. Empty when the panel has no tabs.
    pub fn tabs(&self) -> Vec<(&'static str, bool)> {
        let PanelKind::Plugins { tab, view: PluginView::List, .. } = &self.kind else { return Vec::new() };
        [("Installed", *tab == PluginTab::Installed), ("Discover", *tab == PluginTab::Discover), ("Marketplaces", *tab == PluginTab::Marketplaces)].to_vec()
    }

    /// True when `/` activates live search filtering on this view.
    pub fn searchable(&self) -> bool {
        matches!(
            &self.kind,
            PanelKind::Skills { .. }
                | PanelKind::Resume { .. }
                | PanelKind::Mcp { view: McpView::List | McpView::Tools(_), .. }
                | PanelKind::Plugins { view: PluginView::List, tab: PluginTab::Installed | PluginTab::Discover, .. }
        )
    }

    /// Key-value detail lines shown above the action rows in a detail sub-view.
    pub fn info_lines(&self) -> Vec<(String, String)> {
        match &self.kind {
            PanelKind::Mcp { servers, view: McpView::Detail(name) } => servers.iter().find(|s| s.name == *name).map(mcp_info).unwrap_or_default(),
            PanelKind::Plugins { markets, view: PluginView::Detail(id), .. } => plugin_info(markets, id),
            PanelKind::Plugins { markets, view: PluginView::MarketDetail(name), .. } => market_info(markets, name),
            _ => Vec::new(),
        }
    }

    /// Extra status bar below the list (used by `/model` to show and adjust effort).
    pub fn effort_bar(&self) -> Option<String> {
        let PanelKind::Model { models, effort, .. } = &self.kind else { return None };
        let chosen = models.get(self.selected).map(String::as_str)?;
        let levels = levels::known(chosen).map_or(&[][..], |known| known.levels);
        if levels.is_empty() {
            return Some("Effort: none (not used by this model)".to_string());
        }
        let shown = effort.as_deref().filter(|level| levels.contains(level)).unwrap_or("default");
        let extra = if chosen == "api-glm-5.3-flash" && shown == "default" { " · longest" } else { "" };
        Some(format!("Effort: {shown}{extra}   (←/→ to change)"))
    }

    /// Helpful lines shown when the list is empty and not loading.
    pub fn empty_hint(&self) -> Vec<String> {
        if !self.query.is_empty() {
            return vec![format!("No matches for \"{}\". Press esc to clear the filter.", self.query)];
        }
        match &self.kind {
            PanelKind::Skills { .. } => vec!["No skills found in Triton Code's skills folder.".to_string()],
            PanelKind::Mcp { view: McpView::List, .. } => vec![
                "No MCP servers configured yet.".to_string(),
                "Local program: /mcp add <name> <command> [args]".to_string(),
                "Web server:    /mcp add <name> <https address>".to_string(),
            ],
            PanelKind::Plugins { tab: PluginTab::Installed, errors, .. } => empty_installed(errors),
            PanelKind::Plugins { tab: PluginTab::Discover | PluginTab::Marketplaces, errors, .. } => empty_markets(errors),
            PanelKind::Hooks { .. } => vec!["No plugin hooks found.".to_string()],
            PanelKind::Resume { .. } => vec!["No saved conversations in this folder yet.".to_string()],
            _ => Vec::new(),
        }
    }

    /// Footer key hint for the panel in its current state.
    pub fn keys_hint(&self) -> &'static str {
        if self.searching {
            return " type to filter · ↑↓ move · enter select · esc clear";
        }
        match &self.kind {
            PanelKind::Model { .. } => " ↑↓ choose · ←→ effort · enter save · esc close",
            PanelKind::Skills { .. } => " ↑↓ move · space/enter toggle · / search · esc close",
            PanelKind::Mcp { view: McpView::List, .. } => " ↑↓ move · space on/off · enter details · / search · esc close",
            PanelKind::Mcp { view: McpView::Detail(_), .. } => " ↑↓ move · enter select · esc back",
            PanelKind::Mcp { view: McpView::Tools(_), .. } => " ↑↓ scroll · / search · esc back",
            PanelKind::Plugins { view: PluginView::List, tab: PluginTab::Installed, .. } => {
                " ↑↓ move · tab section · space on/off · enter manage · / search · esc close"
            }
            PanelKind::Plugins { view: PluginView::List, tab: PluginTab::Discover, .. } => {
                " ↑↓ move · tab section · enter install/manage · / search · esc close"
            }
            PanelKind::Plugins { view: PluginView::List, tab: PluginTab::Marketplaces, .. } => " ↑↓ move · tab section · enter manage · esc close",
            PanelKind::Plugins { .. } => " ↑↓ move · enter select · esc back",
            PanelKind::Hooks { .. } => " ↑↓ move · space/enter trust · esc close",
            PanelKind::Resume { .. } => " ↑↓ choose · / search · enter resume · esc close",
            PanelKind::Mode { .. } | PanelKind::Effort { .. } | PanelKind::TuiView { .. } | PanelKind::Notify { .. } => " ↑↓ choose · enter save · esc close",
        }
    }

    /// All currently visible selectable rows for this panel.
    pub fn rows(&self) -> Vec<PanelRow> {
        let needle = self.query.to_ascii_lowercase();
        match &self.kind {
            PanelKind::Model { current, models, effort } => model_rows(current, models, effort.as_deref()),
            PanelKind::Skills { skills } => skill_rows(skills, &needle),
            PanelKind::Mcp { servers, view } => mcp_rows(servers, view, &needle),
            PanelKind::Plugins { markets, tab, view, .. } => plugin_rows(markets, *tab, view, &needle),
            PanelKind::Hooks { hooks } => hook_rows(hooks),
            PanelKind::Mode { current } => mode_rows(*current),
            PanelKind::Effort { model, current } => effort_rows(model, current.as_deref()),
            PanelKind::Resume { threads } => resume_rows(threads, &needle),
            PanelKind::TuiView { current } => tui_rows(current),
            PanelKind::Notify { current } => notify_rows(*current),
        }
    }
}

fn skills_subtitle(skills: &[SkillEntry], query: &str) -> String {
    let on = skills.iter().filter(|skill| skill.enabled).count();
    if query.is_empty() {
        format!("{} · {on} on", count(skills.len(), "skill"))
    } else {
        format!("{} · filtered by \"{query}\"", count(skills.len(), "skill"))
    }
}

fn mcp_subtitle(servers: &[McpEntry]) -> String {
    if servers.is_empty() {
        return "0 servers".to_string();
    }
    let on = servers.iter().filter(|server| server.enabled).count();
    format!("{} · {on} on · /mcp add <name> <command|url>", count(servers.len(), "server"))
}

fn plugins_subtitle(markets: &[Market]) -> String {
    let installed: usize = markets.iter().flat_map(|m| &m.plugins).filter(|p| p.installed).count();
    let total: usize = markets.iter().map(|m| m.plugins.len()).sum();
    if markets.is_empty() {
        return "0 installed · 0 available".to_string();
    }
    format!("{installed} installed · {total} available · /plugins market add <source>")
}

fn empty_installed(errors: &[String]) -> Vec<String> {
    let mut lines = vec!["No plugins installed yet. Press Tab to browse Discover.".to_string()];
    lines.extend(errors.iter().map(|error| format!("Could not read {error}")));
    lines
}

fn empty_markets(errors: &[String]) -> Vec<String> {
    let mut lines = vec!["No plugin marketplaces configured yet.".to_string(), "Add one: /plugins market add <folder, owner/repo, or Git address>".to_string()];
    lines.extend(errors.iter().map(|error| format!("Could not read {error}")));
    lines
}

fn model_rows(current: &str, models: &[String], effort: Option<&str>) -> Vec<PanelRow> {
    models
        .iter()
        .map(|name| {
            let active = name == current;
            let called = levels::known(name).map_or("", |known| known.called);
            let meta = match (called.is_empty(), active) {
                (false, true) => format!("{called} · active"),
                (false, false) => called.to_string(),
                (true, true) => "active".to_string(),
                (true, false) => String::new(),
            };
            let chosen_effort = effort.filter(|level| levels::takes(name, level)).map(str::to_string);
            PanelRow {
                badge: if active { Badge::Active } else { Badge::None },
                label: name.clone(),
                meta,
                detail: String::new(),
                toggle: None,
                enter: Some(PanelAction::SetModel { model: name.clone(), effort: chosen_effort }),
            }
        })
        .collect()
}

fn mode_rows(current: Mode) -> Vec<PanelRow> {
    MODES
        .into_iter()
        .map(|mode| PanelRow {
            badge: if mode == current { Badge::Active } else { Badge::None },
            label: mode.word().to_string(),
            meta: if mode == current { "active".to_string() } else { String::new() },
            detail: mode_look(mode).hint.to_string(),
            toggle: None,
            enter: Some(PanelAction::SetMode(mode)),
        })
        .collect()
}

fn effort_rows(model: &str, current: Option<&str>) -> Vec<PanelRow> {
    let levels = levels::known(model).map_or(&[][..], |known| known.levels);
    let default_detail = if model == "api-glm-5.3-flash" { "None sent (thinks longest on this model)" } else { "None sent (model default)" };
    let mut rows = vec![PanelRow {
        badge: if current.is_none() { Badge::Active } else { Badge::None },
        label: "default".to_string(),
        meta: if current.is_none() { "active".to_string() } else { String::new() },
        detail: default_detail.to_string(),
        toggle: None,
        enter: Some(PanelAction::SetEffort(None)),
    }];
    for &level in levels {
        let active = current == Some(level);
        rows.push(PanelRow {
            badge: if active { Badge::Active } else { Badge::None },
            label: level.to_string(),
            meta: if active { "active".to_string() } else { String::new() },
            detail: String::new(),
            toggle: None,
            enter: Some(PanelAction::SetEffort(Some(level.to_string()))),
        });
    }
    rows
}

fn resume_rows(threads: &[(String, String)], needle: &str) -> Vec<PanelRow> {
    threads
        .iter()
        .filter(|(id, label)| matches_any(needle, &[id, label]))
        .map(|(id, label)| {
            let line = label.lines().next().unwrap_or_default();
            PanelRow {
                badge: Badge::None,
                label: clip_end(line, 56),
                meta: id.clone(),
                detail: String::new(),
                toggle: None,
                enter: Some(PanelAction::ResumeThread(id.clone())),
            }
        })
        .collect()
}

fn tui_rows(current: &str) -> Vec<PanelRow> {
    let options = [("fullscreen", "Conversation scrolls above the input area"), ("default", "Prints into the terminal's own scrollback")];
    options
        .into_iter()
        .map(|(name, detail)| {
            let active = name == current;
            PanelRow {
                badge: if active { Badge::Active } else { Badge::None },
                label: name.to_string(),
                meta: if active { "active".to_string() } else { String::new() },
                detail: detail.to_string(),
                toggle: None,
                enter: Some(PanelAction::SetView(name.to_string())),
            }
        })
        .collect()
}

fn notify_rows(current: Notify) -> Vec<PanelRow> {
    let about = |item: Notify| match item {
        Notify::On => "Desktop notification and bell",
        Notify::Bell => "Bell only",
        Notify::Off => "Nothing",
    };
    NOTIFIES
        .into_iter()
        .map(|item| {
            let active = item == current;
            PanelRow {
                badge: if active { Badge::Active } else { Badge::None },
                label: item.word().to_string(),
                meta: if active { "active".to_string() } else { String::new() },
                detail: about(item).to_string(),
                toggle: None,
                enter: Some(PanelAction::SetNotify(item)),
            }
        })
        .collect()
}
