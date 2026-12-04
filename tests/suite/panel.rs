//! Interactive TUI panels: state, filtering, tabs, navigation, and actions.

use serde_json::json;
use triton_code::args::Mode;
use triton_code::editor::{Key, Press};
use triton_code::hooks::{Hook, Trust};
use triton_code::notify::Notify;
use triton_code::panel::{Badge, KeyOutcome, McpView, Panel, PanelAction, PluginTab, PluginView, SkillEntry, mcp_entries_from};
use triton_code::plugins::{Market, Plugin};
use triton_code::rows::Ctx;
use triton_code::servers::servers_from;
use triton_code::session::Effect;
use triton_code::theme::PLAIN;
use triton_code::tui::{Tui, View};

use crate::session::{answer, open, said};

fn key(press: Press) -> Key {
    Key { press, ctrl: false, meta: false, shift: false }
}

fn sample_skills() -> Vec<SkillEntry> {
    vec![
        SkillEntry {
            name: "alpha".to_string(),
            about: "First skill".to_string(),
            path: "/s/alpha/SKILL.md".to_string(),
            enabled: true,
            scope: "user".to_string(),
            plugin: None,
        },
        SkillEntry {
            name: "beta".to_string(),
            about: "Second skill".to_string(),
            path: "/s/beta/SKILL.md".to_string(),
            enabled: false,
            scope: "repo".to_string(),
            plugin: Some("kit".to_string()),
        },
    ]
}

fn sample_markets() -> Vec<Market> {
    vec![Market {
        name: "team".to_string(),
        path: Some("/m/marketplace.json".to_string()),
        plugins: vec![
            Plugin { id: "alpha@team".to_string(), name: "alpha".to_string(), installed: true, enabled: true, about: "Alpha plugin".to_string() },
            Plugin { id: "beta@team".to_string(), name: "beta".to_string(), installed: false, enabled: false, about: "Beta plugin".to_string() },
        ],
    }]
}

#[test]
fn model_panel_selects_active_model_and_cycles_effort_with_arrows() {
    let mut panel = Panel::model_loading("api-glm-5.3-flash", Some("low".to_string()));
    assert!(panel.loading);
    panel.set_models(vec!["api-deepseek-4.1-flash".to_string(), "api-glm-5.3-flash".to_string(), "api-muse-glimmer-30b".to_string()]);
    assert!(!panel.loading);
    assert_eq!(panel.selected, 1);
    let rows = panel.rows();
    assert_eq!(rows[1].badge, Badge::Active);
    assert!(panel.effort_bar().expect("effort bar").contains("low"));

    assert_eq!(panel.handle_key(key(Press::Right)), KeyOutcome::Stay);
    assert!(panel.effort_bar().expect("effort bar").contains("high"));

    assert_eq!(panel.handle_key(key(Press::Up)), KeyOutcome::Stay);
    assert_eq!(panel.selected, 0);
    assert_eq!(
        panel.handle_key(key(Press::Return)),
        KeyOutcome::Act(PanelAction::SetModel { model: "api-deepseek-4.1-flash".to_string(), effort: Some("high".to_string()) })
    );
}

#[test]
fn skills_panel_filters_with_search_and_toggles_with_space_or_enter() {
    let mut panel = Panel::skills(sample_skills(), false);
    assert_eq!(panel.rows().len(), 2);
    assert_eq!(panel.rows()[0].badge, Badge::On);
    assert_eq!(panel.rows()[1].badge, Badge::Off);

    assert_eq!(panel.handle_key(key(Press::Char('/'))), KeyOutcome::Stay);
    assert!(panel.searching);
    for ch in "beta".chars() {
        assert_eq!(panel.handle_key(key(Press::Char(ch))), KeyOutcome::Stay);
    }
    assert_eq!(panel.rows().len(), 1);
    assert_eq!(panel.rows()[0].label, "beta");

    // Enter while searching runs the highlighted row's action directly.
    assert_eq!(
        panel.handle_key(key(Press::Return)),
        KeyOutcome::Act(PanelAction::ToggleSkill { name: "beta".to_string(), path: "/s/beta/SKILL.md".to_string(), enabled: true })
    );

    // Escape clears search first, second Escape closes.
    assert_eq!(panel.handle_key(key(Press::Escape)), KeyOutcome::Stay);
    assert!(!panel.searching && panel.query.is_empty());
    assert_eq!(panel.handle_key(key(Press::Escape)), KeyOutcome::Close);
}

