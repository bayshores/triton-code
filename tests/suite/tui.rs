//! The live interface: keys in, session calls and drawn rows out.

use serde_json::{Value, json};
use triton_code::args::Mode;
use triton_code::config::Config;
use triton_code::editor::{Key, Press};
use triton_code::protocol::Incoming;
use triton_code::rows::Ctx;
use triton_code::session::{Session, Setup};
use triton_code::theme::{PLAIN, strip_ansi};
use triton_code::transcript::Collapse;
use triton_code::tui::{Tui, View};
use triton_code::words::own_words;

use crate::{FakeLink, temp_dir};

pub fn ctx(now: u64) -> Ctx<'static> {
    Ctx { theme: PLAIN, width: 60, cwd: Some("/work"), home: "/home/x", verbose: false, now, utc_offset: 0 }
}

pub struct Rig {
    pub home: std::path::PathBuf,
    pub tui: Tui,
    pub session: Session,
    pub link: FakeLink,
    pub now: u64,
}

/// An interface on a session whose conversation "t1" is open, drawn in the terminal's scrollback.
fn rig(name: &str) -> Rig {
    rig_view(name, View::Scrollback)
}

/// An interface on a session whose conversation "t1" is open.
pub fn rig_view(name: &str, view: View) -> Rig {
    let home = temp_dir(name);
    let cwd = temp_dir(&format!("{name}-cwd")).to_string_lossy().into_owned();
    let config = Config { home: home.clone(), base_url: "https://gateway.test".to_string(), model: "api-glm-5.3".to_string(), mode: Mode::Auto, effort: None };
    let setup =
        Setup { config, cwd: cwd.clone(), home: "/home/x".to_string(), utc_offset: 0, words: own_words(), live: true, team: true, collapse: Collapse::Looks };
    let (mut session, mut link) = (Session::new(setup), FakeLink::default());
    session.open(&mut link, "0.1.0", None, false);
    session.incoming(&mut link, Incoming::Answer { id: 2, outcome: Ok(json!({ "thread": { "id": "t1" } })) });
    session.log.collapse = if view == View::Fullscreen { Collapse::All } else { Collapse::Looks };
    Rig { tui: Tui::new(&home, &cwd, view, false), home, session, link, now: 10_000 }
}

impl Rig {
    pub fn key(&mut self, key: Key) {
        self.tui.key(key, &mut self.session, &mut self.link, self.now);
    }

    pub fn press(&mut self, press: Press) {
        self.key(Key::plain(press));
    }

    pub fn paste(&mut self, text: &str) {
        self.tui.paste(text, &mut self.session, self.now);
    }

    pub fn kind(&mut self, text: &str) {
        text.chars().for_each(|character| self.press(Press::Char(character)));
    }

    fn lines(&mut self) -> Vec<String> {
        self.tui.dock(&self.session, &ctx(self.now)).lines
    }

    pub fn notice(&mut self, method: &str, params: Value) {
        self.session.incoming(&mut self.link, Incoming::Notice { method: method.to_string(), params });
    }

    pub fn start_turn(&mut self) {
        self.kind("go");
        self.press(Press::Return);
        self.notice("turn/started", json!({ "turn": { "id": "u1" } }));
    }

    pub fn ask(&mut self) {
        self.ask_command(9, "touch a");
    }

    /// The engine asks to run `command`, as its request `id`.
    pub fn ask_command(&mut self, id: u64, command: &str) {
        let command = format!("/bin/zsh -lc '{command}'");
        let params = json!({ "itemId": "c1", "command": command, "availableDecisions": ["accept", "cancel"] });
        self.session.incoming(&mut self.link, Incoming::Ask { id: json!(id), method: "item/commandExecution/requestApproval".to_string(), params });
    }

    /// The agent starts the teammate ada; its conversation "m1" is open and its turn runs.
    pub fn teammate(&mut self) {
        let given = json!({ "name": "ada", "task": "read the tests" });
        let params = json!({ "threadId": "t1", "turnId": "u", "callId": "c9", "tool": "start_teammate", "arguments": given });
        self.session.incoming(&mut self.link, Incoming::Ask { id: json!(30), method: "item/tool/call".to_string(), params });
        let asked = self.link.requests.len() as u64;
        self.session.incoming(&mut self.link, Incoming::Answer { id: asked, outcome: Ok(json!({ "thread": { "id": "m1" } })) });
        self.notice("turn/started", json!({ "threadId": "m1", "turn": { "id": "m1-u" } }));
    }

