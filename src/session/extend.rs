//! `/mcp` and `/plugins`, carried out. Each is a few requests to the engine,
//! one after the other; `Step` says which answer is waited for.

use serde_json::{Value, json};

use super::{Sent, Session};
use crate::commands::parse_command;
use crate::hooks::{HookAsk, parse_hooks};
use crate::paths::clip_end;
use crate::plugins::{PluginAsk, brings, find_plugin, market_errors, market_source, markets_from, parse_plugins, plugins_text};
use crate::protocol::Link;
use crate::servers::{Server, ServerAsk, needs_login, parse_servers, server_key, servers_from, servers_text};

/// What is done to a plugin once the plugins are listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verb {
    /// Install it.
    Add,
    /// Remove it.
    Remove,
}

/// A step of `/mcp` or `/plugins` whose answer is waited for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// The servers are listed: to show them, or to remove the one named.
    Servers { remove: Option<String> },
    /// The engine's settings were written; the servers are loaded again next.
    Written { done: String },
    /// The servers were loaded again; `done` is said and they are listed.
    Loaded { done: String },
    /// The plugins are listed: to show those with `word`, or to act on one.
    Plugins { word: String, then: Option<(Verb, String)> },
    /// A plugin was read, to say what it holds; it is installed next.
    Read { name: String, market: String, path: String },
    /// A marketplace was added; its plugins are listed next.
    MarketAdded,
    /// Plugins or marketplaces changed: `done` is said, and skills and servers are loaded again.
    Changed { done: String },
    /// The engine was asked where to log in to this MCP server.
    LoginAsked { name: String },
    /// The hooks are listed: to show them, or to change the one named.
    Hooks { ask: HookAsk },
    /// A hook's trust was written; `done` is said and the hooks are listed.
    HookWritten { done: String },
    /// Panel: MCP servers were listed; config is read next to include disabled servers.
    PanelServers,
    /// Panel: engine config was read after `PanelServers`.
    PanelMcpConfig { servers: Vec<Server> },
    /// Panel: an MCP server setting was written; reload next.
    PanelMcpWritten { done: String },
    /// Panel: MCP servers reloaded; refresh the panel next.
    PanelMcpReloaded { done: String },
    /// Panel: a skill's enabled state was written; refresh skills next.
    PanelSkillToggled { done: String },
    /// Panel: plugins were listed.
    PanelPlugins,
    /// Panel: a plugin was read before installing from the panel.
    PanelPluginRead { name: String, market: String, path: String },
    /// Panel: a plugin or marketplace changed; reload and refresh next.
    PanelPluginChanged { done: String },
    /// Panel: hooks were listed.
    PanelHooks,
    /// Panel: a hook's trust was written; refresh hooks next.
    PanelHookWritten { done: String },
}

impl Step {
    /// True when this step belongs to an interactive panel.
    pub(crate) fn is_panel(&self) -> bool {
        matches!(
            self,
            Step::PanelServers
                | Step::PanelMcpConfig { .. }
                | Step::PanelMcpWritten { .. }
                | Step::PanelMcpReloaded { .. }
                | Step::PanelSkillToggled { .. }
                | Step::PanelPlugins
                | Step::PanelPluginRead { .. }
                | Step::PanelPluginChanged { .. }
                | Step::PanelHooks
                | Step::PanelHookWritten { .. }
        )
    }

    /// What failed, when the engine refuses this step.
    pub(crate) fn what(&self) -> &'static str {
        match self {
            Step::Servers { .. } | Step::PanelServers | Step::PanelMcpConfig { .. } => "Listing the MCP servers",
            Step::Written { .. } | Step::Loaded { .. } | Step::PanelMcpWritten { .. } | Step::PanelMcpReloaded { .. } => "Changing the MCP servers",
            Step::PanelSkillToggled { .. } => "Changing the skill",
            Step::Plugins { .. } | Step::Read { .. } | Step::PanelPlugins | Step::PanelPluginRead { .. } => "Reading the plugins",
            Step::MarketAdded => "Adding the marketplace",
            Step::Changed { .. } | Step::PanelPluginChanged { .. } => "Changing the plugins",
            Step::LoginAsked { .. } => "Logging in to the MCP server",
            Step::Hooks { .. } | Step::PanelHooks => "Listing the hooks",
            Step::HookWritten { .. } | Step::PanelHookWritten { .. } => "Changing the hook",
        }
    }
}

impl Session {
    pub(crate) fn ask_engine(&mut self, link: &mut dyn Link, method: &str, params: Value, step: Step) {
        let asked = link.request(method, params);
        self.sent.insert(asked, Sent::Extend(step));
    }

