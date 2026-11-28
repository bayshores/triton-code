//! Inputs saved per working folder.

use triton_code::inputlog::{load_inputs, save_input};

use crate::temp_dir;

#[test]
fn saved_inputs_come_back_for_their_folder_only_oldest_first() {
    let home = temp_dir("inputlog");
    for (cwd, text) in [("/a", "one"), ("/b", "elsewhere"), ("/a", "two"), ("/a", "two"), ("/a", "line\nbreak")] {
        save_input(&home, cwd, text);
    }
    assert_eq!(load_inputs(&home, "/a", 500), ["one", "two", "line\nbreak"]);
    assert_eq!(load_inputs(&home, "/a", 2), ["two", "line\nbreak"]);
    assert!(load_inputs(&home, "/c", 500).is_empty());
}

#[test]
fn a_damaged_row_is_skipped_and_a_missing_file_is_empty() {
    let home = temp_dir("inputlog-damaged");
    assert!(load_inputs(&home, "/a", 500).is_empty());
    std::fs::write(home.join("inputs.jsonl"), "not json\n{\"cwd\":\"/a\",\"text\":\"kept\"}\n{\"cwd\":\"/a\"}\n").expect("a file");
    assert_eq!(load_inputs(&home, "/a", 500), ["kept"]);
}

#[cfg(unix)]
#[test]
fn the_file_is_readable_by_the_user_only() {
    use std::os::unix::fs::PermissionsExt;
    let home = temp_dir("inputlog-mode");
    save_input(&home, "/a", "secret plan");
    let mode = std::fs::metadata(home.join("inputs.jsonl")).expect("the file").permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}
