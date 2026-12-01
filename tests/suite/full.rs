//! The full-screen view, the detail view over it, and the mouse.

use serde_json::json;
use triton_code::dock::Spot;
use triton_code::editor::{Key, Press};
use triton_code::pointer::Mouse;
use triton_code::session::Effect;
use triton_code::theme::strip_ansi;
use triton_code::transcript::{Collapse, Item};
use triton_code::tui::{Tui, View};

use crate::tui::{Rig, ctx, rig_view};

const HEIGHT: usize = 16;

impl Rig {
    /// Draw a screen 60 columns wide and 16 rows high; the codes written and the rows shown.
    pub(crate) fn screen(&mut self) -> (String, Vec<String>) {
        let written = self.tui.draw(&self.session, &ctx(self.now), HEIGHT);
        (written, self.tui.on_screen().iter().map(|row| strip_ansi(row)).collect())
    }

    pub(crate) fn mouse(&mut self, mouse: Mouse, row: usize, col: usize) {
        self.now += 1_000;
        self.tui.mouse(mouse, Spot { row, col }, &mut self.session, &mut self.link, self.now);
    }

    pub(crate) fn click(&mut self, row: usize, col: usize) {
        self.mouse(Mouse::Down, row, col);
        self.tui.mouse(Mouse::Up, Spot { row, col }, &mut self.session, &mut self.link, self.now);
    }

    /// Thirty notes, so the conversation is taller than the screen.
    fn fill(&mut self) {
        (0..30).for_each(|line| self.session.log.note(&format!("line {line}"), None, false));
    }

    pub(crate) fn row_of(&mut self, text: &str) -> usize {
        self.screen().1.iter().position(|row| row.contains(text)).unwrap_or_else(|| panic!("no row with {text}"))
    }
}

#[test]
fn the_own_screen_asks_again_for_the_enhanced_key_codes() {
    let mut rig = rig_view("full-keys", View::Fullscreen);
    rig.tui = Tui::new(&rig.home, "/work", View::Fullscreen, true);
    let written = rig.screen().0;
    assert!(written.starts_with("\u{1b}[?1049h\u{1b}[>1u\u{1b}[?1000h"), "{written:?}");
    let closing = rig.tui.close(&rig.session, &ctx(rig.now));
    assert!(closing.ends_with("\u{1b}[<u\u{1b}[?1049l"), "{closing:?}");
}

#[test]
fn full_screen_takes_a_screen_of_its_own_and_gives_it_back() {
    let mut rig = rig_view("full-own", View::Fullscreen);
    let (written, rows) = rig.screen();
    assert!(written.starts_with("\u{1b}[?1049h\u{1b}[?1000h\u{1b}[?1002h\u{1b}[?1006h"));
    assert_eq!((rows.len(), rig.tui.collapse()), (HEIGHT, Collapse::All));
    assert!(rows[0].contains("Triton Code") || rows[1].contains("Triton Code"), "{rows:?}");
    assert!(rows[HEIGHT - 4].starts_with("ψ") && rows[HEIGHT - 2].contains("api-glm-5.3"), "{rows:?}");
    assert_eq!(rig.screen().0, "", "nothing changed, nothing is written");
    let closing = rig.tui.close(&rig.session, &ctx(rig.now));
    assert!(closing.ends_with("\u{1b}[?1006l\u{1b}[?1002l\u{1b}[?1000l\u{1b}[?25h\u{1b}[?1049l"));
}

#[test]
fn page_keys_and_the_wheel_scroll_and_ctrl_end_goes_back_to_the_end() {
    let mut rig = rig_view("full-scroll", View::Fullscreen);
    rig.fill();
    let last = rig.row_of("line 29");
    rig.press(Press::PageUp);
    let rows = rig.screen().1;
    assert!(rows[last].contains("Back to the end") && !rows.iter().any(|row| row.contains("line 29")), "{rows:?}");
    rig.mouse(Mouse::Wheel(1), 0, 0);
    rig.mouse(Mouse::Wheel(1), 0, 0);
    assert_eq!(rig.row_of("line 29"), last, "the wheel reached the end, so the label is gone");
    rig.key(Key { ctrl: true, ..Key::plain(Press::Home) });
    assert!(rig.screen().1[0].contains("█"), "the first row is the header's");
    rig.click(last, 20);
    assert_eq!(rig.row_of("line 29"), last, "a click on the label goes to the end");
    rig.press(Press::PageUp);
    rig.key(Key { ctrl: true, ..Key::plain(Press::End) });
    assert_eq!(rig.row_of("line 29"), last);
}

