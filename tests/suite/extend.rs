//! `/mcp`, `/plugins` and the question before a tool of an MCP server runs,
//! with an engine that only records what it is sent. The answers given here
//! have the shape the Codex engine 0.169.0 answered with.

use serde_json::{Value, json};
use triton_code::args::Mode;
use triton_code::protocol::Incoming;

use crate::FakeLink;
use crate::session::{answer, methods, notice, open, play, said};

fn listed_plugins() -> Value {
    json!({ "marketplaces": [{ "name": "team", "path": "/m/marketplace.json", "plugins": [
        { "id": "dicekit@team", "name": "dicekit", "installed": false },
        { "id": "notes@team", "name": "notes", "installed": true },
    ] }] })
}

fn last(link: &FakeLink) -> (&str, &Value) {
    let (method, params) = link.requests.last().expect("a request");
    (method.as_str(), params)
}

#[test]
fn a_tool_of_an_mcp_server_asks_first_and_the_answer_goes_back_in_the_engine_s_form() {
    let (mut session, mut link) = open("extend-tool", Mode::Supervised);
    session.line(&mut link, "roll the die");
    play(&mut session, &mut link, "tool", "mcpServer/elicitation/request");
    let card = session.asking().expect("a question").clone();
    assert_eq!((card.title.as_str(), card.question.as_str()), ("Use tool", "Let dice run roll?"));
    assert!(said(&session).contains("┌ Tool dice.roll\n└ waiting for your answer"), "{}", said(&session));
    session.answer(&mut link, 1);
    assert_eq!(link.replies, [(json!(7), json!({ "action": "accept", "content": {}, "_meta": { "persist": "session" } }))]);
    assert!(session.asking().is_none() && !said(&session).contains("waiting for your answer"));
}

#[test]
fn saying_no_to_a_tool_declines_it_and_marks_the_step_refused() {
    let (mut session, mut link) = open("extend-tool-no", Mode::Supervised);
    session.line(&mut link, "roll the die");
    play(&mut session, &mut link, "toolrefused", "mcpServer/elicitation/request");
    session.refuse(&mut link);
    assert_eq!(link.replies, [(json!(7), json!({ "action": "decline" }))]);
    assert!(said(&session).contains("└ refused"), "{}", said(&session));
}

#[test]
fn a_form_an_mcp_server_wants_filled_in_is_declined_in_the_form_s_own_terms() {
    let (mut session, mut link) = open("extend-form", Mode::Supervised);
    let params = json!({ "serverName": "docs", "mode": "form", "message": "Your name?", "requestedSchema": { "type": "object" } });
    session.incoming(&mut link, Incoming::Ask { id: json!(9), method: "mcpServer/elicitation/request".to_string(), params });
    assert_eq!(link.replies, [(json!(9), json!({ "action": "decline" }))]);
    assert!(session.asking().is_none() && said(&session).contains("cannot show yet"));
}

#[test]
fn mcp_lists_the_servers_with_their_tools() {
    let (mut session, mut link) = open("extend-mcp-list", Mode::Auto);
    session.line(&mut link, "/mcp");
    assert_eq!(last(&link), ("mcpServerStatus/list", &json!({ "detail": "full" })));
    answer(&mut session, &mut link, 3, json!({ "data": [{ "name": "dice", "tools": { "roll": {} }, "authStatus": "unsupported" }] }));
    assert!(said(&session).contains("MCP servers\n    dice   1 tool: roll\n"), "{}", said(&session));
}