    fn sent(&self) -> Vec<&str> {
        self.link.requests.iter().skip(2).map(|(method, _)| method.as_str()).collect()
    }
}

#[test]
fn return_sends_the_line_and_the_input_is_empty_again_and_an_empty_line_is_not_sent() {
    let mut rig = rig("tui-send");
    rig.press(Press::Return);
    rig.kind("  ");
    rig.press(Press::Return);
    assert!(rig.sent().is_empty());
    rig.kind("hello");
    assert_eq!(rig.lines()[2], "ψ hello");
    rig.press(Press::Return);
    assert_eq!(rig.link.requests[2].1["input"][0]["text"], "hello");
    assert_eq!(rig.lines()[4], "ψ ");
}

#[test]
fn a_backslash_then_return_starts_a_new_line_instead_of_sending() {
    let mut rig = rig("tui-newline");
    rig.kind("one\\");
    rig.press(Press::Return);
    rig.kind("two");
    assert_eq!(&rig.lines()[2..4], ["ψ one", "  two"]);
    assert!(rig.sent().is_empty());
}

#[test]
fn a_line_typed_during_a_turn_waits_above_the_input_and_a_command_runs_at_once() {
    let mut rig = rig("tui-queue");
    rig.start_turn();
    rig.kind("next");
    rig.press(Press::Return);
    rig.kind("/mode edits");
    rig.press(Press::Return);
    assert_eq!(&rig.lines()[1..3], ["▌ next", "  queued · sends when this turn ends"]);
    assert_eq!((rig.session.mode, rig.sent()), (Mode::Edits, vec!["turn/start"]));
    rig.notice("turn/completed", json!({ "turn": { "status": "completed" } }));
    assert_eq!(rig.link.requests[3].1["input"][0]["text"], "next");
}

#[test]
fn an_approval_takes_the_input_s_place_arrows_move_and_return_confirms_after_a_short_guard() {
    let mut rig = rig("tui-approve");
    rig.start_turn();
    rig.ask();
    assert!(rig.lines().contains(&" ▸ 1. Yes".to_string()));
    rig.press(Press::Return);
    assert!(rig.link.replies.is_empty(), "the guard time has not passed");
    rig.now += 400;
    rig.kind("still typing");
    rig.now += 400;
    rig.press(Press::Return);
    assert!(rig.link.replies.is_empty(), "typing starts the guard time again");
    rig.press(Press::Down);
    assert!(rig.lines().contains(&" ▸ 2. No".to_string()));
    rig.press(Press::Up);
    rig.now += 600;
    rig.press(Press::Return);
    assert_eq!(rig.link.replies, [(json!(9), json!({ "decision": "accept" }))]);
    assert!(rig.session.asking().is_none());
}

#[test]
fn a_digit_picks_an_answer_escape_says_no_and_other_keys_do_nothing() {
    let mut rig = rig("tui-answers");
    rig.start_turn();
    rig.ask();
    rig.lines();
    rig.now += 600;
    rig.kind("x7");
    rig.kind("2");
    assert!(rig.link.replies.is_empty(), "what was typed went to the message box, so an arrow comes first");
    rig.press(Press::Down);
    rig.now += 600;
    rig.kind("2");
    assert_eq!(rig.link.replies[0].1, json!({ "decision": "cancel" }));
    rig.ask();
    rig.lines();
    rig.now += 600;
    rig.press(Press::Escape);
    assert_eq!(rig.link.replies[1].1, json!({ "decision": "cancel" }));
    assert_eq!(rig.tui.editor.text(), "x72");
}

#[test]
fn ctrl_c_clears_typed_text_and_with_none_the_second_press_exits() {
    let mut rig = rig("tui-ctrl-c");
    rig.kind("abc");
    rig.key(Key::ctrl('c'));
    assert_eq!((rig.tui.editor.text(), rig.session.done), (String::new(), false));
    rig.key(Key::ctrl('c'));
    assert_eq!(rig.lines().last().map(String::as_str), Some("  Press ctrl+c again to exit"));
    rig.now += 3_000;
    rig.key(Key::ctrl('c'));
    assert!(!rig.session.done, "too late: this press counts as the first");
    rig.now += 500;
    rig.key(Key::ctrl('c'));
    assert!(rig.session.done);
}

