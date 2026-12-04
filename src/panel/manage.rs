//! Row and detail builders for managing skills, MCP servers, plugins, and hooks.

use super::{Badge, McpEntry, McpView, PanelAction, PanelRow, PluginTab, PluginView, SkillEntry};
use crate::hooks::{Hook, Trust, when};
use crate::outcome::count;
use crate::paths::clip_end;
use crate::plugins::{Market, Plugin};
use crate::theme::Tone;

/// Case-insensitive substring match against any of `fields`.
pub(super) fn matches_any(needle: &str, fields: &[&str]) -> bool {
    needle.is_empty() || fields.iter().any(|field| field.to_ascii_lowercase().contains(needle))
}

pub(super) fn skill_rows(skills: &[SkillEntry], needle: &str) -> Vec<PanelRow> {
    skills
        .iter()
        .filter(|s| matches_any(needle, &[&s.name, &s.about, &s.scope, s.plugin.as_deref().unwrap_or("")]))
        .map(|skill| {
            let action = PanelAction::ToggleSkill { name: skill.name.clone(), path: skill.path.clone(), enabled: !skill.enabled };
            let meta = match &skill.plugin {
                Some(plugin) => format!("plugin {}", plugin.split('@').next().unwrap_or(plugin)),
                None => skill.scope.clone(),
            };
            let about = skill.about.replace('\n', " ");
            PanelRow {
                badge: if skill.enabled { Badge::On } else { Badge::Off },
                label: skill.name.clone(),
                meta,
                detail: clip_end(&about, 90),
                toggle: Some(action.clone()),
                enter: Some(action),
            }
        })
        .collect()
}

pub(super) fn mcp_rows(servers: &[McpEntry], view: &McpView, needle: &str) -> Vec<PanelRow> {
    match view {
        McpView::List => mcp_list_rows(servers, needle),
        McpView::Detail(name) => servers.iter().find(|s| s.name == *name).map(mcp_detail_rows).unwrap_or_default(),
        McpView::Tools(name) => servers.iter().find(|s| s.name == *name).map(|s| mcp_tool_rows(s, needle)).unwrap_or_default(),
    }
}

fn mcp_list_rows(servers: &[McpEntry], needle: &str) -> Vec<PanelRow> {
    servers
        .iter()
        .filter(|s| matches_any(needle, &[&s.name, &s.source, s.plugin.as_deref().unwrap_or("")]))
        .map(|server| {
            let (badge, status) = mcp_badge_status(server);
            let from = server.plugin.as_ref().map(|p| format!(" · plugin {p}")).unwrap_or_default();
            let toggle = match &server.plugin {
                Some(plugin) => PanelAction::Notice(format!("Managed by plugin {plugin} — use /plugins"), Tone::Grey),
                None => PanelAction::ToggleMcp { name: server.name.clone(), enabled: !server.enabled },
            };
            PanelRow {
                badge,
                label: server.name.clone(),
                meta: format!("{status}{from}"),
                detail: String::new(),
                toggle: Some(toggle),
                enter: Some(PanelAction::OpenMcp(server.name.clone())),
            }
        })
        .collect()
}

fn mcp_badge_status(server: &McpEntry) -> (Badge, String) {
    if !server.enabled {
        return (Badge::Off, "disabled".to_string());
    }
    if server.needs_login {
        return (Badge::Warn, "needs login".to_string());
    }
    if server.trouble.is_some() {
        return (Badge::Bad, "failed".to_string());
    }
    let tools = if server.tools.is_empty() { "no tools".to_string() } else { count(server.tools.len(), "tool") };
    let login = if server.logged_in { " · logged in" } else { "" };
    (Badge::On, format!("{tools}{login}"))
}

pub(super) fn mcp_info(server: &McpEntry) -> Vec<(String, String)> {
    let status = if !server.enabled {
        "disabled".to_string()
    } else if let Some(trouble) = &server.trouble {
        clip_end(trouble, 70)
    } else {
        "connected".to_string()
    };
    let mut lines = vec![("Status".to_string(), status)];
    if !server.source.is_empty() {
        let key = if server.web { "Address" } else { "Command" };
        lines.push((key.to_string(), clip_end(&server.source, 70)));
    }
    if let Some(plugin) = &server.plugin {
        lines.push(("Plugin".to_string(), plugin.clone()));
    }
    lines.push(("Tools".to_string(), count(server.tools.len(), "tool")));
    lines
}