#[test]
fn mcp_add_writes_the_engine_s_settings_loads_the_servers_again_and_lists_them() {
    let (mut session, mut link) = open("extend-mcp-add", Mode::Auto);
    session.line(&mut link, "/mcp add docs --env DOCS_KEY node server.js");
    let entry = json!({ "command": "node", "args": ["server.js"], "env_vars": ["DOCS_KEY"] });
    assert_eq!(last(&link), ("config/value/write", &json!({ "keyPath": "mcp_servers.docs", "mergeStrategy": "replace", "value": entry })));
    answer(&mut session, &mut link, 3, json!({ "status": "ok" }));
    assert_eq!(last(&link), ("config/mcpServer/reload", &json!({})));
    assert!(!said(&session).contains("Added"));
    answer(&mut session, &mut link, 4, json!({}));
    assert!(said(&session).contains("Added the MCP server docs."));
    assert_eq!(last(&link).0, "mcpServerStatus/list");
}

#[test]
fn mcp_remove_takes_out_an_own_server_and_points_to_the_plugin_for_one_it_brought() {
    let (mut session, mut link) = open("extend-mcp-remove", Mode::Auto);
    let servers = json!({ "data": [{ "name": "dice", "tools": {} }, { "name": "coin", "tools": {}, "pluginId": "coinkit@team" }] });
    session.line(&mut link, "/mcp remove coin");
    answer(&mut session, &mut link, 3, servers.clone());
    assert!(said(&session).contains("coin comes with the plugin coinkit. Remove it with: /plugins remove coinkit"));
    session.line(&mut link, "/mcp remove nothing");
    answer(&mut session, &mut link, 4, servers.clone());
    assert!(said(&session).contains("No MCP server is named nothing. /mcp lists them."));
    session.line(&mut link, "/mcp remove dice");
    answer(&mut session, &mut link, 5, servers);
    assert_eq!(last(&link), ("config/value/write", &json!({ "keyPath": "mcp_servers.dice", "mergeStrategy": "replace", "value": null })));
    answer(&mut session, &mut link, 6, json!({ "status": "ok" }));
    answer(&mut session, &mut link, 7, json!({}));
    assert!(said(&session).contains("Removed the MCP server dice."));
}

#[test]
fn during_a_turn_the_lists_work_and_a_change_waits_for_the_turn_to_end() {
    let (mut session, mut link) = open("extend-busy", Mode::Auto);
    session.line(&mut link, "hello");
    let sent = link.requests.len();
    session.line(&mut link, "/mcp add docs node");
    session.line(&mut link, "/plugins add dicekit");
    assert_eq!((link.requests.len(), session.waiting()), (sent, 2));
    session.line(&mut link, "/mcp");
    answer(&mut session, &mut link, sent as u64 + 1, json!({ "data": [] }));
    session.line(&mut link, "/plugins");
    assert_eq!(&methods(&link)[sent..], ["mcpServerStatus/list", "plugin/list"]);
    assert_eq!(session.waiting(), 2);
}

#[test]
fn a_line_that_is_not_understood_shows_how_the_command_is_used() {
    let (mut session, mut link) = open("extend-usage", Mode::Auto);
    session.line(&mut link, "/mcp add docs");
    session.line(&mut link, "/plugins market");
    assert_eq!(link.requests.len(), 2);
    assert!(said(&session).contains("/mcp remove <name>") && said(&session).contains("/plugins market add <source>"));
}

#[test]
fn plugins_add_reads_the_plugin_installs_it_and_loads_skills_and_servers_again() {
    let (mut session, mut link) = open("extend-plugin-add", Mode::Auto);
    session.line(&mut link, "/plugin add dicekit");
    assert_eq!(last(&link), ("plugin/list", &json!({ "cwds": ["/work"] })));
    answer(&mut session, &mut link, 3, listed_plugins());
    let target = json!({ "pluginName": "dicekit", "marketplacePath": "/m/marketplace.json" });
    assert_eq!(last(&link), ("plugin/read", &target));
    answer(&mut session, &mut link, 4, json!({ "plugin": { "skills": [{ "name": "dicekit:lucky" }], "mcpServers": ["plugdice"] } }));
    assert_eq!(last(&link), ("plugin/install", &target));
    answer(&mut session, &mut link, 5, json!({ "authPolicy": "ON_INSTALL", "appsNeedingAuth": [] }));
    assert!(said(&session).contains("Installed the plugin dicekit from team: 1 skill, 1 MCP server (plugdice)."), "{}", said(&session));
    assert!(said(&session).contains("Its MCP servers are programs that run on this computer"));
    assert_eq!(&methods(&link)[5..], ["config/mcpServer/reload", "skills/list"]);
    assert_eq!(last(&link).1["forceReload"], true);
    answer(&mut session, &mut link, 7, json!({ "data": [{ "skills": [{ "name": "dicekit:lucky", "description": "Lucky.", "path": "/p/SKILL.md" }] }] }));
    assert_eq!(session.skills.iter().map(|skill| skill.name.as_str()).collect::<Vec<_>>(), ["dicekit:lucky"]);
}

