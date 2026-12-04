//! Interactive dock panels for managing models, skills, MCP servers, plugins,
//! hooks, modes, effort, saved conversations, view, and notifications.

mod keys;
mod manage;
mod rows;

use std::collections::BTreeMap;

use serde_json::Value;

use crate::args::Mode;
use crate::hooks::Hook;
use crate::levels;
use crate::notify::Notify;
use crate::plugins::Market;
use crate::servers::Server;
use crate::theme::Tone;

/// Leading status badge drawn before a panel row's label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    /// No badge.
    None,
    /// Switched on / trusted (`[x]` in green).
    On,
    /// Switched off / untrusted (`[ ]` in grey).
    Off,
    /// Active selection (`✓` in green).
    Active,
    /// Needs attention (`[!]` in orange).
    Warn,
    /// Failed (`[×]` in red).
    Bad,
    /// Locked / managed (`[•]` in aqua).
    Locked,
}

/// One selectable row in an interactive panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelRow {
    /// Leading status badge.
    pub badge: Badge,
    /// Primary label on the left.
    pub label: String,
    /// Short inline metadata tag (e.g. tool count, scope, marketplace).
    pub meta: String,
    /// Optional muted second line (e.g. description or hook command).
    pub detail: String,
    /// Action performed on Space (when supported).
    pub toggle: Option<PanelAction>,
    /// Action performed on Enter.
    pub enter: Option<PanelAction>,
}

/// A skill entry as reported by `skills/list`, whether enabled or disabled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillEntry {
    /// Skill name (`$name`).
    pub name: String,
    /// Short description.
    pub about: String,
    /// Path to its `SKILL.md`, used by `skills/config/write`.
    pub path: String,
    /// Whether the skill is enabled.
    pub enabled: bool,
    /// Where it lives (`user`, `repo`, `system`, `admin`).
    pub scope: String,
    /// Owning plugin id, when brought by a plugin.
    pub plugin: Option<String>,
}

/// An MCP server merged from runtime status and engine configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpEntry {
    /// Server name.
    pub name: String,
    /// Whether the server is enabled in config.
    pub enabled: bool,
    /// Tools advertised by the server.
    pub tools: Vec<String>,
    /// Owning plugin name, if brought by a plugin.
    pub plugin: Option<String>,
    /// Startup or auth trouble text, if any.
    pub trouble: Option<String>,
    /// Whether OAuth login is active.
    pub logged_in: bool,
    /// Whether OAuth login is required.
    pub needs_login: bool,
    /// Command or URL configured for a user server.
    pub source: String,
    /// True when the server uses an HTTP/HTTPS URL.
    pub web: bool,
}

/// Which sub-view the MCP panel is showing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpView {
    /// The list of all MCP servers.
    List,
    /// Details and actions for one server.
    Detail(String),
    /// Scrollable list of tools for one server.
    Tools(String),
}

/// Which tab the plugins panel is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginTab {
    /// Installed plugins across all marketplaces.
    Installed,
    /// All plugins across all marketplaces.
    Discover,
    /// Configured plugin marketplaces.
    Marketplaces,
}

/// Which sub-view the plugins panel is showing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginView {
    /// Tabbed list view.
    List,
    /// Details and actions for one installed plugin (`id`).
    Detail(String),
    /// Actions for one marketplace (`name`).
    MarketDetail(String),
}

