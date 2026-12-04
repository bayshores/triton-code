//! Panel rendering: header, tabs, search bar, scrolling window, status, and click areas.

use triton_code::args::Mode;
use triton_code::panel::{Panel, PluginTab, SkillEntry};
use triton_code::panel_view::panel_dock;
use triton_code::plugins::{Market, Plugin};
use triton_code::rows::Ctx;
use triton_code::theme::{PLAIN, Tone};

const CTX: Ctx = Ctx { theme: PLAIN, width: 80, cwd: Some("/work"), home: "/home/x", verbose: false, now: 0, utc_offset: 0 };

#[test]
fn skills_panel_draws_badges_search_hint_and_click_areas() {
    let skills = vec![
        SkillEntry {
            name: "alpha".to_string(),
            about: "First skill".to_string(),
            path: "/s/a".to_string(),
            enabled: true,
            scope: "user".to_string(),
            plugin: None,
        },
        SkillEntry {
            name: "beta".to_string(),
            about: "Second skill".to_string(),
            path: "/s/b".to_string(),
            enabled: false,
            scope: "repo".to_string(),
            plugin: None,
        },
    ];
    let mut panel = Panel::skills(skills, false);
    panel.set_status("Disabled beta", Tone::Ok);
    let dock = panel_dock(&panel, 24, 80, &CTX);
    let text = dock.lines.join("\n");
    assert!(text.contains("── skills "), "{text}");
    assert!(text.contains("[x] alpha") && text.contains("[ ] beta"), "{text}");
    assert!(text.contains("Disabled beta"), "{text}");
    assert_eq!(dock.answers.len(), 2);
}

#[test]
fn plugins_panel_draws_tabs_and_windows_long_lists_on_short_screens() {
    let plugins: Vec<Plugin> = (0..20)
        .map(|i| Plugin { id: format!("p{i:02}@team"), name: format!("p{i:02}"), installed: false, enabled: false, about: format!("Plugin {i}") })
        .collect();
    let mut panel = Panel::plugins_loading(PluginTab::Discover, "");
    panel.set_plugins(vec![Market { name: "team".to_string(), path: Some("/m.json".to_string()), plugins }], Vec::new());
    panel.selected = 10;
    let dock = panel_dock(&panel, 16, 80, &CTX);
    let text = dock.lines.join("\n");
    assert!(text.contains("Installed  [Discover]  Marketplaces"), "{text}");
    assert!(text.contains("p10"), "{text}");
    assert!(text.contains("more"), "{text}");
    assert!(dock.lines.len() <= 16, "height {} > 16:\n{text}", dock.lines.len());
}

#[test]
fn model_panel_draws_effort_bar_and_mode_panel_draws_active_mark() {
    let mut model = Panel::model_loading("api-glm-5.3-flash", Some("high".to_string()));
    model.set_models(vec!["api-glm-5.3-flash".to_string(), "api-muse-glimmer-30b".to_string()]);
    let text = panel_dock(&model, 24, 80, &CTX).lines.join("\n");
    assert!(text.contains("Effort: high"), "{text}");
    assert!(text.contains("✓ api-glm-5.3-flash"), "{text}");

    let mode = Panel::mode(Mode::Auto);
    let text = panel_dock(&mode, 24, 80, &CTX).lines.join("\n");
    assert!(text.contains("✓ auto"), "{text}");
    assert!(text.contains("a reviewer answers the questions"), "{text}");
}
