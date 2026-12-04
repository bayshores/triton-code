//! Updates: a check for a newer release at every start, an install of it in the
//! background when Triton Code came from npm, the line under the input that says
//! how that went, and the release notes shown once on the new version's first start.
//!
//! What was learned is kept in `update.json` in Triton Code's home folder.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use crate::config::Settings;
use crate::env::Env;
use crate::theme::Tone;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
static STOPPING: AtomicBool = AtomicBool::new(false);
static INSTALLING: AtomicBool = AtomicBool::new(false);

/// Where the newest release is described.
pub const RELEASES_API: &str = "https://api.github.com/repos/bayshores/triton-code/releases/latest";

/// Where every release's notes can be read.
pub const RELEASES_PAGE: &str = "https://github.com/bayshores/triton-code/releases";

/// The environment variable that turns the background install off.
pub const DISABLE_NAME: &str = "TRITON_CODE_DISABLE_AUTOUPDATE";

/// How long a check is trusted before the release page is asked again.
const CHECK_EVERY_MS: u64 = 10 * 60 * 1_000;

/// How long an install may hold the lock before another window may take it.
const LOCK_STALE_MS: u64 = 10 * 60 * 1_000;

/// A published release: its version and the points of its notes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// The version, without the leading "v".
    pub version: String,
    /// The notes' points, one per line, without their dash.
    pub notes: Vec<String>,
}

/// What a check found and did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Found {
    /// This is the newest version, or the release page could not be read.
    #[default]
    Newest,
    /// A newer version was installed; it runs from the next start.
    Installed(String),
    /// A newer version is out and was not installed: built from source,
    /// updates turned off, or Windows.
    Available(String),
    /// A newer version is out and installing it failed.
    Failed(String),
    /// The release page is being asked.
    Checking,
    /// A newer version is being installed.
    Installing(String),
    /// The release page could not be read.
    Unreachable,
}

/// How to look for a newer version.
pub struct Look<'a> {
    /// Ask the release page even when it was asked a moment ago.
    pub force: bool,
    /// Asks the release page.
    pub fetch: &'a dyn Fn() -> Option<Release>,
    /// Installs a newer version; none when it is only told.
    pub install: Option<Installer<'a>>,
    /// Told each step while it runs: `Installing` before the install starts.
    pub progress: &'a dyn Fn(Found),
}

/// Installs one version; says why when it could not.
pub type Installer<'a> = &'a dyn Fn(&str) -> Result<(), String>;

/// How this copy of Triton Code was installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Install {
    /// With npm, from a release's package file. The npm start script says so.
    Npm,
    /// Built from source with cargo.
    Source,
}

/// How this copy was installed: the npm start script sets `TRITON_CODE_INSTALL=npm`.
pub fn how_installed(env: &Env) -> Install {
    if env.get("TRITON_CODE_INSTALL") == Some("npm") { Install::Npm } else { Install::Source }
}

/// Whether a newer version is installed without asking: an npm install, not on
/// Windows (a running program cannot be replaced there), and not turned off by
/// `TRITON_CODE_DISABLE_AUTOUPDATE` or `"autoUpdates": false` in triton.json.
pub fn installs_itself(env: &Env, settings: &Settings, windows: bool) -> bool {
    let off = env.filled(DISABLE_NAME).is_some_and(|value| value != "0") || settings.get("autoUpdates") == Some(&Value::Bool(false));
    how_installed(env) == Install::Npm && !windows && !off
}

/// The npm package file of one release.
pub fn package_url(version: &str) -> String {
    format!("https://github.com/bayshores/triton-code/releases/download/v{version}/triton-code.tgz")
}

/// The command that installs one release.
pub fn install_command(version: &str) -> String {
    format!("npm install -g {}", package_url(version))
}

/// The version numbers of "1.2.3" or "v1.2.3"; none when it is not that shape.
fn numbers(version: &str) -> Option<Vec<u64>> {
    version.trim().trim_start_matches('v').split('.').map(|part| part.parse().ok()).collect()
}

/// Whether `latest` is a later version than `current`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (numbers(latest), numbers(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

/// The points of a release's notes: its lines that start with "- " or "* ".
pub fn note_points(body: &str) -> Vec<String> {
    let point = |line: &str| line.trim().strip_prefix("- ").or_else(|| line.trim().strip_prefix("* ")).map(str::to_string);
    body.lines().filter_map(point).filter(|line| !line.starts_with("Install or update")).collect()
}

/// The release in the release page's answer; none when the answer is not one.
pub fn read_release(answer: &str) -> Option<Release> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    let version = answer["tag_name"].as_str()?.trim_start_matches('v').to_string();
    numbers(&version)?;
    Some(Release { version, notes: note_points(answer["body"].as_str().unwrap_or_default()) })
}