#[test]
fn clearing_a_recalled_line_puts_the_arrows_back_after_the_newest_input() {
    let mut rig = rig("tui-clear-recall");
    rig.tui.editor.set_history(vec!["first".to_string(), "second".to_string()]);
    rig.press(Press::Up);
    rig.press(Press::Up);
    assert_eq!(rig.tui.editor.text(), "first");
    rig.key(Key::ctrl('c'));
    rig.press(Press::Up);
    assert_eq!(rig.tui.editor.text(), "second", "after ctrl+c, up starts again from the newest input");
    rig.press(Press::Escape);
    rig.press(Press::Escape);
    assert_eq!(rig.tui.editor.text(), "");
    rig.press(Press::Up);
    assert_eq!(rig.tui.editor.text(), "second", "after two escapes, up starts again from the newest input");
}

#[test]
fn ctrl_c_and_escape_stop_a_turn_on_the_first_press() {
    let mut rig = rig("tui-stop");
    rig.start_turn();
    rig.key(Key::ctrl('c'));
    rig.press(Press::Escape);
    assert_eq!(rig.sent(), ["turn/start", "turn/interrupt", "turn/interrupt"]);
    assert!(!rig.session.done);
}

#[test]
fn when_idle_two_escapes_clear_the_input_and_one_leaves_a_bare_shell_mark() {
    let mut rig = rig("tui-escape");
    rig.kind("abc");
    rig.press(Press::Escape);
    assert_eq!(rig.tui.editor.text(), "abc");
    rig.now += 300;
    rig.press(Press::Escape);
    assert_eq!(rig.tui.editor.text(), "");
    rig.kind("!");
    rig.press(Press::Escape);
    assert_eq!(rig.tui.editor.text(), "");
}

#[test]
fn shift_tab_switches_the_mode_and_ctrl_d_on_an_empty_line_leaves() {
    let mut rig = rig("tui-mode");
    rig.key(Key { shift: true, ..Key::plain(Press::Tab) });
    assert_eq!(rig.session.mode, Mode::Supervised);
    assert!(rig.lines().last().is_some_and(|row| row.starts_with("  supervised · ")));
    rig.key(Key::ctrl('d'));
    assert!(rig.session.done);
}

#[test]
fn a_slash_opens_the_command_list_arrows_pick_tab_fills_in_and_escape_hides_it() {
    let mut rig = rig("tui-list");
    rig.kind("/mo");
    assert_eq!(&rig.lines()[1..3], ["  ▸ /model        Show or switch the model", "    /mode         Switch: supervised | edits | auto | full …"]);
    rig.press(Press::Down);
    rig.press(Press::Tab);
    assert_eq!(rig.tui.editor.text(), "/mode");
    rig.press(Press::Escape);
    assert!(!rig.lines()[1].contains("/mode "), "the list is put away");
    rig.kind("l");
    assert!(rig.lines()[1].contains("/model"), "typing brings it back");
    rig.press(Press::Return);
    assert!(rig.tui.editor.text().is_empty() && rig.sent().is_empty());
    assert!(rig.session.log.entries.len() > 1, "the picked command ran");
}

#[test]
fn a_question_mark_on_an_empty_line_lists_the_keys_and_the_next_key_puts_them_away() {
    let mut rig = rig("tui-help");
    rig.kind("?");
    assert_eq!((rig.tui.editor.text(), rig.lines()[4].as_str()), (String::new(), "  /          commands"));
    rig.kind("a");
    assert_eq!(rig.tui.editor.text(), "a");
    assert!(rig.lines().last().is_some_and(|row| row.starts_with("  auto")));
    rig.kind("?");
    assert_eq!(rig.tui.editor.text(), "a?");
}

#[test]
fn an_at_sign_opens_the_file_list_and_tab_or_return_fills_in_the_path_without_sending() {
    let mut rig = rig("tui-files");
    let folder = std::path::PathBuf::from(rig.link.requests[1].1["cwd"].as_str().expect("a folder"));
    std::fs::write(folder.join("main.rs"), "").expect("a file");
    std::fs::write(folder.join("notes.md"), "").expect("a file");
    rig.kind("see @ma");
    assert_eq!(rig.lines()[1], "  ▸ main.rs");
    rig.press(Press::Return);
    assert_eq!(rig.tui.editor.text(), "see @main.rs ");
    assert!(rig.sent().is_empty());
    rig.kind("@no");
    rig.press(Press::Escape);
    assert_eq!(rig.tui.editor.text(), "see @main.rs @no");
    assert!(!rig.lines()[1].contains("notes.md"));
}

