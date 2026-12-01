//! Opening an agent in the live interface: the row above the message box, the
//! agent's chat, what the keys do there, and the way back.

use serde_json::{Value, json};
use triton_code::args::Mode;
use triton_code::editor::{Key, Press};
use triton_code::protocol::Incoming;
use triton_code::tui::View;

use crate::tui::{Rig, rig_view};

impl Rig {
    /// The screen's rows as one text.
    fn text(&mut self) -> String {
        self.screen().1.join("\n")
    }

    /// Down to the row of agents, then Return: the first agent's chat opens.
    fn open_first(&mut self) {
        self.press(Press::Down);
        self.press(Press::Return);
    }

    fn requests_since(&self, at: usize) -> Vec<(String, Value)> {
        self.link.requests[at..].to_vec()
    }

    fn lead_says(&mut self) {
        self.session.log.note("only the lead says this", None, false);
    }
}

/// A full screen on which the teammate ada works.
fn with_ada(name: &str) -> Rig {
    let mut rig = rig_view(name, View::Fullscreen);
    rig.lead_says();
    rig.teammate();
    rig
}

fn opened(name: &str) -> Rig {
    let mut rig = with_ada(name);
    rig.screen();
    rig.open_first();
    rig
}

#[test]
fn the_row_of_agents_stands_above_the_message_box_once_there_is_one() {
    let mut rig = rig_view("view-row", View::Fullscreen);
    assert!(!rig.text().contains("[main]"));
    rig.teammate();
    let rows = rig.screen().1;
    let row = rig.row_of("[main]   ada: working");
    assert!(rows[row + 1].starts_with('─') && rows[row + 2].starts_with('ψ'), "{rows:?}");
}

#[test]
fn down_then_return_opens_an_agent_and_escape_goes_back_without_stopping_it() {
    let mut rig = opened("view-open");
    let text = rig.text();
    assert!(text.contains("Task: read the tests") && !text.contains("only the lead"), "{text}");
    assert!(text.contains("─ to ada ─") && text.contains("[ada: working]"), "{text}");
    assert!(text.contains("esc goes back · ctrl+c stops ada"), "{text}");
    let before = rig.link.requests.len();
    rig.press(Press::Escape);
    let text = rig.text();
    assert!(text.contains("only the lead") && !text.contains("to ada"), "{text}");
    assert_eq!(rig.link.requests.len(), before, "nothing was stopped");
}

#[test]
fn the_arrows_choose_in_the_row_and_up_or_escape_leaves_it() {
    let mut rig = with_ada("view-choose");
    rig.press(Press::Down);
    assert!(rig.text().contains("▸ ada: working"), "{}", rig.text());
    rig.press(Press::Left);
    assert!(rig.text().contains("▸ [main]"), "{}", rig.text());
    rig.press(Press::Up);
    assert!(!rig.text().contains('▸'), "{}", rig.text());
    rig.press(Press::Down);
    rig.press(Press::Escape);
    assert!(!rig.text().contains('▸'));
    // Another key leaves the row and does what it does.
    rig.press(Press::Down);
    rig.press(Press::Char('x'));
    assert!(!rig.text().contains('▸') && rig.tui.editor.text() == "x");
}

#[test]
fn down_goes_through_the_history_first() {
    let mut rig = with_ada("view-history");
    rig.kind("earlier");
    rig.press(Press::Return);
    rig.press(Press::Up);
    assert_eq!(rig.tui.editor.text(), "earlier");
    rig.press(Press::Down);
    assert!(!rig.text().contains('▸') && rig.tui.editor.text().is_empty());
    rig.press(Press::Down);
    assert!(rig.text().contains('▸'));
}

#[test]
fn a_click_on_a_name_opens_that_chat() {
    let mut rig = with_ada("view-click");
    let row = rig.row_of("[main]   ada");
    rig.click(row, 12);
    assert!(rig.text().contains("Task: read the tests"), "{}", rig.text());
    let row = rig.row_of("main   [ada");
    rig.click(row, 3);
    assert!(rig.text().contains("only the lead"), "{}", rig.text());
}

