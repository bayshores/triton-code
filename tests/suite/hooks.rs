//! `/hooks`: what it understands, how the hooks are listed, and how one is
//! trusted. The shapes are what the Codex engine 0.169.0 sent for a test
//! plugin with hooks.

use serde_json::{Value, json};
use triton_code::args::Mode;
use triton_code::hooks::{HookAsk, Trust, USAGE, hook_note, hooks_from, hooks_text, parse_hooks, pick_hook, trust_write, untrust_write, when};
use triton_code::protocol::Incoming;

use crate::session::{answer, methods, notice, open, open_plain, said};

const KEY: &str = "hookkit@team:hooks/hooks.json:user_prompt_submit:0:0";

/// The engine's answer to `hooks/list`, cut down to what is read.
fn listed(first: &str) -> Value {
    let hook = |key: &str, event: &str, command: &str, trust: &str| {
        json!({ "key": key, "eventName": event, "handlerType": "command", "command": command, "source": "plugin", "pluginId": "hookkit@team",
                "currentHash": "sha256:aa/sha256:bb", "trustStatus": trust, "enabled": true, "isManaged": false })
    };
    let own = json!({ "key": "user:stop:0:0", "eventName": "stop", "handlerType": "prompt", "source": "user", "pluginId": null, "currentHash": "sha256:cc", "trustStatus": "managed" });
    json!({ "data": [{ "cwd": "/work", "hooks": [hook(KEY, "userPromptSubmit", "sh check.sh", first), hook("k2", "postToolUse", "sh after.sh", "modified"), own], "warnings": [], "errors": [] }] })
}

#[test]
fn the_line_after_hooks_is_read() {
    assert_eq!(parse_hooks(""), Ok(HookAsk::List));
    assert_eq!(parse_hooks(" list "), Ok(HookAsk::List));
    assert_eq!(parse_hooks("trust 2"), Ok(HookAsk::Trust(2)));
    assert_eq!(parse_hooks("untrust 1"), Ok(HookAsk::Untrust(1)));
    for wrong in ["trust", "trust 0", "trust two", "untrust 1 2", "remove 1"] {
        assert_eq!(parse_hooks(wrong), Err(USAGE.to_string()), "{wrong}");
    }
}

#[test]
fn the_hooks_are_read_from_the_engine_s_answer() {
    let hooks = hooks_from(&listed("untrusted"));
    let seen: Vec<(&str, &str, &str, Trust)> = hooks.iter().map(|hook| (hook.from.as_str(), hook.event.as_str(), hook.command.as_str(), hook.trust)).collect();
    let expected = [
        ("hookkit", "userPromptSubmit", "sh check.sh", Trust::Untrusted),
        ("hookkit", "postToolUse", "sh after.sh", Trust::Changed),
        ("user", "stop", "(a prompt hook)", Trust::Managed),
    ];
    assert_eq!(seen, expected);
    assert_eq!((hooks[0].key.as_str(), hooks[0].hash.as_str()), (KEY, "sha256:aa/sha256:bb"));
    assert!(hooks_from(&json!({})).is_empty());
}

#[test]
fn the_list_says_where_a_hook_comes_from_when_it_runs_and_whether_it_runs() {
    let expected = "Hooks
  1. hookkit   when you send a message   does not run: not trusted
       sh check.sh
  2. hookkit   after a tool ran   does not run: changed since you trusted it
       sh after.sh
  3. user      when the agent finishes a turn   runs: set by whoever manages this computer
       (a prompt hook)
Let one run: /hooks trust <number>     Stop one: /hooks untrust <number>
A hook is a command that a plugin runs by itself at a certain moment, for example each time you send a message.
Read a hook's command before you trust it: it runs without asking.";
    assert_eq!(hooks_text(&hooks_from(&listed("untrusted"))), expected);
    assert!(hooks_text(&[]).starts_with("No hooks. A hook is a command"));
    assert_eq!((when("preToolUse"), when("somethingNew")), ("before a tool runs".to_string(), "at somethingNew".to_string()));
}

#[test]
fn a_hook_is_picked_by_its_number_and_a_managed_one_cannot_be_changed() {
    let hooks = hooks_from(&listed("untrusted"));
    assert_eq!(pick_hook(&hooks, 2).map(|hook| hook.key.as_str()), Ok("k2"));
    assert_eq!(pick_hook(&hooks, 4).map(|hook| hook.key.as_str()), Err("No hook has the number 4. /hooks lists them.".to_string()));
    assert_eq!(pick_hook(&hooks, 0).map(|hook| hook.key.as_str()), Err("No hook has the number 0. /hooks lists them.".to_string()));
    let managed = pick_hook(&hooks, 3).map(|hook| hook.key.as_str());
    assert_eq!(managed, Err("Hook 3 is set by whoever manages this computer; it cannot be changed here.".to_string()));
}