#[test]
fn plugins_remove_uninstalls_by_the_engine_s_id_and_says_when_there_is_nothing_to_do() {
    let (mut session, mut link) = open("extend-plugin-remove", Mode::Auto);
    session.line(&mut link, "/plugins remove notes");
    answer(&mut session, &mut link, 3, listed_plugins());
    assert_eq!(last(&link), ("plugin/uninstall", &json!({ "pluginId": "notes@team" })));
    answer(&mut session, &mut link, 4, json!({}));
    assert!(said(&session).contains("Removed the plugin notes."));
    let sent = link.requests.len();
    for (line, expected) in [
        ("/plugins remove dicekit", "dicekit is not installed."),
        ("/plugins add notes", "notes is already installed."),
        ("/plugins add zzz", "No plugin is named zzz."),
    ] {
        session.line(&mut link, line);
        let asked = link.requests.len() as u64;
        answer(&mut session, &mut link, asked, listed_plugins());
        assert!(said(&session).contains(expected), "{line}");
    }
    assert_eq!(link.requests.len(), sent + 3);
}

#[test]
fn a_marketplace_is_added_from_a_whole_path_and_its_plugins_are_listed() {
    let (mut session, mut link) = open("extend-market", Mode::Auto);
    session.line(&mut link, "/plugins market add ./team-plugins");
    let whole = std::path::Path::new("/work").join("team-plugins").to_string_lossy().into_owned();
    assert_eq!(last(&link), ("marketplace/add", &json!({ "source": whole })));
    answer(&mut session, &mut link, 3, json!({ "marketplaceName": "team", "installedRoot": "/work/team-plugins", "alreadyAdded": false }));
    assert!(said(&session).contains("Added the marketplace team."));
    assert_eq!(last(&link).0, "plugin/list");
    answer(&mut session, &mut link, 4, listed_plugins());
    assert!(said(&session).contains("notes   installed"), "{}", said(&session));
    session.line(&mut link, "/plugins market remove team");
    assert_eq!(last(&link), ("marketplace/remove", &json!({ "marketplaceName": "team" })));
}

#[test]
fn what_the_engine_refuses_is_said_with_its_reason() {
    let (mut session, mut link) = open("extend-fail", Mode::Auto);
    session.line(&mut link, "/plugins market add /nowhere");
    session.incoming(&mut link, Incoming::Answer { id: 3, outcome: Err("failed to resolve local marketplace source path".to_string()) });
    assert!(said(&session).contains("Adding the marketplace failed") && said(&session).contains("failed to resolve local marketplace source path"));
    assert_eq!(link.requests.len(), 3);
}

