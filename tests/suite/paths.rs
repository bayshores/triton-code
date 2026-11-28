//! Paths on screen: short when possible, and never cut so the file name is lost.

use triton_code::paths::{clip_end, clip_folder, clip_start, display_path};

#[test]
fn a_path_inside_the_working_folder_is_shown_relative_to_it() {
    assert_eq!(display_path("/work/src/a.ts", Some("/work"), "/Users/x"), "src/a.ts");
    assert_eq!(display_path("/work", Some("/work"), "/Users/x"), ".");
}

#[test]
fn a_path_outside_the_working_folder_keeps_its_full_form_with_a_tilde_for_home() {
    assert_eq!(display_path("/Users/x/notes/a.md", Some("/work"), "/Users/x"), "~/notes/a.md");
    assert_eq!(display_path("/etc/hosts", Some("/work"), "/Users/x"), "/etc/hosts");
    assert_eq!(display_path("/workshop/a.ts", Some("/work"), "/Users/x"), "/workshop/a.ts");
    assert_eq!(display_path("/Users/x", None, "/Users/x"), "~");
}

#[test]
fn a_long_path_is_cut_at_the_front_so_the_file_name_survives() {
    let cut = clip_start("/very/long/folder/name/file.txt", 12);
    assert_eq!(cut.chars().count(), 12);
    assert!(cut.starts_with('…') && cut.ends_with("file.txt"));
}

#[test]
fn long_text_is_cut_at_the_end_with_a_mark() {
    assert_eq!(clip_end("abcdefgh", 5), "abcd…");
    assert_eq!(clip_end("abc", 5), "abc");
}

#[test]
fn a_long_folder_is_cut_between_folder_names_keeping_the_last_ones() {
    assert_eq!(clip_folder("~/Code/demo", 40), "~/Code/demo");
    assert_eq!(clip_folder("/Users/someone/projects/client/website", 22), "/…/client/website");
    assert_eq!(clip_folder("/Users/someone/projects/client/website", 12), "/…/website");
    assert_eq!(clip_folder("/a/folder-with-a-very-long-name", 12), "…y-long-name");
}
