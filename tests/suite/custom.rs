//! What a plugin's `commands/` and `agents/` folders hold: how a file is
//! read, how a command's text is filled in, and which names reach which file.
//! The file shapes are those of the plugins `commit-commands` and `feature-dev`.

use std::path::Path;

use serde_json::json;
use triton_code::args::Mode;
use triton_code::custom::{Customs, fill, load_customs, read_command, read_helper, split_header};
use triton_code::session::Session;

use crate::session::{answer, notice, said, setup};
use crate::{FakeLink, temp_dir};

const COMMIT: &str = "---
allowed-tools: Bash(git add:*), Bash(git status:*)
description: Create a git commit
---

## Context

- Current git status: !`git status`

## Your task

Create a single git commit.
";

const EXPLORER: &str = "---
name: code-explorer
description: Deeply analyzes existing codebase features
  by tracing execution paths. <example>user: how does login work</example>
tools: Glob, Grep
model: sonnet
---

You are an expert code analyst.
";

fn write(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
    std::fs::write(path, text).expect("the file");
}

/// An engine home with two plugins of one marketplace, one of them in two versions.
fn home(name: &str) -> std::path::PathBuf {
    let home = temp_dir(name);
    plugins(&home);
    home
}

/// A session whose engine home holds the two plugins; request 2 opens its conversation and is not answered yet.
pub(crate) fn with_plugins(name: &str, mode: Mode) -> (Session, FakeLink) {
    let setup = setup(name, mode, true);
    plugins(&setup.config.home.join("codex"));
    let (mut session, mut link) = (Session::new(setup), FakeLink::default());
    session.open(&mut link, "0.1.0", None, false);
    (session, link)
}

/// The same session with the conversation "t1" open.
pub(crate) fn open_with_plugins(name: &str, mode: Mode) -> (Session, FakeLink) {
    let (mut session, mut link) = with_plugins(name, mode);
    answer(&mut session, &mut link, 2, json!({ "thread": { "id": "t1" } }));
    (session, link)
}

fn plugins(home: &Path) {
    let market = home.join("plugins").join("cache").join("official");
    write(&market, "commit-commands/1.0.1/commands/commit.md", COMMIT);
    write(&market, "commit-commands/1.0.1/commands/clean_gone.md", "Remove the branches that are gone.");
    write(&market, "commit-commands/1.0.1/commands/git/Sync.md", "---\ndescription: \"Sync with main\"\nargument-hint: [branch]\n---\nSync $1 now.");
    write(&market, "commit-commands/1.0.1/commands/notes.txt", "not a command");
    write(&market, "feature-dev/1.0.9/commands/commit.md", "An old commit command.");
    write(&market, "feature-dev/1.0.10/commands/commit.md", "Commit the feature.");
    write(&market, "feature-dev/1.0.10/commands/help.md", "Explain the feature workflow.");
    write(&market, "feature-dev/1.0.10/agents/code-explorer.md", EXPLORER);
    write(&market, "feature-dev/1.0.10/agents/empty.md", "---\nname: empty\n---\n");
}

#[test]
fn a_header_is_the_lines_between_two_rules_and_the_rest_is_the_text() {
    let (header, text) = split_header(COMMIT);
    let expected = [("allowed-tools", "Bash(git add:*), Bash(git status:*)"), ("description", "Create a git commit")];
    assert_eq!(header.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect::<Vec<_>>(), expected);
    assert!(text.starts_with("## Context") && text.ends_with("Create a single git commit."));
    let (header, text) = split_header("Just text.\n---\nmore");
    assert!(header.is_empty());
    assert_eq!(text, "Just text.\n---\nmore");
    // A header that never ends is text.
    assert_eq!(split_header("---\ndescription: x\nno end").1, "---\ndescription: x\nno end");
}

#[test]
fn a_header_value_may_be_quoted_or_go_on_over_indented_lines() {
    let (header, text) = split_header("---\r\ndescription: |\r\n  First line\r\n  second line\r\nname: 'reviewer'\r\n---\r\nBody\r\n");
    assert_eq!(header, [("description".to_string(), "First line second line".to_string()), ("name".to_string(), "reviewer".to_string())]);
    assert_eq!(text, "Body");
}