#[test]
fn mcp_entries_merge_config_enabled_state_and_support_toggle_and_detail_navigation() {
    let status = json!({ "data": [
        { "name": "docs", "tools": { "find": {} }, "pluginId": null, "toolsError": null, "authStatus": "unsupported" },
        { "name": "plug", "tools": { "run": {} }, "pluginId": "kit@team", "toolsError": null, "authStatus": "unsupported" },
    ] });
    let config = json!({ "config": { "mcp_servers": {
        "docs": { "command": "npx", "args": ["docs-mcp"], "enabled": true },
        "quiet": { "url": "https://example.com/mcp", "enabled": false },
    } } });
    let entries = mcp_entries_from(&servers_from(&status), &config);
    assert_eq!(entries.iter().map(|e| (e.name.as_str(), e.enabled)).collect::<Vec<_>>(), [("docs", true), ("plug", true), ("quiet", false)]);

    let mut panel = Panel::mcp_loading();
    panel.set_mcp(entries);
    assert_eq!(panel.rows().len(), 3);
    assert_eq!(panel.handle_key(key(Press::Char(' '))), KeyOutcome::Act(PanelAction::ToggleMcp { name: "docs".to_string(), enabled: false }));
    assert_eq!(panel.handle_key(key(Press::Return)), KeyOutcome::Stay);
    assert!(matches!(panel.kind, triton_code::panel::PanelKind::Mcp { view: McpView::Detail(_), .. }));

    // First row in detail for docs is View tools.
    assert_eq!(panel.handle_key(key(Press::Return)), KeyOutcome::Stay);
    assert!(matches!(panel.kind, triton_code::panel::PanelKind::Mcp { view: McpView::Tools(_), .. }));

    // Escape goes Tools -> Detail -> List -> Close.
    assert_eq!(panel.handle_key(key(Press::Escape)), KeyOutcome::Stay);
    assert!(matches!(panel.kind, triton_code::panel::PanelKind::Mcp { view: McpView::Detail(_), .. }));
    assert_eq!(panel.handle_key(key(Press::Escape)), KeyOutcome::Stay);
    assert!(matches!(panel.kind, triton_code::panel::PanelKind::Mcp { view: McpView::List, .. }));
    assert_eq!(panel.handle_key(key(Press::Escape)), KeyOutcome::Close);
}

#[test]
fn plugins_panel_switches_tabs_toggles_installed_and_installs_from_discover() {
    let mut panel = Panel::plugins_loading(PluginTab::Installed, "");
    panel.set_plugins(sample_markets(), Vec::new());
    assert_eq!(panel.rows().len(), 1);
    assert_eq!(panel.rows()[0].label, "alpha");
    assert_eq!(
        panel.handle_key(key(Press::Char(' '))),
        KeyOutcome::Act(PanelAction::TogglePlugin { id: "alpha@team".to_string(), name: "alpha".to_string(), enabled: false })
    );

    // Tab moves to Discover.
    assert_eq!(panel.handle_key(key(Press::Tab)), KeyOutcome::Stay);
    assert_eq!(panel.rows().len(), 2);
    assert_eq!(panel.handle_key(key(Press::Down)), KeyOutcome::Stay);
    assert_eq!(
        panel.handle_key(key(Press::Return)),
        KeyOutcome::Act(PanelAction::InstallPlugin { name: "beta".to_string(), market: "team".to_string(), path: "/m/marketplace.json".to_string() })
    );

    // Tab moves to Marketplaces, Enter opens MarketDetail.
    assert_eq!(panel.handle_key(key(Press::Tab)), KeyOutcome::Stay);
    assert_eq!(panel.rows().len(), 1);
    assert_eq!(panel.handle_key(key(Press::Return)), KeyOutcome::Stay);
    assert!(matches!(panel.kind, triton_code::panel::PanelKind::Plugins { view: PluginView::MarketDetail(_), .. }));
}