/// Ask the release page for the newest release, with `curl` as the gateway is asked.
pub fn fetch_release() -> Option<Release> {
    let mut curl = Command::new("curl");
    curl.args(["-s", "-f", "-L", "--max-time", "10", "-H", "Accept: application/vnd.github+json", RELEASES_API]);
    let output = curl.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    if !output.status.success() {
        return None;
    }
    read_release(&String::from_utf8_lossy(&output.stdout))
}

fn state_file(home: &Path) -> PathBuf {
    home.join("update.json")
}

/// What update.json holds; an empty object when it is missing or broken.
pub fn read_state(home: &Path) -> Value {
    let text = fs::read_to_string(state_file(home)).unwrap_or_default();
    serde_json::from_str::<Value>(&text).ok().filter(Value::is_object).unwrap_or_else(|| json!({}))
}

/// Set some values in update.json, keeping the others.
pub fn write_state(home: &Path, patch: &Value) {
    let mut state = read_state(home);
    if let (Some(state), Some(patch)) = (state.as_object_mut(), patch.as_object()) {
        state.extend(patch.clone());
    }
    let _ = fs::create_dir_all(home);
    let _ = write_atomic(&state_file(home), &format!("{state:#}\n"));
}

fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let temp = path.with_extension(format!("json.{}.{seq}.tmp", std::process::id()));
    fs::write(&temp, text)?;
    let moved = match fs::rename(&temp, path) {
        Ok(()) => Ok(()),
        Err(_) if cfg!(windows) && path.exists() => {
            let _ = fs::remove_file(path);
            fs::rename(&temp, path)
        }
        Err(error) => Err(error),
    };
    if moved.is_err() {
        let _ = fs::remove_file(&temp);
    }
    moved
}