#[test]
fn a_command_file_becomes_a_command_with_what_it_is_for() {
    let command = read_command("commit-commands", "commit", "/plugins/cc", COMMIT);
    assert_eq!(
        (command.plugin.as_str(), command.name.as_str(), command.about.as_str(), command.hint.as_str()),
        ("commit-commands", "commit", "Create a git commit", "")
    );
    assert_eq!(command.root, "/plugins/cc");
    let bare = read_command("kit", "clean_gone", "/r", "Remove the branches\nthat are gone.");
    assert_eq!((bare.about.as_str(), bare.text.as_str()), ("Remove the branches", "Remove the branches\nthat are gone."));
}

#[test]
fn a_command_s_text_is_filled_in_with_what_was_typed_after_it() {
    let command = |text: &str| read_command("kit", "x", "/plugins/kit", text);
    assert_eq!(fill(&command("Fix issue $ARGUMENTS today."), "42 now"), "Fix issue 42 now today.");
    assert_eq!(fill(&command("From $1 to $2, not $3. Cost: $5 or $10."), "a b"), "From a to b, not . Cost:  or $10.");
    assert_eq!(fill(&command("Run ${CLAUDE_PLUGIN_ROOT}/check.sh"), ""), "Run /plugins/kit/check.sh");
    // No place for it: what was typed is added at the end.
    assert_eq!(fill(&command("Review the code."), "only src/"), "Review the code.\n\nonly src/");
    assert_eq!(fill(&command("Review the code."), ""), "Review the code.");
    // What was typed is never read as a place itself.
    assert_eq!(fill(&command("Say $ARGUMENTS"), "$1 ${CLAUDE_PLUGIN_ROOT}"), "Say $1 ${CLAUDE_PLUGIN_ROOT}");
}

#[test]
fn shell_lines_of_a_command_are_not_run_the_agent_is_told_to_run_them() {
    let filled = fill(&read_command("commit-commands", "commit", "/r", COMMIT), "");
    assert!(filled.starts_with(
        "Where the text below has a shell command written as !`command`, run that command first and use what it prints in its place.\n\n## Context"
    ));
    assert!(filled.contains("- Current git status: !`git status`"));
    assert!(!fill(&read_command("kit", "x", "/r", "No shell here!"), "").contains("run that command"));
}

#[test]
fn an_agent_file_becomes_a_helper_with_its_instructions() {
    let helper = read_helper("feature-dev", "code-explorer", EXPLORER).expect("a helper");
    assert_eq!((helper.plugin.as_str(), helper.name.as_str(), helper.text.as_str()), ("feature-dev", "code-explorer", "You are an expert code analyst."));
    // What it is for stops where the examples start.
    assert_eq!(helper.about, "Deeply analyzes existing codebase features by tracing execution paths.");
    assert_eq!((helper.model.as_deref(), helper.effort.as_deref()), (Some("sonnet"), None));
    let chosen = read_helper("kit", "quick", "---\nmodel: api-glm-5.3-flash\neffort: low\n---\nBe quick.").expect("a helper");
    assert_eq!((chosen.model.as_deref(), chosen.effort.as_deref()), (Some("api-glm-5.3-flash"), Some("low")));
    // The file's name is used when the header names nothing; a file without instructions is no helper.
    assert_eq!(read_helper("kit", "reviewer", "Review the change.").map(|helper| helper.name), Some("reviewer".to_string()));
    assert_eq!(read_helper("kit", "empty", "---\nname: empty\n---\n"), None);
}

#[test]
fn the_plugin_folders_are_read_newest_version_only() {
    let customs = load_customs(&home("custom-load"));
    let names: Vec<String> = customs.commands.iter().map(|command| format!("{}:{}", command.plugin, command.name)).collect();
    assert_eq!(names, ["commit-commands:clean_gone", "commit-commands:commit", "commit-commands:git:Sync", "feature-dev:commit", "feature-dev:help"]);
    assert_eq!(customs.commands[3].text, "Commit the feature.");
    assert!(customs.commands[1].root.ends_with("1.0.1") && Path::new(&customs.commands[1].root).is_dir());
    assert_eq!(customs.helpers.iter().map(|helper| helper.name.as_str()).collect::<Vec<_>>(), ["general", "code-explorer"]);
    // With no plugin there is only the built-in helper.
    let bare = load_customs(&temp_dir("custom-none"));
    assert_eq!((bare.commands.len(), bare.call_names()), (0, vec!["general".to_string()]));
}