#[test]
fn a_click_opens_a_group_places_the_cursor_and_picks_a_list_row() {
    let mut rig = rig_view("full-click", View::Fullscreen);
    rig.notice("turn/started", json!({ "turn": { "id": "u1" } }));
    let item = json!({ "type": "commandExecution", "id": "c1", "command": "/bin/zsh -lc 'ls -la'", "status": "completed", "commandActions": [], "aggregatedOutput": "a.txt\nb.txt\n", "exitCode": 0 });
    rig.notice("item/started", json!({ "item": item }));
    rig.notice("item/completed", json!({ "item": item }));
    rig.notice("turn/completed", json!({ "turn": { "id": "u1", "status": "completed", "items": [] } }));
    let group = rig.row_of("ran 1 command");
    rig.click(group, 4);
    assert!(rig.session.log.entries.iter().any(|entry| matches!(&entry.item, Item::Work(work) if work.open)));
    assert!(rig.screen().1.iter().any(|row| row.contains("b.txt")), "{:?}", rig.screen().1);
    rig.kind("hello");
    let input = rig.row_of("ψ hello");
    rig.click(input, 4);
    assert_eq!(rig.tui.editor.cursor, 2);
    rig.tui.editor.set_text("/mo");
    let row = rig.row_of("/model");
    rig.click(row, 3);
    assert_eq!(rig.tui.editor.text(), "/model");
}

#[test]
fn a_click_on_an_answer_gives_it() {
    let mut rig = rig_view("full-answer", View::Fullscreen);
    rig.notice("turn/started", json!({ "turn": { "id": "u1" } }));
    let params = json!({ "itemId": "c1", "command": "/bin/zsh -lc 'touch a'", "availableDecisions": ["accept", "cancel"] });
    rig.session
        .incoming(&mut rig.link, triton_code::protocol::Incoming::Ask { id: json!(9), method: "item/commandExecution/requestApproval".to_string(), params });
    let no = rig.row_of("2. No");
    rig.click(no, 5);
    assert_eq!(rig.link.replies.last(), Some(&(json!(9), json!({ "decision": "cancel" }))));
}

#[test]
fn a_drag_copies_what_it_covers_and_two_clicks_a_word() {
    let mut rig = rig_view("full-select", View::Fullscreen);
    rig.session.log.note("alpha beta gamma", None, false);
    let row = rig.row_of("alpha beta");
    let col = rig.screen().1[row].find("beta").unwrap();
    rig.mouse(Mouse::Down, row, col);
    rig.tui.mouse(Mouse::Drag, Spot { row, col: col + 9 }, &mut rig.session, &mut rig.link, rig.now);
    assert!(rig.tui.draw(&rig.session, &ctx(rig.now), HEIGHT).contains("\u{1b}[7m"), "the selection is shown in reverse");
    rig.tui.mouse(Mouse::Up, Spot { row, col: col + 9 }, &mut rig.session, &mut rig.link, rig.now);
    assert_eq!(rig.session.effects, [Effect::Copy("beta gamma".to_string())]);
    rig.session.effects.clear();
    rig.click(row, col);
    rig.tui.mouse(Mouse::Down, Spot { row, col }, &mut rig.session, &mut rig.link, rig.now + 100);
    rig.tui.mouse(Mouse::Up, Spot { row, col }, &mut rig.session, &mut rig.link, rig.now + 150);
    assert_eq!(rig.session.effects, [Effect::Copy("beta".to_string())]);
    rig.press(Press::Char('x'));
    assert!(!rig.tui.draw(&rig.session, &ctx(rig.now), HEIGHT).contains("\u{1b}[7m"), "a key drops the selection");
}

#[test]
fn ctrl_o_shows_everything_in_full_and_q_closes_it() {
    let mut rig = rig_view("full-detail", View::Fullscreen);
    rig.fill();
    rig.screen();
    rig.key(Key::ctrl('o'));
    let rows = rig.screen().1;
    assert!(rows[HEIGHT - 1].starts_with("  Everything in full") && rows[HEIGHT - 3].contains("line 29"), "{rows:?}");
    rig.kind("/line 7");
    assert!(rig.screen().1[HEIGHT - 1].contains("1 of 1"));
    rig.press(Press::Return);
    rig.kind("g");
    assert!(rig.screen().1[0].contains("█"));
    rig.mouse(Mouse::Wheel(1), 0, 0);
    assert!(!rig.screen().1[0].contains("█"), "the wheel scrolls the detail view");
    rig.kind("q");
    let rows = rig.screen().1;
    assert!(rows[HEIGHT - 4].starts_with("ψ") && rig.tui.editor.text().is_empty(), "{rows:?}");
}