#[test]
fn sent_lines_are_saved_and_are_there_for_the_up_arrow_in_the_next_session() {
    let mut rig = rig("tui-history");
    rig.kind("remember me");
    rig.press(Press::Return);
    let cwd = rig.link.requests[1].1["cwd"].as_str().expect("a folder").to_string();
    let mut next = Tui::new(&rig.home, &cwd, View::Scrollback, false);
    let mut session = rig.session;
    next.key(Key::plain(Press::Up), &mut session, &mut rig.link, 0);
    assert_eq!(next.editor.text(), "remember me");
}

#[test]
fn on_an_empty_input_two_escapes_ask_which_message_to_go_back_to() {
    let mut rig = rig("tui-rewind-keys");
    rig.press(Press::Escape);
    rig.now += 300;
    rig.press(Press::Escape);
    assert!(rig.session.asking().is_none(), "no message yet: nothing to go back to");
    rig.start_turn();
    rig.notice("turn/completed", json!({ "turn": { "status": "completed", "durationMs": 10 } }));
    rig.now += 1_000;
    rig.press(Press::Escape);
    rig.now += 300;
    rig.press(Press::Escape);
    assert_eq!(rig.session.asking().map(|card| card.options.clone()), Some(vec!["go".to_string(), "Cancel".to_string()]));
}

#[test]
fn going_back_in_scrollback_clears_the_terminal_and_prints_the_conversation_again() {
    let mut rig = rig("tui-rewind-draw");
    rig.tui.draw(&rig.session, &ctx(rig.now), 40);
    rig.start_turn();
    rig.notice("item/completed", json!({ "item": { "type": "agentMessage", "id": "m1", "text": "Done." } }));
    rig.notice("turn/completed", json!({ "turn": { "status": "completed", "durationMs": 10 } }));
    rig.tui.draw(&rig.session, &ctx(rig.now), 40);
    rig.session.rewind();
    rig.session.answer(&mut rig.link, 0);
    rig.session.answer(&mut rig.link, 0);
    let asked = rig.link.requests.len() as u64;
    rig.session.incoming(&mut rig.link, Incoming::Answer { id: asked, outcome: Ok(json!({})) });
    let again = rig.tui.draw(&rig.session, &ctx(rig.now), 40);
    assert!(again.contains("\u{1b}[3J"), "{again:?}");
    let shown = strip_ansi(&again);
    assert!(shown.contains("Triton Code 0.1.0") && shown.contains("Went back to before your message") && !shown.contains("Done."), "{shown:?}");
}

#[test]
fn final_rows_are_printed_once_and_rows_that_can_change_stay_above_the_input() {
    let mut rig = rig("tui-draw");
    let first = strip_ansi(&rig.tui.draw(&rig.session, &ctx(rig.now), 40));
    assert!(first.contains("Triton Code 0.1.0") && first.contains("ψ "));
    assert_eq!(rig.tui.draw(&rig.session, &ctx(rig.now), 40), "");
    rig.start_turn();
    rig.notice("item/agentMessage/delta", json!({ "itemId": "m1", "delta": "Half a li" }));
    let streaming = strip_ansi(&rig.tui.draw(&rig.session, &ctx(rig.now), 40));
    assert!(streaming.contains("▌ go\r\n") && streaming.contains("  Half a li\r\n"), "{streaming:?}");
    rig.notice("item/agentMessage/delta", json!({ "itemId": "m1", "delta": "ne." }));
    rig.notice("item/completed", json!({ "item": { "type": "agentMessage", "id": "m1", "text": "Half a line." } }));
    rig.notice("turn/completed", json!({ "turn": { "status": "completed", "durationMs": 1200 } }));
    let done = strip_ansi(&rig.tui.draw(&rig.session, &ctx(rig.now), 40));
    assert!(done.contains("  Half a line.\r\n") && !done.contains("▌ go") && !done.contains("Half a li\r"), "{done:?}");
    assert_eq!(done.matches("ψ ").count(), 1, "one write: the rows, then the input area once");
    let closed = rig.tui.close(&rig.session, &ctx(rig.now));
    assert!(closed.ends_with("\u{1b}[J") || closed.contains("\u{1b}[J"));
    assert_eq!(rig.tui.draw(&rig.session, &ctx(rig.now), 40), "");
}