/// An action the session carries out in response to a panel key or click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelAction {
    /// Switch the model and effort level, then close.
    SetModel {
        /// Chosen model id.
        model: String,
        /// Chosen effort level (`None` for default).
        effort: Option<String>,
    },
    /// Enable or disable a skill.
    ToggleSkill {
        /// Skill name.
        name: String,
        /// Path to `SKILL.md`.
        path: String,
        /// Desired enabled state.
        enabled: bool,
    },
    /// Enable or disable a user MCP server.
    ToggleMcp {
        /// Server name.
        name: String,
        /// Desired enabled state.
        enabled: bool,
    },
    /// Open MCP server detail view.
    OpenMcp(String),
    /// Open MCP server tools list.
    OpenMcpTools(String),
    /// Reload MCP servers.
    ReloadMcp,
    /// Log in to a web MCP server in the browser.
    LoginMcp(String),
    /// Forget the login of an MCP server.
    LogoutMcp(String),
    /// Remove a user MCP server.
    RemoveMcp(String),
    /// Enable or disable an installed plugin.
    TogglePlugin {
        /// Plugin id (`name@marketplace`).
        id: String,
        /// Plugin display name.
        name: String,
        /// Desired enabled state.
        enabled: bool,
    },
    /// Open plugin detail view.
    OpenPlugin(String),
    /// Install a plugin from a local marketplace.
    InstallPlugin {
        /// Plugin name.
        name: String,
        /// Marketplace name.
        market: String,
        /// Local marketplace manifest path.
        path: String,
    },
    /// Uninstall an installed plugin.
    RemovePlugin {
        /// Plugin id (`name@marketplace`).
        id: String,
        /// Plugin name.
        name: String,
    },
    /// Open marketplace detail view.
    OpenMarket(String),
    /// Remove a configured marketplace.
    RemoveMarket(String),
    /// Trust or untrust a hook by index in the current list.
    ToggleHook {
        /// Zero-based index into `hooks`.
        index: usize,
        /// True to trust, false to untrust.
        trust: bool,
    },
    /// Switch approval mode, then close.
    SetMode(Mode),
    /// Switch effort level, then close.
    SetEffort(Option<String>),
    /// Resume a saved conversation by thread id, then close.
    ResumeThread(String),
    /// Switch fullscreen / default scrollback view, then close.
    SetView(String),
    /// Switch notification setting, then close.
    SetNotify(Notify),
    /// Show an informational message inside the panel without closing.
    Notice(String, Tone),
    /// Return from a sub-view to the parent view.
    Back,
}

/// Result of handling a key or click inside a panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyOutcome {
    /// Stay open; state was updated (or key ignored).
    Stay,
    /// Close the panel.
    Close,
    /// Carry out this action in the session.
    Act(PanelAction),
}

/// Which interactive panel is currently open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelKind {
    /// Gateway model picker with inline effort adjustment.
    Model {
        /// Active model id when the panel opened.
        current: String,
        /// Available gateway chat models.
        models: Vec<String>,
        /// Selected effort level (`None` for default).
        effort: Option<String>,
    },
    /// Skill enable/disable manager.
    Skills {
        /// All known skills.
        skills: Vec<SkillEntry>,
    },
    /// MCP server manager.
    Mcp {
        /// Merged server entries.
        servers: Vec<McpEntry>,
        /// Active sub-view.
        view: McpView,
    },
    /// Plugin and marketplace manager.
    Plugins {
        /// Marketplaces and their plugins.
        markets: Vec<Market>,
        /// Marketplace load errors, if any.
        errors: Vec<String>,
        /// Active tab.
        tab: PluginTab,
        /// Active sub-view.
        view: PluginView,
    },
    /// Plugin hook trust manager.
    Hooks {
        /// All hooks reported by the engine.
        hooks: Vec<Hook>,
    },
    /// Approval mode picker.
    Mode {
        /// Active approval mode.
        current: Mode,
    },
    /// Effort level picker.
    Effort {
        /// Current model name.
        model: String,
        /// Current effort level.
        current: Option<String>,
    },
    /// Saved conversation picker.
    Resume {
        /// `(thread_id, label)` entries, newest first.
        threads: Vec<(String, String)>,
    },
    /// Terminal view picker (`fullscreen` or `default`).
    TuiView {
        /// Active view name.
        current: String,
    },
    /// Notification mode picker.
    Notify {
        /// Active notification setting.
        current: Notify,
    },
}

/// State of an open interactive panel shown in the dock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    /// Panel kind and its underlying data.
    pub kind: PanelKind,
    /// Highlighted row index among currently visible rows.
    pub selected: usize,
    /// Current search filter text.
    pub query: String,
    /// True while keystrokes edit `query`.
    pub searching: bool,
    /// True while waiting on the gateway or engine.
    pub loading: bool,
    /// Short feedback line shown at the bottom of the panel.
    pub status: Option<(String, Tone)>,
}

