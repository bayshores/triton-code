//! Opening interactive panels, refreshing them from engine/gateway responses,
//! and carrying out actions picked inside a panel.

use serde_json::{Value, json};

use super::extend::Step;
use super::{Effect, Sent, Session};
use crate::args::Mode;
use crate::config::read_settings;
use crate::editor::Key;
use crate::hooks::{hooks_from, trust_write, untrust_write};
use crate::levels;
use crate::notify::{Notify, notify_setting};
use crate::panel::{KeyOutcome, Panel, PanelAction, PanelKind, PluginTab, SkillEntry, mcp_entries_from};
use crate::paths::clip_end;
use crate::plugins::{brings, market_errors, markets_from};
use crate::protocol::Link;
use crate::servers::{Server, server_key, servers_from};
use crate::theme::Tone;

/// Interactive panel state held by a session.
#[derive(Default)]
pub(crate) struct Panels {
    /// Currently open management panel, if any.
    pub(crate) open: Option<Panel>,
    /// Every skill reported by `skills/list` (both enabled and disabled).
    pub(crate) skills: Vec<SkillEntry>,
}

impl Session {
    /// The open interactive panel, if any.
    pub fn panel(&self) -> Option<&Panel> {
        self.panels.open.as_ref()
    }

    /// Close the open panel, if any.
    pub fn close_panel(&mut self) {
        self.panels.open = None;
    }

    /// Pass one key press to the open panel and carry out any resulting action.
    pub fn panel_key(&mut self, link: &mut dyn Link, key: Key) {
        let Some(outcome) = self.panels.open.as_mut().map(|panel| panel.handle_key(key)) else { return };
        self.finish_panel(link, outcome);
    }

    /// Pass a mouse click on visible row `row` to the open panel.
    pub fn panel_click(&mut self, link: &mut dyn Link, row: usize) {
        let Some(outcome) = self.panels.open.as_mut().map(|panel| panel.click_row(row)) else { return };
        self.finish_panel(link, outcome);
    }

    /// Paste text into the panel's active search query.
    pub fn panel_paste(&mut self, text: &str) {
        let Some(panel) = self.panels.open.as_mut().filter(|panel| panel.searching) else { return };
        let clean: String = text.chars().filter(|ch| !ch.is_control()).collect();
        if !clean.is_empty() {
            panel.query.push_str(&clean);
            panel.selected = 0;
        }
    }

    fn finish_panel(&mut self, link: &mut dyn Link, outcome: KeyOutcome) {
        match outcome {
            KeyOutcome::Stay => {}
            KeyOutcome::Close => self.panels.open = None,
            KeyOutcome::Act(action) => self.run_panel_action(link, action),
        }
    }

    /// Open the `/model` panel and request the gateway's chat models.
    pub(crate) fn open_model_panel(&mut self) {
        self.panels.open = Some(Panel::model_loading(&self.model, self.effort.clone()));
        self.effects.push(Effect::ListModels);
    }

    /// Open the `/skills` panel and ask the engine for a fresh skill list.
    pub(crate) fn open_skills_panel(&mut self, link: &mut dyn Link) {
        let loading = self.panels.skills.is_empty();
        self.panels.open = Some(Panel::skills(self.panels.skills.clone(), loading));
        let listing = link.request("skills/list", json!({ "cwds": [self.setup.cwd], "forceReload": true }));
        self.sent.insert(listing, Sent::Skills);
    }

    /// Open the `/mcp` panel and load servers plus engine config.
    pub(crate) fn open_mcp_panel(&mut self, link: &mut dyn Link) {
        self.panels.open = Some(Panel::mcp_loading());
        self.refresh_mcp_panel(link);
    }

    /// Open the `/plugins` panel on `tab` with optional filter `word`.
    pub(crate) fn open_plugins_panel(&mut self, link: &mut dyn Link, word: &str) {
        let tab = if word.is_empty() { PluginTab::Installed } else { PluginTab::Discover };
        self.panels.open = Some(Panel::plugins_loading(tab, word));
        self.refresh_plugins_panel(link);
    }

    /// Open the `/hooks` panel and load hooks from the engine.
    pub(crate) fn open_hooks_panel(&mut self, link: &mut dyn Link) {
        self.panels.open = Some(Panel::hooks_loading());
        self.refresh_hooks_panel(link);
    }

    /// Open the `/mode`, `/effort`, `/tui`, `/notify`, or `/resume` panel.
    pub(crate) fn open_mode_panel(&mut self) {
        self.panels.open = Some(Panel::mode(self.mode));
    }

