//! The terminal is told when a long turn ends or a question waits.

use serde_json::json;
use triton_code::notify::{Notify, notify_codes, notify_setting};
use triton_code::tui::View;

use crate::temp_dir;
use crate::tui::{ctx, rig_view};

#[test]
fn the_setting_is_on_bell_or_off_and_on_when_it_is_missing_or_unknown() {
    assert_eq!(Notify::from_setting(None), Notify::On);
    assert_eq!(Notify::from_setting(Some("bell")), Notify::Bell);
    assert_eq!(Notify::from_setting(Some("off")), Notify::Off);
    assert_eq!(Notify::from_setting(Some("loud")), Notify::On);
    assert_eq!((Notify::from_word("bell"), Notify::from_word("x")), (Some(Notify::Bell), None));
    assert_eq!(Notify::Bell.word(), "bell");
    let home = temp_dir("notify-setting");
    assert_eq!(notify_setting(&home), Notify::On);
    std::fs::write(home.join("triton.json"), r#"{ "notify": "off" }"#).unwrap();
    assert_eq!(notify_setting(&home), Notify::Off);
}

#[test]
fn on_writes_a_desktop_notification_and_a_bell_bell_only_the_bell_off_nothing() {
    assert_eq!(notify_codes(Notify::On, "Triton Code: done"), "\u{1b}]9;Triton Code: done\u{7}\u{7}");
    assert_eq!(notify_codes(Notify::Bell, "Triton Code: done"), "\u{7}");
    assert_eq!(notify_codes(Notify::Off, "Triton Code: done"), "");
    // A code inside the text cannot end the notification early or start another.
    assert_eq!(notify_codes(Notify::On, "a\u{7}b\u{1b}]c\nd"), "\u{1b}]9;ab]c d\u{7}\u{7}");
}

#[test]
fn a_turn_that_ran_ten_seconds_or_more_tells_the_terminal_when_it_ends() {
    let mut rig = rig_view("notify-long", View::Scrollback);
    rig.start_turn();
    assert!(!rig.tui.draw(&rig.session, &ctx(rig.now), 40).contains("\u{1b}]9;"));
    rig.now += 12_000;
    rig.notice("turn/completed", json!({ "turn": { "id": "u1", "status": "completed" } }));
    let drawn = rig.tui.draw(&rig.session, &ctx(rig.now), 40);
    assert!(drawn.contains("\u{1b}]9;Triton Code: the agent is done (12s)\u{7}\u{7}"), "{drawn:?}");
    assert!(!rig.tui.draw(&rig.session, &ctx(rig.now), 40).contains('\u{7}'), "once");
}

#[test]
fn a_short_turn_ends_without_a_word() {
    let mut rig = rig_view("notify-short", View::Scrollback);
    rig.start_turn();
    rig.tui.draw(&rig.session, &ctx(rig.now), 40);
    rig.now += 3_000;
    rig.notice("turn/completed", json!({ "turn": { "id": "u1", "status": "completed" } }));
    assert!(!rig.tui.draw(&rig.session, &ctx(rig.now), 40).contains('\u{7}'));
}

#[test]
fn a_question_tells_the_terminal_once_unless_the_window_has_focus() {
    let mut rig = rig_view("notify-ask", View::Scrollback);
    rig.start_turn();
    rig.tui.draw(&rig.session, &ctx(rig.now), 40);
    rig.ask();
    let drawn = rig.tui.draw(&rig.session, &ctx(rig.now), 40);
    assert!(drawn.contains("\u{1b}]9;Triton Code: a question waits for your answer\u{7}"), "{drawn:?}");
    assert!(!rig.tui.draw(&rig.session, &ctx(rig.now), 40).contains('\u{7}'), "once");
    for (focus, told) in [(true, false), (false, true)] {
        let mut rig = rig_view("notify-focus", View::Scrollback);
        rig.tui.focus(true);
        rig.tui.focus(focus);
        rig.start_turn();
        rig.tui.draw(&rig.session, &ctx(rig.now), 40);
        rig.ask();
        assert_eq!(rig.tui.draw(&rig.session, &ctx(rig.now), 40).contains('\u{7}'), told, "focus {focus}");
    }
}

#[test]
fn the_notify_setting_off_keeps_the_terminal_quiet() {
    let mut rig = rig_view("notify-off", View::Scrollback);
    rig.kind("/notify off");
    rig.press(triton_code::editor::Press::Return);
    assert!(crate::session::said(&rig.session).contains("notify: off"));
    rig.start_turn();
    rig.tui.draw(&rig.session, &ctx(rig.now), 40);
    rig.ask();
    assert!(!rig.tui.draw(&rig.session, &ctx(rig.now), 40).contains('\u{7}'));
}