fn mcp_detail_rows(server: &McpEntry) -> Vec<PanelRow> {
    let mut rows = Vec::new();
    let plain = |label: &str, action: PanelAction| PanelRow {
        badge: Badge::None,
        label: label.to_string(),
        meta: String::new(),
        detail: String::new(),
        toggle: None,
        enter: Some(action),
    };
    if !server.tools.is_empty() {
        rows.push(plain(&format!("View tools ({})", server.tools.len()), PanelAction::OpenMcpTools(server.name.clone())));
    }
    if server.plugin.is_none() {
        let word = if server.enabled { "Disable" } else { "Enable" };
        rows.push(plain(word, PanelAction::ToggleMcp { name: server.name.clone(), enabled: !server.enabled }));
    }
    rows.push(plain("Reload", PanelAction::ReloadMcp));
    if server.needs_login || (server.web && !server.logged_in) {
        rows.push(plain("Log in (opens browser)", PanelAction::LoginMcp(server.name.clone())));
    }
    if server.logged_in {
        rows.push(plain("Log out", PanelAction::LogoutMcp(server.name.clone())));
    }
    if server.plugin.is_none() {
        rows.push(plain("Remove", PanelAction::RemoveMcp(server.name.clone())));
    }
    rows.push(plain("Back", PanelAction::Back));
    rows
}

fn mcp_tool_rows(server: &McpEntry, needle: &str) -> Vec<PanelRow> {
    server
        .tools
        .iter()
        .filter(|tool| matches_any(needle, &[tool.as_str()]))
        .map(|tool| PanelRow {
            badge: Badge::None,
            label: tool.clone(),
            meta: String::new(),
            detail: String::new(),
            toggle: None,
            enter: Some(PanelAction::Back),
        })
        .collect()
}

pub(super) fn plugin_rows(markets: &[Market], tab: PluginTab, view: &PluginView, needle: &str) -> Vec<PanelRow> {
    match view {
        PluginView::List => match tab {
            PluginTab::Installed => plugin_list_rows(markets, true, needle),
            PluginTab::Discover => plugin_list_rows(markets, false, needle),
            PluginTab::Marketplaces => market_list_rows(markets),
        },
        PluginView::Detail(id) => plugin_detail_rows(markets, id),
        PluginView::MarketDetail(name) => market_detail_rows(markets, name),
    }
}

fn plugin_list_rows(markets: &[Market], installed_only: bool, needle: &str) -> Vec<PanelRow> {
    let mut rows = Vec::new();
    for market in markets {
        for plugin in market.plugins.iter().filter(|p| !installed_only || p.installed) {
            if !matches_any(needle, &[&plugin.name, &market.name, &plugin.about]) {
                continue;
            }
            rows.push(one_plugin_row(market, plugin));
        }
    }
    rows
}

fn one_plugin_row(market: &Market, plugin: &Plugin) -> PanelRow {
    let (badge, state) = match (plugin.installed, plugin.enabled) {
        (true, true) => (Badge::On, "on"),
        (true, false) => (Badge::Off, "off"),
        (false, _) if market.path.is_some() => (Badge::None, "available"),
        (false, _) => (Badge::Locked, "remote"),
    };
    let toggle = if plugin.installed {
        Some(PanelAction::TogglePlugin { id: plugin.id.clone(), name: plugin.name.clone(), enabled: !plugin.enabled })
    } else {
        install_action(market, plugin)
    };
    let enter = if plugin.installed { Some(PanelAction::OpenPlugin(plugin.id.clone())) } else { install_action(market, plugin) };
    PanelRow {
        badge,
        label: plugin.name.clone(),
        meta: format!("{} · {state}", market.name),
        detail: clip_end(&plugin.about.replace('\n', " "), 90),
        toggle,
        enter,
    }
}

fn install_action(market: &Market, plugin: &Plugin) -> Option<PanelAction> {
    match &market.path {
        Some(path) => Some(PanelAction::InstallPlugin { name: plugin.name.clone(), market: market.name.clone(), path: path.clone() }),
        None => Some(PanelAction::Notice(format!("{} is in a remote catalog and cannot be installed here.", plugin.name), Tone::Warn)),
    }
}

