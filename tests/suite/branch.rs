//! Reading the git branch from git's own files.

use std::fs;

use triton_code::branch::git_branch;

use crate::temp_dir;

#[test]
fn the_branch_is_read_from_head_in_this_folder_or_a_parent() {
    let root = temp_dir("branch");
    assert_eq!(git_branch(&root), "");
    fs::create_dir_all(root.join(".git")).expect("a folder");
    fs::write(root.join(".git/HEAD"), "ref: refs/heads/feature/tide\n").expect("a file");
    fs::create_dir_all(root.join("a/b")).expect("a folder");
    assert_eq!(git_branch(&root.join("a/b")), "feature/tide");
    fs::write(root.join(".git/HEAD"), "0123456789abcdef\n").expect("a file");
    assert_eq!(git_branch(&root), "0123456");
}

#[test]
fn a_worktree_s_git_file_names_the_folder_that_holds_head() {
    let root = temp_dir("branch-worktree");
    fs::create_dir_all(root.join("real")).expect("a folder");
    fs::write(root.join("real/HEAD"), "ref: refs/heads/side\n").expect("a file");
    fs::create_dir_all(root.join("tree")).expect("a folder");
    fs::write(root.join("tree/.git"), "gitdir: ../real\n").expect("a file");
    assert_eq!(git_branch(&root.join("tree")), "side");
}
