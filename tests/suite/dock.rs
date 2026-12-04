//! The input area: its rows, the lists, the key list and the approval dialog.

use serde_json::json;
use triton_code::agent_bar::Bar;
use triton_code::approval::{change_card, command_card, plan_card, tool_card};
use triton_code::args::Mode;
use triton_code::commands::MenuItem;
use triton_code::dock::{Area, Dock, DockState, Spot, build_dock, layout_input, list_matches};
use triton_code::form::{Place, field_card, fields_from};
use triton_code::rows::Ctx;
use triton_code::theme::PLAIN;
use triton_code::transcript::{ChangeKind, FileChange};
use triton_code::update::Found;

pub const CTX: Ctx = Ctx { theme: PLAIN, width: 60, cwd: Some("/work"), home: "/home/x", verbose: false, now: 0, utc_offset: 0 };

pub const BASE: DockState = DockState {
    mode: Mode::Auto,
    model: "api-glm-5.3",
    effort: "",
    branch: "main",
    context: Some(4),
    busy: false,
    seconds: 0,
    tokens: 0,
    frame: 0,
    word: "Surfing",
    shell: false,
    asking: None,
    panel: None,
    choice: 0,
    chars: &[],
    cursor: 0,
    queued: &[],
    menu: 0,
    menu_off: false,
    help: false,
    team: (0, 0),
    notice: "",
    skills: &[],
    files: &[],
    rows: 0,
    locked: false,
    bar: Bar { agents: &[], shown: None, focus: None },
    talk: None,
    update: None,
    vim: "",
    search: None,
    status_line: "",
    background: 0,
};

fn chars(text: &str) -> Vec<char> {
    text.chars().collect()
}

fn typed<'a>(chars: &'a [char]) -> DockState<'a> {
    DockState { chars, cursor: chars.len(), ..BASE }
}

pub fn dock(state: &DockState) -> Dock {
    build_dock(state, &CTX)
}

#[test]
fn the_idle_area_is_a_rule_the_prompt_a_rule_the_status_row_and_the_mode_row() {
    let made = dock(&BASE);
    let rule = "─".repeat(60);
    assert_eq!(made.lines, ["", rule.as_str(), "ψ ", rule.as_str(), "  api-glm-5.3 · main · 4% context", "  auto · shift+tab switches · / commands · ? keys"]);
    assert_eq!((made.row, made.col), (2, 2));
    let bare = dock(&DockState { branch: "", context: None, mode: Mode::Plan, ..BASE });
    assert_eq!(&bare.lines[4..], ["  api-glm-5.3", "  plan · shift+tab switches · / commands · ? keys"]);
    // The effort stands after the model, only when one is sent.
    assert_eq!(dock(&DockState { effort: "low", ..BASE }).lines[4], "  api-glm-5.3 · effort low · main · 4% context");
}

#[test]
fn a_turn_shows_the_wave_the_word_the_seconds_and_the_tokens() {
    let made = dock(&DockState { busy: true, seconds: 4, tokens: 651, frame: 2, ..BASE });
    assert_eq!(&made.lines[..3], ["", "≋ Surfing… 4s · 651 tokens", ""]);
    assert_eq!(made.lines.last().map(String::as_str), Some("  auto · esc stops the turn · enter queues a message"));
    let fresh = dock(&DockState { busy: true, ..BASE });
    assert_eq!(fresh.lines[1], "∼ Surfing…");
    let shell = dock(&DockState { busy: true, shell: true, seconds: 2, tokens: 9_000, ..BASE });
    assert_eq!(shell.lines[1], "∼ Running… 2s · 9.0k tokens");
}

#[test]
fn messages_typed_during_a_turn_wait_above_the_working_row() {
    let queued = ["first  one\nmore".to_string(), "second".to_string()];
    let made = dock(&DockState { busy: true, seconds: 1, queued: &queued, ..BASE });
    assert_eq!(&made.lines[..6], ["", "▌ first one more", "▌ second", "  queued · sends when this turn ends", "", "∼ Surfing… 1s"]);
}

#[test]
fn long_input_wraps_between_words_under_the_prompt_and_every_character_has_a_place() {
    let (rows, spots) = layout_input(&chars(&"a".repeat(45)), 40, 0);
    assert_eq!(rows, [format!("ψ {}", "a".repeat(37)), format!("  {}", "a".repeat(8))]);
    assert_eq!(spots[45], Spot { row: 1, col: 10 });
    let (rows, spots) = layout_input(&chars("one two three four"), 14, 0);
    assert_eq!(rows, ["ψ one two ", "  three four"]);
    assert_eq!((spots[18], spots[8]), (Spot { row: 1, col: 12 }, Spot { row: 1, col: 2 }));
    let (rows, spots) = layout_input(&chars("ab\ncd"), 40, 0);
    assert_eq!(rows, ["ψ ab", "  cd"]);
    assert_eq!(spots[3], Spot { row: 1, col: 2 });
}

