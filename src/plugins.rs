//! Plugins: what `/plugins` understands and how plugins are listed. A plugin is
//! a package of skills, MCP servers and hooks; a marketplace is a folder or a Git
//! repository that lists plugins.

use serde_json::Value;

/// How `/plugins` is used.
pub const USAGE: &str = "/plugins                              list the plugins
/plugins <word>                       list the plugins whose name has this word
/plugins add <name>                   install one
/plugins remove <name>                remove one
/plugins market add <source>          add a marketplace: a folder, owner/repo, or a Git address
/plugins market remove <name>         remove a marketplace
A plugin is a package of skills, MCP servers and hooks. A marketplace lists plugins.";

/// How many plugins that are not installed are listed for one marketplace.
const SHOWN: usize = 12;

/// What a `/plugins` line asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginAsk {
    /// List the plugins whose name or marketplace has this word; all of them for "".
    List(String),
    /// Install the plugin with this name, or `name@marketplace`.
    Add(String),
    /// Remove the plugin with this name, or `name@marketplace`.
    Remove(String),
    /// Add the marketplace found at this source.
    MarketAdd(String),
    /// Remove the marketplace with this name.
    MarketRemove(String),
}

/// A plugin a marketplace lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugin {
    /// What the engine calls it: `name@marketplace`.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Whether it is installed.
    pub installed: bool,
    /// Whether it is switched on.
    pub enabled: bool,
    /// Short description from the plugin's metadata, if any.
    pub about: String,
}

/// A marketplace and what it lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Market {
    /// Its name.
    pub name: String,
    /// Its file on this computer; `None` for a catalog that is not on this computer.
    pub path: Option<String>,
    /// Its plugins, by name.
    pub plugins: Vec<Plugin>,
}

/// Read what follows `/plugins`. The error is the text shown to the user.
pub fn parse_plugins(arg: &str) -> Result<PluginAsk, String> {
    let words: Vec<&str> = arg.split_whitespace().collect();
    let ask = match words.as_slice() {
        [] | ["list"] => PluginAsk::List(String::new()),
        ["add" | "install", name] => PluginAsk::Add(name.to_string()),
        ["remove" | "uninstall", name] => PluginAsk::Remove(name.to_string()),
        ["market" | "marketplace", "add", source] => PluginAsk::MarketAdd(source.to_string()),
        ["market" | "marketplace", "remove", name] => PluginAsk::MarketRemove(name.to_string()),
        [word] if !["add", "install", "remove", "uninstall", "market", "marketplace"].contains(word) => PluginAsk::List(word.to_string()),
        _ => return Err(USAGE.to_string()),
    };
    Ok(ask)
}

/// A marketplace's source as the engine wants it: a folder written with `~`,
/// `./` or `../` is made whole; anything else (owner/repo, a Git address, a
/// whole path) is left as it is.
pub fn market_source(source: &str, cwd: &str, home: &str) -> String {
    let under = |base: &str, rest: &str| std::path::Path::new(base).join(rest).to_string_lossy().into_owned();
    match source {
        "~" => home.to_string(),
        "." => cwd.to_string(),
        _ if source.starts_with("~/") => under(home, &source[2..]),
        _ if source.starts_with("./") => under(cwd, &source[2..]),
        _ if source.starts_with("../") => under(cwd, source),
        _ => source.to_string(),
    }
}

/// The marketplaces in the engine's answer to `plugin/list`.
pub fn markets_from(result: &Value) -> Vec<Market> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let plugin = |plugin: &Value| {
        let installed = plugin["installed"] == true;
        let enabled = plugin["enabled"].as_bool().unwrap_or(installed);
        let about = plugin["interface"]["shortDescription"].as_str().unwrap_or_default().to_string();
        Plugin { id: text(&plugin["id"]), name: text(&plugin["name"]), installed, enabled, about }
    };
    let market = |market: &Value| {
        let mut plugins: Vec<Plugin> = market["plugins"].as_array().into_iter().flatten().map(plugin).collect();
        plugins.sort_by(|a, b| a.name.cmp(&b.name));
        Market { name: text(&market["name"]), path: market["path"].as_str().map(str::to_string), plugins }
    };
    result["marketplaces"].as_array().into_iter().flatten().map(market).collect()
}

/// The marketplaces that could not be read, as "file: reason".
pub fn market_errors(result: &Value) -> Vec<String> {
    let line = |error: &Value| format!("{}: {}", error["marketplacePath"].as_str().unwrap_or_default(), error["message"].as_str().unwrap_or_default());
    result["marketplaceLoadErrors"].as_array().into_iter().flatten().map(line).collect()
}