#[test]
fn a_server_that_does_not_start_is_said_once() {
    let (mut session, mut link) = open("extend-startup", Mode::Auto);
    let failed = json!({ "name": "broken", "status": "failed", "error": "MCP startup failed: No such file or directory (os error 2)" });
    notice(&mut session, &mut link, "mcpServer/startupStatus/updated", failed.clone());
    notice(&mut session, &mut link, "mcpServer/startupStatus/updated", failed);
    notice(&mut session, &mut link, "mcpServer/startupStatus/updated", json!({ "name": "dice", "status": "ready", "error": null }));
    let text = said(&session);
    assert_eq!(text.matches("The MCP server broken did not start: MCP startup failed").count(), 1, "{text}");
    assert!(text.contains("/mcp remove broken") && !text.contains("dice"));
    let locked = json!({ "name": "cloud", "status": "failed", "error": "The cloud MCP server is not logged in. Run `codex mcp login cloud`." });
    notice(&mut session, &mut link, "mcpServer/startupStatus/updated", locked);
    let text = said(&session);
    assert!(text.contains("The MCP server cloud needs a login in a browser, which Triton Code cannot do yet") && !text.contains("codex mcp login"), "{text}");
}

#[test]
fn a_second_change_and_a_message_wait_until_the_first_change_is_done() {
    let (mut session, mut link) = open("extend-queue", Mode::Auto);
    session.line(&mut link, "/mcp add docs node server.js");
    session.line(&mut link, "/mcp remove old");
    session.line(&mut link, "use the docs tool");
    assert_eq!((&methods(&link)[2..], session.waiting()), (&["config/value/write"][..], 2));
    answer(&mut session, &mut link, 3, json!({ "status": "ok" }));
    answer(&mut session, &mut link, 4, json!({}));
    let both = json!({ "data": [{ "name": "docs", "tools": {} }, { "name": "old", "tools": {} }] });
    assert_eq!((&methods(&link)[4..], session.waiting()), (&["mcpServerStatus/list"][..], 2));
    answer(&mut session, &mut link, 5, both.clone());
    answer(&mut session, &mut link, 6, both);
    answer(&mut session, &mut link, 7, json!({ "status": "ok" }));
    answer(&mut session, &mut link, 8, json!({}));
    assert_eq!((methods(&link).last(), session.waiting()), (Some(&"mcpServerStatus/list"), 1));
    answer(&mut session, &mut link, 9, json!({ "data": [{ "name": "docs", "tools": {} }] }));
    assert_eq!(&methods(&link)[5..], ["mcpServerStatus/list", "config/value/write", "config/mcpServer/reload", "mcpServerStatus/list", "turn/start"]);
}

#[test]
fn piped_lines_that_arrive_before_the_conversation_is_open_are_carried_out_in_order() {
    let mut session = triton_code::session::Session::new(crate::session::setup("extend-piped", Mode::Auto, false));
    let mut link = FakeLink::default();
    session.open(&mut link, "0.1.0", None, false);
    session.line(&mut link, "/mcp add docs node server.js");
    session.line(&mut link, "/mcp");
    assert_eq!((link.requests.len(), session.waiting()), (2, 2));
    answer(&mut session, &mut link, 2, json!({ "thread": { "id": "t1" } }));
    assert_eq!((last(&link).0, session.waiting()), ("config/value/write", 1));
    session.drain(&mut link);
    assert!(!session.done);
}

#[test]
fn removing_means_the_installed_plugin_when_two_marketplaces_list_the_name() {
    let (mut session, mut link) = open("extend-plugin-two", Mode::Auto);
    let two = json!({ "marketplaces": [
        { "name": "a", "path": "/a.json", "plugins": [{ "id": "cloud@a", "name": "cloud", "installed": false }] },
        { "name": "b", "path": "/b.json", "plugins": [{ "id": "cloud@b", "name": "cloud", "installed": true }] },
    ] });
    session.line(&mut link, "/plugins remove cloud");
    answer(&mut session, &mut link, 3, two.clone());
    assert_eq!(last(&link), ("plugin/uninstall", &json!({ "pluginId": "cloud@b" })));
    answer(&mut session, &mut link, 4, json!({}));
    session.line(&mut link, "/plugins add cloud");
    let asked = link.requests.len() as u64;
    answer(&mut session, &mut link, asked, two);
    assert!(said(&session).contains("cloud is in more than one marketplace. Say which: cloud@a or cloud@b"));
}