#[test]
fn hooks_mode_effort_tui_notify_and_resume_panels_return_expected_actions() {
    let mut hooks = Panel::hooks_loading();
    hooks.set_hooks(vec![Hook {
        key: "k1".to_string(),
        event: "userPromptSubmit".to_string(),
        command: "echo hi".to_string(),
        from: "kit".to_string(),
        hash: "h1".to_string(),
        trust: Trust::Untrusted,
    }]);
    assert_eq!(hooks.handle_key(key(Press::Char(' '))), KeyOutcome::Act(PanelAction::ToggleHook { index: 0, trust: true }));

    let mut mode = Panel::mode(Mode::Edits);
    assert_eq!(mode.selected, 1);
    assert_eq!(mode.handle_key(key(Press::Down)), KeyOutcome::Stay);
    assert_eq!(mode.handle_key(key(Press::Return)), KeyOutcome::Act(PanelAction::SetMode(Mode::Auto)));

    let mut effort = Panel::effort("api-glm-5.3", Some("low".to_string()));
    assert_eq!(effort.selected, 1);
    assert_eq!(effort.handle_key(key(Press::Down)), KeyOutcome::Stay);
    assert_eq!(effort.handle_key(key(Press::Return)), KeyOutcome::Act(PanelAction::SetEffort(Some("high".to_string()))));

    let mut view = Panel::tui_view("fullscreen");
    assert_eq!(view.selected, 0);
    assert_eq!(view.handle_key(key(Press::Down)), KeyOutcome::Stay);
    assert_eq!(view.handle_key(key(Press::Return)), KeyOutcome::Act(PanelAction::SetView("default".to_string())));

    let mut notify = Panel::notify(Notify::On);
    assert_eq!(notify.handle_key(key(Press::Down)), KeyOutcome::Stay);
    assert_eq!(notify.handle_key(key(Press::Return)), KeyOutcome::Act(PanelAction::SetNotify(Notify::Bell)));

    let mut resume = Panel::resume_loading();
    resume.set_threads(vec![("t1".to_string(), "Fix bug".to_string())]);
    assert_eq!(resume.handle_key(key(Press::Return)), KeyOutcome::Act(PanelAction::ResumeThread("t1".to_string())));
}

#[test]
fn live_session_opens_skills_panel_and_toggles_skill_via_engine() {
    let (mut session, mut link) = open("panel-skills-live", Mode::Auto);
    session.line(&mut link, "/skills");
    assert!(session.panel().is_some());
    assert_eq!(link.requests.last().expect("skills/list").0, "skills/list");
    answer(
        &mut session,
        &mut link,
        3,
        json!({ "data": [{ "skills": [
            { "name": "alpha", "description": "One", "path": "/s/alpha/SKILL.md", "enabled": true, "scope": "user" },
            { "name": "beta", "description": "Two", "path": "/s/beta/SKILL.md", "enabled": false, "scope": "user" },
        ] }] }),
    );
    assert_eq!(session.skills.len(), 1);
    assert_eq!(session.panel().expect("open").rows().len(), 2);

    session.panel_key(&mut link, key(Press::Char(' ')));
    assert_eq!(
        link.requests.last().expect("skills/config/write"),
        &("skills/config/write".to_string(), json!({ "path": "/s/alpha/SKILL.md", "enabled": false }))
    );
    answer(&mut session, &mut link, 4, json!({ "effectiveEnabled": false }));
    assert_eq!(link.requests.last().expect("reload").0, "skills/list");
    assert!(session.panel().expect("stays open").status.as_ref().is_some_and(|(msg, _)| msg.contains("Disabled alpha")));
}

#[test]
fn live_session_opens_mcp_panel_and_toggles_server() {
    let (mut session, mut link) = open("panel-mcp-live", Mode::Auto);
    session.line(&mut link, "/mcp");
    assert_eq!(link.requests.last().expect("status").0, "mcpServerStatus/list");
    answer(&mut session, &mut link, 3, json!({ "data": [{ "name": "docs", "tools": { "find": {} }, "authStatus": "unsupported" }] }));
    assert_eq!(link.requests.last().expect("config").0, "config/read");
    answer(&mut session, &mut link, 4, json!({ "config": { "mcp_servers": { "docs": { "command": "npx", "args": ["docs"], "enabled": true } } } }));
    session.panel_key(&mut link, key(Press::Char(' ')));
    assert_eq!(
        link.requests.last().expect("disable mcp"),
        &("config/value/write".to_string(), json!({ "keyPath": "mcp_servers.docs.enabled", "mergeStrategy": "replace", "value": false }))
    );
    session.panel_key(&mut link, key(Press::Escape));
    assert!(session.panel().is_none());
}