/// The release update.json knows of, when it knows one.
pub fn saved_release(home: &Path) -> Option<Release> {
    let state = read_state(home);
    let version = state["version"].as_str()?.to_string();
    let notes = state["notes"].as_array().map(|notes| notes.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
    Some(Release { version, notes })
}

/// The newest release: asked for when `force` or the last check is older than ten minutes, else the saved one.
fn newest_release(home: &Path, now: u64, force: bool, fetch: &dyn Fn() -> Option<Release>) -> Option<Release> {
    let checked = read_state(home)["checked"].as_u64();
    if !force && checked.is_some_and(|checked| now.saturating_sub(checked) < CHECK_EVERY_MS) {
        return saved_release(home);
    }
    let release = fetch()?;
    write_state(home, &json!({ "checked": now, "version": release.version, "notes": release.notes }));
    Some(release)
}

/// What the background check does: find the newest release, and install it when
/// it is newer and `install` is given. `install` runs at most once per version.
pub fn check(home: &Path, current: &str, now: u64, fetch: &dyn Fn() -> Option<Release>, install: Option<Installer>) -> Found {
    match look(home, current, now, &Look { force: false, fetch, install, progress: &|_| {} }) {
        Found::Unreachable => Found::Newest,
        found => found,
    }
}

/// Find the newest release and install it when it is newer and `install` is given; the
/// install runs at most once per version, and `progress` hears when it starts.
pub fn look(home: &Path, current: &str, now: u64, look: &Look) -> Found {
    let Some(release) = newest_release(home, now, look.force, look.fetch) else { return Found::Unreachable };
    let version = release.version;
    if !is_newer(&version, current) {
        return Found::Newest;
    }
    let Some(install) = look.install else { return Found::Available(version) };
    if read_state(home)["installed"].as_str() == Some(&version) {
        return Found::Installed(version);
    }
    (look.progress)(Found::Installing(version.clone()));
    match install(&version) {
        Ok(()) => {
            write_state(home, &json!({ "installed": version }));
            Found::Installed(version)
        }
        Err(_) => Found::Failed(version),
    }
}

/// The line at the right end of the row under the input, and its color; none when there is nothing to say.
pub fn footer_text(found: &Found) -> Option<(String, Tone)> {
    match found {
        Found::Newest | Found::Unreachable => None,
        Found::Checking => Some(("checking for updates…".to_string(), Tone::Grey)),
        Found::Installing(version) => Some((format!("installing {version}…"), Tone::Grey)),
        Found::Installed(version) => Some((format!("updated to {version} · restart to use it"), Tone::Ok)),
        Found::Available(version) => Some((format!("{version} is out · /update"), Tone::Grey)),
        Found::Failed(_) => Some(("update failed · /update".to_string(), Tone::Bad)),
    }
}

/// What a check started by hand (/update) says of a step, in words; none for a step it does not tell.
pub fn found_text(found: &Found, current: &str, install: Install, windows: bool) -> Option<String> {
    let text = match found {
        Found::Checking => return None,
        Found::Newest => format!("{current} is the newest version."),
        Found::Unreachable => format!("The release page could not be read. Check your network, or see {RELEASES_PAGE}"),
        Found::Installing(version) => format!("{version} is out. Installing it…"),
        Found::Installed(version) => format!("Updated {current} → {version}. Restart Triton Code to use it: /quit, then triton-code --continue."),
        Found::Available(version) => available_text(version, install, windows),
        Found::Failed(version) => {
            format!("Installing {version} failed; what npm said is in update.log in Triton Code's home. Run it yourself:\n{}", install_command(version))
        }
    };
    Some(text)
}

/// What to do for a newer version this copy does not install itself.
fn available_text(version: &str, install: Install, windows: bool) -> String {
    match (install, windows) {
        (Install::Source, _) => format!("{version} is out. Built from source: git pull, then cargo build --release."),
        (Install::Npm, true) => format!("{version} is out. Close Triton Code, then run:\n{}", install_command(version)),
        (Install::Npm, false) => format!("{version} is out. Turn automatic updates on, or run:\n{}", install_command(version)),
    }
}

/// The `update:` row of /status: the running version, what the last check found and when, and how updates come.
pub fn update_status(home: &Path, current: &str, install: Install, auto: bool, now: u64) -> String {
    let state = read_state(home);
    let (newest, installed) = (state["version"].as_str().unwrap_or_default(), state["installed"].as_str().unwrap_or_default());
    let when = state["checked"].as_u64().map(|checked| match now.saturating_sub(checked) / 60_000 {
        0 => " (checked just now)".to_string(),
        minutes => format!(" (checked {minutes} min ago)"),
    });
    let found = match &when {
        None => "not checked yet".to_string(),
        Some(_) if is_newer(installed, current) => format!("{installed} is installed, restart to use it"),
        Some(_) if is_newer(newest, current) => format!("{newest} is out"),
        Some(_) => "the newest".to_string(),
    };
    let how = match (install, auto) {
        (Install::Source, _) => "built from source",
        (Install::Npm, true) => "installs itself with npm",
        (Install::Npm, false) => "automatic updates are off; /update installs",
    };
    format!("{current} · {found}{} · {how}", when.unwrap_or_default())
}

/// The notes to show at this start: the running version's, once. Later starts show none.
pub fn notes_to_show(home: &Path, current: &str) -> Option<String> {
    let release = saved_release(home).filter(|release| release.version == current && !release.notes.is_empty())?;
    if read_state(home)["shown"].as_str() == Some(current) {
        return None;
    }
    write_state(home, &json!({ "shown": current }));
    Some(notes_text(&release, 5))
}

/// "New in <version>:" and up to `most` points; 0 shows every point.
pub fn notes_text(release: &Release, most: usize) -> String {
    let shown = if most == 0 { release.notes.len() } else { most.min(release.notes.len()) };
    let mut lines = vec![format!("New in {}:", release.version)];
    lines.extend(release.notes.iter().take(shown).map(|point| format!("• {point}")));
    if shown < release.notes.len() {
        lines.push(format!("/release-notes shows {} more", release.notes.len() - shown));
    }
    lines.join("\n")
}

/// What /release-notes says: the saved notes of the running version, or where to read them.
pub fn release_notes_text(home: &Path, current: &str) -> String {
    match saved_release(home).filter(|release| release.version == current && !release.notes.is_empty()) {
        Some(release) => format!("{}\nEvery release: {RELEASES_PAGE}", notes_text(&release, 0)),
        None => format!("No notes are saved for {current}. Every release's notes: {RELEASES_PAGE}"),
    }
}

/// An active update install lock; dropping it removes the lock file.
#[derive(Debug)]
pub struct UpdateLock(PathBuf);

impl Drop for UpdateLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Ask any background update install to stop so the program can exit cleanly.
pub fn stop_install() {
    STOPPING.store(true, Ordering::SeqCst);
}

/// True while a background update install is holding or taking the install lock.
pub fn installing() -> bool {
    INSTALLING.load(Ordering::SeqCst)
}

/// Take the install lock; none while another window holds it. A lock older than ten minutes is taken over.
pub fn acquire_lock(home: &Path, now: u64) -> Option<UpdateLock> {
    let _ = fs::create_dir_all(home);
    let lock = home.join("update.lock");
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let staged = home.join(format!("update.lock.{}.{seq}", std::process::id()));
    fs::write(&staged, now.to_string()).ok()?;
    let got = link_lock(&staged, &lock, now);
    let _ = fs::remove_file(&staged);
    got.then_some(UpdateLock(lock))
}

fn link_lock(staged: &Path, lock: &Path, now: u64) -> bool {
    match fs::hard_link(staged, lock) {
        Ok(()) => true,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => break_stale(staged, lock, now),
        Err(error) if error.kind() == ErrorKind::Unsupported => fallback_lock(staged, lock, now),
        Err(_) => false,
    }
}

fn break_stale(staged: &Path, lock: &Path, now: u64) -> bool {
    if !lock_is_stale(lock, now) {
        return false;
    }
    let _ = fs::remove_file(lock);
    fs::hard_link(staged, lock).is_ok()
}

fn fallback_lock(staged: &Path, lock: &Path, now: u64) -> bool {
    if lock.exists() && !lock_is_stale(lock, now) {
        return false;
    }
    if lock.exists() {
        let _ = fs::remove_file(lock);
    }
    let text = fs::read(staged).unwrap_or_default();
    fs::OpenOptions::new().write(true).create_new(true).open(lock).and_then(|mut file| std::io::Write::write_all(&mut file, &text)).is_ok()
}

fn lock_is_stale(lock: &Path, now: u64) -> bool {
    if let Some(since) = fs::read_to_string(lock).ok().and_then(|text| text.trim().parse::<u64>().ok()) {
        return now.saturating_sub(since) >= LOCK_STALE_MS;
    }
    fs::metadata(lock)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_some_and(|age| age.as_millis() >= u128::from(LOCK_STALE_MS))
}

struct InstallingGuard;

impl Drop for InstallingGuard {
    fn drop(&mut self) {
        INSTALLING.store(false, Ordering::SeqCst);
    }
}

/// Install a release with npm, writing what npm prints to update.log.
pub fn npm_install(home: &Path, version: &str, now: u64) -> Result<(), String> {
    if STOPPING.load(Ordering::SeqCst) {
        return Err("interrupted".to_string());
    }
    INSTALLING.store(true, Ordering::SeqCst);
    let _guard = InstallingGuard;
    if STOPPING.load(Ordering::SeqCst) {
        return Err("interrupted".to_string());
    }
    let Some(_lock) = acquire_lock(home, now) else {
        return Err("another window is installing it".to_string());
    };
    run_npm(home, version)
}

fn run_npm(home: &Path, version: &str) -> Result<(), String> {
    let log = fs::File::create(home.join("update.log")).map_err(|error| error.to_string())?;
    let errors = log.try_clone().map_err(|error| error.to_string())?;
    let mut child = Command::new("npm")
        .args(["install", "-g", &package_url(version)])
        .stdin(Stdio::null())
        .stdout(log)
        .stderr(errors)
        .spawn()
        .map_err(|error| format!("npm could not be started: {error}"))?;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => return Err(format!("npm ended with {status}")),
            Ok(None) if STOPPING.load(Ordering::SeqCst) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("interrupted".to_string());
            }
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(error) => return Err(format!("npm failed: {error}")),
        }
    }
}

