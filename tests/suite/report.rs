//! The texts of /status, /usage, /config, /memory, /permissions, /export and /copy.

use serde_json::json;
use triton_code::args::Mode;
use triton_code::clock::civil_time;
use triton_code::protocol::TESTED_ENGINE;
use triton_code::report::{
    Status, config_text, export_name, export_text, find_project_root, instruction_files, last_answer, memory_text, permissions_text, status_text, usage_text,
};
use triton_code::transcript::{Collapse, Transcript};

use crate::temp_dir;

#[test]
fn status_lines_up_its_values() {
    let status = Status {
        model: "api-glm-5.3",
        effort: "high",
        mode: "auto",
        base_url: "https://gateway/v1",
        cwd: "/work",
        home: "/home/x/.triton-code",
        thread: None,
        engine: None,
        name: None,
        folders: &[],
        update: "",
    };
    let text = status_text(&status);
    assert!(text.starts_with("model:        api-glm-5.3\neffort:       high\nmode:         auto\ngateway:      https://gateway/v1\n"), "{text}");
    assert!(text.ends_with("conversation: not started yet\nengine:       not known yet"));
    let newer = status_text(&Status { engine: Some("0.200.1"), ..status.clone() });
    assert!(newer.ends_with(&format!("engine:       Codex 0.200.1 (tested with {TESTED_ENGINE})")), "{newer}");
}

#[test]
fn usage_gives_tokens_and_how_full_the_conversation_is_and_says_there_is_no_cost() {
    let text = usage_text(52_000, Some((11_860, 258_400)), 0, 0);
    assert_eq!(text, "tokens used:  52.0k\nconversation: 4% full (11.9k of 258.4k tokens)\ncost:         the gateway does not report one");
    assert!(usage_text(0, None, 0, 0).contains("conversation: not known yet"));
    assert!(!text.contains("helper agents"));
    assert!(usage_text(52_000, None, 1_234, 0).contains("helper agents: 1.2k more, in conversations of their own"));
    let both = usage_text(52_000, None, 1_234, 2_000);
    assert!(both.find("helper agents:") < both.find("teammates:"), "{both}");
    assert!(both.contains("teammates:     2.0k more, in conversations of their own"), "{both}");
}

#[test]
fn config_names_the_file_each_value_and_how_to_change_it() {
    let home = std::path::Path::new("/home/x/.triton-code");
    let settings = json!({ "model": "api-glm-5.3", "workingWords": ["Surfing", ["Paddling", "Paddled"]] });
    let text = config_text(home, settings.as_object().expect("an object"));
    let file = home.join("triton.json");
    assert!(text.starts_with(&format!("settings file: {}\nmodel:        api-glm-5.3   change: /model <name>\n", file.display())));
    assert!(text.contains("mode:         (not saved; auto is used)   change: /mode <mode>"));
    assert!(text.contains("effort:       (not saved; none is sent)   change: /effort low | high | default"), "{text}");
    assert!(text.contains("\nworkingWords: Surfing, Paddling   change: edit the file\n"));
    assert!(text.contains("\nnotify:       (not saved; on is used)   change: /notify on | bell | off\n"), "{text}");
    assert!(text.contains("\nstatusLine:   (not saved; none is shown)   change: edit the file (/statusline)\n"), "{text}");
    assert!(text.ends_with("autoUpdates:  (not saved; newer versions install themselves)   change: edit the file"), "{text}");
    let off = json!({ "autoUpdates": false });
    assert!(config_text(home, off.as_object().expect("an object")).contains("autoUpdates:  false (a newer version is only told)"));
}

#[test]
fn the_instruction_files_are_the_global_one_then_one_per_folder_from_the_project_s_root() {
    let base = temp_dir("report-memory");
    let (engine, deep) = (base.join("engine"), base.join("project/app/src"));
    std::fs::create_dir_all(&deep).expect("folders");
    std::fs::create_dir_all(base.join("project/.git")).expect("a repository");
    std::fs::create_dir_all(&engine).expect("the engine home");
    for file in [engine.join("AGENTS.md"), base.join("AGENTS.md"), base.join("project/AGENTS.md"), deep.join("AGENTS.md")] {
        std::fs::write(file, "x").expect("a file");
    }
    assert_eq!(find_project_root(&deep), base.join("project"));
    let files = instruction_files(&engine, &deep);
    assert_eq!(files, [engine.join("AGENTS.md"), base.join("project/AGENTS.md"), deep.join("AGENTS.md")]);
    let text = memory_text(&files, &deep);
    assert!(text.contains("\n  AGENTS.md\n") && text.starts_with("Instruction files the agent reads:"));
    assert!(memory_text(&[], &deep).starts_with("No AGENTS.md was found"));
}

#[test]
fn permissions_marks_the_current_mode_among_all_five() {
    let text = permissions_text(Mode::Edits);
    assert!(text.starts_with("mode: edits\n"));
    assert!(text.contains("\n  ▸ edits      changes and commands inside this folder run without a question"));
    assert!(text.contains("\n    full       nothing asks, and nothing is fenced in"));
    assert_eq!(text.lines().count(), 7);
}

#[test]
fn export_writes_everything_out_and_copy_takes_the_last_answer() {
    let mut log = Transcript::new(Collapse::None);
    assert_eq!(last_answer(&log.entries), None);
    log.user("hi");
    log.answer("Hello.\n");
    log.answer("\nBye.  ");
    assert_eq!(export_text(&log.entries, "/work", "/home/x", 0), "▌ hi\n\n  Hello.\n\n  Bye.\n");
    assert_eq!(last_answer(&log.entries), Some("Bye.".to_string()));
}

#[test]
fn the_export_file_is_named_for_the_local_date_and_time() {
    let moment = 1_795_836_207_000;
    assert_eq!(civil_time(0, 0), (1970, 1, 1, 0, 0, 0));
    assert_eq!(civil_time(951_782_400_000, 0), (2000, 2, 29, 0, 0, 0));
    let (year, month, day, ..) = civil_time(moment, -8 * 3_600);
    assert_eq!((year, month, day), (2026, 11, 27));
    assert!(export_name(moment, -8 * 3_600).starts_with("triton-code-2026-11-27-") && export_name(moment, 0).ends_with(".txt"));
}

#[test]
fn status_gives_the_name_and_the_more_folders_when_there_are_some() {
    let folders = ["/docs".to_string(), "/data".to_string()];
    let base = Status { model: "m", effort: "e", mode: "auto", cwd: "/work", ..Status::default() };
    let text = status_text(&Status { name: Some("tide work"), folders: &folders, ..base.clone() });
    assert!(text.contains("folder:       /work\nmore folders: /docs, /data\n"), "{text}");
    assert!(text.contains("name:         tide work\nconversation: "), "{text}");
    let plain = status_text(&base);
    let updated = status_text(&Status { update: "0.8.0 · the newest · installs itself with npm", ..base.clone() });
    assert!(updated.ends_with("\nupdate:       0.8.0 · the newest · installs itself with npm"), "{updated}");
    assert!(!plain.contains("name:") && !plain.contains("more folders:"), "{plain}");
}
