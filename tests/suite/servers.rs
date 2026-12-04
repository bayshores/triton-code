//! `/mcp`: what the line asks for, the entry written to the engine's settings, and the list.

use serde_json::json;
use triton_code::servers::{Server, ServerAsk, USAGE, parse_servers, server_key, servers_from, servers_text, split_words};

fn entry(line: &str) -> serde_json::Value {
    match parse_servers(line) {
        Ok(ServerAsk::Add { entry, .. }) => entry,
        other => panic!("{line}: {other:?}"),
    }
}

#[test]
fn words_are_split_on_spaces_and_a_quoted_part_stays_whole() {
    assert_eq!(split_words("add  docs \"C:\\Program Files\\node.exe\" a\tb"), ["add", "docs", "C:\\Program Files\\node.exe", "a", "b"]);
    assert_eq!(split_words("x \"\""), ["x", ""]);
    assert!(split_words("   ").is_empty());
}

#[test]
fn nothing_or_list_lists_and_remove_names_a_server() {
    assert_eq!(parse_servers(""), Ok(ServerAsk::List));
    assert_eq!(parse_servers("list"), Ok(ServerAsk::List));
    assert_eq!(parse_servers("remove docs"), Ok(ServerAsk::Remove("docs".to_string())));
    assert_eq!(parse_servers("login docs"), Ok(ServerAsk::Login("docs".to_string())));
    assert_eq!(parse_servers("logout docs"), Ok(ServerAsk::Logout("docs".to_string())));
    assert_eq!(parse_servers("login"), Err(USAGE.to_string()));
    assert!(parse_servers("logout a;b").is_err_and(|error| error.contains("cannot be a server's name")));
    assert_eq!(parse_servers("remove"), Err(USAGE.to_string()));
    assert_eq!(parse_servers("add docs"), Err(USAGE.to_string()));
    assert_eq!(parse_servers("start docs"), Err(USAGE.to_string()));
}

#[test]
fn a_program_is_added_with_its_arguments_and_the_variables_it_is_handed() {
    assert_eq!(entry("add docs npx -y @example/docs --port 3"), json!({ "command": "npx", "args": ["-y", "@example/docs", "--port", "3"] }));
    assert_eq!(entry("add docs node"), json!({ "command": "node", "args": [] }));
    let handed = entry("add docs --env DOCS_KEY --env OTHER node server.js");
    assert_eq!(handed, json!({ "command": "node", "args": ["server.js"], "env_vars": ["DOCS_KEY", "OTHER"] }));
    assert_eq!(server_key("docs"), "mcp_servers.docs");
}

#[test]
fn an_address_is_added_as_a_server_on_the_web_with_the_variable_that_holds_its_token() {
    assert_eq!(entry("add docs https://example.com/mcp"), json!({ "url": "https://example.com/mcp" }));
    let with_token = entry("add docs --token-env DOCS_TOKEN http://127.0.0.1:8093/mcp");
    assert_eq!(with_token, json!({ "url": "http://127.0.0.1:8093/mcp", "bearer_token_env_var": "DOCS_TOKEN" }));
    assert_eq!(parse_servers("add docs --env A https://example.com/mcp"), Err(USAGE.to_string()));
    assert_eq!(parse_servers("add docs --token-env A node server.js"), Err(USAGE.to_string()));
}

#[test]
fn a_value_is_never_taken_for_a_variable_and_a_name_has_no_dots() {
    let refused = parse_servers("add docs --env KEY=secret node server.js").expect_err("a value is refused");
    assert!(refused.contains("never its value") && !refused.contains("secret"), "{refused}");
    let dotted = parse_servers("add my.docs node").expect_err("a dot is refused");
    assert!(dotted.contains("letters, digits, - and _"), "{dotted}");
    assert!(parse_servers("remove a/b").is_err());
    for bad in ["logout --help", "logout -c", "remove --all", "add -x node"] {
        assert!(parse_servers(bad).is_err_and(|error| error.contains("cannot be a server's name")), "{bad}");
    }
}

#[test]
fn the_engine_s_answer_becomes_servers_by_name_with_their_tools_and_their_trouble() {
    let result = json!({ "data": [
        { "name": "web", "tools": { "ping": {} }, "pluginId": null, "toolsError": null, "authStatus": "oAuth" },
        { "name": "coin", "tools": { "roll": {}, "flip": {} }, "pluginId": "coinkit@some-market", "toolsError": null, "authStatus": "unsupported" },
        { "name": "broken", "tools": {}, "pluginId": null, "toolsError": "MCP startup failed: No such file or directory (os error 2)", "authStatus": "unsupported" },
        { "name": "locked", "tools": {}, "pluginId": null, "toolsError": "MCP startup failed: handshaking", "authStatus": "notLoggedIn" },
    ] });
    let servers = servers_from(&result);
    assert_eq!(servers.iter().map(|server| server.name.as_str()).collect::<Vec<_>>(), ["broken", "coin", "locked", "web"]);
    assert_eq!((servers[1].tools.clone(), servers[1].plugin.as_deref()), (vec!["flip".to_string(), "roll".to_string()], Some("coinkit")));
    assert_eq!(servers[0].trouble.as_deref(), Some("did not start: MCP startup failed: No such file or directory (os error 2)"));
    assert_eq!(servers[2].trouble.as_deref(), Some("needs a login: /mcp login locked"));
    assert!(servers[3].logged_in && !servers[2].logged_in);
    let expected = "MCP servers
  broken   did not start: MCP startup failed: No such file or director…
  coin     2 tools: flip, roll   (plugin coinkit)
  locked   needs a login: /mcp login locked
  web      1 tool: ping   (logged in)
Add one:    /mcp add <name> <command> [arguments]
            /mcp add <name> <https address>
Remove one: /mcp remove <name>";
    assert_eq!(servers_text(&servers), expected);
}

#[test]
fn with_no_servers_the_list_says_what_one_is_and_how_to_add_it() {
    let text = servers_text(&[]);
    assert!(text.starts_with("No MCP servers yet. An MCP server gives the agent more tools.\nAdd one:"), "{text}");
    let bare = Server { name: "quiet".to_string(), tools: Vec::new(), plugin: None, trouble: None, logged_in: false };
    assert!(servers_text(&[bare]).contains("  quiet   no tools\n"));
}