    /// True when a `/mcp`, `/plugins` or `/hooks` line has to wait its turn: no conversation is open yet, an
    /// earlier one is not answered yet, or it changes something while a turn runs.
    pub(crate) fn holds(&self, line: &str) -> bool {
        let Some(command) = parse_command(line) else { return false };
        let changes = match command.name.as_str() {
            "mcp" => !matches!(parse_servers(&command.arg), Ok(ServerAsk::List) | Err(_)),
            "plugins" | "plugin" => !matches!(parse_plugins(&command.arg), Ok(PluginAsk::List(_)) | Err(_)),
            "hooks" => !matches!(parse_hooks(&command.arg), Ok(HookAsk::List) | Err(_)),
            _ => return false,
        };
        self.thread.is_none() || self.extending() || (changes && self.busy)
    }

    /// /mcp: list the servers, add one or remove one.
    pub(crate) fn mcp_command(&mut self, link: &mut dyn Link, arg: &str) {
        let ask = match parse_servers(arg) {
            Ok(ask) => ask,
            Err(usage) => return self.say(&usage),
        };
        match ask {
            ServerAsk::List if self.setup.live && arg.trim().is_empty() => self.open_mcp_panel(link),
            ServerAsk::List => self.list_servers(link, None),
            ServerAsk::Remove(name) => self.list_servers(link, Some(name)),
            ServerAsk::Login(name) => self.login(link, &name),
            ServerAsk::Logout(name) => self.logout(&name),
            ServerAsk::Add { name, entry } => {
                let params = json!({ "keyPath": server_key(&name), "mergeStrategy": "replace", "value": entry });
                self.ask_engine(link, "config/value/write", params, Step::Written { done: format!("Added the MCP server {name}.") });
            }
        }
    }

    fn list_servers(&mut self, link: &mut dyn Link, remove: Option<String>) {
        self.ask_engine(link, "mcpServerStatus/list", json!({ "detail": "full" }), Step::Servers { remove });
    }

    /// Remove a server that was added with `/mcp add`; one a plugin brought goes with its plugin.
    fn remove_server(&mut self, link: &mut dyn Link, name: &str, servers: &[Server]) {
        match servers.iter().find(|server| server.name == name) {
            None => self.say(&format!("No MCP server is named {name}. /mcp lists them.")),
            Some(Server { plugin: Some(plugin), .. }) => self.say(&format!("{name} comes with the plugin {plugin}. Remove it with: /plugins remove {plugin}")),
            Some(_) => {
                let params = json!({ "keyPath": server_key(name), "mergeStrategy": "replace", "value": null });
                self.ask_engine(link, "config/value/write", params, Step::Written { done: format!("Removed the MCP server {name}.") });
            }
        }
    }

    /// /plugins: list the plugins, install or remove one, add or remove a marketplace.
    pub(crate) fn plugins_command(&mut self, link: &mut dyn Link, arg: &str) {
        let ask = match parse_plugins(arg) {
            Ok(ask) => ask,
            Err(usage) => return self.say(&usage),
        };
        match ask {
            PluginAsk::List(word) if self.setup.live && arg.trim() != "list" => self.open_plugins_panel(link, &word),
            PluginAsk::List(word) => self.list_plugins(link, word, None),
            PluginAsk::Add(name) => self.list_plugins(link, String::new(), Some((Verb::Add, name))),
            PluginAsk::Remove(name) => self.list_plugins(link, String::new(), Some((Verb::Remove, name))),
            PluginAsk::MarketAdd(source) => {
                let source = market_source(&source, &self.setup.cwd, &self.setup.home);
                if !std::path::Path::new(&source).is_dir() {
                    self.note("Downloading the marketplace. This can take a minute.");
                }
                self.ask_engine(link, "marketplace/add", json!({ "source": source }), Step::MarketAdded);
            }
            PluginAsk::MarketRemove(name) => {
                let done = format!("Removed the marketplace {name}.");
                self.ask_engine(link, "marketplace/remove", json!({ "marketplaceName": name }), Step::Changed { done });
            }
        }
    }

    fn list_plugins(&mut self, link: &mut dyn Link, word: String, then: Option<(Verb, String)>) {
        self.ask_engine(link, "plugin/list", json!({ "cwds": [self.setup.cwd] }), Step::Plugins { word, then });
    }

    /// The engine answered a step of `/mcp` or `/plugins`. Lines that waited for it go on once nothing more is asked.
    pub(crate) fn extended(&mut self, link: &mut dyn Link, step: Step, outcome: Result<Value, String>) {
        self.next_step(link, step, outcome);
        self.release(link);
    }