#[test]
fn trust_is_written_and_taken_back_in_the_engine_s_settings() {
    let hooks = hooks_from(&listed("untrusted"));
    let trusted = json!({ "keyPath": "hooks.state", "mergeStrategy": "upsert", "value": { KEY: { "trusted_hash": "sha256:aa/sha256:bb" } } });
    assert_eq!(trust_write(&hooks[0]), trusted);
    assert_eq!(untrust_write(&hooks[0]), json!({ "keyPath": format!("hooks.state.\"{KEY}\""), "mergeStrategy": "replace", "value": null }));
    let mut win = hooks[0].clone();
    win.key = r#"p@m:hooks\hooks.json:"0""#.to_string();
    assert_eq!(untrust_write(&win)["keyPath"], r#"hooks.state."p@m:hooks\\hooks.json:\"0\"""#);
}

#[test]
fn a_hook_that_ran_quietly_is_not_mentioned_and_one_that_blocked_or_failed_is() {
    let run = |event: &str, status: &str, entries: Value| json!({ "eventName": event, "status": status, "entries": entries });
    assert_eq!(hook_note(&run("userPromptSubmit", "completed", json!([{ "kind": "context", "text": "The secret word is plum." }]))), None);
    assert_eq!(hook_note(&run("postToolUse", "completed", json!([]))), None);
    let blocked = hook_note(&run("userPromptSubmit", "blocked", json!([{ "kind": "feedback", "text": "The test hook blocks this message." }])));
    assert_eq!(blocked.as_deref(), Some("A hook stopped your message; the model did not get it: The test hook blocks this message.\n/hooks lists the hooks."));
    let tool = hook_note(&run("preToolUse", "blocked", json!([{ "kind": "feedback", "text": "Not this file." }])));
    assert_eq!(tool.as_deref(), Some("A hook (before a tool runs) blocked this: Not this file.\n/hooks lists the hooks."));
    let failed = hook_note(&run("stop", "failed", json!([])));
    assert_eq!(failed.as_deref(), Some("A hook (when the agent finishes a turn) failed: it gave no reason\n/hooks lists the hooks."));
    let warned =
        hook_note(&run("postToolUse", "completed", json!([{ "kind": "context", "text": "quiet" }, { "kind": "warning", "text": "Tests were not run." }])));
    assert_eq!(warned.as_deref(), Some("A hook (after a tool ran) says: Tests were not run.\n/hooks lists the hooks."));
}

#[test]
fn hooks_lists_them_and_trusting_one_writes_the_settings_and_lists_again() {
    let (mut session, mut link) = open_plain("hooks-trust", Mode::Auto);
    session.line(&mut link, "/hooks");
    let (method, params) = link.requests.last().expect("a request");
    assert_eq!((method.as_str(), params["cwds"].as_array().map(Vec::len)), ("hooks/list", Some(1)));
    answer(&mut session, &mut link, 3, listed("untrusted"));
    assert!(said(&session).contains("1. hookkit   when you send a message   does not run: not trusted"));
    session.line(&mut link, "/hooks trust 1");
    answer(&mut session, &mut link, 4, listed("untrusted"));
    let (method, params) = link.requests.last().expect("a request");
    assert_eq!((method.as_str(), &params["value"][KEY]["trusted_hash"]), ("config/value/write", &json!("sha256:aa/sha256:bb")));
    answer(&mut session, &mut link, 5, json!({ "status": "ok" }));
    assert_eq!(methods(&link).last(), Some(&"hooks/list"));
    answer(&mut session, &mut link, 6, listed("trusted"));
    let text = said(&session);
    let (done, from_now) = ("Hook 1 of hookkit may run now: sh check.sh", "This counts for conversations started from now on; /clear starts one.");
    assert!(text.contains(done) && text.contains(from_now) && text.contains("1. hookkit   when you send a message   runs\n"), "{text}");
}

#[test]
fn untrusting_removes_the_entry_and_a_change_that_is_not_one_only_says_so() {
    let (mut session, mut link) = open("hooks-untrust", Mode::Auto);
    session.line(&mut link, "/hooks untrust 1");
    answer(&mut session, &mut link, 3, listed("trusted"));
    let (method, params) = link.requests.last().expect("a request");
    assert_eq!(
        (method.as_str(), params),
        ("config/value/write", &json!({ "keyPath": format!("hooks.state.\"{KEY}\""), "mergeStrategy": "replace", "value": null }))
    );
    answer(&mut session, &mut link, 4, json!({ "status": "ok" }));
    answer(&mut session, &mut link, 5, listed("untrusted"));
    assert!(said(&session).contains("Hook 1 of hookkit does not run any more: sh check.sh"));
    let asked = link.requests.len();
    session.line(&mut link, "/hooks untrust 1");
    answer(&mut session, &mut link, 6, listed("untrusted"));
    session.line(&mut link, "/hooks trust 9");
    answer(&mut session, &mut link, 7, listed("untrusted"));
    session.line(&mut link, "/hooks trust");
    let text = said(&session);
    assert!(
        text.contains("Hook 1 is not trusted; it does not run.")
            && text.contains("No hook has the number 9.")
            && text.contains("/hooks untrust <number>   stop it again"),
        "{text}"
    );
    assert_eq!(link.requests.len(), asked + 2, "only the two lists were asked for");
    session.incoming(&mut link, Incoming::Answer { id: 99, outcome: Ok(json!({})) });
}

#[test]
fn a_hook_that_stops_a_message_is_said_and_a_quiet_one_is_not() {
    let (mut session, mut link) = open("hooks-ran", Mode::Auto);
    let run = |status: &str, kind: &str, text: &str| json!({ "threadId": "t1", "turnId": "u1", "run": { "eventName": "userPromptSubmit", "status": status, "entries": [{ "kind": kind, "text": text }] } });
    notice(&mut session, &mut link, "hook/completed", run("completed", "context", "The secret word is plum."));
    assert!(!said(&session).contains("hook"), "{}", said(&session));
    notice(&mut session, &mut link, "hook/completed", run("blocked", "feedback", "The test hook blocks this message."));
    assert!(said(&session).contains("A hook stopped your message; the model did not get it: The test hook blocks this message."));
}