    /// Open the `/effort` panel, or say that this model takes no effort level.
    pub(crate) fn open_effort_panel(&mut self) {
        if levels::known(&self.model).is_none_or(|known| known.levels.is_empty()) {
            return self.say(&levels::choices(&self.model));
        }
        self.panels.open = Some(Panel::effort(&self.model, self.effort.clone()));
    }

    /// Open the `/tui` screen view picker.
    pub(crate) fn open_tui_panel(&mut self) {
        let settings = read_settings(&self.setup.config.home);
        let now = if settings.get("tui").and_then(Value::as_str) == Some("default") { "default" } else { "fullscreen" };
        self.panels.open = Some(Panel::tui_view(now));
    }

    /// Open the `/notify` picker.
    pub(crate) fn open_notify_panel(&mut self) {
        self.panels.open = Some(Panel::notify(notify_setting(&self.setup.config.home)));
    }

    /// Open the `/resume` picker and load saved conversations.
    pub(crate) fn open_resume_panel(&mut self, link: &mut dyn Link) {
        self.panels.open = Some(Panel::resume_loading());
        let asked = link.request("thread/list", json!({ "cwd": self.setup.cwd, "limit": 20 }));
        self.sent.insert(asked, Sent::Threads);
    }

    pub(crate) fn refresh_mcp_panel(&mut self, link: &mut dyn Link) {
        self.ask_engine(link, "mcpServerStatus/list", json!({ "detail": "full" }), Step::PanelServers);
    }

    pub(crate) fn refresh_plugins_panel(&mut self, link: &mut dyn Link) {
        self.ask_engine(link, "plugin/list", json!({ "cwds": [self.setup.cwd] }), Step::PanelPlugins);
    }

    pub(crate) fn refresh_hooks_panel(&mut self, link: &mut dyn Link) {
        self.ask_engine(link, "hooks/list", json!({ "cwds": [self.setup.cwd] }), Step::PanelHooks);
    }

    /// Run a panel action chosen by the user.
    fn run_panel_action(&mut self, link: &mut dyn Link, action: PanelAction) {
        match action {
            PanelAction::SetModel { model, effort } => self.apply_model_pick(model, effort),
            PanelAction::SetMode(mode) => self.apply_mode_pick(mode),
            PanelAction::SetEffort(effort) => self.apply_effort_pick(effort),
            PanelAction::SetView(view) => self.apply_view_pick(view),
            PanelAction::SetNotify(notify) => self.apply_notify_pick(notify),
            PanelAction::ResumeThread(id) => {
                self.panels.open = None;
                self.start_over(link);
                self.resume(link, &id);
            }
            PanelAction::ToggleSkill { name, path, enabled } => self.toggle_skill(link, &name, &path, enabled),
            PanelAction::LoginMcp(name) => {
                self.panels.open = None;
                self.login(link, &name);
            }
            PanelAction::LogoutMcp(name) => {
                self.panels.open = None;
                self.logout(&name);
            }
            other => self.run_engine_panel_action(link, other),
        }
    }

    /// Actions that write engine settings or change plugins/MCP/hooks; wait when a turn is running.
    fn run_engine_panel_action(&mut self, link: &mut dyn Link, action: PanelAction) {
        if self.busy {
            return self.panel_status("Wait for the current turn to end (or press esc to stop it).", Tone::Warn);
        }
        if self.extending() {
            return self.panel_status("Waiting for the previous change to finish…", Tone::Grey);
        }
        match action {
            PanelAction::ToggleMcp { name, enabled } => self.toggle_mcp(link, &name, enabled),
            PanelAction::ReloadMcp => {
                self.ask_engine(link, "config/mcpServer/reload", json!({}), Step::PanelMcpReloaded { done: "Reloaded MCP servers.".to_string() })
            }
            PanelAction::RemoveMcp(name) => self.remove_mcp(link, &name),
            PanelAction::TogglePlugin { id, name, enabled } => self.toggle_plugin(link, &id, &name, enabled),
            PanelAction::InstallPlugin { name, market, path } => self.install_plugin_panel(link, name, market, path),
            PanelAction::RemovePlugin { id, name } => self.remove_plugin_panel(link, &id, &name),
            PanelAction::RemoveMarket(name) => self.remove_market_panel(link, &name),
            PanelAction::ToggleHook { index, trust } => self.toggle_hook(link, index, trust),
            _ => {}
        }
    }