/// The plugin meant by `wanted` (a name, or `name@marketplace`) and its
/// marketplace; with `installed`, only among the installed ones. The error is
/// the text shown to the user.
pub fn find_plugin<'a>(markets: &'a [Market], wanted: &str, installed: bool) -> Result<(&'a Market, &'a Plugin), String> {
    let (name, place) = wanted.split_once('@').map_or((wanted, None), |(name, place)| (name, Some(place)));
    let listed = |market: &&Market| place.is_none_or(|place| market.name == place);
    let found: Vec<(&Market, &Plugin)> = markets
        .iter()
        .filter(listed)
        .flat_map(|market| market.plugins.iter().filter(|plugin| plugin.name == name && (plugin.installed || !installed)).map(move |plugin| (market, plugin)))
        .collect();
    match found.as_slice() {
        [] => Err(format!("No plugin is named {wanted}. /plugins lists them.")),
        [only] => Ok(*only),
        many => {
            let places: Vec<String> = many.iter().map(|(market, _)| format!("{name}@{}", market.name)).collect();
            Err(format!("{name} is in more than one marketplace. Say which: {}", places.join(" or ")))
        }
    }
}

/// The list `/plugins` shows: each marketplace with its plugins, then how to
/// install one. With a `word`, only the plugins and marketplaces that have it
/// in their name; a marketplace shown whole is cut after a few plugins.
pub fn plugins_text(markets: &[Market], word: &str, errors: &[String]) -> String {
    let more = "More plugins: /plugins market add <folder, owner/repo, or Git address>";
    let unread: Vec<String> = errors.iter().map(|error| format!("Could not read {error}")).collect();
    if markets.is_empty() {
        let none = "No plugin marketplaces yet. A plugin is a package of skills, MCP servers and hooks; a marketplace lists plugins.";
        return std::iter::once(none.to_string()).chain(unread).chain([more.replace("More plugins", "Add one")]).collect::<Vec<_>>().join("\n");
    }
    let blocks: Vec<String> = markets.iter().filter_map(|market| market_rows(market, word)).collect();
    if blocks.is_empty() {
        return format!("No plugin or marketplace has \"{word}\" in its name. /plugins lists them all.");
    }
    let how = "Install one: /plugins add <name>     Remove one: /plugins remove <name>";
    std::iter::once("Plugins".to_string()).chain(blocks).chain(unread).chain([how.to_string(), more.to_string()]).collect::<Vec<_>>().join("\n")
}

/// One marketplace's rows: its name, the installed plugins, then the others.
/// `None` when a word is looked for and nothing here has it.
fn market_rows(market: &Market, word: &str) -> Option<String> {
    let whole = word.is_empty() || market.name.contains(word);
    let (installed, others): (Vec<&Plugin>, Vec<&Plugin>) =
        market.plugins.iter().filter(|plugin| whole || plugin.name.contains(word)).partition(|plugin| plugin.installed);
    if !word.is_empty() && installed.is_empty() && others.is_empty() {
        return None;
    }
    let most = if whole { SHOWN } else { usize::MAX };
    let wide = installed.iter().map(|plugin| plugin.name.chars().count()).max().unwrap_or(0);
    let mut rows = vec![format!("  {}", market.name)];
    rows.extend(installed.iter().map(|plugin| format!("    {:<wide$}   installed", plugin.name)));
    rows.extend(others.iter().take(most).map(|plugin| format!("    {}", plugin.name)));
    if others.len() > most {
        rows.push(format!("    … {} more; /plugins <word> looks for one by name", others.len() - most));
    }
    if market.plugins.is_empty() {
        rows.push("    (it lists no plugins)".to_string());
    }
    Some(rows.join("\n"))
}

/// What a plugin holds, from the engine's answer to `plugin/read`: for example
/// "1 skill, 2 MCP servers (docs, search), 1 hook".
pub fn brings(read: &Value) -> String {
    let plugin = &read["plugin"];
    let many = |name: &str| plugin[name].as_array().map_or(0, Vec::len);
    let counted = |number: usize, word: &str| format!("{number} {word}{}", if number == 1 { "" } else { "s" });
    let servers: Vec<&str> = plugin["mcpServers"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut parts = Vec::new();
    if many("skills") > 0 {
        parts.push(counted(many("skills"), "skill"));
    }
    if !servers.is_empty() {
        parts.push(format!("{} ({})", counted(servers.len(), "MCP server"), servers.join(", ")));
    }
    if many("hooks") > 0 {
        parts.push(counted(many("hooks"), "hook"));
    }
    if parts.is_empty() { "no skills, no MCP servers and no hooks".to_string() } else { parts.join(", ") }
}