#[test]
fn in_scrollback_the_detail_view_has_a_screen_of_its_own_and_the_mouse_does_nothing() {
    let mut rig = rig_view("full-scrollback", View::Scrollback);
    rig.screen();
    rig.click(0, 0);
    rig.key(Key::ctrl('o'));
    assert!(rig.screen().0.starts_with("\u{1b}[?1049h"));
    rig.key(Key::ctrl('o'));
    assert!(rig.screen().0.starts_with("\u{1b}[?25h\u{1b}[?1049l"));
}

#[test]
fn the_view_changes_while_running() {
    let mut rig = rig_view("full-switch", View::Scrollback);
    rig.screen();
    rig.tui.set_view(View::Fullscreen, &mut rig.session);
    let (written, rows) = rig.screen();
    assert!(written.contains("\u{1b}[?1049h") && rows.len() == HEIGHT);
    assert_eq!((rig.tui.view(), rig.session.log.collapse), (View::Fullscreen, Collapse::All));
    rig.session.log.note("said in full screen", None, false);
    rig.tui.set_view(View::Scrollback, &mut rig.session);
    let written = rig.screen().0;
    assert!(written.starts_with("\u{1b}[?1006l") && written.contains("\u{1b}[?1049l"), "the terminal's own screen is back");
    assert!(written.contains("said in full screen") && !written.contains("Triton Code"), "only what is new is printed under what was there");
    assert_eq!((View::from_setting(Some("default")), View::from_setting(None)), (View::Scrollback, View::Fullscreen));
}

#[test]
fn an_open_chat_shows_what_the_agent_does_as_it_happens() {
    let mut rig = rig_view("full-watch", View::Fullscreen);
    rig.teammate();
    rig.screen();
    rig.tui.open_chat(Some(rig.session.agents()[0].id), &rig.session);
    rig.row_of("Task: read the tests");
    rig.notice("item/completed", json!({ "threadId": "m1", "item": { "type": "agentMessage", "id": "a1", "text": "All pass." } }));
    rig.row_of("All pass.");
}

/// The command's first row and eleven more.
fn long_command() -> String {
    (1..=12).map(|number| format!("echo step{number}")).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_click_cannot_answer_a_question_that_has_just_appeared() {
    let mut rig = rig_view("full-click-guard", View::Fullscreen);
    rig.start_turn();
    rig.ask();
    let row = rig.row_of("1. Yes");
    rig.tui.mouse(Mouse::Down, Spot { row, col: 5 }, &mut rig.session, &mut rig.link, rig.now);
    rig.tui.mouse(Mouse::Up, Spot { row, col: 5 }, &mut rig.session, &mut rig.link, rig.now);
    assert!(rig.link.replies.is_empty(), "a click answered a question that had just appeared");
    rig.click(row, 5);
    assert_eq!(rig.link.replies.len(), 1);
}

#[test]
fn a_short_screen_keeps_what_is_asked_and_cuts_the_end_of_the_preview() {
    let mut rig = rig_view("full-short", View::Fullscreen);
    rig.start_turn();
    rig.ask_command(9, &long_command());
    let rows = rig.screen().1;
    for wanted in ["Run command", "echo step1", "more line", "Run this command?", "1. Yes", "2. No"] {
        assert!(rows.iter().any(|row| row.contains(wanted)), "{wanted}: {rows:#?}");
    }
}

#[test]
fn a_click_on_a_choice_picks_it_and_one_meant_for_a_question_that_is_gone_does_nothing() {
    let mut rig = rig_view("full-click-quiz", View::Fullscreen);
    rig.start_turn();
    rig.ask_command(9, "touch a");
    rig.ask_command(10, "rm a");
    let row = rig.row_of("1. Yes");
    rig.session.answer(&mut rig.link, 0);
    rig.click(row, 5);
    assert_eq!(rig.link.replies.len(), 1, "the frame on screen showed the first question");
    let row = rig.row_of("1. Yes");
    rig.click(row, 5);
    assert_eq!(rig.link.replies[1].0, json!(10));
    let option = |label: &str| json!({ "label": label, "description": "x" });
    let asked = json!({ "questions": [{ "header": "h", "question": "Which?", "options": [option("One"), option("Two")] }] });
    let params = json!({ "threadId": "t1", "turnId": "u1", "callId": "q1", "tool": "ask_user", "arguments": asked });
    rig.session.incoming(&mut rig.link, triton_code::protocol::Incoming::Ask { id: json!(60), method: "item/tool/call".to_string(), params });
    let row = rig.row_of("2. Two");
    rig.click(row, 5);
    assert!(rig.link.replies[2].1["contentItems"][0]["text"].as_str().is_some_and(|text| text.contains("Two")));
}