/// All five approval modes in display order.
pub(crate) const MODES: [Mode; 5] = [Mode::Supervised, Mode::Edits, Mode::Auto, Mode::Full, Mode::Plan];

/// All three notification modes in display order.
pub(crate) const NOTIFIES: [Notify; 3] = [Notify::On, Notify::Bell, Notify::Off];

impl Panel {
    fn new(kind: PanelKind, selected: usize, loading: bool) -> Panel {
        Panel { kind, selected, query: String::new(), searching: false, loading, status: None }
    }

    /// Open the `/model` panel while waiting for the gateway's model list.
    pub fn model_loading(current: &str, effort: Option<String>) -> Panel {
        let kind = PanelKind::Model { current: current.to_string(), models: vec![current.to_string()], effort };
        Panel::new(kind, 0, true)
    }

    /// Open the `/skills` panel with the skills already known (or loading).
    pub fn skills(skills: Vec<SkillEntry>, loading: bool) -> Panel {
        Panel::new(PanelKind::Skills { skills }, 0, loading)
    }

    /// Open the `/mcp` panel while loading server status and config.
    pub fn mcp_loading() -> Panel {
        Panel::new(PanelKind::Mcp { servers: Vec::new(), view: McpView::List }, 0, true)
    }

    /// Open the `/plugins` panel on `tab`, optionally pre-filtered with `query`.
    pub fn plugins_loading(tab: PluginTab, query: &str) -> Panel {
        let mut panel = Panel::new(PanelKind::Plugins { markets: Vec::new(), errors: Vec::new(), tab, view: PluginView::List }, 0, true);
        panel.query = query.to_string();
        panel
    }

    /// Open the `/hooks` panel while loading hooks.
    pub fn hooks_loading() -> Panel {
        Panel::new(PanelKind::Hooks { hooks: Vec::new() }, 0, true)
    }

    /// Open the `/mode` picker with the active mode pre-selected.
    pub fn mode(current: Mode) -> Panel {
        let at = MODES.iter().position(|mode| *mode == current).unwrap_or(0);
        Panel::new(PanelKind::Mode { current }, at, false)
    }

    /// Open the `/effort` picker for `model` with the active effort pre-selected.
    pub fn effort(model: &str, current: Option<String>) -> Panel {
        let levels = levels::known(model).map_or(&[][..], |known| known.levels);
        let at = current.as_deref().and_then(|level| levels.iter().position(|entry| *entry == level)).map_or(0, |index| index + 1);
        Panel::new(PanelKind::Effort { model: model.to_string(), current }, at, false)
    }

    /// Open the `/resume` panel while loading saved conversations.
    pub fn resume_loading() -> Panel {
        Panel::new(PanelKind::Resume { threads: Vec::new() }, 0, true)
    }

    /// Open the `/tui` picker with the active view pre-selected.
    pub fn tui_view(current: &str) -> Panel {
        let at = usize::from(current == "default");
        Panel::new(PanelKind::TuiView { current: current.to_string() }, at, false)
    }

    /// Open the `/notify` picker with the active setting pre-selected.
    pub fn notify(current: Notify) -> Panel {
        let at = NOTIFIES.iter().position(|item| *item == current).unwrap_or(0);
        Panel::new(PanelKind::Notify { current }, at, false)
    }

    /// Update the `/model` panel when the gateway returns its chat models.
    pub fn set_models(&mut self, mut list: Vec<String>) {
        if let PanelKind::Model { current, models, .. } = &mut self.kind {
            if !list.contains(current) {
                list.insert(0, current.clone());
            }
            self.selected = list.iter().position(|name| name == current).unwrap_or(0);
            *models = list;
            self.loading = false;
        }
    }

    /// Update the `/skills` panel with a refreshed skill list.
    pub fn set_skills(&mut self, next: Vec<SkillEntry>) {
        if let PanelKind::Skills { skills } = &mut self.kind {
            *skills = next;
            self.loading = false;
            self.clamp_selected();
        }
    }

