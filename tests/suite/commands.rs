//! Slash commands.

use triton_code::args::Mode;
use triton_code::commands::{Command, command_list, help_line, help_text, is_builtin, is_command, is_slash_line, mode_from_name, parse_command, prompt_for};

#[test]
fn a_slash_line_is_a_name_in_small_letters_and_a_trimmed_argument() {
    assert_eq!(parse_command("  /Mode  plan "), Some(Command { name: "mode".to_string(), arg: "plan".to_string() }));
    assert_eq!(parse_command("/quit"), Some(Command { name: "quit".to_string(), arg: String::new() }));
    assert_eq!(parse_command("hello /mode"), None);
}

#[test]
fn modes_are_named_by_their_word_or_a_short_form() {
    assert_eq!((mode_from_name(" Plan "), mode_from_name("sup"), mode_from_name("full-access")), (Some(Mode::Plan), Some(Mode::Supervised), Some(Mode::Full)));
    assert_eq!(mode_from_name("turbo"), None);
}

#[test]
fn only_listed_commands_are_commands() {
    assert!(is_command("/status") && is_command("/export notes.txt"));
    assert!(is_command("/mcp add docs node server.js") && is_command("/plugins"));
    assert!(!is_command("/usr/bin/env") && !is_command("status"));
    assert!(command_list().iter().any(|item| item.name == "/compact" && item.about.starts_with("Summarize")));
    assert!(["/rename x", "/fork", "/review", "/add-dir ../docs"].iter().all(|line| is_command(line)));
}

#[test]
fn a_path_at_the_start_is_not_a_command() {
    assert!(is_slash_line("/status") && is_slash_line("/export notes.txt") && is_slash_line("/plugin:skill go"));
    assert!(!is_slash_line("/Users/x/shot.png what is this?") && !is_slash_line("/tmp/x") && !is_slash_line("/notes.md"));
    assert!(!is_slash_line("hello /status"));
}

#[test]
fn help_lists_each_command_with_its_hint_then_the_keys() {
    let help = help_text();
    assert!(help.starts_with("/help            show the commands and the keys\n/model [name]    show or switch the model\n"));
    assert!(help.contains("\n!<command>       run a shell command here"));
    assert!(help.contains("\n/mcp             list, add or remove MCP servers: more tools for the agent\n/plugins         list, install or remove plugins"));
    assert!(help.contains("↓ then enter     open a helper's or teammate's chat; esc goes back"), "{help}");
    assert!(help.ends_with("drag             select text and copy it (full screen)"));
    assert!(help.contains("\n/vim             switch vim keys for the input on or off\n"), "{help}");
    assert!(help.contains("\nctrl+r           search earlier inputs; ctrl+r again goes older, enter takes it"));
    assert!(help.contains("\nctrl+g           write the message in your own editor ($VISUAL, $EDITOR or vi)"));
}

#[test]
fn the_shell_commands_are_listed() {
    let help = help_text();
    assert!(help.contains("\n/bg [command]    run a shell command in the background; /bg lists them, /bg show|stop <n>\n"), "{help}");
    assert!(help.contains("\n/notify [on|bell|off] show or set how the terminal is told"), "{help}");
    assert!(help.contains("\n/statusline      show the status line command and how to set it\n"), "{help}");
    assert!(is_command("/bg npm test") && is_command("/notify") && is_command("/statusline"));
}

#[test]
fn init_becomes_a_request_to_the_agent_with_what_was_typed_after_it() {
    let plain = prompt_for(&parse_command("/init").expect("a command")).expect("a request");
    assert!(plain.starts_with("Look through this project and write an AGENTS.md"));
    let extra = prompt_for(&parse_command("/init focus on tests").expect("a command")).expect("a request");
    assert!(extra.ends_with("\n\nfocus on tests"));
    assert_eq!(prompt_for(&parse_command("/status").expect("a command")), None);
}

#[test]
fn a_plugin_cannot_take_the_name_of_a_command_of_triton_code() {
    assert!(is_builtin("help") && is_builtin("agent") && is_builtin("plugin"));
    assert!(!is_builtin("commit") && !is_builtin("Help"));
    assert_eq!(help_line("/commit [message]", "Create a commit"), "/commit [message] create a commit");
    assert_eq!(help_line("/jot", "Write a note"), "/jot             write a note");
}

#[test]
fn commands_split_on_any_whitespace_and_plugin_alias_counts_as_a_command() {
    assert_eq!(parse_command("/review\ncheck auth"), Some(Command { name: "review".to_string(), arg: "check auth".to_string() }));
    assert_eq!(parse_command("/model\tapi-glm-5.3"), Some(Command { name: "model".to_string(), arg: "api-glm-5.3".to_string() }));
    assert!(is_command("/plugin") && is_command("/plugin\tlist"));
}
