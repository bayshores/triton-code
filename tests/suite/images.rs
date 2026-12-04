//! Pictures attached to a message: dragged or pasted image paths, and the tags in the input.

use triton_code::images::{image_paths, image_tag, tag_before, tagged_numbers};

use crate::temp_dir;

#[test]
fn a_pasted_text_of_image_files_gives_their_paths() {
    let folder = temp_dir("images-paths");
    let (shot, spaced, notes) = (folder.join("shot.PNG"), folder.join("my shot.jpg"), folder.join("notes.txt"));
    for file in [&shot, &spaced, &notes] {
        std::fs::write(file, b"x").expect("a file");
    }
    let (shot_text, spaced_text) = (shot.to_string_lossy().into_owned(), spaced.to_string_lossy().into_owned());
    assert_eq!(image_paths(&format!(" {shot_text}\n")), vec![shot.clone()]);
    assert_eq!(image_paths(&format!("'{spaced_text}'")), vec![spaced.clone()]);
    assert_eq!(image_paths(&format!("\"{spaced_text}\"")), vec![spaced.clone()]);
    if !cfg!(windows) {
        assert_eq!(image_paths(&spaced_text.replace(' ', "\\ ")), vec![spaced.clone()]);
        assert_eq!(image_paths(&format!("{shot_text} {}", spaced_text.replace(' ', "\\ "))), [shot.clone(), spaced.clone()]);
    }
    assert_eq!(image_paths(&format!("{shot_text} \"{spaced_text}\"")), [shot.clone(), spaced]);
    assert_eq!(image_paths(&format!("file://{shot_text}")), vec![shot.clone()]);
}

#[test]
fn other_text_gives_no_paths() {
    let folder = temp_dir("images-none");
    let notes = folder.join("notes.txt");
    std::fs::write(&notes, b"x").expect("a file");
    let missing = folder.join("gone.png");
    assert!(image_paths(&notes.to_string_lossy()).is_empty());
    assert!(image_paths(&missing.to_string_lossy()).is_empty());
    assert!(image_paths("what is in this picture?").is_empty());
    assert!(image_paths("").is_empty());
}

#[test]
fn tags_are_numbered_found_and_removed_whole() {
    assert_eq!(image_tag(2), "[Image #2]");
    assert_eq!(tagged_numbers("[Image #1] and [Image #3] but not [Image #x] or [Image #2"), [1, 3]);
    let chars: Vec<char> = "look [Image #12]".chars().collect();
    assert_eq!(tag_before(&chars, chars.len()), 11);
    assert_eq!(tag_before(&chars, chars.len() + 5), 11);
    assert_eq!(tag_before(&chars, chars.len() - 1), 0);
    assert_eq!(tag_before(&"x]".chars().collect::<Vec<_>>(), 2), 0);
}
