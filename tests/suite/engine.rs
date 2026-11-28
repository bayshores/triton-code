//! How the engine is started.

use std::path::PathBuf;

use triton_code::args::Mode;
use triton_code::config::Config;
use triton_code::engine::{engine_home, launch_args};

fn config() -> Config {
    Config { home: PathBuf::from("/tmp/th"), base_url: "https://x.edu".to_string(), model: "api-glm-5.3".to_string(), mode: Mode::Auto }
}

#[test]
fn the_engine_keeps_its_files_inside_triton_s_home() {
    assert_eq!(engine_home(&config()).to_str(), Some("/tmp/th/codex"));
}

#[test]
fn the_engine_is_pointed_at_the_gateway_by_arguments_and_the_key_is_only_named() {
    let args = launch_args(&config());
    assert_eq!(args[0], "app-server");
    assert_eq!(args[1..5], ["-c", "model_provider=\"tritonai\"", "-c", "model=\"api-glm-5.3\""]);
    assert_eq!(
        args[6],
        "model_providers.tritonai={name=\"TritonAI\", base_url=\"https://x.edu/v1\", env_key=\"TRITONAI_API_KEY\", wire_api=\"responses\"}"
    );
}
