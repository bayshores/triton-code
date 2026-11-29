//! The question model: the tool's arguments, the engine's questions, picking and typing, and what goes back.

use serde_json::{Value, json};
use triton_code::ask::{Quiz, TOOL, tool};

use crate::recorded;

/// The details of the first recorded line with this method.
fn request(name: &str, method: &str) -> Value {
    recorded(name).into_iter().find(|(found, _)| found == method).map(|(_, params)| params).expect("a recorded request")
}

fn option(label: &str) -> Value {
    json!({ "label": label, "description": format!("About {label}.") })
}

fn question(header: &str, many: bool) -> Value {
    json!({ "header": header, "question": format!("Which {header}?"), "options": [option("One"), option("Two")], "multi_select": many })
}

fn quiz(questions: &[Value]) -> Quiz {
    Quiz::from_tool(&json!({ "questions": questions })).expect("good questions")
}

fn answers(quiz: &Quiz) -> Value {
    serde_json::from_str(&quiz.tool_reply()).expect("the reply is JSON")
}

#[test]
fn the_tool_takes_one_to_four_questions_of_two_to_four_choices() {
    let made = tool();
    assert_eq!((made["type"].as_str(), made["name"].as_str()), (Some("function"), Some(TOOL)));
    let questions = &made["inputSchema"]["properties"]["questions"];
    assert_eq!((questions["minItems"].as_u64(), questions["maxItems"].as_u64()), (Some(1), Some(4)));
    let options = &questions["items"]["properties"]["options"];
    assert_eq!((options["minItems"].as_u64(), options["maxItems"].as_u64()), (Some(2), Some(4)));
    assert_eq!(questions["items"]["required"], json!(["header", "question", "options"]));
    assert!(made["description"].as_str().is_some_and(|about| about.contains("Not for permission")));
}

#[test]
fn a_recorded_call_of_the_tool_is_read() {
    let params = request("ask", "item/tool/call");
    let quiz = Quiz::from_tool(&params["arguments"]).expect("good questions");
    assert_eq!(quiz.questions.len(), 2);
    let first = &quiz.questions[0];
    assert_eq!((first.header.as_str(), first.words.as_str()), ("Language", "Which language should I use?"));
    assert_eq!((first.choices.len(), first.choices[0].label.as_str()), (4, "Python (Recommended)"));
    assert!(first.choices[0].about.starts_with("Fast to write") && first.open && !first.many && !first.secret);
    assert_eq!((quiz.at, quiz.replies.len()), (0, 2));
}

#[test]
fn too_few_or_too_many_questions_or_choices_are_refused_with_the_reason() {
    let refused = |arguments: Value| Quiz::from_tool(&arguments).expect_err("refused");
    assert_eq!(refused(json!({})), "Give 1 to 4 questions.");
    assert_eq!(refused(json!({ "questions": [] })), "Give 1 to 4 questions.");
    let five: Vec<Value> = (0..5).map(|_| question("x", false)).collect();
    assert_eq!(refused(json!({ "questions": five })), "Give 1 to 4 questions.");
    let one = json!({ "header": "h", "question": "q?", "options": [option("One")] });
    assert_eq!(refused(json!({ "questions": [one] })), "Question 1 needs 2 to 4 options.");
    let five: Vec<Value> = ["a", "b", "c", "d", "e"].iter().map(|label| option(label)).collect();
    let many = json!({ "header": "h", "question": "q?", "options": five });
    assert_eq!(refused(json!({ "questions": [question("ok", false), many] })), "Question 2 needs 2 to 4 options.");
    let silent = json!({ "header": "h", "question": " ", "options": [option("One"), option("Two")] });
    assert_eq!(refused(json!({ "questions": [silent] })), "Question 1 has no question.");
    let nameless = json!({ "header": "h", "question": "q?", "options": [option("One"), option("")] });
    assert_eq!(refused(json!({ "questions": [nameless] })), "Question 1 has an option with no label.");
}

#[test]
fn control_characters_are_taken_out_and_a_long_header_is_cut() {
    let options = [json!({ "label": "O\u{1b}[31mne", "description": "a\nb\u{7}", "preview": "x\ty\u{1b}]0;t\u{7}\r\nz\n" }), option("Two")];
    let asked = json!({ "header": "A header that is long", "question": "Why\u{9b}2J\nnow?\u{0}", "options": options });
    let quiz = quiz(&[asked]);
    let first = &quiz.questions[0];
    assert_eq!((first.header.chars().count(), first.header.as_str()), (12, "A header th…"));
    assert_eq!(first.words, "Why2J now?");
    assert_eq!((first.choices[0].label.as_str(), first.choices[0].about.as_str()), ("O[31mne", "a b"));
    assert_eq!(first.choices[0].preview, ["x    y]0;t", "z"]);
    assert!(first.choices[1].preview.is_empty());
}

