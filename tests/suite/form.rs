//! A form an MCP server sends: its fields, the dialog for each, and the answer that goes back.
//! The description used here is the one the Codex engine 0.169.0 passed on from a test server.

use serde_json::{Value, json};
use triton_code::approval::{Answer, CardKind};
use triton_code::form::{Field, Kind, Picked, Place, agree_card, field_card, fields_from, form_reply, link_card, pick, typed};

use crate::recorded;

fn fields() -> Vec<Field> {
    let asked = recorded("form").into_iter().find(|(method, _)| method == "mcpServer/elicitation/request").expect("the form");
    fields_from(&asked.1["requestedSchema"])
}

fn field(name: &str) -> Field {
    fields().into_iter().find(|field| field.name == name).expect("the field")
}

fn place<'a>(picked: &'a [usize], trouble: &'a str) -> Place<'a> {
    Place { server: "asker", message: "Please fill in the order.", at: (2, 9), picked, trouble }
}

#[test]
fn the_fields_that_must_be_answered_come_first_and_every_kind_is_told_apart() {
    let fields = fields();
    assert_eq!(
        fields.iter().map(|field| field.name.as_str()).collect::<Vec<_>>(),
        ["name", "size", "color", "count", "email", "extras", "gift", "plain", "price"]
    );
    assert_eq!((fields[0].required, fields[1].required, fields[2].required), (true, true, false));
    assert_eq!((fields[0].label.as_str(), fields[0].about.as_str()), ("Your name", "As it should be printed"));
    assert_eq!(fields[0].kind, Kind::Text { least: 1, most: Some(20) });
    assert_eq!(field("count").kind, Kind::Number { whole: true, least: Some(1.0), most: Some(9.0) });
    assert_eq!((field("count").default, field("gift").kind), (Some(json!(2)), Kind::YesNo));
    assert_eq!(field("price").kind, Kind::Number { whole: false, least: None, most: None });
    let labels = |kind: &Kind| match kind {
        Kind::One(choices) | Kind::Many { choices, .. } => choices.iter().map(|choice| format!("{}={}", choice.value, choice.label)).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    assert_eq!(labels(&field("size").kind), ["\"s\"=Small", "\"m\"=Medium", "\"l\"=Large"]);
    assert_eq!(labels(&field("color").kind), ["\"r\"=Red", "\"b\"=Blue"]);
    assert_eq!(labels(&field("extras").kind), ["\"bow\"=A bow", "\"card\"=A card", "\"box\"=A box"]);
    assert_eq!(labels(&field("plain").kind), ["\"x\"=x", "\"y\"=y"]);
    assert!(matches!(field("extras").kind, Kind::Many { least: 0, most: Some(2), .. }));
    assert!(fields_from(&json!({ "type": "object" })).is_empty());
}

#[test]
fn a_field_with_choices_lists_them_by_number_and_an_optional_one_can_be_skipped() {
    let size = field_card(&field("size"), &place(&[], ""));
    assert_eq!((size.kind, size.title.as_str(), size.note.as_str(), size.question.as_str()), (CardKind::Form, "asker asks", "Field 3 of 9", "Size"));
    assert_eq!(size.options, ["Small", "Medium", "Large", "Cancel the form"]);
    assert_eq!(size.answers, [Answer::Pick, Answer::Pick, Answer::Pick, Answer::No]);
    assert_eq!(
        (size.body.clone(), size.summary.as_str(), size.entry.as_str()),
        (vec!["Please fill in the order.".to_string()], "Please fill in the order.", "")
    );
    let gift = field_card(&field("gift"), &place(&[], ""));
    assert_eq!(
        (gift.question.as_str(), gift.options.clone()),
        ("Is it a gift? (optional)", vec!["Yes", "No", "Skip this field", "Cancel the form"].into_iter().map(String::from).collect())
    );
    let extras = field_card(&field("extras"), &place(&[0, 2], "Pick 2 at most."));
    assert_eq!(extras.options, ["[x] A bow", "[ ] A card", "[x] A box", "Done", "Skip this field", "Cancel the form"]);
    assert_eq!(extras.question, "Pick 2 at most. Again: Extras (optional)");
}

#[test]
fn a_typed_field_says_what_to_type_and_what_an_empty_answer_does() {
    let name = field_card(&field("name"), &place(&[], ""));
    assert!(name.options.is_empty() && name.answers == [Answer::No]);
    assert_eq!(name.entry, "Type the answer, 20 characters at most, then press enter.");
    assert_eq!(name.body, ["Please fill in the order.", "As it should be printed"]);
    assert_eq!(field_card(&field("count"), &place(&[], "")).entry, "Type a whole number from 1 to 9, then press enter. Enter alone takes 2.");
    assert_eq!(field_card(&field("price"), &place(&[], "")).entry, "Type a number, then press enter. Enter alone skips this field.");
    assert_eq!(field_card(&field("email"), &place(&[], "")).entry, "Type the answer, then press enter. Enter alone skips this field.");
}

#[test]
fn picking_fills_a_field_switches_a_choice_or_says_what_is_wrong() {
    assert_eq!(pick(&field("gift"), 0, &[]), Picked::Filled(Some(json!(true))));
    assert_eq!(pick(&field("gift"), 1, &[]), Picked::Filled(Some(json!(false))));
    assert_eq!(pick(&field("gift"), 2, &[]), Picked::Filled(None));
    assert_eq!(pick(&field("size"), 1, &[]), Picked::Filled(Some(json!("m"))));
    assert_eq!(pick(&field("color"), 2, &[]), Picked::Filled(None));
    assert_eq!(pick(&field("extras"), 1, &[]), Picked::Toggled(1));
    assert_eq!(pick(&field("extras"), 3, &[2, 0]), Picked::Filled(Some(json!(["bow", "box"]))));
    assert_eq!(pick(&field("extras"), 3, &[0, 1, 2]), Picked::Trouble("Pick 2 at most.".to_string()));
    assert_eq!(pick(&field("extras"), 3, &[]), Picked::Filled(Some(json!([]))));
    assert_eq!(pick(&field("extras"), 4, &[0]), Picked::Filled(None));
    let two: Field = fields_from(&json!({ "properties": { "tags": { "type": "array", "minItems": 2, "items": { "enum": ["a", "b"] } } } })).remove(0);
    assert_eq!(pick(&two, 2, &[1]), Picked::Trouble("Pick 2 or more.".to_string()));
}

#[test]
fn a_typed_answer_is_checked_against_what_the_field_takes() {
    let ok = |name: &str, text: &str| typed(&field(name), text).unwrap_or_else(|trouble| panic!("{name} {text}: {trouble}"));
    let trouble = |name: &str, text: &str| typed(&field(name), text).expect_err("trouble");
    assert_eq!((ok("name", "  Ada "), ok("email", ""), ok("count", ""), ok("count", "7")), (Some(json!("Ada")), None, Some(json!(2)), Some(json!(7))));
    assert_eq!((ok("price", "2.5"), ok("price", "3")), (Some(json!(2.5)), Some(json!(3.0))));
    assert_eq!(trouble("name", ""), "This field cannot stay empty.");
    assert_eq!(trouble("name", "a name that is far too long"), "That is longer than 20 characters.");
    assert_eq!(
        (trouble("count", "many"), trouble("count", "2.5")),
        ("\"many\" is not a whole number.".to_string(), "\"2.5\" is not a whole number.".to_string())
    );
    assert_eq!(
        (trouble("count", "0"), trouble("count", "10"), trouble("price", "inf")),
        ("That is less than 1.".to_string(), "That is more than 9.".to_string(), "\"inf\" is not a number.".to_string())
    );
    let long: Field = fields_from(&json!({ "properties": { "code": { "type": "string", "minLength": 4 } }, "required": ["code"] })).remove(0);
    assert_eq!(typed(&long, "abc"), Err("That is shorter than 4 characters.".to_string()));
}

#[test]
fn the_answer_holds_each_answered_field_by_name() {
    let filled: Vec<(String, Value)> = vec![("name".to_string(), json!("Ada")), ("extras".to_string(), json!(["bow"]))];
    assert_eq!(form_reply(&filled), json!({ "action": "accept", "content": { "name": "Ada", "extras": ["bow"] } }));
    assert_eq!(form_reply(&[]), json!({ "action": "accept", "content": {} }));
}

#[test]
fn an_address_is_shown_whole_and_a_form_without_fields_is_a_yes_or_no() {
    let link = link_card("asker", "Open this page to confirm the order.", "http://127.0.0.1:8094/pay?order=77", true);
    assert_eq!((link.kind, link.title.as_str(), link.question.as_str()), (CardKind::Link, "asker asks", "Open this address in your browser?"));
    assert_eq!(link.body, ["Open this page to confirm the order.", "http://127.0.0.1:8094/pay?order=77"]);
    assert_eq!(
        (link.options.clone(), link.answers.clone(), link.summary.as_str()),
        (vec!["Yes, open it".to_string(), "No".to_string()], vec![Answer::Once, Answer::No], "Open http://127.0.0.1:8094/pay?order=77")
    );
    assert_eq!(link_card("asker", "", "https://x.test", false).options, ["Yes", "No"]);
    let agree = agree_card("asker", "Delete the draft?\nIt cannot be undone.");
    assert_eq!(
        (agree.body.len(), agree.options.clone(), agree.answers.clone()),
        (2, vec!["Yes".to_string(), "No".to_string()], vec![Answer::Once, Answer::No])
    );
}
