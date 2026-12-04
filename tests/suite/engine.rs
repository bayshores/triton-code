//! How the engine is started.

use std::path::PathBuf;

use triton_code::args::Mode;
use triton_code::config::Config;
use triton_code::engine::{engine_home, engine_program, last_engine_error, launch_args, logout_args, npm_entry};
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

#[test]
fn last_engine_error_picks_the_error_line_out_of_node_and_rust_logs() {
    let home = crate::temp_dir("engine-log-parse");
    assert_eq!(last_engine_error(&home), None, "missing log gives none");
    let log = home.join("engine.log");
    std::fs::write(&log, "   \n\n").unwrap();
    assert_eq!(last_engine_error(&home), None, "blank log gives none");
    let node_trace = concat!(
        "/Users/someone/lib/node_modules/@openai/codex/bin/codex.js:116\n",
        "  throw new Error(\n",
        "  ^\n\n",
        "Error: Missing optional dependency @openai/codex-darwin-arm64. Reinstall @openai/codex.\n",
        "    at Object.<anonymous> (/Users/someone/lib/codex.js:116:9)\n",
        "    at Module._compile (node:internal/modules/cjs/loader:1565:14)\n\n",
        "Node.js v22.14.0\n",
    );
    std::fs::write(&log, node_trace).unwrap();
    assert_eq!(last_engine_error(&home).as_deref(), Some("Error: Missing optional dependency @openai/codex-darwin-arm64. Reinstall @openai/codex."));
    let module_err = "Error: Cannot find module 'x'\n    at Module._load (node:internal:1:1)\n{\n  code: 'MODULE_NOT_FOUND'\n}\nNode.js v22.14.0\n";
    std::fs::write(&log, module_err).unwrap();
    assert_eq!(last_engine_error(&home).as_deref(), Some("Error: Cannot find module 'x'"));
    std::fs::write(&log, "dyld[12]: Library not loaded: libfoo.dylib\n").unwrap();
    assert_eq!(last_engine_error(&home).as_deref(), Some("dyld[12]: Library not loaded: libfoo.dylib"));
    std::fs::write(&log, "thread 'main' panicked at src/main.rs:42:5:\nbad config\nnote: run with `RUST_BACKTRACE=1` for a backtrace\n").unwrap();
    assert_eq!(last_engine_error(&home).as_deref(), Some("thread 'main' panicked at src/main.rs:42:5:"));
}

#[cfg(unix)]
fn setup_fake_npm_package(kind: &str) -> (PathBuf, PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;

    let root = crate::temp_dir("npm-wrapper-fallback");
    let (bin_dir, vendor_dir, codex_dir) = (root.join("bin"), root.join("vendor").join(kind), root.join("node_modules").join("@openai").join("codex"));
    for dir in [&bin_dir, &vendor_dir, &codex_dir.join("bin")] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let wrapper = bin_dir.join("triton-code.js");
    std::fs::copy(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("npm/bin/triton-code.js"), &wrapper).unwrap();
    let fake_bin = vendor_dir.join("triton-code");
    std::fs::write(&fake_bin, "#!/bin/sh\nprintf 'BIN=%s\\nENTRY=%s\\n' \"$TRITON_CODEX_BIN\" \"$TRITON_CODEX_ENTRY\"\n").unwrap();
    std::fs::set_permissions(&fake_bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(codex_dir.join("package.json"), "{\"name\":\"@openai/codex\"}\n").unwrap();
    std::fs::write(codex_dir.join("bin").join("codex.js"), "").unwrap();
    (root, wrapper, codex_dir)
}

#[cfg(unix)]
#[test]
fn npm_wrapper_skips_bundled_codex_when_its_platform_package_is_missing() {
    use std::process::Command;

    let Ok(kind_out) = Command::new("node").args(["-p", "process.platform + '-' + process.arch"]).output() else { return };
    if !kind_out.status.success() {
        return;
    }
    let kind = String::from_utf8_lossy(&kind_out.stdout).trim().to_string();
    let (root, wrapper, codex_dir) = setup_fake_npm_package(&kind);
    let run = || {
        let out = Command::new("node").arg(&wrapper).env_remove("TRITON_CODEX_BIN").env("TRITON_CODEX_ENTRY", "/stale/codex.js").output().expect("node ran");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    };

    assert_eq!(run(), "BIN=\nENTRY=\n", "missing platform binary must fall back to PATH and drop stale entry");

    let plat_dir = root.join("node_modules").join("@openai").join(format!("codex-{kind}"));
    std::fs::create_dir_all(&plat_dir).unwrap();
    std::fs::write(plat_dir.join("package.json"), "{}\n").unwrap();
    let with_plat = run();
    assert!(with_plat.contains("BIN=") && !with_plat.contains("BIN=\n") && with_plat.contains("codex.js\n"), "{with_plat}");

    std::fs::remove_dir_all(&plat_dir).unwrap();
    std::fs::create_dir_all(codex_dir.join("vendor")).unwrap();
    let with_vendor = run();
    assert!(with_vendor.contains("BIN=") && !with_vendor.contains("BIN=\n") && with_vendor.contains("codex.js\n"), "{with_vendor}");
}