    fn apply_model_pick(&mut self, model: String, effort: Option<String>) {
        self.panels.open = None;
        self.model = model.clone();
        self.log.model = model.clone();
        self.remember("model", json!(&model));
        if levels::known(&model).is_some_and(|known| !known.levels.is_empty()) {
            self.effort = effort.clone();
            self.remember("effort", json!(&effort));
        }
        let shown_effort = levels::sent(&self.model, self.effort.as_deref()).map(|level| format!(" · effort {level}")).unwrap_or_default();
        self.say(&format!("model: {model}{shown_effort}"));
    }

    fn apply_mode_pick(&mut self, mode: Mode) {
        self.panels.open = None;
        self.set_mode(mode);
        let when = if self.busy { " (from the next message)" } else { "" };
        self.say(&format!("mode: {}{when}", self.mode.word()));
    }

    fn apply_effort_pick(&mut self, effort: Option<String>) {
        self.panels.open = None;
        self.remember("effort", json!(&effort));
        self.effort = effort;
        let when = if self.busy { " (from the next message)" } else { "" };
        self.say(&format!("effort: {}{when}", levels::shown(&self.model, self.effort.as_deref())));
    }

    fn apply_view_pick(&mut self, view: String) {
        self.panels.open = None;
        self.remember("tui", json!(&view));
        self.effects.push(Effect::SetView(view.clone()));
        self.say(&format!("tui: {view}"));
    }

    fn apply_notify_pick(&mut self, notify: Notify) {
        self.panels.open = None;
        self.remember("notify", json!(notify.word()));
        self.say(&format!("notify: {}", notify.word()));
    }

    fn toggle_skill(&mut self, link: &mut dyn Link, name: &str, path: &str, enabled: bool) {
        let done = if enabled { format!("Enabled {name}.") } else { format!("Disabled {name}.") };
        let params = json!({ "path": path, "enabled": enabled });
        self.ask_engine(link, "skills/config/write", params, Step::PanelSkillToggled { done });
    }

    fn toggle_mcp(&mut self, link: &mut dyn Link, name: &str, enabled: bool) {
        let done = if enabled { format!("Enabled {name}.") } else { format!("Disabled {name}.") };
        let params = json!({ "keyPath": format!("{}.enabled", server_key(name)), "mergeStrategy": "replace", "value": enabled });
        self.ask_engine(link, "config/value/write", params, Step::PanelMcpWritten { done });
    }

    fn remove_mcp(&mut self, link: &mut dyn Link, name: &str) {
        let done = format!("Removed {name}.");
        let params = json!({ "keyPath": server_key(name), "mergeStrategy": "replace", "value": null });
        self.ask_engine(link, "config/value/write", params, Step::PanelMcpWritten { done });
    }

    fn toggle_plugin(&mut self, link: &mut dyn Link, id: &str, name: &str, enabled: bool) {
        let done = if enabled { format!("Enabled {name}.") } else { format!("Disabled {name}.") };
        let params = json!({ "keyPath": format!("plugins.\"{id}\".enabled"), "mergeStrategy": "replace", "value": enabled });
        self.ask_engine(link, "config/value/write", params, Step::PanelPluginChanged { done });
    }

    fn install_plugin_panel(&mut self, link: &mut dyn Link, name: String, market: String, path: String) {
        self.panel_status(format!("Installing {name}…"), Tone::Grey);
        let step = Step::PanelPluginRead { name: name.clone(), market, path: path.clone() };
        self.ask_engine(link, "plugin/read", json!({ "pluginName": name, "marketplacePath": path }), step);
    }

    fn remove_plugin_panel(&mut self, link: &mut dyn Link, id: &str, name: &str) {
        let done = format!("Removed {name}.");
        self.ask_engine(link, "plugin/uninstall", json!({ "pluginId": id }), Step::PanelPluginChanged { done });
    }

    fn remove_market_panel(&mut self, link: &mut dyn Link, name: &str) {
        let done = format!("Removed marketplace {name}.");
        self.ask_engine(link, "marketplace/remove", json!({ "marketplaceName": name }), Step::PanelPluginChanged { done });
    }

