//! A form and an address an MCP server sends while its tool runs, played from
//! recordings of the Codex engine 0.169.0 with a test server.

use serde_json::json;
use triton_code::args::Mode;
use triton_code::protocol::Incoming;
use triton_code::session::{Effect, Session};

use crate::FakeLink;
use crate::session::{answer, open, play, said, setup};

const ASKED: &str = "mcpServer/elicitation/request";

fn asked(name: &str, recording: &str) -> (Session, FakeLink) {
    let (mut session, mut link) = open(name, Mode::Supervised);
    session.line(&mut link, "order it");
    play(&mut session, &mut link, recording, ASKED);
    (session, link)
}

fn question(session: &Session) -> String {
    session.asking().expect("a question").question.clone()
}

#[test]
fn a_form_is_asked_field_by_field_and_goes_back_with_what_was_answered() {
    let (mut session, mut link) = asked("fill-form", "form");
    assert!(said(&session).contains("┌ Tool asker.form\n└ waiting for your answer"), "{}", said(&session));
    let card = session.asking().expect("the first field").clone();
    assert_eq!((card.title.as_str(), card.note.as_str(), card.question.as_str()), ("asker asks", "Field 1 of 9", "Your name"));
    session.line(&mut link, "Ada");
    assert_eq!(question(&session), "Size");
    session.answer(&mut link, 1);
    assert_eq!(question(&session), "Color (optional)");
    session.answer(&mut link, 2);
    assert_eq!(question(&session), "How many (optional)");
    session.line(&mut link, "");
    session.line(&mut link, "");
    assert_eq!(question(&session), "Extras (optional)");
    session.answer(&mut link, 0);
    session.answer(&mut link, 2);
    session.answer(&mut link, 0);
    assert_eq!(session.asking().expect("extras").options[..3], ["[ ] A bow", "[ ] A card", "[x] A box"]);
    session.answer(&mut link, 3);
    assert_eq!(question(&session), "Is it a gift? (optional)");
    session.answer(&mut link, 0);
    session.answer(&mut link, 3);
    session.line(&mut link, "12.5");
    let content = json!({ "name": "Ada", "size": "m", "count": 2, "extras": ["box"], "gift": true, "price": 12.5 });
    assert_eq!(link.replies, [(json!(7), json!({ "action": "accept", "content": content }))]);
    assert!(session.asking().is_none() && !said(&session).contains("waiting for your answer"));
}

#[test]
fn an_answer_that_cannot_be_taken_is_asked_for_again_and_escape_cancels_the_form() {
    let (mut session, mut link) = asked("fill-again", "form");
    session.line(&mut link, "");
    assert_eq!(question(&session), "This field cannot stay empty. Again: Your name");
    session.line(&mut link, "Ada");
    session.answer(&mut link, 0);
    session.answer(&mut link, 2);
    session.line(&mut link, "ten");
    assert_eq!(question(&session), "\"ten\" is not a whole number. Again: How many (optional)");
    assert!(link.replies.is_empty());
    session.refuse(&mut link);
    assert_eq!(link.replies, [(json!(7), json!({ "action": "cancel" }))]);
    assert!(session.asking().is_none() && !said(&session).contains("waiting for your answer"));
}

#[test]
fn a_form_without_fields_is_a_yes_or_no_and_an_unknown_kind_of_question_is_refused() {
    let (mut session, mut link) = open("fill-agree", Mode::Supervised);
    let bare = json!({ "serverName": "asker", "mode": "form", "_meta": null, "message": "Delete the draft?", "requestedSchema": { "type": "object", "properties": {} } });
    session.incoming(&mut link, Incoming::Ask { id: json!(8), method: ASKED.to_string(), params: bare.clone() });
    assert_eq!(session.asking().expect("a yes or no").options, ["Yes", "No"]);
    session.answer(&mut link, 0);
    session.incoming(&mut link, Incoming::Ask { id: json!(9), method: ASKED.to_string(), params: bare });
    session.refuse(&mut link);
    let other = json!({ "serverName": "asker", "mode": "openai/form", "message": "x", "requestedSchema": {} });
    session.incoming(&mut link, Incoming::Ask { id: json!(10), method: ASKED.to_string(), params: other });
    let accept = json!({ "action": "accept", "content": {} });
    assert_eq!(link.replies, [(json!(8), accept), (json!(9), json!({ "action": "decline" })), (json!(10), json!({ "action": "decline" }))]);
    assert!(said(&session).contains("cannot show yet") && session.asking().is_none());
}

#[test]
fn a_web_address_is_opened_after_a_yes_and_anything_else_is_refused_unasked() {
    let (mut session, mut link) = asked("fill-link", "link");
    let card = session.asking().expect("the address").clone();
    assert_eq!(
        (card.question.as_str(), card.body.last().map(String::as_str)),
        ("Open this address in your browser?", Some("http://127.0.0.1:8094/pay?order=77"))
    );
    session.answer(&mut link, 0);
    assert_eq!(session.effects, [Effect::Open("http://127.0.0.1:8094/pay?order=77".to_string())]);
    assert_eq!(link.replies, [(json!(7), json!({ "action": "accept" }))]);
    let (mut session, mut link) = asked("fill-link-no", "link");
    session.answer(&mut link, 1);
    assert!(session.effects.is_empty() && link.replies == [(json!(7), json!({ "action": "decline" }))]);
    let odd = json!({ "serverName": "asker", "mode": "url", "message": "Open it.", "url": "file:///etc/hosts", "elicitationId": "e1" });
    session.incoming(&mut link, Incoming::Ask { id: json!(8), method: ASKED.to_string(), params: odd });
    assert!(session.asking().is_none() && link.replies[1] == (json!(8), json!({ "action": "decline" })));
    assert!(said(&session).contains("not a web address; it was refused:\nfile:///etc/hosts"), "{}", said(&session));
}

#[test]
fn piped_input_answers_a_form_by_lines_and_is_told_to_open_an_address_itself() {
    let (mut session, mut link) = (Session::new(setup("fill-piped", Mode::Supervised, false)), FakeLink::default());
    session.open(&mut link, "0.1.0", None, false);
    answer(&mut session, &mut link, 2, json!({ "thread": { "id": "t1" } }));
    session.line(&mut link, "order it");
    play(&mut session, &mut link, "link", ASKED);
    assert_eq!(session.asking().expect("the address").options, ["Yes", "No"]);
    session.line(&mut link, "1");
    assert!(session.effects.is_empty() && link.replies == [(json!(7), json!({ "action": "accept" }))]);
    play(&mut session, &mut link, "form", ASKED);
    for line in ["Ada", "2", "3", "5", "", "4", "2", "4", ""] {
        session.line(&mut link, line);
    }
    let content = json!({ "name": "Ada", "size": "m", "count": 5, "extras": [], "gift": false });
    assert_eq!(link.replies[1], (json!(7), json!({ "action": "accept", "content": content })));
}
