//! Mentioning files with "@".

use triton_code::files::{Mention, file_matches, fill_mention, list_files, mention_at};

use crate::temp_dir;

fn chars(text: &str) -> Vec<char> {
    text.chars().collect()
}

#[test]
fn files_are_listed_nearest_first_and_dependency_folders_are_left_out() {
    let root = temp_dir("files-list");
    for path in ["src/deep/c.rs", "src/b.rs", "a.md", "node_modules/x/index.js", ".git/HEAD", "target/debug/app"] {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("folders");
        std::fs::write(file, "").expect("a file");
    }
    assert_eq!(list_files(&root, 100), ["a.md", "src/b.rs", "src/deep/c.rs"]);
    assert_eq!(list_files(&root, 2), ["a.md", "src/b.rs"]);
    assert!(list_files(&root.join("missing"), 10).is_empty());
}

#[test]
fn a_mention_is_the_word_at_the_cursor_that_starts_with_an_at_sign() {
    let text = chars("look at @src/ma now");
    assert_eq!(mention_at(&text, 15), Some(Mention { start: 8, query: "src/ma".to_string() }));
    assert_eq!(mention_at(&text, 9), Some(Mention { start: 8, query: String::new() }));
    assert_eq!(mention_at(&text, 7), None);
    assert_eq!(mention_at(&chars("mail@host"), 9), None);
}

#[test]
fn a_quoted_mention_may_hold_spaces_until_its_closing_quote() {
    let text = chars("see @\"my notes/to");
    assert_eq!(mention_at(&text, text.len()), Some(Mention { start: 4, query: "my notes/to".to_string() }));
    let closed = chars("see @\"my notes\" and \"quoted");
    assert_eq!(mention_at(&closed, closed.len()), None);
}

#[test]
fn matches_are_ranked_by_name_then_depth_then_alphabet() {
    let files: Vec<String> = ["docs/main.md", "src/main.rs", "main.rs", "src/domain.rs", "mainframe/x.rs", "other.rs"].map(String::from).to_vec();
    assert_eq!(file_matches(&files, "Main"), ["main.rs", "docs/main.md", "src/main.rs", "src/domain.rs", "mainframe/x.rs"]);
}

#[test]
fn the_chosen_path_replaces_the_mention_and_a_path_with_a_space_is_quoted() {
    let text = chars("open @ma please");
    let (filled, cursor) = fill_mention(&text, 8, "src/main.rs");
    assert_eq!((filled.iter().collect::<String>(), cursor), ("open @src/main.rs  please".to_string(), 18));
    let (quoted, _) = fill_mention(&chars("@no"), 3, "my notes.txt");
    assert_eq!(quoted.iter().collect::<String>(), "@\"my notes.txt\" ");
    assert_eq!(mention_at(&chars("@ma"), 99), Some(Mention { start: 0, query: "ma".to_string() }));
    let (clamped, at) = fill_mention(&chars("@ma"), 99, "main.rs");
    assert_eq!((clamped.iter().collect::<String>(), at), ("@main.rs ".to_string(), 9));
}