#[test]
fn a_typed_field_takes_the_keys_return_sends_the_answer_and_what_was_being_typed_comes_back() {
    let mut rig = rig("tui-field");
    rig.kind("my own half message");
    let schema =
        json!({ "type": "object", "properties": { "name": { "type": "string", "title": "Your name" }, "gift": { "type": "boolean" } }, "required": ["name"] });
    let params = json!({ "serverName": "asker", "mode": "form", "_meta": null, "message": "Fill in.", "requestedSchema": schema });
    rig.session.incoming(&mut rig.link, Incoming::Ask { id: json!(9), method: "mcpServer/elicitation/request".to_string(), params });
    rig.kind("early");
    assert!(rig.lines().contains(&"ψ ".to_string()), "typed too soon: it stays in the message box: {:?}", rig.lines());
    rig.press(Press::Down);
    rig.now += 600;
    rig.kind("Ada");
    rig.press(Press::Return);
    assert!(rig.lines().contains(&" ▸ 1. Yes".to_string()) && rig.link.replies.is_empty());
    rig.now += 600;
    rig.kind("2");
    assert_eq!(rig.link.replies, [(json!(9), json!({ "action": "accept", "content": { "name": "Ada", "gift": false } }))]);
    assert!(rig.lines().contains(&"ψ my own half messageearly".to_string()), "{:?}", rig.lines());
    assert!(rig.sent().is_empty(), "nothing was sent as a message");
}

#[test]
fn escape_on_a_typed_field_cancels_the_form() {
    let mut rig = rig("tui-field-esc");
    let schema = json!({ "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"] });
    let params = json!({ "serverName": "asker", "mode": "form", "_meta": null, "message": "Fill in.", "requestedSchema": schema });
    rig.session.incoming(&mut rig.link, Incoming::Ask { id: json!(9), method: "mcpServer/elicitation/request".to_string(), params });
    rig.lines();
    rig.now += 600;
    rig.kind("Ad");
    rig.press(Press::Escape);
    assert_eq!(rig.link.replies, [(json!(9), json!({ "action": "cancel" }))]);
    let lines = rig.lines();
    assert_eq!(rig.tui.editor.text(), "", "what was typed for the field is gone: {lines:?}");
}

#[test]
fn escape_and_ctrl_c_stop_a_working_teammate_also_when_the_conversation_is_idle() {
    let mut rig = rig("tui-team-stop");
    rig.teammate();
    assert_eq!(rig.lines().last().map(String::as_str), Some("  auto · team: 1 working · esc stops the team"));
    rig.press(Press::Escape);
    rig.key(Key::ctrl('c'));
    let stops = rig.sent().iter().filter(|method| **method == "turn/interrupt").count();
    assert_eq!((stops, rig.session.done), (2, false));
}

#[test]
fn a_question_that_takes_another_one_s_place_waits_before_it_can_be_answered() {
    let mut rig = rig("tui-next");
    rig.start_turn();
    rig.ask_command(9, "touch a");
    rig.ask_command(10, "rm a");
    rig.lines();
    rig.now += 600;
    rig.session.answer(&mut rig.link, 0);
    rig.press(Press::Return);
    assert_eq!(rig.link.replies.len(), 1, "the second question was answered the moment it appeared");
    rig.press(Press::Down);
    rig.press(Press::Up);
    rig.now += 600;
    rig.press(Press::Return);
    assert_eq!(rig.link.replies[1].0, json!(10));
}

#[test]
fn text_pasted_while_a_question_is_open_stays_in_the_message_box_and_an_arrow_is_needed() {
    let mut rig = rig("tui-paste");
    rig.start_turn();
    rig.ask();
    rig.lines();
    rig.now += 600;
    rig.paste("some notes");
    rig.now += 600;
    rig.press(Press::Return);
    assert!(rig.link.replies.is_empty(), "return after a paste answered the question");
    assert_eq!(rig.tui.editor.text(), "some notes");
    rig.press(Press::Down);
    rig.press(Press::Up);
    rig.now += 600;
    rig.press(Press::Return);
    assert_eq!(rig.link.replies.len(), 1);
}