    fn next_step(&mut self, link: &mut dyn Link, step: Step, outcome: Result<Value, String>) {
        let result = match outcome {
            Ok(result) => result,
            Err(reason) => return self.refused(&step, &reason),
        };
        if step.is_panel() {
            return self.panel_step(link, step, &result);
        }
        match step {
            Step::Servers { remove: None } => self.say(&servers_text(&servers_from(&result))),
            Step::Servers { remove: Some(name) } => self.remove_server(link, &name, &servers_from(&result)),
            Step::Written { done } => self.ask_engine(link, "config/mcpServer/reload", json!({}), Step::Loaded { done }),
            Step::Loaded { done } => {
                self.say(&done);
                self.list_servers(link, None);
            }
            Step::Plugins { word, then: None } => self.say(&plugins_text(&markets_from(&result), &word, &market_errors(&result))),
            Step::Plugins { then: Some((verb, name)), .. } => self.change_plugin(link, verb, &name, &result),
            Step::Read { name, market, path } => self.install(link, &name, &market, &path, &result),
            Step::MarketAdded => {
                let name = result["marketplaceName"].as_str().unwrap_or_default().to_string();
                self.say(&format!("Added the marketplace {name}."));
                self.list_plugins(link, name, None);
            }
            Step::Changed { done } => self.plugins_changed(link, &done),
            Step::LoginAsked { name } => self.login_address(&name, &result),
            Step::Hooks { ask } => self.hooks_listed(link, ask, &result),
            Step::HookWritten { done } => self.hook_written(link, &done),
            _ => {}
        }
    }

    /// The plugins are listed: install or remove the one that was named.
    fn change_plugin(&mut self, link: &mut dyn Link, verb: Verb, wanted: &str, result: &Value) {
        let markets = markets_from(result);
        // To remove, the installed plugin of that name is meant, even when another marketplace lists the name too.
        let found = find_plugin(&markets, wanted, verb == Verb::Remove).or_else(|_| find_plugin(&markets, wanted, false));
        let (market, plugin) = match found {
            Ok(found) => found,
            Err(reason) => return self.say(&reason),
        };
        let name = &plugin.name;
        match (verb, plugin.installed, &market.path) {
            (Verb::Add, true, _) => self.say(&format!("{name} is already installed.")),
            (Verb::Remove, false, _) => self.say(&format!("{name} is not installed.")),
            (Verb::Remove, true, _) => {
                let done = format!("Removed the plugin {name}.");
                self.ask_engine(link, "plugin/uninstall", json!({ "pluginId": plugin.id }), Step::Changed { done });
            }
            (Verb::Add, false, None) => self.say(&format!("{name} is in a catalog that is not on this computer; Triton Code cannot install it.")),
            (Verb::Add, false, Some(path)) => {
                let step = Step::Read { name: name.clone(), market: market.name.clone(), path: path.clone() };
                self.ask_engine(link, "plugin/read", json!({ "pluginName": name, "marketplacePath": path }), step);
            }
        }
    }

    /// The plugin was read: install it, and say afterwards what it holds.
    fn install(&mut self, link: &mut dyn Link, name: &str, market: &str, path: &str, read: &Value) {
        let servers = read["plugin"]["mcpServers"].as_array().is_some_and(|servers| !servers.is_empty());
        let hooks = read["plugin"]["hooks"].as_array().is_some_and(|hooks| !hooks.is_empty());
        let caution = if servers { "\nIts MCP servers are programs that run on this computer when a conversation starts." } else { "" };
        let trust = if hooks { "\nIts hooks do not run until you trust them: /hooks" } else { "" };
        let done = format!("Installed the plugin {name} from {market}: {}.{caution}{trust}", brings(read));
        self.ask_engine(link, "plugin/install", json!({ "pluginName": name, "marketplacePath": path }), Step::Changed { done });
    }

    /// Plugins changed: say so, then have the engine load the servers and the skills again.
    fn plugins_changed(&mut self, link: &mut dyn Link, done: &str) {
        self.say(done);
        self.customs_changed();
        let loading = link.request("config/mcpServer/reload", json!({}));
        self.sent.insert(loading, Sent::Notice("Loading the MCP servers"));
        let listing = link.request("skills/list", json!({ "cwds": [self.setup.cwd], "forceReload": true }));
        self.sent.insert(listing, Sent::Skills);
    }

    /// The engine says an MCP server did not start. Said once for each server.
    pub(crate) fn server_failed(&mut self, params: &Value) {
        let name = params["name"].as_str().unwrap_or_default().to_string();
        if self.failed_servers.contains(&name) {
            return;
        }
        let error = params["error"].as_str().unwrap_or("no reason was given");
        if params["failureReason"] == "reauthenticationRequired" || error.contains("not logged in") {
            self.note(&format!("The MCP server {name} {}", needs_login(&name)));
        } else {
            let reason = clip_end(error, 200);
            self.note(&format!("The MCP server {name} did not start: {reason}\n/mcp lists the servers; /mcp remove {name} removes this one."));
        }
        self.failed_servers.push(name);
    }
}
