//! The session as plain lines: the prompt, the numbered question, and when each is written.

use serde_json::json;
use triton_code::approval::{command_card, plan_card};
use triton_code::args::Mode;
use triton_code::config::Config;
use triton_code::plain::{Plain, approval_prompt, prompt_label};
use triton_code::protocol::Incoming;
use triton_code::rows::Ctx;
use triton_code::session::{Session, Setup};
use triton_code::theme::PLAIN;
use triton_code::transcript::Collapse;
use triton_code::words::own_words;

use crate::{FakeLink, temp_dir};

const CTX: Ctx = Ctx { theme: PLAIN, width: 90, cwd: Some("/work"), home: "/home/x", verbose: false, now: 0, utc_offset: 0 };

#[test]
fn the_prompt_names_the_mode() {
    assert_eq!(prompt_label(Mode::Auto, &PLAIN), "ψ auto › ");
    assert_eq!(prompt_label(Mode::Supervised, &PLAIN), "ψ supervised › ");
}

#[test]
fn an_approval_is_a_numbered_question_and_a_plan_is_not_repeated() {
    let card = command_card(&json!({ "command": "/bin/zsh -lc 'touch a.txt'", "availableDecisions": ["accept", "cancel"] }));
    assert_eq!(approval_prompt(&card, &PLAIN), "\n Run command · Run touch a.txt\n Run this command?\n   1. Yes\n   2. No\n answer 1-2 › ");
    let plan = approval_prompt(&plan_card("# Steps\n1. Read\n2. Write"), &PLAIN);
    assert!(plan.starts_with("\n Plan ready") && !plan.contains("# Steps"));
    assert!(plan.ends_with("\n Start on this plan?\n   1. Yes, in auto mode\n   2. Yes, in edits mode\n   3. No, keep planning\n answer 1-3 › "));
    let field = triton_code::form::fields_from(&json!({ "properties": { "name": { "type": "string" } }, "required": ["name"] })).remove(0);
    let place = triton_code::form::Place { server: "asker", message: "Fill in\nthe order.", at: (0, 2), picked: &[], trouble: "" };
    let typed = approval_prompt(&triton_code::form::field_card(&field, &place), &PLAIN);
    assert_eq!(typed, "\n asker asks · Field 1 of 2\n  Fill in\n  the order.\n name\n Type the answer, then press enter. › ");
    let link = approval_prompt(&triton_code::form::link_card("asker", "Confirm the order.", "https://example.com/pay", false), &PLAIN);
    let question = "Open this address in a browser yourself, then answer. Go on?";
    assert_eq!(link, format!("\n asker asks\n  Confirm the order.\n  https://example.com/pay\n {question}\n   1. Yes\n   2. No\n answer 1-2 › "));
}

fn session(name: &str) -> (Session, FakeLink) {
    let config =
        Config { home: temp_dir(name), base_url: "https://gateway.test".to_string(), model: "api-glm-5.3".to_string(), mode: Mode::Edits, effort: None };
    let setup = Setup {
        config,
        cwd: "/work".to_string(),
        home: "/home/x".to_string(),
        utc_offset: 0,
        words: own_words(),
        live: false,
        team: false,
        collapse: Collapse::Looks,
    };
    let (mut session, mut link) = (Session::new(setup), FakeLink::default());
    session.open(&mut link, "0.1.0", None, false);
    (session, link)
}

fn drawn(plain: &mut Plain, session: &Session) -> String {
    let mut out = Vec::new();
    plain.draw(session, &CTX, &mut out);
    String::from_utf8(out).expect("text")
}

#[test]
fn the_prompt_is_written_once_the_conversation_is_open_and_again_after_each_line() {
    let (mut session, mut link) = session("plain-prompt");
    let mut plain = Plain::default();
    let header = drawn(&mut plain, &session);
    assert!(header.contains("Triton Code") && !header.contains("›"));
    session.incoming(&mut link, Incoming::Answer { id: 2, outcome: Ok(json!({ "thread": { "id": "t1" } })) });
    assert_eq!(drawn(&mut plain, &session), "ψ edits › ");
    assert_eq!(drawn(&mut plain, &session), "");
    plain.typed();
    session.line(&mut link, "/mode auto");
    assert_eq!(drawn(&mut plain, &session), "\n▌ /mode auto\n└ mode: auto\nψ auto › ");
    plain.typed();
    session.line(&mut link, "hello");
    assert_eq!(drawn(&mut plain, &session), "\n▌ hello\n");
}

#[test]
fn rows_that_arrive_under_a_prompt_start_on_their_own_line_and_the_prompt_comes_back() {
    let (mut session, mut link) = session("plain-late");
    let mut plain = Plain::default();
    session.incoming(&mut link, Incoming::Answer { id: 2, outcome: Ok(json!({ "thread": { "id": "t1" } })) });
    drawn(&mut plain, &session);
    session.models_listed(Err("no network".to_string()));
    let text = drawn(&mut plain, &session);
    assert!(text.starts_with("\n") && text.ends_with("no network\nψ edits › "));
}

#[test]
fn when_piped_input_ends_the_session_refuses_what_is_asked_and_leaves_once_idle() {
    let (mut session, mut link) = session("plain-drain");
    session.line(&mut link, "hello");
    session.drain(&mut link);
    assert!(!session.done);
    session.incoming(&mut link, Incoming::Answer { id: 2, outcome: Ok(json!({ "thread": { "id": "t1" } })) });
    session.drain(&mut link);
    assert!(!session.done && session.busy);
    let ask = json!({ "itemId": "c1", "command": "/bin/zsh -lc 'touch a'", "availableDecisions": ["accept", "cancel"] });
    session.incoming(&mut link, Incoming::Ask { id: json!(9), method: "item/commandExecution/requestApproval".to_string(), params: ask });
    session.drain(&mut link);
    assert_eq!(link.replies, [(json!(9), json!({ "decision": "cancel" }))]);
    session.incoming(&mut link, Incoming::Notice { method: "turn/completed".to_string(), params: json!({ "turn": { "status": "interrupted" } }) });
    let mut plain = Plain::default();
    assert!(drawn(&mut plain, &session).ends_with("ψ edits › "));
    session.drain(&mut link);
    assert!(session.done);
    assert_eq!(drawn(&mut plain, &session), "\n");
}