#[test]
fn a_shell_line_has_its_own_prompt_and_hint() {
    let line = chars("!ls -la");
    let made = dock(&typed(&line));
    assert_eq!(made.lines[2], "! ls -la");
    assert_eq!((made.row, made.col), (2, 8));
    assert_eq!(made.lines.last().map(String::as_str), Some("  shell command · runs here · the agent sees the output"));
}

#[test]
fn a_slash_opens_the_commands_and_a_dollar_sign_the_skills() {
    let names = |text: &str, skills: &[MenuItem]| list_matches(text, skills).into_iter().map(|item| item.name).collect::<Vec<_>>();
    assert_eq!(names("/mo", &[]), ["/model", "/mode"]);
    assert_eq!(names("/mode", &[]), ["/mode", "/model"]);
    assert!(names("/mode sup", &[]).is_empty() && names("hello", &[]).is_empty());
    let skills = [
        MenuItem { name: "$retide".to_string(), about: "Again.".to_string() },
        MenuItem { name: "$tide-word".to_string(), about: "Gives the tide word.".to_string() },
    ];
    assert_eq!(names("$ti", &skills), ["$tide-word", "$retide"]);
    // A plugin's commands are offered after a slash with Triton Code's own, and never after a dollar sign.
    let extra = [MenuItem { name: "/model-card".to_string(), about: "Write a model card (plugin kit)".to_string() }, skills[0].clone()];
    assert_eq!(names("/mode", &extra), ["/mode", "/model", "/model-card"]);
    assert_eq!(names("$", &extra), ["$retide"]);
    let line = chars("/mo");
    let made = dock(&DockState { menu: 1, ..typed(&line) });
    assert_eq!(
        &made.lines[..4],
        ["", "    /model        Show or switch the model", "  ▸ /mode         Switch: supervised | edits | auto | full …", "─".repeat(60).as_str()]
    );
    assert_eq!(made.list.map(|list| (list.top, list.start, list.count)), Some((1, 0, 2)));
    assert_eq!(made.input.0, 4);
    assert!(dock(&DockState { menu_off: true, ..typed(&line) }).list.is_none());
}

#[test]
fn a_long_list_shows_a_window_that_follows_the_chosen_row() {
    let line = chars("/");
    let top = dock(&typed(&line));
    assert_eq!(top.list.map(|list| (list.start, list.count)), Some((0, 6)));
    assert_eq!(top.lines[7], "    32 more · ↑↓ to move, or keep typing");
    let down = dock(&DockState { menu: 21, ..typed(&line) });
    assert_eq!(down.list.map(|list| (list.start, list.count)), Some((16, 6)));
    assert!(down.lines[6].starts_with("  ▸ /config"));
}

#[test]
fn files_for_a_mention_are_listed_with_a_long_path_keeping_its_end() {
    let line = chars("see @ma");
    let files = ["src/main.rs".to_string(), format!("{}/main.rs", "deep".repeat(20))];
    let made = dock(&DockState { files: &files, ..typed(&line) });
    assert_eq!(made.lines[1], "  ▸ src/main.rs");
    assert!(made.lines[2].starts_with("    …") && made.lines[2].ends_with("/main.rs"));
}

#[test]
fn the_key_list_takes_the_place_of_the_bottom_rows() {
    let made = dock(&DockState { help: true, ..BASE });
    assert_eq!(made.lines.len(), 4 + 17);
    assert_eq!(made.lines[4], "  /          commands");
    let wide = build_dock(&DockState { help: true, ..BASE }, &Ctx { width: 100, ..CTX });
    assert_eq!(wide.lines[4], "  /          commands           $          skills             @          mention a file");
    assert_eq!(wide.lines.len(), 4 + 6);
    assert!(made.lines.iter().any(|row| row.trim_end() == "  ctrl+r     search earlier inputs"));
    assert!(made.lines.iter().any(|row| row.trim_end() == "  ctrl+g     write in your editor"));
}

#[test]
fn with_vim_keys_the_mode_row_starts_with_the_vim_mode() {
    let made = dock(&DockState { vim: "NORMAL", ..BASE });
    assert_eq!(made.lines.last().map(String::as_str), Some("  NORMAL · auto · shift+tab switches · / commands · ? keys"));
}