#[test]
fn live_session_opens_plugins_and_hooks_panels() {
    let (mut session, mut link) = open("panel-plugins-hooks-live", Mode::Auto);
    session.line(&mut link, "/plugins");
    let id = link.requests.len() as u64;
    answer(
        &mut session,
        &mut link,
        id,
        json!({ "marketplaces": [{ "name": "team", "path": "/m.json", "plugins": [{ "id": "kit@team", "name": "kit", "installed": false, "enabled": false }] }] }),
    );
    assert!(matches!(session.panel().expect("open").kind, triton_code::panel::PanelKind::Plugins { tab: PluginTab::Discover, .. }));
    session.panel_key(&mut link, key(Press::Escape));

    session.line(&mut link, "/hooks");
    let id = link.requests.len() as u64;
    answer(
        &mut session,
        &mut link,
        id,
        json!({ "data": [{ "hooks": [{ "key": "k1", "eventName": "userPromptSubmit", "command": "echo hi", "source": "kit", "currentHash": "h1", "trustStatus": "untrusted" }] }] }),
    );
    session.panel_key(&mut link, key(Press::Char(' ')));
    assert_eq!(link.requests.last().expect("trust hook").0, "config/value/write");
}

#[test]
fn live_tui_handles_model_and_mode_pickers() {
    let (mut session, mut link) = open("panel-model-mode-live", Mode::Supervised);
    let home = session.engine_folder().parent().expect("home").to_path_buf();
    let mut tui = Tui::new(&home, "/work", View::Fullscreen, true);
    let ctx = Ctx { theme: PLAIN, width: 80, cwd: Some("/work"), home: "/home/x", verbose: false, now: 0, utc_offset: 0 };

    session.line(&mut link, "/model");
    assert_eq!(session.effects, [Effect::ListModels]);
    session.effects.clear();
    session.models_listed(Ok(vec!["api-glm-5.3".to_string(), "api-deepseek-4.1-flash".to_string()]));
    assert!(tui.dock(&session, &ctx).lines.join("\n").contains("Select model"));

    tui.key(key(Press::Down), &mut session, &mut link, 10);
    tui.key(key(Press::Right), &mut session, &mut link, 20);
    tui.key(key(Press::Return), &mut session, &mut link, 30);
    assert!(session.panel().is_none());
    assert_eq!((session.model.as_str(), session.effort.as_deref()), ("api-deepseek-4.1-flash", Some("low")));

    session.line(&mut link, "/mode");
    tui.key(key(Press::Down), &mut session, &mut link, 40);
    tui.key(key(Press::Return), &mut session, &mut link, 50);
    assert_eq!(session.mode, Mode::Edits);
}

#[test]
fn live_tui_handles_tui_notify_and_resume_pickers() {
    let (mut session, mut link) = open("panel-misc-pickers", Mode::Supervised);
    let home = session.engine_folder().parent().expect("home").to_path_buf();
    let mut tui = Tui::new(&home, "/work", View::Fullscreen, true);

    session.line(&mut link, "/tui");
    tui.key(key(Press::Down), &mut session, &mut link, 60);
    tui.key(key(Press::Return), &mut session, &mut link, 70);
    assert!(session.effects.contains(&Effect::SetView("default".to_string())));

    session.line(&mut link, "/notify");
    tui.key(key(Press::Down), &mut session, &mut link, 80);
    tui.key(key(Press::Return), &mut session, &mut link, 90);
    assert!(said(&session).contains("notify: bell"));

    session.line(&mut link, "/resume");
    let id = link.requests.len() as u64;
    answer(&mut session, &mut link, id, json!({ "data": [{ "id": "old-7", "name": "Past work", "preview": "hi" }] }));
    tui.key(key(Press::Return), &mut session, &mut link, 100);
    assert_eq!(link.requests.last().expect("resume"), &("thread/resume".to_string(), json!({ "threadId": "old-7" })));
}
