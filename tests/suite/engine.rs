//! How the engine is started.

use std::path::PathBuf;

use triton_code::args::Mode;
use triton_code::config::Config;
use triton_code::engine::{engine_home, engine_program, launch_args, logout_args, npm_entry};
use triton_code::env::Env;

fn config() -> Config {
    Config { home: PathBuf::from("/tmp/th"), base_url: "https://x.edu".to_string(), model: "api-glm-5.3".to_string(), mode: Mode::Auto, effort: None }
}

#[test]
fn the_engine_keeps_its_files_inside_triton_s_home() {
    assert_eq!(engine_home(&config()), std::path::Path::new("/tmp/th").join("codex"));
}

#[test]
fn the_engine_is_pointed_at_the_gateway_by_arguments_and_the_key_is_only_named() {
    let args = launch_args(&config());
    assert_eq!(args[0], "app-server");
    assert_eq!(args[1..5], ["-c", "model_provider=\"tritonai\"", "-c", "model=\"api-glm-5.3\""]);
    assert_eq!(args[6], "model_providers.tritonai={name=\"TritonAI\", base_url=\"https://x.edu/v1\", env_key=\"TRITONAI_API_KEY\", wire_api=\"responses\"}");
}

#[test]
fn logins_of_mcp_servers_are_kept_in_the_engine_s_own_folder_and_logout_looks_there_too() {
    let store = "mcp_oauth_credentials_store=\"file\"";
    assert_eq!(launch_args(&config())[7..9], ["-c", store]);
    assert_eq!(logout_args("docs"), ["mcp", "logout", "docs", "-c", store]);
}

#[test]
fn the_engine_s_own_helper_tools_are_off() {
    // They refuse the gateway's model names, and their messages would mix into the conversation.
    assert_eq!(launch_args(&config())[9..], ["-c", "agents.enabled=false"]);
}

#[test]
fn the_engine_is_codex_unless_the_environment_names_a_program_and_a_script() {
    assert_eq!(engine_program(&Env::of(&[]), false), ("codex".to_string(), vec![]));
    assert_eq!(engine_program(&Env::of(&[("TRITON_CODEX_BIN", "/opt/codex")]), true), ("/opt/codex".to_string(), vec![]));
    let npm = Env::of(&[("TRITON_CODEX_BIN", "/usr/bin/node"), ("TRITON_CODEX_ENTRY", "/lib/codex.js")]);
    assert_eq!(engine_program(&npm, false), ("/usr/bin/node".to_string(), vec!["/lib/codex.js".to_string()]));
}

#[test]
fn on_windows_the_script_behind_npm_s_codex_cmd_is_found_in_the_path() {
    let folder = crate::temp_dir("engine-npm");
    let env = Env::of(&[("Path", folder.to_str().unwrap())]);
    assert_eq!(npm_entry(&env), None, "no codex.cmd there");
    let bin = folder.join("node_modules").join("@openai").join("codex").join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("codex.js"), "").unwrap();
    std::fs::write(folder.join("codex.cmd"), "").unwrap();
    let script = bin.join("codex.js").to_string_lossy().into_owned();
    assert_eq!(npm_entry(&env), Some(script.clone()));
    assert_eq!(engine_program(&env, true), ("node".to_string(), vec![script]));
    assert_eq!(engine_program(&env, false), ("codex".to_string(), vec![]), "elsewhere codex starts by its name");
    std::fs::write(folder.join("codex.exe"), "").unwrap();
    assert_eq!(npm_entry(&env), None, "a real program in the same folder is used as it is");
}

#[cfg(unix)]
#[test]
fn leaving_closes_the_engine_s_input_first_so_it_can_end_what_it_runs() {
    // The engine ends the background commands it runs when its input closes;
    // killed at once, it leaves them running.
    let home = crate::temp_dir("engine-leave");
    let marker = home.join("closed");
    let script = home.join("engine.sh");
    std::fs::write(&script, format!("cat > /dev/null\necho closed > '{}'\n", marker.display())).unwrap();
    let env = Env::of(&[("TRITON_CODEX_BIN", "sh"), ("TRITON_CODEX_ENTRY", &script.to_string_lossy())]);
    let engine = triton_code::engine::Engine::start(&Config { home: home.clone(), ..config() }, &env, |_| {}).expect("started");
    drop(engine);
    assert!(marker.exists(), "the engine saw its input close and ended by itself");
}