#[test]
fn a_search_shows_its_words_on_the_mode_row() {
    let found = dock(&DockState { search: Some(("fix", true)), ..BASE });
    assert_eq!(found.lines.last().map(String::as_str), Some("  search earlier: fix · ctrl+r older · enter takes it"));
    let none = dock(&DockState { search: Some(("zz", false)), ..BASE });
    assert_eq!(none.lines.last().map(String::as_str), Some("  search earlier: zz · nothing found · esc leaves"));
}

#[test]
fn a_notice_takes_the_mode_row() {
    let made = dock(&DockState { notice: "Press ctrl+c again to exit", ..BASE });
    assert_eq!(made.lines.last().map(String::as_str), Some("  Press ctrl+c again to exit"));
}

#[test]
fn a_command_s_approval_shows_the_command_the_question_and_numbered_answers() {
    let card = command_card(&json!({ "command": "/bin/zsh -lc 'touch a.txt'", "reason": "needs to write", "availableDecisions": ["accept", "cancel"] }));
    let made = dock(&DockState { asking: Some(&card), choice: 1, ..BASE });
    let dashes = "╌".repeat(60);
    let expected = [
        "",
        &format!("── approve {}", "─".repeat(49)),
        " Run command",
        " needs to write",
        &dashes,
        "  touch a.txt",
        &dashes,
        " Run this command?",
        "   1. Yes",
        " ▸ 2. No",
        "",
        " ↑↓ choose · enter confirm · 1-9 pick · esc says no",
    ];
    assert_eq!(made.lines, expected);
    assert_eq!((made.answers.clone(), made.row, made.col), (vec![Area { top: 8, count: 1, row: 0 }, Area { top: 9, count: 1, row: 1 }], 9, 0));
}

#[test]
fn a_change_s_approval_shows_the_numbered_lines_and_a_plan_s_only_the_question() {
    let file = FileChange { path: "/work/p.txt".to_string(), kind: ChangeKind::Add, diff: "one\ntwo\n".to_string() };
    let card = change_card(&[file], &json!({}), Some("/work"), "/home/x");
    let made = dock(&DockState { asking: Some(&card), ..BASE });
    let at = made.lines.iter().position(|row| row.starts_with('╌')).expect("a preview");
    assert_eq!(&made.lines[at + 1..at + 4], [" p.txt", " 1 +one", " 2 +two"]);
    assert!(made.lines.contains(&" Create p.txt?".to_string()) && made.lines.contains(&" ▸ 1. Yes".to_string()));
    let plan = plan_card("# Steps\n1. Read");
    let made = dock(&DockState { asking: Some(&plan), ..BASE });
    assert!(!made.lines.iter().any(|row| row.contains("Steps") || row.starts_with('╌')));
    assert_eq!(&made.lines[made.answers[0].top..made.answers[0].top + 3], [" ▸ 1. Yes, in auto mode", "   2. Yes, in edits mode", "   3. No, keep planning"]);
}

#[test]
fn a_tool_s_approval_shows_what_the_tool_is_given_and_leaves_out_an_empty_preview() {
    let meta = json!({ "tool_name": "roll", "tool_description": "Roll the die.", "tool_params": { "sides": 6 }, "persist": ["session"] });
    let card = tool_card(&json!({ "serverName": "dice", "_meta": meta }));
    let made = dock(&DockState { asking: Some(&card), ..BASE });
    let dashes = "╌".repeat(60);
    let expected = [
        "",
        &format!("── approve {}", "─".repeat(49)),
        " Use tool",
        " Roll the die.",
        &dashes,
        "  sides: 6",
        &dashes,
        " Let dice run roll?",
        " ▸ 1. Yes",
        "   2. Yes, and don't ask again for this tool in this",
        "      session",
        "   3. No",
        "",
        " ↑↓ choose · enter confirm · 1-9 pick · esc says no",
    ];
    assert_eq!(made.lines, expected);
    let bare = tool_card(&json!({ "serverName": "dice", "_meta": { "tool_name": "roll", "tool_params": {} } }));
    let made = dock(&DockState { asking: Some(&bare), ..BASE });
    assert_eq!(&made.lines[2..4], [" Use tool", " Let dice run roll?"]);
}

