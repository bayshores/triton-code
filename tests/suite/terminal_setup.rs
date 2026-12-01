//! /terminal-setup: Shift+Return as a new line, set up in the terminal the person uses.

use triton_code::env::Env;
use triton_code::terminal_setup::{add_binding, editor_folders, setup_terminal};

use crate::temp_dir;

#[test]
fn the_binding_goes_into_an_empty_file_a_list_with_others_and_only_once() {
    let empty = add_binding("").expect("an empty file takes the binding");
    assert!(empty.starts_with("[\n") && empty.contains("\"shift+enter\"") && empty.contains("\\u001b\\r"));
    assert!(empty.trim_end().ends_with(']'));
    let commented = add_binding("// Put your keys here\n[\n]\n").expect("an empty list takes it");
    assert!(commented.starts_with("// Put your keys here\n[") && commented.contains("\"shift+enter\""));
    assert!(!commented.contains("[,"));
    let others = "[\n  { \"key\": \"ctrl+k\", \"command\": \"x\" }\n]\n";
    let both = add_binding(others).expect("a list with another binding takes it");
    assert!(both.contains("\"command\": \"x\" },\n") && both.contains("\"shift+enter\""));
    assert_eq!(add_binding(&both), None);
}

#[test]
fn only_editor_folders_that_exist_are_used() {
    let home = temp_dir("setup-folders");
    let cursor = if cfg!(target_os = "macos") { home.join("Library/Application Support/Cursor/User") } else { home.join(".config/Cursor/User") };
    std::fs::create_dir_all(&cursor).expect("a folder");
    let home_text = home.to_string_lossy().into_owned();
    let env = Env::of(&[("HOME", &home_text), ("APPDATA", &home_text)]);
    if !cfg!(windows) {
        assert_eq!(editor_folders(&env), [cursor]);
    }
}

#[test]
fn an_editor_terminal_gets_the_binding_and_others_get_the_keys_that_work() {
    let home = temp_dir("setup-editor");
    let folder = if cfg!(target_os = "macos") { home.join("Library/Application Support/Code/User") } else { home.join(".config/Code/User") };
    std::fs::create_dir_all(&folder).expect("a folder");
    let home_text = home.to_string_lossy().into_owned();
    let env = Env::of(&[("HOME", &home_text), ("TERM_PROGRAM", "vscode")]);
    if !cfg!(windows) {
        let said = setup_terminal(&env, false);
        assert!(said.contains("Shift+Return"), "{said}");
        let written = std::fs::read_to_string(folder.join("keybindings.json")).expect("the file was written");
        assert!(written.contains("\"shift+enter\""));
        assert!(setup_terminal(&env, false).contains("already"));
    }
    assert!(setup_terminal(&Env::of(&[("TERM_PROGRAM", "ghostty")]), true).contains("already makes a new line"));
    let apple = setup_terminal(&Env::of(&[("TERM_PROGRAM", "Apple_Terminal")]), false);
    assert!(apple.contains("Option as Meta") && apple.contains("\\ then Return"));
}
