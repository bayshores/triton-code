//! `/mcp login` and `/mcp logout`, with an engine that only records what it is
//! sent. The answers and notices have the shape the Codex engine 0.169.0 sent
//! for a test MCP server that wanted a login.

use serde_json::json;
use triton_code::args::Mode;
use triton_code::protocol::Incoming;
use triton_code::session::{Effect, Session};

use crate::FakeLink;
use crate::session::{answer, methods, notice, open, said, setup};

const ADDRESS: &str = "http://127.0.0.1:8094/authorize?response_type=code&client_id=test-client&state=abc";

fn asked_to_log_in(name: &str) -> (Session, FakeLink) {
    let (mut session, mut link) = open(name, Mode::Auto);
    session.line(&mut link, "/mcp login locked");
    (session, link)
}

#[test]
fn login_asks_the_engine_for_an_address_and_opens_it_in_the_browser() {
    let (mut session, mut link) = asked_to_log_in("login-open");
    let (method, params) = link.requests.last().expect("a request");
    assert_eq!((method.as_str(), params), ("mcpServer/oauth/login", &json!({ "name": "locked", "threadId": "t1", "timeoutSecs": 300 })));
    answer(&mut session, &mut link, 3, json!({ "authorizationUrl": ADDRESS, "loginId": "l1" }));
    assert_eq!(session.effects, [Effect::Open(ADDRESS.to_string())]);
    let text = said(&session);
    assert!(text.contains("Your browser opens to log in to locked.") && text.contains("state=abc"), "{text}");
    assert_eq!(link.requests.len(), 3, "nothing more is asked until the login ends");
}

#[test]
fn a_finished_login_loads_the_servers_again_and_lists_them() {
    let (mut session, mut link) = asked_to_log_in("login-done");
    answer(&mut session, &mut link, 3, json!({ "authorizationUrl": ADDRESS, "loginId": "l1" }));
    notice(&mut session, &mut link, "mcpServer/oauthLogin/completed", json!({ "name": "locked", "threadId": "t1", "loginId": "l1", "success": true }));
    assert_eq!(methods(&link).last(), Some(&"config/mcpServer/reload"));
    answer(&mut session, &mut link, 4, json!({}));
    assert_eq!(methods(&link).last(), Some(&"mcpServerStatus/list"));
    answer(&mut session, &mut link, 5, json!({ "data": [{ "name": "locked", "tools": { "vault": {} }, "authStatus": "oAuth" }] }));
    let text = said(&session);
    assert!(text.contains("Logged in to the MCP server locked.") && text.contains("locked   1 tool: vault   (logged in)"), "{text}");
}

#[test]
fn a_login_that_fails_or_runs_out_of_time_gives_the_engine_s_reason() {
    let (mut session, mut link) = asked_to_log_in("login-refused");
    answer(&mut session, &mut link, 3, json!({ "authorizationUrl": ADDRESS, "loginId": "l1" }));
    let refused = json!({ "name": "locked", "threadId": null, "loginId": "l1", "success": false, "error": "OAuth provider returned `access_denied`" });
    notice(&mut session, &mut link, "mcpServer/oauthLogin/completed", refused);
    assert!(said(&session).contains("The login to the MCP server locked did not finish: OAuth provider returned `access_denied`"));
    assert_eq!(link.requests.len(), 3);
}

#[test]
fn a_server_the_engine_does_not_know_is_said_so() {
    let (mut session, mut link) = asked_to_log_in("login-unknown");
    session.incoming(&mut link, Incoming::Answer { id: 3, outcome: Err("No MCP server named 'locked' found.".to_string()) });
    let text = said(&session);
    assert!(text.contains("Logging in to the MCP server failed") && text.contains("No MCP server named 'locked' found."), "{text}");
    assert!(session.effects.is_empty());
}

#[test]
fn piped_input_gets_the_address_and_no_browser_and_an_odd_address_is_never_opened() {
    let (mut session, mut link) = (Session::new(setup("login-piped", Mode::Auto, false)), FakeLink::default());
    session.open(&mut link, "0.1.0", None, false);
    answer(&mut session, &mut link, 2, json!({ "thread": { "id": "t1" } }));
    session.line(&mut link, "/mcp login locked");
    answer(&mut session, &mut link, 3, json!({ "authorizationUrl": ADDRESS, "loginId": "l1" }));
    assert!(session.effects.is_empty() && said(&session).contains("Open this address in a browser to log in to locked:"));
    let (mut session, mut link) = asked_to_log_in("login-odd");
    answer(&mut session, &mut link, 3, json!({ "authorizationUrl": "file:///etc/hosts", "loginId": "l1" }));
    assert!(session.effects.is_empty() && said(&session).contains("not a web address"), "{}", said(&session));
}

#[test]
fn logout_is_done_by_the_engine_s_own_command_and_later_lines_wait_for_it() {
    let (mut session, mut link) = open("login-out", Mode::Auto);
    session.line(&mut link, "/mcp logout locked");
    session.line(&mut link, "/mcp");
    assert_eq!((session.effects.clone(), link.requests.len(), session.waiting()), (vec![Effect::Logout("locked".to_string())], 2, 1));
    session.logged_out(&mut link, "locked", Ok("Removed OAuth credentials for 'locked'.".to_string()));
    assert_eq!((methods(&link).last(), session.waiting()), (Some(&"config/mcpServer/reload"), 1));
    answer(&mut session, &mut link, 3, json!({}));
    answer(&mut session, &mut link, 4, json!({ "data": [{ "name": "locked", "tools": {}, "authStatus": "notLoggedIn" }] }));
    let text = said(&session);
    assert!(text.contains("Logged out of the MCP server locked.") && text.contains("locked   needs a login: /mcp login locked"), "{text}");
    assert_eq!((&methods(&link)[2..], session.waiting()), (&["config/mcpServer/reload", "mcpServerStatus/list", "mcpServerStatus/list"][..], 0));
}

#[test]
fn a_logout_with_nothing_to_forget_or_one_that_fails_is_said_plainly() {
    let (mut session, mut link) = open("login-out-none", Mode::Auto);
    session.line(&mut link, "/mcp logout locked");
    session.logged_out(&mut link, "locked", Ok("No OAuth credentials stored for 'locked'.".to_string()));
    assert!(said(&session).contains("locked was not logged in.") && link.requests.len() == 2);
    session.line(&mut link, "/mcp logout nothere");
    session.logged_out(&mut link, "nothere", Err("Error: No MCP server named 'nothere' found in configuration.".to_string()));
    let text = said(&session);
    assert!(text.contains("Logging out failed") && text.contains("No MCP server named 'nothere' found in configuration."), "{text}");
    assert!(!session.must_wait());
}

#[test]
fn a_server_that_is_a_program_on_this_computer_has_no_login_and_that_is_said_plainly() {
    let (mut session, mut link) = asked_to_log_in("login-program");
    session.incoming(&mut link, Incoming::Answer { id: 3, outcome: Err("OAuth login is only supported for streamable HTTP servers.".to_string()) });
    session.logged_out(&mut link, "locked", Err("Error: OAuth logout is only supported for streamable_http transports.".to_string()));
    let text = said(&session);
    assert_eq!(text.matches("locked is a program on this computer. Only an MCP server on the web can have a login.").count(), 2, "{text}");
    assert!(!text.contains("streamable") && !text.contains("failed"), "{text}");
}