#[test]
fn the_built_in_helper_general_is_always_there_and_keeps_its_name() {
    let mut customs = load_customs(&home("custom-general"));
    let general = customs.helper("General").expect("a helper").clone();
    assert_eq!((general.plugin.as_str(), general.about.as_str()), ("", "Does any task."));
    assert!(general.text.starts_with("You are a general-purpose helper agent."), "{}", general.text);
    // A plugin's helper of the same name is reached by its long name.
    customs.helpers.push(read_helper("other-kit", "general", "Do things.").expect("a helper"));
    assert_eq!(customs.helper("general").map(|helper| helper.plugin.as_str()), Ok(""));
    assert_eq!(customs.helper("other-kit:general").map(|helper| helper.plugin.as_str()), Ok("other-kit"));
    assert_eq!(customs.call_names(), ["general", "code-explorer", "other-kit:general"]);
}

#[test]
fn a_short_name_works_when_only_one_plugin_has_it_and_no_command_of_triton_code() {
    let customs = load_customs(&home("custom-names"));
    let found = |name: &str| customs.command(name).map(|command| format!("{}:{}", command.plugin, command.name));
    assert_eq!(found("clean_gone"), Some("commit-commands:clean_gone".to_string()));
    assert_eq!(found("git:sync"), Some("commit-commands:git:Sync".to_string()));
    // Two plugins have a commit command, and /help is Triton Code's own: only the long names reach them.
    assert_eq!((found("commit"), found("help"), found("nothing")), (None, None, None));
    assert_eq!(found("feature-dev:commit"), Some("feature-dev:commit".to_string()));
    assert_eq!(found("feature-dev:help"), Some("feature-dev:help".to_string()));
    assert_eq!(found("commit-commands:clean_gone"), Some("commit-commands:clean_gone".to_string()));
}

#[test]
fn the_list_under_the_input_and_help_name_each_command_with_its_plugin() {
    let customs = load_customs(&home("custom-menu"));
    let menu: Vec<(String, String)> = customs.menu().into_iter().map(|item| (item.name, item.about)).collect();
    assert_eq!(menu[0], ("/clean_gone".to_string(), "Remove the branches that are gone. (plugin commit-commands)".to_string()));
    assert_eq!(menu[1], ("/commit-commands:commit".to_string(), "Create a git commit (plugin commit-commands)".to_string()));
    assert_eq!(menu[2], ("/git:Sync".to_string(), "Sync with main (plugin commit-commands)".to_string()));
    assert_eq!(menu[4].0, "/feature-dev:help");
    let help = customs.help();
    assert!(help.starts_with("Commands from your plugins:\n/clean_gone      remove the branches that are gone. (plugin commit-commands)\n"));
    assert!(help.contains("\n/git:Sync [branch] sync with main (plugin commit-commands)"));
    assert_eq!(Customs::default().help(), "");
    let worded = read_command("kit", "plan", "/r", "---\ndescription: Plan a feature\nargument-hint: Optional feature description\n---\nPlan it.");
    let customs = Customs { commands: vec![worded], helpers: Vec::new() };
    assert_eq!(customs.help(), "Commands from your plugins:\n/kit:plan [Optional feature description] plan a feature (plugin kit)");
}

#[test]
fn a_helper_is_found_by_its_name_or_by_plugin_and_name() {
    let mut customs = load_customs(&home("custom-helpers"));
    assert_eq!(customs.helper("code-explorer").map(|helper| helper.plugin.as_str()), Ok("feature-dev"));
    assert_eq!(customs.helper("Feature-Dev:Code-Explorer").map(|helper| helper.name.as_str()), Ok("code-explorer"));
    assert_eq!(customs.helper("nobody").map(|helper| helper.name.clone()), Err("No helper agent is named nobody. /agents lists them.".to_string()));
    let twin = read_helper("other-kit", "code-explorer", "Explore.").expect("a helper");
    customs.helpers.push(twin);
    let both = "More than one plugin has a helper agent named code-explorer. Use feature-dev:code-explorer or other-kit:code-explorer.";
    assert_eq!(customs.helper("code-explorer").map(|helper| helper.name.clone()), Err(both.to_string()));
    assert_eq!(customs.call_names(), ["general", "feature-dev:code-explorer", "other-kit:code-explorer"]);
}

