//! A model that cannot read a picture a tool shows it: the conversation goes on
//! in a copy without the picture, and the picture tool stays off for that model.

use serde_json::{Value, json};
use triton_code::args::Mode;
use triton_code::config::read_settings;
use triton_code::session::{Effect, Session, refuses_tool_pictures};
use triton_code::transcript::Item;

use crate::FakeLink;
use crate::session::{answer, notice, open, said};

/// What the gateway said when a model refused a picture in a tool's output.
const REFUSED: &str = "{\"error\":{\"message\":\"litellm.BadRequestError: Hosted_vllmException - function_call_output only supports text content parts; got part type 'input_image'\",\"code\":\"400\"}}";

fn turn(session: &mut Session, link: &mut FakeLink, said: &str, id: &str, picture: bool) {
    session.line(link, said);
    notice(session, link, "turn/started", json!({ "turn": { "id": id } }));
    if picture {
        notice(session, link, "item/completed", json!({ "turnId": id, "item": { "type": "imageView", "id": "v1", "path": "/work/shot.png" } }));
    }
    let (status, error) = if picture { ("failed", json!({ "message": REFUSED })) } else { ("completed", Value::Null) };
    notice(session, link, "turn/completed", json!({ "turn": { "id": id, "status": status, "error": error } }));
}

fn last_user(session: &Session) -> String {
    let user = |entry: &triton_code::transcript::Entry| if let Item::User(text) = &entry.item { Some(text.clone()) } else { None };
    session.log.entries.iter().rev().find_map(user).unwrap_or_default()
}

#[test]
fn the_gateway_s_refusal_is_known() {
    assert!(refuses_tool_pictures(REFUSED));
    assert!(!refuses_tool_pictures("rate limited"));
}

#[test]
fn the_conversation_goes_on_in_a_copy_without_the_picture() {
    let (mut session, mut link) = open("pictures-copy", Mode::Auto);
    turn(&mut session, &mut link, "hello", "u1", false);
    turn(&mut session, &mut link, "look at shot.png", "u2", true);
    let models = read_settings(&session.setup().config.home).get("noToolPictures").cloned();
    assert_eq!(models, Some(json!(["api-glm-5.3"])));
    let card = session.asking().cloned().expect("a question");
    assert_eq!(card.options, ["Yes, go on in a copy", "No"]);
    assert!(card.question.contains("look at shot.png"));
    session.answer(&mut link, 0);
    let (method, params) = link.requests.last().cloned().expect("a request");
    let config = json!({ "features": { "view_image": false } });
    assert_eq!((method.as_str(), params), ("thread/fork", json!({ "threadId": "t1", "lastTurnId": "u1", "excludeTurns": true, "config": config })));
    let id = link.requests.len() as u64;
    answer(&mut session, &mut link, id, json!({ "thread": { "id": "t2" } }));
    assert_eq!(last_user(&session), "hello");
    assert!(session.effects.contains(&Effect::Fill("look at shot.png".to_string())));
    assert!(said(&session).contains("The picture tool is off for api-glm-5.3"));
    session.line(&mut link, "again");
    assert_eq!(link.requests.last().map(|(_, params)| params["threadId"].clone()), Some(json!("t2")));
}

#[test]
fn a_picture_in_the_first_turn_starts_a_fresh_conversation_without_the_tool() {
    let (mut session, mut link) = open("pictures-first", Mode::Auto);
    turn(&mut session, &mut link, "look at shot.png", "u1", true);
    session.answer(&mut link, 0);
    let (method, params) = link.requests.last().cloned().expect("a request");
    assert_eq!((method.as_str(), params["config"].clone()), ("thread/start", json!({ "features": { "view_image": false } })));
    assert!(session.effects.contains(&Effect::Fill("look at shot.png".to_string())));
    assert_eq!(last_user(&session), "");
}

#[test]
fn a_model_known_to_refuse_starts_and_resumes_without_the_tool() {
    let (mut session, mut link) = open("pictures-known", Mode::Auto);
    turn(&mut session, &mut link, "look at shot.png", "u1", true);
    session.refuse(&mut link);
    session.line(&mut link, "/clear");
    let start = link.requests.iter().rev().find(|(method, _)| method == "thread/start").cloned().expect("a start");
    assert_eq!(start.1["config"], json!({ "features": { "view_image": false } }));
    let id = link.requests.len() as u64;
    answer(&mut session, &mut link, id, json!({ "thread": { "id": "t3" } }));
    session.line(&mut link, "/resume old-1");
    let resume = link.requests.iter().rev().find(|(method, _)| method == "thread/resume").cloned().expect("a resume");
    assert_eq!(resume.1["config"], json!({ "features": { "view_image": false } }));
}

#[test]
fn another_failure_asks_nothing() {
    let (mut session, mut link) = open("pictures-other", Mode::Auto);
    session.line(&mut link, "hi");
    notice(&mut session, &mut link, "turn/started", json!({ "turn": { "id": "u1" } }));
    notice(&mut session, &mut link, "turn/completed", json!({ "turn": { "id": "u1", "status": "failed", "error": { "message": "rate limited" } } }));
    assert!(session.asking().is_none());
    assert!(read_settings(&session.setup().config.home).get("noToolPictures").is_none());
}