#[test]
fn what_is_typed_in_an_agent_s_chat_goes_to_that_agent() {
    let mut rig = opened("view-send");
    let before = rig.link.requests.len();
    rig.kind("and the docs");
    rig.press(Press::Return);
    let sent = rig.requests_since(before);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!((sent[0].1["threadId"].as_str(), sent[0].1["input"][0]["text"].as_str()), (Some("m1"), Some("and the docs")));
    assert!(rig.text().contains("and the docs"));
    rig.press(Press::Escape);
    assert!(!rig.text().contains("and the docs"), "{}", rig.text());
}

#[test]
fn every_chat_keeps_what_is_being_typed_in_it() {
    let mut rig = with_ada("view-drafts");
    rig.kind("for main");
    rig.open_first();
    assert_eq!(rig.tui.editor.text(), "");
    rig.kind("for ada");
    rig.press(Press::Escape);
    assert_eq!(rig.tui.editor.text(), "for main");
    rig.open_first();
    assert_eq!(rig.tui.editor.text(), "for ada");
}

#[test]
fn ctrl_c_clears_what_is_typed_then_stops_only_that_agent() {
    let mut rig = opened("view-stop");
    rig.kind("never mind");
    let before = rig.link.requests.len();
    rig.key(Key::ctrl('c'));
    assert!(rig.tui.editor.text().is_empty() && rig.link.requests.len() == before);
    rig.key(Key::ctrl('c'));
    let sent = rig.requests_since(before);
    assert_eq!((sent.len(), sent[0].0.as_str(), sent[0].1["threadId"].as_str()), (1, "turn/interrupt", Some("m1")));
    rig.notice("turn/completed", json!({ "threadId": "m1", "turn": { "id": "m1-u", "status": "interrupted" } }));
    assert!(rig.text().contains("[ada: idle]") && !rig.text().contains("ctrl+c stops"), "{}", rig.text());
    rig.key(Key::ctrl('c'));
    assert!(!rig.session.done);
    rig.key(Key::ctrl('c'));
    assert!(rig.session.done);
}

#[test]
fn a_command_typed_in_an_agent_s_chat_runs_in_the_main_one() {
    let mut rig = opened("view-command");
    rig.kind("/mode edits");
    rig.press(Press::Return);
    assert_eq!(rig.session.mode, Mode::Edits);
    assert!(rig.text().contains("only the lead"), "{}", rig.text());
}

#[test]
fn a_command_that_starts_a_turn_is_not_told_to_the_agent() {
    let mut rig = opened("view-command-turn");
    let before = rig.link.requests.len();
    rig.kind("/agent general count the files");
    rig.press(Press::Return);
    let sent = rig.requests_since(before);
    assert!(sent.iter().all(|(_, params)| params["threadId"] != "m1"), "{sent:?}");
    assert!(rig.text().contains("only the lead"), "{}", rig.text());
}

#[test]
fn copy_typed_in_an_agent_s_chat_takes_that_chat_s_answer() {
    let mut rig = opened("view-copy");
    rig.notice("item/completed", json!({ "threadId": "m1", "item": { "type": "agentMessage", "id": "a1", "text": "All pass." } }));
    rig.kind("/copy");
    rig.press(Press::Return);
    assert!(rig.session.effects.contains(&triton_code::session::Effect::Copy("All pass.".to_string())), "{:?}", rig.session.effects);
    assert!(rig.text().contains("Task: read the tests"), "the chat stays open");
}

#[test]
fn an_agent_that_goes_away_takes_its_chat_along() {
    let mut rig = opened("view-gone");
    rig.session.line(&mut rig.link, "/team stop ada");
    let text = rig.text();
    assert!(text.contains("Stopped ada.") && !text.contains("[main]"), "{text}");
}

