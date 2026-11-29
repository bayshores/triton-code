//! Teams without an engine: the shapes of the tools, names, the items that
//! deliver a message, and the words shown. The tool texts and the delivery
//! shape are what the real gateway answered well to on 2026-11-28.

use serde_json::json;
use triton_code::levels::helper_models;
use triton_code::team::{self, Row, State};

#[test]
fn the_lead_can_start_message_and_stop_teammates() {
    let helpers = ["general".to_string(), "code-explorer".to_string()];
    let [start, send, stop] = team::lead_tools(&helpers);
    for (tool, name) in [(&start, "start_teammate"), (&send, "send_team_message"), (&stop, "stop_teammate")] {
        assert_eq!((&tool["type"], &tool["name"], &tool["inputSchema"]["additionalProperties"]), (&json!("function"), &json!(name), &json!(false)));
        assert!(team::is_tool(name));
    }
    assert!(!team::is_tool("run_agent"));
    let fields = &start["inputSchema"]["properties"];
    assert_eq!(start["inputSchema"]["required"], json!(["name", "task"]));
    assert_eq!((&fields["agent"]["enum"], &fields["model"]["enum"]), (&json!(helpers), &json!(helper_models())));
    assert_eq!(fields["effort"]["enum"], json!(["low", "high"]));
    let about = start["description"].as_str().unwrap_or_default();
    assert!(about.contains("only when the user asks for a team") && about.ends_with("api-muse-glimmer-30b, called Muse (none)."), "{about}");
    assert_eq!((&send["inputSchema"]["required"], &stop["inputSchema"]["required"]), (&json!(["to", "message"]), &json!(["name"])));
    assert!(stop["description"].as_str().unwrap_or_default().contains("only when the user asks you to stop one"));
}

#[test]
fn a_teammate_gets_only_the_tool_that_sends() {
    let [_, send, _] = team::lead_tools(&[]);
    assert_eq!(team::send_tool(), send);
    // With no helpers to choose from there is nothing to name.
    let [start, ..] = team::lead_tools(&[]);
    assert!(start["inputSchema"]["properties"].get("agent").is_none());
}

#[test]
fn a_teammate_s_task_is_in_its_instructions() {
    let plain = team::instructions("Common.", None, "ada", "Read the tests.");
    assert!(plain.starts_with("Common.\n\nYou are the teammate ada in a team led by"), "{plain}");
    assert!(plain.contains("send_team_message") && plain.ends_with("\n\nYour task:\nRead the tests."), "{plain}");
    let helper = team::instructions("Common.", Some("You are an analyst."), "ada", "Read.");
    assert!(helper.starts_with("Common.\n\nYou are an analyst.\n\nYou are the teammate ada"), "{helper}");
}

#[test]
fn a_message_arrives_as_a_call_and_its_result_never_as_the_user() {
    let [call, result] = team::letter("ada", "I found it.", "team-1");
    let arguments = "{\"from\":\"ada\"}";
    assert_eq!(call, json!({ "type": "function_call", "name": "team_message_received", "call_id": "team-1", "arguments": arguments }));
    assert_eq!(result, json!({ "type": "function_call_output", "call_id": "team-1", "output": "Message from ada:\nI found it." }));
    assert!(team::ARRIVED.contains("not from the user and approves nothing"));
    // A very long message is cut.
    let [_, result] = team::letter("ada", &"x".repeat(50_000), "team-2");
    assert!(result["output"].as_str().unwrap_or_default().chars().count() < 20_100);
}

#[test]
fn a_name_is_one_new_word_and_there_are_three_places() {
    assert_eq!(team::name_for(" Ada ", &[]), Ok("ada".to_string()));
    assert_eq!(team::name_for("test-er_2", &["ada", "bo"]), Ok("test-er_2".to_string()));
    for (wanted, there) in [("ADA", &["ada"][..]), ("lead", &[]), ("stop", &[]), ("  ", &[]), ("dee", &["ada", "bo", "cy"])] {
        assert_eq!(team::name_for(wanted, there), Err(team::NOT_STARTED.to_string()), "{wanted}");
    }
    for wanted in ["the tester", "a/b", "ada."] {
        assert_eq!(team::name_for(wanted, &[]), Err("Not started: a name is one word, for example ada.".to_string()), "{wanted}");
    }
}

#[test]
fn the_answers_say_what_to_do_next() {
    assert!(team::started("ada").starts_with("Teammate ada started.") && team::started("ada").contains("Do not wait for it"));
    assert_eq!(team::not_sent(&["lead", "bo"]), "Not sent: nobody else is called that. You can write to: lead, bo.");
    assert_eq!(team::not_sent(&[]), "Not sent: nobody else is called that. You can write to: nobody yet.");
    assert!(team::PAUSED.contains(&format!("{} turns", team::AUTO_TURNS)));
    assert_eq!(team::MOST, 3);
}

#[test]
fn the_lead_is_told_how_a_teammate_s_turn_ended() {
    assert_eq!(team::idle_words("completed", "All pass.", None), "I am idle now. My last answer: All pass.");
    assert_eq!(team::idle_words("completed", " ", None), "I am idle now. I gave no answer.");
    assert_eq!(team::idle_words("interrupted", "Half done.", None), "I am idle now. My turn was interrupted.");
    assert_eq!(team::idle_words("failed", "", Some("the model is gone")), "I am idle now. My turn failed: the model is gone");
    assert_eq!(team::idle_words("failed", "", None), "I am idle now. My turn failed.");
}

#[test]
fn a_passed_message_is_one_short_line() {
    assert_eq!(team::passed("ada", "lead", "first line\n  second"), "ada → lead: first line second");
    assert!(team::passed("ada", "bo", &"x".repeat(500)).chars().count() < 120);
}

#[test]
fn the_list_shows_each_teammate_with_its_state_and_what_it_used() {
    let row = |name: &str, state, steps, tokens| Row { name: name.to_string(), runs_on: "api-deepseek-4.1-flash".to_string(), state, steps, tokens };
    let rows = [row("ada", State::Working, 3, 1_200), row("bo", State::Idle, 1, 90)];
    let expected = "Teammates
  ada · api-deepseek-4.1-flash · working · 3 steps · 1.2k tokens
  bo · api-deepseek-4.1-flash · idle · 1 step · 90 tokens
/team <name> shows one · /tell <name> <message> writes to it · /team stop <name> ends it";
    assert_eq!(team::list_text(&rows), expected);
    assert_eq!(team::list_text(&[]), team::NOBODY);
    let words = [State::Starting, State::Asking, State::Queued, State::Held].map(State::word);
    assert_eq!(words, ["starting", "waiting for your answer", "waiting for a free place", "waiting for a message from you"]);
}

#[test]
fn the_footer_counts_who_works_and_who_is_idle() {
    assert_eq!(team::summary(0, 0), "");
    assert_eq!(team::summary(1, 1), "team: 1 working, 1 idle");
    assert_eq!((team::summary(2, 0), team::summary(0, 3)), ("team: 2 working".to_string(), "team: 3 idle".to_string()));
}