#[test]
fn one_question_is_answered_by_picking_a_choice() {
    let mut quiz = quiz(&[question("size", false)]);
    assert!(quiz.pick(1), "the only question is answered, so the answers go");
    assert_eq!(answers(&quiz), json!({ "answers": [{ "question": "Which size?", "picked": ["Two"], "typed": "" }] }));
}

#[test]
fn one_question_is_answered_by_typed_words_and_empty_words_answer_nothing() {
    let mut quiz = quiz(&[question("size", false)]);
    assert!(!quiz.write("  ") && quiz.at == 0);
    assert!(quiz.write(" a third one "));
    assert_eq!(answers(&quiz), json!({ "answers": [{ "question": "Which size?", "picked": [], "typed": "a third one" }] }));
}

#[test]
fn several_boxes_are_ticked_and_confirmed_and_the_typed_words_go_with_them() {
    let mut quiz = quiz(&[question("checks", true)]);
    assert!(!quiz.confirm(), "nothing is ticked");
    assert!(!quiz.pick(1) && !quiz.pick(0));
    assert_eq!(quiz.replies[0].picked, [0, 1]);
    assert!(!quiz.pick(0) && quiz.replies[0].picked == [1], "picking again takes the tick away");
    assert!(!quiz.write("and lint"));
    assert!(quiz.confirm());
    assert_eq!(answers(&quiz)["answers"][0], json!({ "question": "Which checks?", "picked": ["Two"], "typed": "and lint" }));
}

#[test]
fn several_questions_end_with_a_list_that_sends_the_answers() {
    let mut quiz = quiz(&[question("size", false), question("color", false)]);
    assert!(!quiz.pick(0) && quiz.at == 1);
    assert!(!quiz.pick(1) && quiz.sending() && quiz.current().is_none());
    quiz.back();
    assert_eq!(quiz.at, 1);
    quiz.back();
    quiz.back();
    assert_eq!(quiz.at, 0, "there is nothing before the first");
    assert!(!quiz.write("small") && quiz.at == 1, "typed words take the place of the pick");
    assert!(quiz.replies[0].picked.is_empty() && quiz.replies[0].typed == "small");
    quiz.forward();
    quiz.forward();
    assert!(quiz.sending(), "there is nothing after the list");
    assert!(quiz.send());
}

#[test]
fn sending_goes_back_to_a_question_that_has_no_answer() {
    let mut quiz = quiz(&[question("size", false), question("color", false)]);
    quiz.forward();
    assert!(!quiz.pick(0) && quiz.sending());
    assert!(!quiz.send());
    assert_eq!(quiz.at, 0);
}

#[test]
fn picking_a_choice_that_is_not_there_changes_nothing() {
    let mut quiz = quiz(&[question("size", false)]);
    assert!(!quiz.pick(2) && quiz.at == 0 && quiz.replies[0].picked.is_empty());
}

#[test]
fn the_engine_s_question_goes_back_under_its_id_in_the_engine_s_shape() {
    let params = request("plan", "item/tool/requestUserInput");
    let questions = params["questions"].as_array().expect("questions");
    let mut quiz = Quiz::from_engine(questions).expect("a question");
    assert_eq!((quiz.questions[0].id.as_str(), quiz.questions[0].header.as_str()), ("output_format", "Output"));
    assert!(quiz.questions[0].open && !quiz.questions[0].secret);
    assert!(quiz.pick(1));
    assert_eq!(quiz.engine_reply(), json!({ "answers": { "output_format": { "answers": ["TSV bytes + path"] } } }));
    quiz = Quiz::from_engine(questions).expect("a question");
    assert!(quiz.write("both"));
    assert_eq!(quiz.engine_reply(), json!({ "answers": { "output_format": { "answers": ["user_note: both"] } } }));
}

#[test]
fn an_engine_question_with_no_options_is_typed_and_a_secret_one_stays_secret() {
    let asked = json!({ "id": "token", "header": "Token", "question": "Paste the token.", "isOther": false, "isSecret": true, "options": null });
    let quiz = Quiz::from_engine(&[asked]).expect("a question");
    let first = &quiz.questions[0];
    assert!(first.choices.is_empty() && first.open && first.secret);
    assert!(Quiz::from_engine(&[]).is_none());
}

#[test]
fn an_engine_question_without_a_typed_answer_offers_only_its_options() {
    let asked = json!({ "id": "a", "header": "h", "question": "q?", "isOther": false, "options": [option("One"), option("Two")] });
    let mut quiz = Quiz::from_engine(&[asked]).expect("a question");
    assert!(!quiz.questions[0].open);
    assert!(!quiz.write("mine") && quiz.replies[0].typed.is_empty());
}