#[test]
fn ctrl_c_with_text_typed_clears_it_and_leaves_a_working_team_alone() {
    let mut rig = rig("tui-clear-team");
    rig.teammate();
    rig.kind("half a thought");
    rig.key(Key::ctrl('c'));
    assert_eq!(rig.tui.editor.text(), "");
    assert!(!rig.sent().contains(&"turn/interrupt"), "the team was stopped");
    rig.key(Key::ctrl('c'));
    assert!(rig.sent().contains(&"turn/interrupt"), "with nothing typed it stops the team");
}

impl Rig {
    /// The agent asks these questions, and the time to answer them has come.
    fn quiz(&mut self, questions: Value) {
        let params = json!({ "threadId": "t1", "turnId": "u1", "callId": "q1", "tool": "ask_user", "arguments": { "questions": questions } });
        self.session.incoming(&mut self.link, Incoming::Ask { id: json!(60), method: "item/tool/call".to_string(), params });
        self.lines();
        self.now += 600;
    }

    /// The answers the tool was given.
    fn answers(&self) -> Value {
        let text = self.link.replies.last().expect("a reply").1["contentItems"][0]["text"].as_str().unwrap_or_default().to_string();
        serde_json::from_str::<Value>(&text).expect("the reply is JSON")["answers"].clone()
    }
}

fn question(header: &str, many: bool) -> Value {
    let option = |label: &str| json!({ "label": label, "description": "x" });
    json!({ "header": header, "question": format!("Which {header}?"), "options": [option("One"), option("Two")], "multi_select": many })
}

#[test]
fn on_a_question_digits_only_highlight_and_return_picks() {
    let mut rig = rig("tui-quiz-pick");
    rig.start_turn();
    rig.quiz(json!([question("size", false)]));
    rig.kind("2");
    assert!(rig.link.replies.is_empty() && rig.lines().contains(&" ▸ 2. Two".to_string()));
    rig.press(Press::Return);
    assert_eq!(rig.answers()[0]["picked"], json!(["Two"]));
}

#[test]
fn space_or_return_ticks_and_the_done_row_confirms() {
    let mut rig = rig("tui-quiz-ticks");
    rig.start_turn();
    rig.quiz(json!([question("checks", true)]));
    rig.press(Press::Char(' '));
    rig.press(Press::Down);
    rig.press(Press::Return);
    assert!(rig.link.replies.is_empty() && rig.lines().contains(&" ▸ 2. [x] Two".to_string()));
    rig.press(Press::Down);
    rig.kind("and lint");
    rig.press(Press::Down);
    rig.press(Press::Return);
    assert_eq!(rig.answers()[0], json!({ "question": "Which checks?", "picked": ["One", "Two"], "typed": "and lint" }));
}

#[test]
fn the_typed_row_takes_every_character_and_escape_clears_it_before_it_declines() {
    let mut rig = rig("tui-quiz-typed");
    rig.start_turn();
    rig.kind("my draft");
    rig.quiz(json!([question("size", false)]));
    rig.kind("3");
    rig.kind("2 or ? ok");
    assert!(rig.lines().contains(&" ▸ 3. 2 or ? ok".to_string()), "{:?}", rig.lines());
    rig.press(Press::Escape);
    assert!(rig.link.replies.is_empty() && rig.lines().contains(&" ▸ 3. Type your own answer".to_string()));
    rig.kind("mine");
    rig.press(Press::Return);
    assert_eq!(rig.answers()[0]["typed"], "mine");
    assert_eq!(rig.tui.editor.text(), "my draft", "the message box is as it was");
    rig.quiz(json!([question("size", false)]));
    rig.press(Press::Escape);
    assert_eq!(rig.link.replies[1].1["success"], false);
}

#[test]
fn the_arrows_change_question_and_the_last_list_sends_the_answers() {
    let mut rig = rig("tui-quiz-several");
    rig.start_turn();
    rig.quiz(json!([question("size", false), question("color", false)]));
    rig.press(Press::Down);
    rig.press(Press::Return);
    assert!(rig.lines().contains(&" size ✓  [color]  Send".to_string()));
    rig.press(Press::Left);
    assert!(rig.lines().contains(&" ▸ 2. Two".to_string()), "the pick is highlighted again: {:?}", rig.lines());
    rig.press(Press::Right);
    rig.press(Press::Return);
    assert!(rig.link.replies.is_empty() && rig.lines().contains(&" ▸ 1. Send answers".to_string()));
    rig.press(Press::Return);
    assert_eq!((rig.answers()[0]["picked"].clone(), rig.answers()[1]["picked"].clone()), (json!(["Two"]), json!(["One"])));
}