    fn toggle_hook(&mut self, link: &mut dyn Link, index: usize, trust: bool) {
        let hook = match self.panels.open.as_ref().map(|panel| &panel.kind) {
            Some(PanelKind::Hooks { hooks }) => hooks.get(index).cloned(),
            _ => None,
        };
        let Some(hook) = hook else { return };
        let cmd = clip_end(&hook.command, 60);
        let (write, done) = if trust {
            (trust_write(&hook), format!("Trusted hook ({cmd}) · active from next conversation (/clear)"))
        } else {
            (untrust_write(&hook), format!("Stopped hook ({cmd}) · active from next conversation (/clear)"))
        };
        self.ask_engine(link, "config/value/write", write, Step::PanelHookWritten { done });
    }

    /// Handle engine responses for panel steps.
    pub(crate) fn panel_step(&mut self, link: &mut dyn Link, step: Step, result: &Value) {
        match step {
            Step::PanelServers => {
                let servers = servers_from(result);
                self.ask_engine(link, "config/read", json!({ "includeLayers": false }), Step::PanelMcpConfig { servers });
            }
            Step::PanelMcpConfig { servers } => self.finish_mcp_panel(&servers, result),
            Step::PanelMcpWritten { done } => self.ask_engine(link, "config/mcpServer/reload", json!({}), Step::PanelMcpReloaded { done }),
            Step::PanelMcpReloaded { done } => {
                self.panel_status(done, Tone::Ok);
                self.refresh_mcp_panel(link);
            }
            Step::PanelSkillToggled { done } => {
                self.panel_status(done, Tone::Ok);
                let listing = link.request("skills/list", json!({ "cwds": [self.setup.cwd], "forceReload": true }));
                self.sent.insert(listing, Sent::Skills);
            }
            Step::PanelPlugins => self.finish_plugins_panel(result),
            Step::PanelPluginRead { name, market, path } => self.finish_plugin_read(link, &name, &market, &path, result),
            Step::PanelPluginChanged { done } => self.finish_plugin_change(link, &done),
            Step::PanelHooks => {
                if let Some(panel) = self.panels.open.as_mut() {
                    panel.set_hooks(hooks_from(result));
                }
            }
            Step::PanelHookWritten { done } => {
                self.panel_status(done, Tone::Ok);
                self.refresh_hooks_panel(link);
            }
            _ => {}
        }
    }

    fn finish_mcp_panel(&mut self, servers: &[Server], config: &Value) {
        let entries = mcp_entries_from(servers, config);
        if let Some(panel) = self.panels.open.as_mut() {
            panel.set_mcp(entries);
        }
    }

    fn finish_plugins_panel(&mut self, result: &Value) {
        let markets = markets_from(result);
        let errors = market_errors(result);
        let Some(panel) = self.panels.open.as_mut() else { return };
        let switch_discover = matches!(panel.kind, PanelKind::Plugins { tab: PluginTab::Installed, .. })
            && panel.loading
            && markets.iter().flat_map(|m| &m.plugins).all(|p| !p.installed)
            && markets.iter().any(|m| !m.plugins.is_empty());
        panel.set_plugins(markets, errors);
        if switch_discover {
            if let PanelKind::Plugins { tab, .. } = &mut panel.kind {
                *tab = PluginTab::Discover;
                panel.selected = 0;
            }
        }
    }

    fn finish_plugin_read(&mut self, link: &mut dyn Link, name: &str, market: &str, path: &str, read: &Value) {
        let done = format!("Installed {name} from {market}: {}.", brings(read));
        self.ask_engine(link, "plugin/install", json!({ "pluginName": name, "marketplacePath": path }), Step::PanelPluginChanged { done });
    }

    fn finish_plugin_change(&mut self, link: &mut dyn Link, done: &str) {
        self.customs_changed();
        let loading = link.request("config/mcpServer/reload", json!({}));
        self.sent.insert(loading, Sent::Notice("Loading the MCP servers"));
        let listing = link.request("skills/list", json!({ "cwds": [self.setup.cwd], "forceReload": true }));
        self.sent.insert(listing, Sent::Skills);
        self.panel_status(done, Tone::Ok);
        self.refresh_plugins_panel(link);
    }

    /// Update the open panel's status banner (used on success or error).
    pub(crate) fn panel_status(&mut self, text: impl Into<String>, tone: Tone) {
        if let Some(panel) = self.panels.open.as_mut() {
            panel.loading = false;
            panel.set_status(text, tone);
        }
    }

    /// Update the open Skills panel whenever `skills/list` arrives.
    pub(crate) fn sync_skills_panel(&mut self, all: Vec<SkillEntry>) {
        self.panels.skills = all.clone();
        if let Some(panel) = self.panels.open.as_mut() {
            panel.set_skills(all);
        }
    }
}
