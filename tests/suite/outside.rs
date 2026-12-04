//! Ctrl+G: writing the message in the person's own text editor.

use triton_code::editor::{Edit, Editor, Key};
use triton_code::env::Env;
use triton_code::outside::{edit_outside, editor_command, split_command, without_last_newline};
use triton_code::tui::View;

use crate::session::said;
use crate::temp_dir;
use crate::tui::rig_view;

#[test]
fn the_editor_is_visual_then_editor_then_vi_or_notepad() {
    let both = Env::of(&[("VISUAL", "nano"), ("EDITOR", "vim")]);
    assert_eq!(editor_command(&both, false), "nano");
    assert_eq!(editor_command(&Env::of(&[("VISUAL", ""), ("EDITOR", "code --wait")]), false), "code --wait");
    assert_eq!(editor_command(&Env::of(&[("VISUAL", "   "), ("EDITOR", "code --wait")]), false), "code --wait");
    assert_eq!(editor_command(&Env::of(&[("VISUAL", "  "), ("EDITOR", "\t")]), true), "notepad");
    assert_eq!(editor_command(&Env::of(&[]), false), "vi");
    assert_eq!(editor_command(&Env::of(&[]), true), "notepad");
}

#[test]
fn editor_commands_keep_quoted_paths_with_spaces_whole() {
    assert_eq!(split_command(r#""C:\Program Files\Code\code.exe" --wait"#, true), [r"C:\Program Files\Code\code.exe", "--wait"]);
    assert_eq!(split_command("'/Applications/Sublime Text.app/subl' -w", false), ["/Applications/Sublime Text.app/subl", "-w"]);
}

#[test]
fn one_last_line_break_is_taken_off() {
    assert_eq!(without_last_newline("hi\n"), "hi");
    assert_eq!(without_last_newline("hi\r\n"), "hi");
    assert_eq!(without_last_newline("a\nb\n\n"), "a\nb\n");
    assert_eq!(without_last_newline("hi"), "hi");
}

#[test]
fn ctrl_g_asks_for_the_editor() {
    assert_eq!(Editor::default().apply_key(Key::ctrl('g')), Edit::Outside);
}

#[test]
fn an_editor_that_cannot_start_leaves_the_text_and_says_why() {
    let home = temp_dir("outside-missing");
    let env = Env::of(&[("EDITOR", "no-such-editor-for-triton")]);
    let failed = edit_outside(&home, "kept", &env, false).expect_err("it cannot start");
    assert!(failed.starts_with("Could not start the editor no-such-editor-for-triton"), "{failed}");
    assert_eq!(std::fs::read_dir(&home).map(|dir| dir.count()).unwrap_or(0), 0, "the file is removed");
}

#[cfg(unix)]
#[test]
fn the_editor_s_text_comes_back_and_the_file_is_removed() {
    let home = temp_dir("outside-ok");
    let script = home.join("fake-editor.sh");
    std::fs::write(&script, "#!/bin/sh\ncat \"$1\" > \"$1.seen\"\nprintf 'new text\\n' > \"$1\"\n").expect("a script");
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("runnable");
    let env = Env::of(&[("VISUAL", &script.to_string_lossy())]);
    assert_eq!(edit_outside(&home, "old text", &env, false), Ok("new text".to_string()));
    let seen: Vec<_> = std::fs::read_dir(&home)
        .expect("the home")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.to_string_lossy().ends_with(".seen"))
        .collect();
    assert_eq!(std::fs::read_to_string(&seen[0]).expect("what the editor saw"), "old text");
    let left: Vec<_> =
        std::fs::read_dir(&home).expect("the home").filter_map(Result::ok).filter(|entry| entry.path().extension().is_some_and(|ext| ext == "md")).collect();
    assert!(left.is_empty(), "the file is removed");
}

#[cfg(unix)]
#[test]
fn an_editor_that_fails_leaves_the_text() {
    let home = temp_dir("outside-fails");
    let failed = edit_outside(&home, "kept", &Env::of(&[("EDITOR", "false")]), false).expect_err("it failed");
    assert!(failed.starts_with("The editor false ended with an error"), "{failed}");
}

#[test]
fn in_the_interface_ctrl_g_hands_over_the_text_and_the_answer_fills_the_input() {
    let mut rig = rig_view("outside-tui", View::Scrollback);
    rig.kind("draft");
    rig.key(Key::ctrl('g'));
    assert_eq!(rig.tui.take_outside(), Some("draft".to_string()));
    assert_eq!(rig.tui.take_outside(), None);
    rig.tui.outside_done(Ok("from the editor".to_string()), &mut rig.session);
    assert_eq!((rig.tui.editor.text(), rig.tui.editor.cursor), ("from the editor".to_string(), 15));
    rig.tui.outside_done(Err("The editor vi ended with an error".to_string()), &mut rig.session);
    assert_eq!(rig.tui.editor.text(), "from the editor");
    assert!(said(&rig.session).contains("The editor vi ended with an error"));
    assert_eq!(rig.link.requests.len(), 2, "nothing was sent");
}

#[test]
fn full_screen_is_left_for_the_editor_and_taken_again_after() {
    let mut rig = rig_view("outside-full", View::Fullscreen);
    rig.tui.draw(&rig.session, &crate::tui::ctx(rig.now), 30);
    let left = rig.tui.suspend();
    assert!(left.contains("\u{1b}[?1049l") && left.contains("\u{1b}[?1000l"), "{left:?}");
    rig.tui.resume();
    let back = rig.tui.draw(&rig.session, &crate::tui::ctx(rig.now), 30);
    assert!(back.contains("\u{1b}[?1049h") && back.contains("\u{1b}[?1000h"), "{back:?}");
}