#[test]
fn typing_when_a_question_appears_goes_to_the_message_box_and_digits_wait_for_an_arrow() {
    let mut rig = rig("tui-quiz-early");
    rig.start_turn();
    rig.quiz(json!([question("size", false)]));
    rig.now -= 600;
    rig.kind("so ");
    rig.now += 600;
    rig.kind("2");
    rig.press(Press::Return);
    assert!(rig.link.replies.is_empty() && rig.lines().contains(&" ▸ 1. One".to_string()));
    assert_eq!(rig.tui.editor.text(), "so 2");
    rig.press(Press::Down);
    rig.now += 600;
    rig.press(Press::Return);
    assert_eq!(rig.answers()[0]["picked"], json!(["Two"]));
}

#[test]
fn a_paste_on_the_typed_row_goes_into_the_answer() {
    let mut rig = rig("tui-quiz-paste");
    rig.start_turn();
    rig.quiz(json!([question("size", false)]));
    rig.kind("3");
    rig.paste("from the\nclipboard");
    rig.press(Press::Return);
    assert_eq!(rig.answers()[0]["typed"], "from the\nclipboard");
    assert_eq!(rig.tui.editor.text(), "");
}

#[test]
fn a_dragged_image_file_is_attached_as_a_tag_and_other_text_is_pasted_as_it_is() {
    let mut rig = rig("tui-image");
    let file = temp_dir("tui-image-file").join("shot.png");
    std::fs::write(&file, b"x").expect("a file");
    rig.paste(&format!("{} ", file.to_string_lossy()));
    assert_eq!(rig.tui.editor.text(), "[Image #1]");
    rig.paste(" /tmp/notes.txt");
    assert_eq!(rig.tui.editor.text(), "[Image #1] /tmp/notes.txt");
}

#[test]
fn clicking_the_input_during_history_search_cannot_corrupt_the_cursor() {
    let mut rig = rig_view("tui-search-click", View::Fullscreen);
    rig.tui.editor.set_history(vec!["a very long earlier command from history".to_string()]);
    rig.key(Key::ctrl('r'));
    let _ = rig.tui.draw(&rig.session, &ctx(rig.now), 20);
    let row = rig.tui.on_screen().iter().position(|line| line.contains("earlier command")).expect("input row");
    let spot = triton_code::dock::Spot { row, col: 20 };
    rig.tui.mouse(triton_code::pointer::Mouse::Down, spot, &mut rig.session, &mut rig.link, rig.now);
    rig.tui.mouse(triton_code::pointer::Mouse::Up, spot, &mut rig.session, &mut rig.link, rig.now);
    rig.press(Press::Escape);
    rig.kind("x");
    assert_eq!(rig.tui.editor.text(), "x");
}

#[test]
fn pasting_is_ignored_in_the_pager_and_closes_history_search() {
    let mut rig = rig_view("tui-paste-overlay", View::Fullscreen);
    rig.tui.editor.set_history(vec!["earlier".to_string()]);
    rig.key(Key::ctrl('o'));
    rig.paste("ignored");
    assert_eq!(rig.tui.editor.text(), "");
    rig.press(Press::Escape);
    let _ = rig.tui.draw(&rig.session, &ctx(rig.now), 20);
    rig.key(Key::ctrl('r'));
    rig.paste("fresh");
    assert_eq!(rig.tui.editor.text(), "fresh");
    assert!(rig.lines().last().is_some_and(|line| !line.contains("search earlier")));
}

#[test]
fn scrollback_clips_drawn_rows_to_narrow_widths() {
    let mut rig = rig("tui-narrow-scrollback");
    rig.kind("/");
    let narrow = Ctx { width: 15, ..ctx(rig.now) };
    let out = rig.tui.draw(&rig.session, &narrow, 20);
    let body = out.split("\r\u{1b}[").next().unwrap_or("");
    for line in body.split("\r\n") {
        assert!(triton_code::width::text_width(line) <= 15, "overflowed: {line:?}");
    }
}
