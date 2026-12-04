//! MCP servers: what `/mcp` understands, what is written to the engine's
//! settings for a new server, and how the servers are listed. An MCP server is
//! a program, or an address on the web, that gives the agent more tools.

use serde_json::{Value, json};

use crate::paths::clip_end;

/// How `/mcp` is used.
pub const USAGE: &str = "/mcp                                  list the MCP servers
/mcp add <name> <command> [arguments]   add a program on this computer
/mcp add <name> <https address>         add a server on the web
/mcp remove <name>                      remove one
/mcp login <name>                       log in to a server in your browser
/mcp logout <name>                      forget that login
Before the command, --env NAME hands the program one of your environment variables;
before an address, --token-env NAME names the variable that holds its access token.";

/// What a `/mcp` line asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum ServerAsk {
    /// List the servers.
    List,
    /// Add a server: its name, and its entry in the engine's settings.
    Add {
        /// The name the server is listed and removed by.
        name: String,
        /// What is written under `mcp_servers.<name>`.
        entry: Value,
    },
    /// Remove the server with this name.
    Remove(String),
    /// Log in to the server with this name, in the browser.
    Login(String),
    /// Forget the login of the server with this name.
    Logout(String),
}

/// An MCP server as the engine reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    /// Its name.
    pub name: String,
    /// The tools it offers, by name.
    pub tools: Vec<String>,
    /// The plugin that brought it, if one did.
    pub plugin: Option<String>,
    /// Why it offers nothing: it did not start, or it wants a login.
    pub trouble: Option<String>,
    /// A login in the browser was done for it.
    pub logged_in: bool,
}

/// Split on spaces; a part in double quotes stays whole.
pub fn split_words(text: &str) -> Vec<String> {
    let (mut words, mut word, mut quoted, mut started) = (Vec::new(), String::new(), false, false);
    for character in text.chars() {
        match character {
            '"' => (quoted, started) = (!quoted, true),
            ' ' | '\t' if !quoted => {
                if std::mem::take(&mut started) {
                    words.push(std::mem::take(&mut word));
                }
            }
            other => {
                word.push(other);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// Read what follows `/mcp`. The error is the text shown to the user.
pub fn parse_servers(arg: &str) -> Result<ServerAsk, String> {
    let words = split_words(arg);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] | ["list"] => Ok(ServerAsk::List),
        ["add", name, rest @ ..] if !rest.is_empty() => Ok(ServerAsk::Add { name: valid_name(name)?, entry: entry(rest)? }),
        ["remove", name] => Ok(ServerAsk::Remove(valid_name(name)?)),
        ["login", name] => Ok(ServerAsk::Login(valid_name(name)?)),
        ["logout", name] => Ok(ServerAsk::Logout(valid_name(name)?)),
        _ => Err(USAGE.to_string()),
    }
}

/// Where a server's entry lives in the engine's settings.
pub fn server_key(name: &str) -> String {
    format!("mcp_servers.{name}")
}

fn valid_name(name: &str) -> Result<String, String> {
    let ok_char = |character: char| character.is_ascii_alphanumeric() || character == '-' || character == '_';
    let fine = !name.is_empty() && !name.starts_with('-') && name.chars().all(ok_char);
    if fine { Ok(name.to_string()) } else { Err(format!("\"{name}\" cannot be a server's name: use letters, digits, - and _ only")) }
}

fn is_variable(name: &str) -> bool {
    let named = name.chars().all(|character| character.is_ascii_alphanumeric() || character == '_');
    named && name.chars().next().is_some_and(|first| !first.is_ascii_digit())
}

/// The settings entry for what follows the name: variables to hand over, then a
/// program with its arguments, or an address. A variable is named, and its
/// value is never written down.
fn entry(words: &[&str]) -> Result<Value, String> {
    let (mut handed, mut token, mut rest) = (Vec::new(), None, words);
    while let [flag @ ("--env" | "--token-env"), name, more @ ..] = rest {
        if !is_variable(name) {
            return Err(format!("{flag} takes the name of an environment variable, never its value. Example: {flag} MY_KEY"));
        }
        if *flag == "--env" {
            handed.push(*name)
        } else {
            token = Some(*name)
        }
        rest = more;
    }
    let web = |address: &&str| address.starts_with("https://") || address.starts_with("http://");
    match rest {
        [address] if web(address) && handed.is_empty() => Ok(match token {
            Some(token) => json!({ "url": address, "bearer_token_env_var": token }),
            None => json!({ "url": address }),
        }),
        [program, arguments @ ..] if !web(program) && token.is_none() && !program.starts_with("--") => Ok(match handed.as_slice() {
            [] => json!({ "command": program, "args": arguments }),
            _ => json!({ "command": program, "args": arguments, "env_vars": handed }),
        }),
        _ => Err(USAGE.to_string()),
    }
}

/// What is said of a server that wants a login in a browser, and how to do it.
pub fn needs_login(name: &str) -> String {
    format!("needs a login: /mcp login {name}")
}

/// The servers in the engine's answer to `mcpServerStatus/list`, by name.
pub fn servers_from(result: &Value) -> Vec<Server> {
    let text = |value: &Value| value.as_str().map(str::to_string);
    let server = |status: &Value| {
        let mut tools: Vec<String> = status["tools"].as_object().map(|tools| tools.keys().cloned().collect()).unwrap_or_default();
        tools.sort();
        let name = text(&status["name"]).unwrap_or_default();
        let login = (status["authStatus"] == "notLoggedIn").then(|| needs_login(&name));
        let trouble = login.or(text(&status["toolsError"]).map(|error| format!("did not start: {error}")));
        let plugin = text(&status["pluginId"]).map(|id| id.split('@').next().unwrap_or_default().to_string());
        Server { name, tools, plugin, trouble, logged_in: status["authStatus"] == "oAuth" }
    };
    let mut servers: Vec<Server> = result["data"].as_array().into_iter().flatten().map(server).collect();
    servers.sort_by(|a, b| a.name.cmp(&b.name));
    servers
}

/// The list `/mcp` shows: each server with its tools, then how to add and remove one.
pub fn servers_text(servers: &[Server]) -> String {
    let how = "Add one:    /mcp add <name> <command> [arguments]\n            /mcp add <name> <https address>";
    if servers.is_empty() {
        return format!("No MCP servers yet. An MCP server gives the agent more tools.\n{how}");
    }
    let wide = servers.iter().map(|server| server.name.chars().count()).max().unwrap_or(0);
    let row = |server: &Server| {
        let tools = match server.tools.len() {
            0 => "no tools".to_string(),
            1 => format!("1 tool: {}", server.tools[0]),
            many => format!("{many} tools: {}", server.tools.join(", ")),
        };
        let plugin = server.plugin.as_ref().map(|plugin| format!("   (plugin {plugin})")).unwrap_or_default();
        let from = format!("{plugin}{}", if server.logged_in { "   (logged in)" } else { "" });
        let room = 60usize.saturating_sub(from.chars().count()).max(24);
        format!("  {:<wide$}   {}{from}", server.name, clip_end(server.trouble.as_deref().unwrap_or(&tools), room))
    };
    let rows: Vec<String> = servers.iter().map(row).collect();
    format!("MCP servers\n{}\n{how}\nRemove one: /mcp remove <name>", rows.join("\n"))
}