    /// Update the `/mcp` panel with refreshed servers.
    pub fn set_mcp(&mut self, next: Vec<McpEntry>) {
        if let PanelKind::Mcp { servers, view } = &mut self.kind {
            let missing = match view {
                McpView::Detail(name) | McpView::Tools(name) => !next.iter().any(|server| server.name == *name),
                McpView::List => false,
            };
            if missing {
                *view = McpView::List;
                self.selected = 0;
            }
            *servers = next;
            self.loading = false;
            self.clamp_selected();
        }
    }

    /// Update the `/plugins` panel with refreshed marketplaces.
    pub fn set_plugins(&mut self, next: Vec<Market>, next_errors: Vec<String>) {
        if let PanelKind::Plugins { markets, errors, view, .. } = &mut self.kind {
            let missing = match view {
                PluginView::Detail(id) => !next.iter().any(|m| m.plugins.iter().any(|p| p.id == *id && p.installed)),
                PluginView::MarketDetail(name) => !next.iter().any(|m| m.name == *name),
                PluginView::List => false,
            };
            if missing {
                *view = PluginView::List;
                self.selected = 0;
            }
            (*markets, *errors, self.loading) = (next, next_errors, false);
            self.clamp_selected();
        }
    }

    /// Update the `/hooks` panel with refreshed hooks.
    pub fn set_hooks(&mut self, next: Vec<Hook>) {
        if let PanelKind::Hooks { hooks } = &mut self.kind {
            *hooks = next;
            self.loading = false;
            self.clamp_selected();
        }
    }

    /// Update the `/resume` panel with refreshed threads.
    pub fn set_threads(&mut self, next: Vec<(String, String)>) {
        if let PanelKind::Resume { threads } = &mut self.kind {
            *threads = next;
            self.loading = false;
            self.clamp_selected();
        }
    }

    /// Set the inline feedback message shown inside the panel.
    pub fn set_status(&mut self, message: impl Into<String>, tone: Tone) {
        self.status = Some((message.into(), tone));
    }

    /// Keep `selected` within the current row count.
    pub(crate) fn clamp_selected(&mut self) {
        let len = self.rows().len();
        self.selected = if len == 0 { 0 } else { self.selected.min(len - 1) };
    }
}

/// Merge runtime MCP server statuses with `config/read`'s `mcp_servers` table
/// so disabled servers and user commands/URLs are visible alongside active ones.
pub fn mcp_entries_from(servers: &[Server], config: &Value) -> Vec<McpEntry> {
    let mut map: BTreeMap<String, McpEntry> = BTreeMap::new();
    for server in servers {
        let needs_login = server.trouble.as_deref().is_some_and(|text| text.starts_with("needs a login"));
        let entry = McpEntry {
            name: server.name.clone(),
            enabled: true,
            tools: server.tools.clone(),
            plugin: server.plugin.clone(),
            trouble: server.trouble.clone(),
            logged_in: server.logged_in,
            needs_login,
            source: String::new(),
            web: needs_login || server.logged_in,
        };
        map.insert(server.name.clone(), entry);
    }
    merge_mcp_config(&mut map, &config["config"]["mcp_servers"]);
    map.into_values().collect()
}

/// Apply configured `enabled`, `command`/`args`, and `url` fields from `config/read`.
fn merge_mcp_config(map: &mut BTreeMap<String, McpEntry>, configured: &Value) {
    for (name, value) in configured.as_object().into_iter().flatten() {
        let enabled = value["enabled"].as_bool().unwrap_or(true);
        let (source, web) = mcp_source(value);
        let entry = map.entry(name.clone()).or_insert_with(|| McpEntry {
            name: name.clone(),
            enabled,
            tools: Vec::new(),
            plugin: None,
            trouble: None,
            logged_in: false,
            needs_login: false,
            source: String::new(),
            web: false,
        });
        entry.enabled = enabled;
        if !source.is_empty() {
            entry.source = source;
        }
        entry.web |= web;
    }
}

/// Format a configured MCP server's command or URL, and whether it is a web server.
fn mcp_source(value: &Value) -> (String, bool) {
    if let Some(url) = value["url"].as_str() {
        return (url.to_string(), true);
    }
    let Some(command) = value["command"].as_str() else { return (String::new(), false) };
    let args: Vec<&str> = value["args"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if args.is_empty() { (command.to_string(), false) } else { (format!("{command} {}", args.join(" ")), false) }
}
