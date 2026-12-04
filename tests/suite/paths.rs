//! Paths on screen: short when possible, and never cut so the file name is lost.

use triton_code::paths::{clip_end, clip_folder, clip_start, display_path, plain_path, real_folder};

#[test]
fn a_path_inside_the_working_folder_is_shown_relative_to_it() {
    assert_eq!(display_path("/work/src/a.ts", Some("/work"), "/home/x"), "src/a.ts");
    assert_eq!(display_path("/work", Some("/work"), "/home/x"), ".");
    assert_eq!(display_path("src/a.ts", Some("/work"), "/home/x"), "src/a.ts", "a relative path stays as it is");
}

#[test]
fn a_path_outside_the_working_folder_keeps_its_full_form_with_a_tilde_for_home() {
    assert_eq!(display_path("/home/x/notes/a.md", Some("/work"), "/home/x"), "~/notes/a.md");
    assert_eq!(display_path("/etc/hosts", Some("/work"), "/home/x"), "/etc/hosts");
    assert_eq!(display_path("/etc/hosts", None, ""), "/etc/hosts");
    assert_eq!(display_path("/etc/hosts", Some(""), ""), "/etc/hosts");
    assert_eq!(display_path("/workshop/a.ts", Some("/work"), "/home/x"), "/workshop/a.ts");
    assert_eq!(display_path("/home/x", None, "/home/x"), "~");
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
    assert_eq!(clip_folder("/home/someone/projects/client/website", 22), "/…/client/website");
    assert_eq!(clip_folder("/home/someone/projects/client/website", 12), "/…/website");
    assert_eq!(clip_folder("/a/folder-with-a-very-long-name", 12), "…y-long-name");
}

#[test]
fn a_windows_real_path_loses_its_prefix() {
    assert_eq!(plain_path(r"\\?\C:\work\app"), r"C:\work\app");
    assert_eq!(plain_path(r"\\?\UNC\server\share"), r"\\?\UNC\server\share");
    assert_eq!(plain_path("/work/app"), "/work/app");
}

#[test]
fn a_folder_to_add_is_found_from_the_working_folder_or_home_and_must_be_a_folder() {
    let root = crate::temp_dir("paths-real-folder");
    std::fs::create_dir_all(root.join("docs")).expect("a folder");
    std::fs::create_dir_all(root.join("~docs")).expect("a tilde-named folder");
    std::fs::write(root.join("note.txt"), "x").expect("a file");
    let real = |path: &std::path::Path| plain_path(&std::fs::canonicalize(path).expect("a real path").to_string_lossy()).to_string();
    let cwd = root.to_string_lossy().into_owned();
    assert_eq!(real_folder("docs", &cwd, "/nowhere"), Ok(real(&root.join("docs"))));
    assert_eq!(real_folder("~docs", &cwd, "/nowhere"), Ok(real(&root.join("~docs"))));
    assert_eq!(real_folder("~", "/nowhere", &cwd), Ok(real(&root)));
    assert_eq!(real_folder("~/docs", "/nowhere", &cwd), Ok(real(&root.join("docs"))));
    assert_eq!(real_folder(&real(&root.join("docs")), "/nowhere", "/nowhere"), Ok(real(&root.join("docs"))));
    assert_eq!(real_folder("missing", &cwd, "/nowhere"), Err("There is no folder missing.".to_string()));
    assert_eq!(real_folder("note.txt", &cwd, "/nowhere"), Err("note.txt is a file, not a folder.".to_string()));
}