fn market_list_rows(markets: &[Market]) -> Vec<PanelRow> {
    markets
        .iter()
        .map(|market| {
            let installed = market.plugins.iter().filter(|p| p.installed).count();
            let place = if market.path.is_some() { "local" } else { "remote" };
            PanelRow {
                badge: Badge::None,
                label: market.name.clone(),
                meta: format!("{installed}/{} installed · {place}", market.plugins.len()),
                detail: String::new(),
                toggle: None,
                enter: Some(PanelAction::OpenMarket(market.name.clone())),
            }
        })
        .collect()
}

pub(super) fn plugin_info(markets: &[Market], id: &str) -> Vec<(String, String)> {
    let found = markets.iter().find_map(|m| m.plugins.iter().find(|p| p.id == id).map(|p| (m, p)));
    let Some((market, plugin)) = found else { return Vec::new() };
    let mut lines = vec![
        ("Status".to_string(), if plugin.enabled { "enabled".to_string() } else { "disabled".to_string() }),
        ("Marketplace".to_string(), market.name.clone()),
    ];
    if !plugin.about.is_empty() {
        lines.push(("About".to_string(), clip_end(&plugin.about, 70)));
    }
    lines
}

fn plugin_detail_rows(markets: &[Market], id: &str) -> Vec<PanelRow> {
    let Some(plugin) = markets.iter().flat_map(|m| &m.plugins).find(|p| p.id == id) else { return Vec::new() };
    let plain = |label: &str, action: PanelAction| PanelRow {
        badge: Badge::None,
        label: label.to_string(),
        meta: String::new(),
        detail: String::new(),
        toggle: None,
        enter: Some(action),
    };
    let word = if plugin.enabled { "Disable" } else { "Enable" };
    vec![
        plain(word, PanelAction::TogglePlugin { id: plugin.id.clone(), name: plugin.name.clone(), enabled: !plugin.enabled }),
        plain("Remove", PanelAction::RemovePlugin { id: plugin.id.clone(), name: plugin.name.clone() }),
        plain("Back", PanelAction::Back),
    ]
}

pub(super) fn market_info(markets: &[Market], name: &str) -> Vec<(String, String)> {
    let Some(market) = markets.iter().find(|m| m.name == name) else { return Vec::new() };
    let installed = market.plugins.iter().filter(|p| p.installed).count();
    vec![
        ("Plugins".to_string(), format!("{installed} installed / {} total", market.plugins.len())),
        ("Source".to_string(), market.path.clone().unwrap_or_else(|| "remote catalog".to_string())),
    ]
}

fn market_detail_rows(markets: &[Market], name: &str) -> Vec<PanelRow> {
    let Some(market) = markets.iter().find(|m| m.name == name) else { return Vec::new() };
    let plain = |label: &str, action: PanelAction| PanelRow {
        badge: Badge::None,
        label: label.to_string(),
        meta: String::new(),
        detail: String::new(),
        toggle: None,
        enter: Some(action),
    };
    let mut rows = Vec::new();
    if market.path.is_some() {
        rows.push(plain("Remove marketplace", PanelAction::RemoveMarket(market.name.clone())));
    }
    rows.push(plain("Back", PanelAction::Back));
    rows
}

pub(super) fn hook_rows(hooks: &[Hook]) -> Vec<PanelRow> {
    hooks
        .iter()
        .enumerate()
        .map(|(index, hook)| {
            let (badge, state) = match hook.trust {
                Trust::Trusted => (Badge::On, "runs"),
                Trust::Untrusted => (Badge::Off, "untrusted"),
                Trust::Changed => (Badge::Warn, "changed"),
                Trust::Managed => (Badge::Locked, "managed"),
            };
            let action = match hook.trust {
                Trust::Managed => PanelAction::Notice("Managed by this computer — cannot change here.".to_string(), Tone::Grey),
                Trust::Trusted => PanelAction::ToggleHook { index, trust: false },
                Trust::Untrusted | Trust::Changed => PanelAction::ToggleHook { index, trust: true },
            };
            PanelRow {
                badge,
                label: format!("{} · {}", hook.from, when(&hook.event)),
                meta: state.to_string(),
                detail: clip_end(&hook.command, 90),
                toggle: Some(action.clone()),
                enter: Some(action),
            }
        })
        .collect()
}