/// What `triton-code update` prints, given how it was installed and what the release page says.
pub fn update_lines(current: &str, install: Install, windows: bool, latest: Option<&Release>) -> (Vec<String>, bool) {
    let mut lines = vec![format!("Triton Code {current} · checking for a newer version…")];
    let Some(release) = latest else {
        lines.push(format!("The release page could not be read. Check your network, or see {RELEASES_PAGE}"));
        return (lines, false);
    };
    if !is_newer(&release.version, current) {
        lines.push(format!("{current} is the newest version."));
        return (lines, false);
    }
    if install == Install::Npm && !windows {
        return (lines, true);
    }
    lines.push(available_text(&release.version, install, windows));
    (lines, false)
}

/// `triton-code update`: check now and install when it can. Returns the exit code.
pub fn update_command(home: &Path, env: &Env, current: &str, now: u64) -> i32 {
    let latest = fetch_release();
    if let Some(release) = &latest {
        write_state(home, &json!({ "checked": now, "version": release.version, "notes": release.notes }));
    }
    let (lines, install) = update_lines(current, how_installed(env), cfg!(windows), latest.as_ref());
    println!("{}", lines.join("\n"));
    let unread = i32::from(latest.is_none());
    let Some(version) = latest.filter(|_| install).map(|release| release.version) else { return unread };
    println!("Installing {version}…");
    match npm_install(home, &version, now) {
        Ok(()) => {
            write_state(home, &json!({ "installed": version }));
            println!("Updated {current} → {version}. Start triton-code again to use it.");
            0
        }
        Err(reason) => {
            println!(
                "The install failed: {reason}. What npm said is in {}.\nTry it yourself:\n{}",
                home.join("update.log").display(),
                install_command(&version)
            );
            1
        }
    }
}
