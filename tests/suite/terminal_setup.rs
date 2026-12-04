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
fn add_binding_handles_jsonc_comments_and_malformed_brackets_without_panicking() {
    let commented = "// [notes]\n[\n  { \"key\": \"ctrl+k\", \"command\": \"x\" }\n  // { \"key\": \"ctrl+j\" }\n]\n";
    let added = add_binding(commented).expect("adds binding");
    assert!(added.contains("\"command\": \"x\" },\n") && added.contains("\"shift+enter\""));
    assert!(added.contains("// { \"key\": \"ctrl+j\" }"), "{added}");
    assert!(add_binding("] [").is_some());
}

fn editor_user_folder(home: &std::path::Path, editor: &str) -> std::path::PathBuf {
    if cfg!(windows) {
        home.join(editor).join("User")
    } else if cfg!(target_os = "macos") {
        home.join("Library/Application Support").join(editor).join("User")
    } else {
        home.join(".config").join(editor).join("User")
    }
}

#[test]
fn only_editor_folders_that_exist_are_used() {
    let home = temp_dir("setup-folders");
    let cursor = editor_user_folder(&home, "Cursor");
    std::fs::create_dir_all(&cursor).expect("a folder");
    let home_text = home.to_string_lossy().into_owned();
    let env = Env::of(&[("HOME", &home_text), ("APPDATA", &home_text)]);
    assert_eq!(editor_folders(&env), [cursor]);
}

#[test]
fn an_editor_terminal_gets_the_binding_and_others_get_the_keys_that_work() {
    let home = temp_dir("setup-editor");
    let folder = editor_user_folder(&home, "Code");
    std::fs::create_dir_all(&folder).expect("a folder");
    let home_text = home.to_string_lossy().into_owned();
    let env = Env::of(&[("HOME", &home_text), ("APPDATA", &home_text), ("TERM_PROGRAM", "vscode")]);
    let said = setup_terminal(&env, false);
    assert!(said.contains("Shift+Return"), "{said}");
    let written = std::fs::read_to_string(folder.join("keybindings.json")).expect("the file was written");
    assert!(written.contains("\"shift+enter\""));
    assert!(setup_terminal(&env, false).contains("already"));
    assert!(setup_terminal(&Env::of(&[("TERM_PROGRAM", "ghostty")]), true).contains("already makes a new line"));
    let apple = setup_terminal(&Env::of(&[("TERM_PROGRAM", "Apple_Terminal")]), false);
    assert!(apple.contains("Option as Meta") && apple.contains("\\ then Return"));
}

#[test]
fn an_unreadable_keybindings_file_is_not_overwritten() {
    let home = temp_dir("setup-non-utf8");
    let folder = editor_user_folder(&home, "Code");
    std::fs::create_dir_all(&folder).expect("a folder");
    let file = folder.join("keybindings.json");
    let invalid = [0xff, 0xfe, b'[', 0x00, b']', 0x00];
    std::fs::write(&file, invalid).expect("invalid utf-8 file");
    let home_text = home.to_string_lossy().into_owned();
    let env = Env::of(&[("HOME", &home_text), ("APPDATA", &home_text), ("TERM_PROGRAM", "vscode")]);
    let said = setup_terminal(&env, false);
    assert!(said.contains("Could not read"), "{said}");
    assert_eq!(std::fs::read(&file).expect("still there"), invalid);
}