#[test]
fn a_typed_field_shows_what_to_type_and_the_line_being_typed() {
    let field = fields_from(&json!({ "properties": { "name": { "type": "string", "title": "Your name" } }, "required": ["name"] })).remove(0);
    let card = field_card(&field, &Place { server: "asker", message: "Please fill in the order.", at: (0, 1), picked: &[], trouble: "" });
    let chars: Vec<char> = "Ada".chars().collect();
    let made = dock(&DockState { asking: Some(&card), chars: &chars, cursor: 3, ..BASE });
    let dashes = "╌".repeat(60);
    let expected = [
        "",
        &format!("── answer {}", "─".repeat(50)),
        " asker asks",
        &dashes,
        "  Please fill in the order.",
        &dashes,
        " Your name",
        " Type the answer, then press enter.",
        "ψ Ada",
        "",
        " enter confirm · esc cancels the form",
    ];
    assert_eq!(made.lines, expected);
    assert_eq!((made.row, made.col, made.answers.len(), made.input.0), (8, 5, 0, 8));
}

#[test]
fn with_teammates_the_mode_row_counts_them_and_says_what_escape_stops() {
    for (busy, team, start) in [
        (false, (0, 1), "  auto · team: 1 idle · shift+tab switches"),
        (false, (1, 0), "  auto · team: 1 working · esc stops the team"),
        (true, (0, 1), "  auto · team: 1 idle · esc stops the turn"),
        (true, (1, 1), "  auto · team: 1 working, 1 idle · esc stops all"),
    ] {
        let row = dock(&DockState { busy, team, ..BASE }).lines.last().cloned().unwrap_or_default();
        assert!(row.starts_with(start), "{row}");
    }
}

#[test]
fn an_update_is_told_at_the_right_of_the_status_row() {
    let installed = Found::Installed("0.7.0".to_string());
    let row = dock(&DockState { update: Some(&installed), ..BASE }).lines[4].clone();
    assert!(row.starts_with("  api-glm-5.3 · main"), "{row}");
    assert!(row.ends_with("updated to 0.7.0 · restart to use it"), "{row}");
    assert_eq!(triton_code::width::text_width(&row), 59);
    assert_eq!(dock(&DockState { update: Some(&Found::Newest), ..BASE }).lines[4], "  api-glm-5.3 · main · 4% context");
}

#[test]
fn a_status_line_takes_the_place_of_the_facts_with_its_colors_and_is_clipped_to_the_width() {
    let row = dock(&DockState { status_line: "\u{1b}[32mgreen\u{1b}[0m and more", ..BASE }).lines[4].clone();
    assert_eq!(row, "  \u{1b}[32mgreen\u{1b}[0m and more");
    let long = "x".repeat(80);
    let clipped = dock(&DockState { status_line: &long, ..BASE }).lines[4].clone();
    assert_eq!(triton_code::width::text_width(&triton_code::theme::strip_ansi(&clipped)), 59);
    let installed = Found::Installed("0.7.0".to_string());
    let both = triton_code::theme::strip_ansi(&dock(&DockState { status_line: &long, update: Some(&installed), ..BASE }).lines[4]);
    assert!(both.starts_with("  xxx") && both.ends_with("  updated to 0.7.0 · restart to use it"), "{both}");
    assert_eq!(triton_code::width::text_width(&both), 59);
}

#[test]
fn the_mode_row_counts_the_background_commands_that_run() {
    let row = dock(&DockState { background: 2, ..BASE }).lines.last().cloned().unwrap_or_default();
    assert!(row.starts_with("  auto · 2 in background (/bg) · shift+tab switches"), "{row}");
    let with_team = dock(&DockState { background: 1, team: (0, 1), ..BASE }).lines.last().cloned().unwrap_or_default();
    assert!(with_team.starts_with("  auto · team: 1 idle · 1 in background (/bg) · shift+tab"), "{with_team}");
}

#[test]
fn wide_characters_after_word_wrap_do_not_overflow_input_width_and_footers_are_clipped() {
    let (rows, spots) = layout_input(&chars(" abcd😀"), 8, 0);
    assert!(rows.iter().all(|row| triton_code::width::text_width(row) <= 7), "{rows:?}");
    assert!(spots.iter().all(|spot| spot.col <= 7), "{spots:?}");
    let narrow = Ctx { width: 20, ..CTX };
    let queued = ["one".to_string()];
    let made = build_dock(&DockState { busy: true, queued: &queued, ..BASE }, &narrow);
    assert!(made.lines.iter().all(|row| triton_code::width::text_width(row) <= 20), "{:#?}", made.lines);
    let slash = chars("/");
    let listed = build_dock(&typed(&slash), &narrow);
    assert!(listed.lines.iter().all(|row| triton_code::width::text_width(row) <= 20), "{:#?}", listed.lines);
}