#[test]
fn the_helpers_are_listed_with_what_each_is_for_what_it_runs_on_and_how_to_run_one() {
    let mut customs = load_customs(&home("custom-agents"));
    customs.helpers.push(read_helper("kit", "quick", "---\nmodel: api-glm-5.3-flash\neffort: low\n---\nBe quick.").expect("a helper"));
    let expected = "Helper agents
  general (built in)
      Does any task.
      runs on api-deepseek-4.1-flash, effort high
  code-explorer (plugin feature-dev)
      Deeply analyzes existing codebase features by tracing execution paths.
      runs on api-deepseek-4.1-flash, effort high
  quick (plugin kit)
      Be quick.
      runs on api-glm-5.3-flash, effort low
Run one: /agent <name> <task>
A helper agent does one task in a conversation of its own and reports back. The agent can start one itself, \
also on another model: ask for it in words.";
    assert_eq!(customs.agents_text("api-deepseek-4.1-flash", Some("high")), expected);
}

fn sent_text(link: &FakeLink) -> (&str, &str) {
    let (method, params) = link.requests.last().expect("a request");
    (method.as_str(), params["input"][0]["text"].as_str().unwrap_or_default())
}

#[test]
fn a_plugin_s_command_is_sent_to_the_agent_as_its_filled_in_text() {
    let (mut session, mut link) = open_with_plugins("custom-send", Mode::Supervised);
    session.line(&mut link, "/git:sync main");
    assert_eq!(sent_text(&link), ("turn/start", "Sync main now."));
    // The conversation shows what was typed, not the plugin's text.
    assert!(said(&session).contains("/git:sync main") && !said(&session).contains("Sync main now."), "{}", said(&session));
    assert!(session.busy);
}

#[test]
fn a_plugin_s_command_waits_for_the_turn_in_progress_like_a_message() {
    let (mut session, mut link) = open_with_plugins("custom-wait", Mode::Supervised);
    session.line(&mut link, "hello");
    session.line(&mut link, "/feature-dev:commit");
    assert_eq!((session.waiting(), sent_text(&link)), (1, ("turn/start", "hello")));
    notice(&mut session, &mut link, "turn/completed", json!({ "turn": { "id": "u1", "status": "completed" } }));
    assert_eq!((session.waiting(), sent_text(&link)), (0, ("turn/start", "Commit the feature.")));
}

#[test]
fn a_name_two_plugins_use_is_answered_with_the_long_names() {
    let (mut session, mut link) = open_with_plugins("custom-two", Mode::Supervised);
    let sent = link.requests.len();
    session.line(&mut link, "/commit");
    assert!(said(&session).contains("unknown command: /commit (try /help)"), "{}", said(&session));
    assert_eq!(said(&session).matches("Plugins have it as: /commit-commands:commit, /feature-dev:commit").count(), 1);
    session.line(&mut link, "/nothing");
    assert!(said(&session).contains("unknown command: /nothing (try /help)"));
    assert_eq!(said(&session).matches("Plugins have it as").count(), 1);
    assert_eq!(link.requests.len(), sent);
}

#[test]
fn help_and_the_list_under_the_input_show_the_plugins_commands() {
    let (mut session, mut link) = open_with_plugins("custom-help", Mode::Supervised);
    assert!(session.plugin_commands().iter().any(|item| item.name == "/clean_gone"));
    session.line(&mut link, "/help");
    let help = said(&session);
    assert!(help.contains("Commands from your plugins:") && help.contains("/feature-dev:help"), "{help}");
    // Triton Code's own /help still answers.
    assert!(help.contains("/model [name]"));
}

#[test]
fn the_commands_are_read_again_after_the_plugins_changed() {
    let (mut session, mut link) = open_with_plugins("custom-again", Mode::Supervised);
    session.line(&mut link, "/plugins market remove team");
    let cache = temp_plugin(&session);
    write(&cache, "notes-kit/0.1.0/commands/jot.md", "Write a note.");
    write(&cache, "notes-kit/0.1.0/agents/scribe.md", "You take notes.");
    answer(&mut session, &mut link, 3, json!({}));
    assert!(session.plugin_commands().iter().any(|item| item.name == "/jot"));
    let text = said(&session);
    assert!(text.contains("Removed the marketplace team."), "{text}");
    assert!(text.contains("New commands: /jot") && text.contains("New helper agents: scribe (run one with /agent <name> <task>)"), "{text}");
}

/// The marketplace folder of the session's engine home that the plugins are kept in.
fn temp_plugin(session: &Session) -> std::path::PathBuf {
    session.engine_folder().join("plugins").join("cache").join("official")
}