#[test]
fn team_with_a_name_opens_that_chat() {
    let mut rig = with_ada("view-team");
    rig.screen();
    rig.session.line(&mut rig.link, "/team ada");
    let Some(triton_code::session::Effect::Watch(id)) = rig.session.effects.pop() else { panic!("{:?}", rig.session.effects) };
    rig.tui.open_chat(Some(id), &rig.session);
    assert!(rig.text().contains("Task: read the tests"), "{}", rig.text());
}

#[test]
fn a_question_is_answered_over_any_chat() {
    let mut rig = opened("view-question");
    let params = json!({ "threadId": "m1", "itemId": "c1", "command": "/bin/zsh -lc 'touch a'", "availableDecisions": ["accept", "cancel"] });
    rig.session.incoming(&mut rig.link, Incoming::Ask { id: json!(70), method: "item/commandExecution/requestApproval".to_string(), params });
    assert!(rig.text().contains("agent ada"), "{}", rig.text());
    rig.now += 1_000;
    rig.press(Press::Return);
    assert_eq!(rig.link.replies.last(), Some(&(json!(70), json!({ "decision": "accept" }))));
    assert!(rig.text().contains("─ to ada ─"), "{}", rig.text());
}

#[test]
fn the_question_about_a_plan_comes_with_the_main_chat() {
    let mut rig = with_ada("view-plan");
    rig.session.mode = Mode::Plan;
    rig.start_turn();
    rig.open_first();
    rig.notice(
        "item/completed",
        json!({ "threadId": "t1", "item": { "type": "plan", "id": "p1", "text": "Read the tests, fix the parser, then run all of the tests again." } }),
    );
    rig.notice("turn/completed", json!({ "threadId": "t1", "turn": { "id": "u1", "status": "completed" } }));
    let text = rig.text();
    assert!(rig.session.asking().is_some() && text.contains("▌ go"), "the main chat: {text}");
    assert!(!text.contains("Task: read the tests"), "{text}");
}

#[test]
fn ctrl_o_shows_the_open_chat_in_full() {
    let mut rig = opened("view-full");
    rig.screen();
    rig.key(Key::ctrl('o'));
    let text = rig.text();
    assert!(text.contains("Agent ada · q closes") && text.contains("Task: read the tests") && !text.contains("only the lead"), "{text}");
    rig.press(Press::Char('q'));
    assert!(rig.text().contains("─ to ada ─"), "{}", rig.text());
}

#[test]
fn in_scrollback_an_agent_s_chat_takes_a_screen_of_its_own_with_the_mouse() {
    let mut rig = rig_view("view-scrollback", View::Scrollback);
    rig.teammate();
    rig.screen();
    assert!(!rig.tui.owns_screen());
    rig.open_first();
    let (written, rows) = rig.screen();
    assert!(written.starts_with("\u{1b}[?1049h\u{1b}[?1000h") && rig.tui.owns_screen(), "{written:?}");
    assert!(rows.iter().any(|row| row.contains("Task: read the tests")), "{rows:?}");
    let row = rig.row_of("main   [ada");
    rig.click(row, 3);
    let written = rig.screen().0;
    assert!(written.starts_with("\u{1b}[?1006l") && written.contains("\u{1b}[?1049l") && !rig.tui.owns_screen(), "{written:?}");
    rig.open_first();
    rig.screen();
    let closing = rig.tui.close(&rig.session, &crate::tui::ctx(rig.now));
    assert!(closing.contains("\u{1b}[?1049l"), "{closing:?}");
}

#[test]
fn in_scrollback_a_chat_that_is_opened_again_is_drawn_in_full() {
    let mut rig = rig_view("view-scrollback-again", View::Scrollback);
    rig.teammate();
    rig.screen();
    rig.open_first();
    let first = rig.screen().0;
    rig.press(Press::Escape);
    rig.screen();
    rig.open_first();
    let again = rig.screen().0;
    // The terminal gives an empty screen each time, so every row is written again.
    let rows = |written: &str| (written.matches("Task: read the tests").count(), written.matches("─ to ada ─").count(), written.matches('ψ').count());
    assert_eq!(rows(&again), rows(&first), "{again:?}");
    assert_eq!(rows(&again), (1, 1, 1), "{again:?}");
}
