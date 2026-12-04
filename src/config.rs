//! Triton's home folder, the gateway address, the key check and the settings file.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Map, Value};

use crate::args::{Flags, Mode};
use crate::env::Env;
use crate::fault::Fault;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// The gateway's host root.
pub const DEFAULT_BASE_URL: &str = "https://tritonai-api.ucsd.edu";

/// The model used when nothing else names one.
pub const DEFAULT_MODEL: &str = "api-deepseek-4.1-flash";

/// The environment variable that holds the gateway key. Triton only checks that
/// it is set; the engine reads it from the environment and it is never written.
pub const KEY_NAME: &str = "TRITONAI_API_KEY";

/// The settings in triton.json, by name.
pub type Settings = Map<String, Value>;

/// Everything a session needs to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// Triton's home folder.
    pub home: PathBuf,
    /// The gateway's host root, without /v1.
    pub base_url: String,
    /// The gateway model.
    pub model: String,
    /// The mode to start in.
    pub mode: Mode,
    /// The saved effort level; none when none was chosen.
    pub effort: Option<String>,
}

/// Strip a trailing slash and refuse an empty base URL or one that carries /v1.
pub fn normalize_base_url(raw: &str) -> Result<String, Fault> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(Fault::Config("TRITON_BASE_URL must not be empty".to_string()));
    }
    if trimmed.ends_with("/v1") {
        return Err(Fault::Config("TRITON_BASE_URL must be the host root, without /v1".to_string()));
    }
    Ok(trimmed.to_string())
}

/// Triton's home: TRITON_CODE_HOME, else ~/.triton-code.
pub fn resolve_home(env: &Env) -> PathBuf {
    match env.filled("TRITON_CODE_HOME") {
        Some(home) => PathBuf::from(home),
        None => Path::new(env.home().unwrap_or(".")).join(".triton-code"),
    }
}

/// Read triton.json; a missing or broken file is no settings.
pub fn read_settings(home: &Path) -> Settings {
    let text = fs::read_to_string(home.join("triton.json")).unwrap_or_default();
    match serde_json::from_str(&text) {
        Ok(Value::Object(settings)) => settings,
        _ => Settings::new(),
    }
}

/// Merge a patch into triton.json, creating the home folder if needed.
/// Refuses to overwrite an existing file that cannot be parsed as JSON.
pub fn write_settings(home: &Path, patch: Settings) -> io::Result<()> {
    let path = home.join("triton.json");
    let mut next = read_existing(&path)?;
    next.extend(patch);
    fs::create_dir_all(home)?;
    let text = serde_json::to_string_pretty(&Value::Object(next)).unwrap_or_default() + "\n";
    write_atomic(&path, &text)
}

fn read_existing(path: &Path) -> io::Result<Settings> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Settings::new()),
        Err(error) => return Err(error),
    };
    if text.trim().is_empty() {
        return Ok(Settings::new());
    }
    match serde_json::from_str(&text) {
        Ok(Value::Object(settings)) => Ok(settings),
        _ => Err(io::Error::new(ErrorKind::InvalidData, "triton.json is not a valid JSON object")),
    }
}

fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let temp = path.with_extension(format!("json.{}.{seq}.tmp", std::process::id()));
    fs::write(&temp, text)?;
    if let Err(error) = replace_file(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    Ok(())
}

fn replace_file(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(_) if cfg!(windows) && to.exists() => {
            let _ = fs::remove_file(to);
            fs::rename(from, to)
        }
        Err(error) => Err(error),
    }
}

fn setting<'a>(settings: &'a Settings, name: &str) -> Option<&'a str> {
    settings.get(name).and_then(Value::as_str)
}

/// How to set the key, in the words of the system the program runs on.
pub fn key_advice(windows: bool) -> String {
    if windows {
        return format!("Set your key, then open a new terminal window: setx {KEY_NAME} \"...\"");
    }
    format!("Set your key: export {KEY_NAME}=\"...\"")
}

/// The effective config from the environment, the flags and triton.json.
pub fn load_config(env: &Env, flags: &Flags) -> Result<Config, Fault> {
    if env.filled(KEY_NAME).is_none() {
        return Err(Fault::MissingKey(key_advice(cfg!(windows))));
    }
    let home = resolve_home(env);
    fs::create_dir_all(&home).map_err(|error| Fault::Config(format!("Cannot create {}: {error}", home.display())))?;
    let settings = read_settings(&home);
    let model = flags.model.as_deref().or(setting(&settings, "model")).or(env.filled("TRITON_MODEL"));
    let saved_mode = setting(&settings, "mode").and_then(Mode::from_word);
    Ok(Config {
        base_url: normalize_base_url(env.filled("TRITON_BASE_URL").unwrap_or(DEFAULT_BASE_URL))?,
        model: model.unwrap_or(DEFAULT_MODEL).to_string(),
        mode: flags.mode.or(saved_mode).unwrap_or(Mode::Auto),
        effort: setting(&settings, "effort").map(str::to_string),
        home,
    })
}
