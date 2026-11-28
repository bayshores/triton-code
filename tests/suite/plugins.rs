//! `/plugins`: what the line asks for, finding a plugin, and the list.

use serde_json::{Value, json};
use triton_code::plugins::{PluginAsk, USAGE, brings, find_plugin, market_errors, market_source, markets_from, parse_plugins, plugins_text};

/// The shape the engine 0.169.0 answered `plugin/list` with, cut down to what is read.
fn listed() -> Value {
    json!({ "marketplaceLoadErrors": [], "marketplaces": [
        { "name": "team", "path": "/work/team/.agents/plugins/marketplace.json", "plugins": [
            { "id": "notes@team", "name": "notes", "installed": false },
            { "id": "dicekit@team", "name": "dicekit", "installed": true },
        ] },
        { "name": "other", "path": "/work/other/.claude-plugin/marketplace.json", "plugins": [{ "id": "notes@other", "name": "notes", "installed": false }] },
        { "name": "far", "path": null, "plugins": [{ "id": "cloud@far", "name": "cloud", "installed": false }] },
    ] })
}

#[test]
fn a_line_lists_looks_for_a_word_installs_removes_or_changes_the_marketplaces() {
    assert_eq!(parse_plugins(""), Ok(PluginAsk::List(String::new())));
    assert_eq!(parse_plugins("dice"), Ok(PluginAsk::List("dice".to_string())));
    assert_eq!(parse_plugins("add dicekit"), Ok(PluginAsk::Add("dicekit".to_string())));
    assert_eq!(parse_plugins("install notes@team"), Ok(PluginAsk::Add("notes@team".to_string())));
    assert_eq!(parse_plugins("remove dicekit"), Ok(PluginAsk::Remove("dicekit".to_string())));
    assert_eq!(parse_plugins("market add owner/repo"), Ok(PluginAsk::MarketAdd("owner/repo".to_string())));
    assert_eq!(parse_plugins("marketplace remove team"), Ok(PluginAsk::MarketRemove("team".to_string())));
    for unclear in ["add", "market", "market add", "add a b", "remove"] {
        assert_eq!(parse_plugins(unclear), Err(USAGE.to_string()), "{unclear}");
    }
}

#[test]
fn a_folder_written_short_is_made_whole_and_anything_else_is_left_alone() {
    let whole = |source: &str| market_source(source, "/work", "/home/x");
    let joined = |base: &str, rest: &str| std::path::Path::new(base).join(rest).to_string_lossy().into_owned();
    assert_eq!(whole("~/plugins"), joined("/home/x", "plugins"));
    assert_eq!(whole("./plugins"), joined("/work", "plugins"));
    assert_eq!(whole("../plugins"), joined("/work", "../plugins"));
    assert_eq!((whole("."), whole("~")), ("/work".to_string(), "/home/x".to_string()));
    assert_eq!(whole("owner/repo"), "owner/repo");
    assert_eq!(whole("https://example.com/plugins.git"), "https://example.com/plugins.git");
    assert_eq!(whole("/abs/plugins"), "/abs/plugins");
}

#[test]
fn a_plugin_is_found_by_name_and_two_of_one_name_need_the_marketplace() {
    let markets = markets_from(&listed());
    let (market, plugin) = find_plugin(&markets, "dicekit", false).expect("one dicekit");
    assert_eq!((market.name.as_str(), plugin.id.as_str(), plugin.installed), ("team", "dicekit@team", true));
    assert_eq!(find_plugin(&markets, "notes@other", false).expect("the other notes").1.id, "notes@other");
    assert_eq!(find_plugin(&markets, "notes", false).expect_err("two"), "notes is in more than one marketplace. Say which: notes@team or notes@other");
    assert_eq!(find_plugin(&markets, "nothing", false).expect_err("none"), "No plugin is named nothing. /plugins lists them.");
    assert_eq!(find_plugin(&markets, "dicekit@other", false).expect_err("not there"), "No plugin is named dicekit@other. /plugins lists them.");
    assert_eq!(markets[2].path, None);
    assert!(find_plugin(&markets, "notes", true).is_err(), "no notes is installed");
    assert_eq!(find_plugin(&markets, "dicekit", true).expect("the installed one").1.id, "dicekit@team");
}

#[test]
fn the_list_shows_each_marketplace_with_the_installed_plugins_first() {
    let expected = "Plugins
  team
    dicekit   installed
    notes
  other
    notes
  far
    cloud
Install one: /plugins add <name>     Remove one: /plugins remove <name>
More plugins: /plugins market add <folder, owner/repo, or Git address>";
    assert_eq!(plugins_text(&markets_from(&listed()), "", &[]), expected);
}

#[test]
fn a_word_narrows_the_list_and_a_long_marketplace_is_cut() {
    let markets = markets_from(&listed());
    let narrowed = plugins_text(&markets, "dice", &[]);
    assert!(narrowed.contains("  team\n    dicekit   installed\nInstall one") && !narrowed.contains("notes"), "{narrowed}");
    assert_eq!(plugins_text(&markets, "zzz", &[]), "No plugin or marketplace has \"zzz\" in its name. /plugins lists them all.");
    assert!(plugins_text(&markets, "other", &[]).contains("  other\n    notes\n"));
    let many: Vec<Value> = (0..20).map(|number| json!({ "id": format!("p{number:02}@big"), "name": format!("p{number:02}"), "installed": false })).collect();
    let big = markets_from(&json!({ "marketplaces": [{ "name": "big", "path": "/m.json", "plugins": many }] }));
    let cut = plugins_text(&big, "", &[]);
    assert!(cut.contains("    p11\n    … 8 more; /plugins <word> looks for one by name\n") && !cut.contains("p12"), "{cut}");
    assert!(plugins_text(&big, "p1", &[]).contains("p19") && !plugins_text(&big, "p1", &[]).contains("more;"));
    assert!(plugins_text(&big, "big", &[]).contains("… 8 more;"), "a marketplace found by its own name is cut too");
}

#[test]
fn with_no_marketplace_the_list_says_what_a_plugin_is_and_what_could_not_be_read() {
    let errors = market_errors(&json!({ "marketplaceLoadErrors": [{ "marketplacePath": "/m/marketplace.json", "message": "not valid" }] }));
    assert_eq!(errors, ["/m/marketplace.json: not valid"]);
    let expected = "No plugin marketplaces yet. A plugin is a package of skills, MCP servers and hooks; a marketplace lists plugins.
Could not read /m/marketplace.json: not valid
Add one: /plugins market add <folder, owner/repo, or Git address>";
    assert_eq!(plugins_text(&[], "", &errors), expected);
    let empty = markets_from(&json!({ "marketplaces": [{ "name": "bare", "path": "/b.json", "plugins": [] }] }));
    assert!(plugins_text(&empty, "", &[]).contains("  bare\n    (it lists no plugins)\n"));
}

#[test]
fn what_a_plugin_holds_is_counted_and_its_servers_are_named() {
    let read = json!({ "plugin": { "skills": [{ "name": "dicekit:lucky" }], "mcpServers": ["plugdice", "more"] } });
    assert_eq!(brings(&read), "1 skill, 2 MCP servers (plugdice, more)");
    assert_eq!(brings(&json!({ "plugin": { "skills": [{}, {}], "mcpServers": [] } })), "2 skills");
    assert_eq!(brings(&json!({ "plugin": {} })), "no skills, no MCP servers and no hooks");
    assert_eq!(brings(&json!({ "plugin": { "skills": [{}], "hooks": [{ "eventName": "stop", "key": "k" }] } })), "1 skill, 1 hook");
}
