//! Going back to an earlier message: the files the agent changed are put back.

use std::fs;

use triton_code::rewind::{Change, Checkpoints, unapply};

use crate::temp_dir;

fn path_text(path: &std::path::Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

#[test]
fn a_changed_file_is_put_back_and_a_new_one_removed() {
    let root = temp_dir("rewind-put-back");
    let (old, new) = (root.join("a.txt"), root.join("sub/b.txt"));
    fs::write(&old, "one\n").expect("a file");
    let mut points = Checkpoints::default();
    points.open("t1", "change them", 3);
    points.before("t1", &old);
    points.before("t1", &new);
    fs::write(&old, "two\n").expect("a file");
    fs::create_dir_all(root.join("sub")).expect("a folder");
    fs::write(&new, "three\n").expect("a file");
    assert_eq!(points.files_from(0), 2);
    assert_eq!(points.restore(0), Ok(2));
    assert_eq!(path_text(&old).as_deref(), Some("one\n"));
    assert!(!new.exists());
}

#[test]
fn the_oldest_saved_content_wins_over_later_turns() {
    let root = temp_dir("rewind-oldest");
    let file = root.join("a.txt");
    let mut points = Checkpoints::default();
    points.open("t1", "make it", 1);
    points.before("t1", &file);
    fs::write(&file, "one\n").expect("a file");
    points.before("t1", &file);
    fs::write(&file, "one and a half\n").expect("a file");
    points.open("t2", "change it", 5);
    points.before("t2", &file);
    fs::write(&file, "two\n").expect("a file");
    assert_eq!(points.restore(1), Ok(1));
    assert_eq!(path_text(&file).as_deref(), Some("one and a half\n"));
    fs::write(&file, "two\n").expect("a file");
    assert_eq!(points.restore(0), Ok(1));
    assert!(!file.exists());
}

#[test]
fn turns_are_found_cut_and_counted() {
    let mut points = Checkpoints::default();
    points.open("t1", "first", 1);
    points.open("t2", "second", 4);
    points.open("t3", "third", 9);
    assert_eq!(points.index_of("t2"), Some(1));
    assert_eq!(points.index_of("t9"), None);
    points.cut(1);
    assert_eq!(points.list.len(), 1);
    assert_eq!(points.list[0].said, "first");
    assert_eq!(points.list[0].row, 1);
}

#[test]
fn a_turn_from_before_a_resume_has_no_known_files() {
    let mut points = Checkpoints::default();
    points.open_unknown("t1", "earlier", 2);
    points.open("t2", "now", 6);
    assert!(!points.list[0].known);
    assert!(points.list[1].known);
    assert!(!points.code_known(0));
    assert!(points.code_known(1));
}

#[test]
fn a_snapshot_taken_after_the_write_is_mended_from_the_diff() {
    let root = temp_dir("rewind-late");
    let (file, made) = (root.join("a.txt"), root.join("new.txt"));
    fs::write(&file, "one\ntwo\nthree\n").expect("a file");
    fs::write(&made, "fresh\n").expect("a file");
    let mut points = Checkpoints::default();
    points.open("t1", "edit", 1);
    fs::write(&file, "one\n2\nthree\n").expect("a file");
    points.before("t1", &file);
    points.before("t1", &made);
    points.settle("t1", &Change { path: file.clone(), kind: "update".into(), diff: "@@ -1,3 +1,3 @@\n one\n-two\n+2\n three\n".into() });
    points.settle("t1", &Change { path: made.clone(), kind: "add".into(), diff: "fresh\n".into() });
    assert_eq!(points.restore(0), Ok(2));
    assert_eq!(path_text(&file).as_deref(), Some("one\ntwo\nthree\n"));
    assert!(!made.exists());
}

#[test]
fn a_snapshot_taken_in_time_is_kept() {
    let root = temp_dir("rewind-in-time");
    let file = root.join("a.txt");
    fs::write(&file, "one\n").expect("a file");
    let mut points = Checkpoints::default();
    points.open("t1", "edit", 1);
    points.before("t1", &file);
    fs::write(&file, "two\n").expect("a file");
    points.settle("t1", &Change { path: file.clone(), kind: "update".into(), diff: "@@ -1 +1 @@\n-one\n+two\n".into() });
    assert_eq!(points.restore(0), Ok(1));
    assert_eq!(path_text(&file).as_deref(), Some("one\n"));
}

#[test]
fn a_deleted_file_comes_back_from_its_diff() {
    let root = temp_dir("rewind-deleted");
    let file = root.join("gone.txt");
    let mut points = Checkpoints::default();
    points.open("t1", "delete", 1);
    points.before("t1", &file);
    points.settle("t1", &Change { path: file.clone(), kind: "delete".into(), diff: "was here\n".into() });
    assert_eq!(points.restore(0), Ok(1));
    assert_eq!(path_text(&file).as_deref(), Some("was here\n"));
}

#[test]
fn a_diff_is_undone_hunk_by_hunk() {
    let now = "a\nB\nc\nd\ne\nf\nG\nh\n";
    let diff = "@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n@@ -6,3 +6,4 @@\n f\n-g\n+G\n h\n+i\n";
    assert_eq!(unapply(&format!("{now}i\n"), diff).as_deref(), Some("a\nb\nc\nd\ne\nf\ng\nh\n"));
    assert_eq!(unapply("one\n", "@@ -1 +1 @@\n-one\n+two\n"), None);
    assert_eq!(unapply("x\ny\n", "@@ -1,0 +2 @@\n+y\n").as_deref(), Some("x\n"));
    assert_eq!(unapply("two", "@@ -1 +1 @@\n-one\n\\ No newline at end of file\n+two\n\\ No newline at end of file\n").as_deref(), Some("one"));
    assert_eq!(unapply("one\n", ""), None);
    assert_eq!(unapply("one\n", "Binary files a and b differ\n"), None);
}

#[test]
fn a_second_change_in_the_same_turn_does_not_overwrite_the_settled_snapshot() {
    let root = temp_dir("rewind-same-turn");
    let (created, edited) = (root.join("tmp.txt"), root.join("edit.txt"));
    fs::write(&edited, "v0\n").expect("a file");
    let mut points = Checkpoints::default();
    points.open("t1", "churn", 1);
    points.before("t1", &created);
    fs::write(&created, "temp\n").expect("a file");
    points.settle("t1", &Change { path: created.clone(), kind: "add".into(), diff: "temp\n".into() });
    fs::remove_file(&created).expect("removed");
    points.settle("t1", &Change { path: created.clone(), kind: "delete".into(), diff: "temp\n".into() });
    points.before("t1", &edited);
    fs::write(&edited, "v1\n").expect("a file");
    points.settle("t1", &Change { path: edited.clone(), kind: "update".into(), diff: "@@ -1 +1 @@\n-v0\n+v1\n".into() });
    fs::write(&edited, "v0\n").expect("a file");
    points.settle("t1", &Change { path: edited.clone(), kind: "update".into(), diff: "@@ -1 +1 @@\n-v1\n+v0\n".into() });
    assert_eq!(points.restore(0), Ok(2));
    assert!(!created.exists());
    assert_eq!(path_text(&edited).as_deref(), Some("v0\n"));
}

#[test]
fn a_late_snapshot_of_a_moved_file_is_rebuilt_from_its_new_place() {
    let root = temp_dir("rewind-moved");
    let (old, moved, pure_old, pure_new) = (root.join("old.txt"), root.join("new.txt"), root.join("p1.txt"), root.join("p2.txt"));
    fs::write(&moved, "two\n").expect("a file");
    fs::write(&pure_new, "same\n").expect("a file");
    let mut points = Checkpoints::default();
    points.open("t1", "move", 1);
    points.before("t1", &old);
    points.before("t1", &moved);
    points.before("t1", &pure_old);
    points.before("t1", &pure_new);
    let update = Change { path: old.clone(), kind: "update".into(), diff: "@@ -1 +1 @@\n-one\n+two\n".into() };
    points.settle_moved("t1", &update, Some(&moved));
    points.settle_moved("t1", &Change { path: moved.clone(), kind: "add".into(), diff: String::new() }, None);
    points.settle_moved("t1", &Change { path: pure_old.clone(), kind: "update".into(), diff: String::new() }, Some(&pure_new));
    points.settle_moved("t1", &Change { path: pure_new.clone(), kind: "add".into(), diff: String::new() }, None);
    assert_eq!(points.restore(0), Ok(4));
    assert_eq!((path_text(&old).as_deref(), moved.exists()), (Some("one\n"), false));
    assert_eq!((path_text(&pure_old).as_deref(), pure_new.exists()), (Some("same\n"), false));
}
