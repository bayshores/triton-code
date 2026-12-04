//! Triton's home, the gateway address, the key check and the settings file.

use serde_json::json;
use triton_code::args::{Flags, Mode};
use triton_code::config::{key_advice, load_config, normalize_base_url, read_settings, resolve_home, write_settings};
use triton_code::env::Env;
use triton_code::fault::Fault;

use crate::temp_dir;

fn settings(value: serde_json::Value) -> triton_code::config::Settings {
    value.as_object().cloned().unwrap_or_default()
}

#[test]
fn the_base_url_loses_a_trailing_slash_and_may_not_carry_v1() {
    assert_eq!(normalize_base_url("https://x.edu/").unwrap(), "https://x.edu");
    assert!(matches!(normalize_base_url("   "), Err(Fault::Config(_))));
    let Err(Fault::Config(text)) = normalize_base_url("https://x.edu/v1/") else { panic!("expected a config fault") };
    assert!(text.contains("TRITON_BASE_URL") && text.contains("host root"));
}

#[test]
fn the_home_is_triton_code_home_or_a_folder_in_the_users_home() {
    assert_eq!(resolve_home(&Env::of(&[("TRITON_CODE_HOME", "/tmp/h"), ("HOME", "/home/x")])).to_str(), Some("/tmp/h"));
    assert_eq!(resolve_home(&Env::of(&[("HOME", "/home/x")])), std::path::Path::new("/home/x").join(".triton-code"));
    assert_eq!(resolve_home(&Env::of(&[("TRITON_CODE_HOME", ""), ("HOME", "/home/x")])), std::path::Path::new("/home/x").join(".triton-code"));
    assert_eq!(resolve_home(&Env::of(&[("USERPROFILE", "C:\\Users\\x")])), std::path::Path::new("C:\\Users\\x").join(".triton-code"), "Windows has no HOME");
}

#[test]
fn a_missing_key_is_reported_with_the_export_line() {
    let home = temp_dir("nokey");
    let env = Env::of(&[("TRITON_CODE_HOME", home.to_str().unwrap())]);
    let Err(Fault::MissingKey(text)) = load_config(&env, &Flags::default()) else { panic!("expected a missing key") };
    assert_eq!(text, key_advice(cfg!(windows)));
    assert_eq!(key_advice(false), "Set your key: export TRITONAI_API_KEY=\"...\"");
    assert_eq!(key_advice(true), "Set your key, then open a new terminal window: setx TRITONAI_API_KEY \"...\"");
}

#[test]
fn settings_round_trip_in_triton_json_and_a_patch_keeps_the_rest() {
    let home = temp_dir("settings");
    write_settings(&home, settings(json!({ "mode": "edits", "model": "big" }))).unwrap();
    write_settings(&home, settings(json!({ "model": "small" }))).unwrap();
    assert_eq!(read_settings(&home), settings(json!({ "mode": "edits", "model": "small" })));
    assert!(home.join("triton.json").exists());
}

#[test]
fn a_broken_settings_file_counts_as_no_settings() {
    let home = temp_dir("broken");
    std::fs::write(home.join("triton.json"), "{ not json").unwrap();
    assert!(read_settings(&home).is_empty());
    assert!(write_settings(&home, settings(json!({ "mode": "edits" }))).is_err());
    assert_eq!(std::fs::read_to_string(home.join("triton.json")).unwrap(), "{ not json");
}

#[test]
fn the_model_comes_from_the_flag_then_the_settings_then_the_environment_then_the_default() {
    let home = temp_dir("model");
    let base = [("TRITON_CODE_HOME", home.to_str().unwrap()), ("TRITONAI_API_KEY", "k")];
    let with_env = Env::of(&[base[0], base[1], ("TRITON_MODEL", "from-env")]);
    assert_eq!(load_config(&Env::of(&base), &Flags::default()).unwrap().model, "api-deepseek-4.1-flash");
    assert_eq!(load_config(&with_env, &Flags::default()).unwrap().model, "from-env");
    write_settings(&home, settings(json!({ "model": "saved" }))).unwrap();
    assert_eq!(load_config(&with_env, &Flags::default()).unwrap().model, "saved");
    let flags = Flags { model: Some("flag".to_string()), ..Flags::default() };
    assert_eq!(load_config(&with_env, &flags).unwrap().model, "flag");
}

#[test]
fn the_mode_comes_from_the_flag_then_the_settings_then_auto() {
    let home = temp_dir("mode");
    let env = Env::of(&[("TRITON_CODE_HOME", home.to_str().unwrap()), ("TRITONAI_API_KEY", "k")]);
    assert_eq!(load_config(&env, &Flags::default()).unwrap().mode, Mode::Auto);
    write_settings(&home, settings(json!({ "mode": "edits" }))).unwrap();
    assert_eq!(load_config(&env, &Flags::default()).unwrap().mode, Mode::Edits);
    let flags = Flags { mode: Some(Mode::Full), ..Flags::default() };
    assert_eq!(load_config(&env, &flags).unwrap().mode, Mode::Full);
}

#[test]
fn the_effort_comes_from_the_settings_and_there_is_none_to_start_with() {
    let home = temp_dir("effort");
    let env = Env::of(&[("TRITON_CODE_HOME", home.to_str().unwrap()), ("TRITONAI_API_KEY", "k")]);
    assert_eq!(load_config(&env, &Flags::default()).unwrap().effort, None);
    write_settings(&home, settings(json!({ "effort": "low" }))).unwrap();
    assert_eq!(load_config(&env, &Flags::default()).unwrap().effort.as_deref(), Some("low"));
    // /effort default writes null over it.
    write_settings(&home, settings(json!({ "effort": null }))).unwrap();
    assert_eq!(load_config(&env, &Flags::default()).unwrap().effort, None);
}

#[test]
fn the_config_holds_the_gateway_address_and_never_the_key() {
    let home = temp_dir("nokeykept");
    let env = Env::of(&[("TRITON_CODE_HOME", home.to_str().unwrap()), ("TRITONAI_API_KEY", "secret-value"), ("TRITON_BASE_URL", "")]);
    let config = load_config(&env, &Flags::default()).unwrap();
    assert_eq!(config.base_url, "https://tritonai-api.ucsd.edu");
    assert!(!format!("{config:?}").contains("secret-value"));
}
