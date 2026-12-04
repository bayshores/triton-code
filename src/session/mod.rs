//! The session: where typed lines go, what the engine's lines do, and what the
//! interface is told to do. It holds no terminal and no process, so it is
//! tested with a link that only records what it is sent.

mod agents;
mod asks;
mod custom;
mod events;
mod extend;
mod fill;
mod folders;
mod helpers;
mod hooked;
mod jobs;
mod login;
mod naming;
mod panels;
mod pictures;
mod planning;
mod review;
mod rewinding;
mod slash;
mod team;
mod toggles;
mod updating;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::args::Mode;
use crate::ask;
use crate::commands::is_slash_line;
use crate::config::{Config, Settings, write_settings};
use crate::custom::Customs;
use crate::feed::FeedState;
use crate::images::{clipboard_image, image_tag, tagged_numbers};
use crate::levels;
use crate::modes::next_mode;
use crate::protocol::{Link, thread_start, turn_start};
use crate::theme::Tone;
use crate::transcript::{BannerInfo, Collapse, Transcript};
use crate::words::{Word, pick_word};

pub use agents::Chat;
pub use asks::Ask;
pub use pictures::refuses_tool_pictures;
pub use planning::is_placeholder;

/// Something the interface must do for the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Leave, and put this text on the terminal afterwards.
    Quit(String),
    /// Put this text on the clipboard.
    Copy(String),
    /// Draw the conversation as "fullscreen" or as "default" (the terminal's own scrollback).
    SetView(String),
    /// Ask the gateway which models it has, then call `models_listed`.
    ListModels,
    /// Open this web address in the user's browser.
    Open(String),
    /// Run the engine's command that forgets the login of this MCP server, then call `logged_out`.
    Logout(String),
    /// Open the chat of the agent with this number.
    Watch(u64),
    /// Put this text in the input, to change and send again.
    Fill(String),
    /// Look for a newer version now and install it when this copy can; each step comes back to `update_found`.
    Update,
}

/// A skill the engine found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skill {
    /// The name it is used by: `$name`.
    pub name: String,
    /// What it is for.
    pub about: String,
    /// Its SKILL.md.
    pub path: String,
}

/// A request Triton sent and what its answer is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Sent {
    /// A conversation is being opened; `resumed` when it is an earlier one.
    Open { resumed: bool },
    /// The newest conversation is looked up, to continue it.
    Newest,
    /// The saved conversations are listed.
    Threads,
    /// The skills are listed.
    Skills,
    /// A step of `/mcp` or `/plugins`.
    Extend(extend::Step),
    /// A request made for the helper agent shown by `step`: the one that opens its conversation, or (`turn`) one about its turn.
    Helper { step: String, turn: bool },
    /// The reports of helper agents are added to the conversation.
    Reports,
    /// The conversation of the teammate with this number is being opened.
    Mate { id: u64 },
    /// A turn of the agent with this number was given `words` of the user's; `starts` when it is a turn of its own.
    Turn { id: u64, words: Vec<String>, starts: bool },
    /// A request for a team that matters only when it fails; the words name it.
    Team(&'static str),
    /// The engine forgets the turns from the checkpoint at `index` on; with `code` the files go back too.
    Rewind { index: usize, code: bool },
    /// A copy of the conversation without the picture the model could not read, to go on in before checkpoint `index`.
    Unpictured { index: usize },
    /// The conversation is given this name.
    Named(String),
    /// A copy of the conversation `from` is made, to go on in.
    Fork { from: String },
    /// A background command with this number: the one that runs it, or (`stop`) the one that stops it.
    Job { number: u64, stop: bool },
    /// A request that does not start a turn and matters only when it fails; the words name it.
    Notice(&'static str),
    /// Anything else; the words name it when it fails.
    Other(&'static str),
}

/// What a session starts with.
#[derive(Clone, Debug)]
pub struct Setup {
    /// The gateway, the model, the mode and Triton's home.
    pub config: Config,
    /// The working folder.
    pub cwd: String,
    /// The user's home folder, shown as `~`.
    pub home: String,
    /// How many seconds local time is ahead of UTC.
    pub utc_offset: i64,
    /// The working words to pick from.
    pub words: Vec<Word>,
    /// A person is at the keyboard: `!` lines are run. Piped input never is.
    pub live: bool,
    /// A person is at the keyboard, in the live interface or the plain one: teams work.
    pub team: bool,
    /// Which steps are gathered into groups.
    pub collapse: Collapse,
}

/// What Triton tells the model about where it runs, added to the engine's own instructions.
pub const INSTRUCTIONS: &str = "You are running inside Triton Code, a terminal coding agent for UC San Diego's TritonAI gateway. \
In plan mode, write the proposed plan block only when the plan is complete: it ends your turn and is put to the user to approve.";

/// The conversation before anything is in it.
fn first_log(setup: &Setup) -> Transcript {
    let mut log = Transcript::new(setup.collapse);
    log.model = setup.config.model.clone();
    log
}

/// A running session.
pub struct Session {
    /// The conversation.
    pub log: Transcript,
    /// What is known about the turn in progress.
    pub feed: FeedState,
    /// The mode the next message is sent under.
    pub mode: Mode,
    /// The gateway model.
    pub model: String,
    /// The chosen effort level; none when none is chosen. It is sent only to a model that takes it.
    pub effort: Option<String>,
    /// A turn or a shell command is running.
    pub busy: bool,
    /// What runs is the user's own shell command.
    pub shell: bool,
    /// The session is over.
    pub done: bool,
    /// The session ended because of a failure (such as the engine stopping).
    pub failed: bool,
    /// The skills the engine found.
    pub skills: Vec<Skill>,
    /// This turn's working word.
    pub word: Word,
    /// What the interface must do; it takes them out.
    pub effects: Vec<Effect>,
    pub(crate) setup: Setup,
    pub(crate) thread: Option<String>,
    pub(crate) waiting: VecDeque<String>,
    pub(crate) asks: VecDeque<Ask>,
    pub(crate) sent: HashMap<u64, Sent>,
    pub(crate) threads: naming::Threads,
    pub(crate) plan: planning::Plan,
    pub(crate) stopping: bool,
    pub(crate) servers: login::Servers,
    pub(crate) customs: Customs,
    pub(crate) help: helpers::Helping,
    pub(crate) agents: agents::Agents,
    pub(crate) team: team::Team,
    pub(crate) engine: Option<String>,
    /// The attached pictures; `[Image #n]` stands for the n-th.
    pub(crate) images: Vec<PathBuf>,
    /// Interactive panel state and full skill list.
    pub(crate) panels: panels::Panels,
}

/// The command in a shell line ("" for a bare "!"), or `None` when the line is not one.
pub fn shell_command(line: &str) -> Option<&str> {
    line.trim_start().strip_prefix('!').map(str::trim)
}

impl Session {
    /// A session that has not talked to the engine yet.
    pub fn new(setup: Setup) -> Session {
        Session {
            log: first_log(&setup),
            feed: FeedState::default(),
            mode: setup.config.mode,
            model: setup.config.model.clone(),
            effort: setup.config.effort.clone(),
            busy: false,
            shell: false,
            done: false,
            failed: false,
            skills: Vec::new(),
            word: pick_word(&setup.words, 0.0).clone(),
            effects: Vec::new(),
            setup,
            thread: None,
            waiting: VecDeque::new(),
            asks: VecDeque::new(),
            sent: HashMap::new(),
            threads: naming::Threads::default(),
            plan: planning::Plan::default(),
            stopping: false,
            servers: login::Servers::default(),
            customs: Customs::default(),
            help: helpers::Helping::default(),
            images: Vec::new(),
            panels: panels::Panels::default(),
            agents: agents::Agents::default(),
            team: team::Team::default(),
            engine: None,
        }
    }

    /// Show the header and open a conversation: a fresh one, the one named by
    /// `resume`, or with `newest` the last one of this folder.
    pub fn open(&mut self, link: &mut dyn Link, version: &str, resume: Option<&str>, newest: bool) {
        let folder = crate::paths::display_path(&self.setup.cwd, None, &self.setup.home);
        self.log.banner(BannerInfo { version: version.to_string(), model: self.model.clone(), folder });
        self.load_customs();
        let listing = link.request("skills/list", json!({ "cwds": [self.setup.cwd] }));
        self.sent.insert(listing, Sent::Skills);
        match resume {
            Some(id) => self.resume(link, id),
            None if newest => {
                let asked = link.request("thread/list", json!({ "cwd": self.setup.cwd, "limit": 1 }));
                self.sent.insert(asked, Sent::Newest);
            }
            None => self.fresh(link),
        }
    }

    pub(crate) fn fresh(&mut self, link: &mut dyn Link) {
        // The agent gets Triton Code's own tools, unless the engine refused them before.
        let tools = self.own_tools();
        let asks = tools.iter().any(|tool| tool["name"] == ask::TOOL);
        let instructions = if asks { format!("{INSTRUCTIONS}\n\n{}", ask::SENTENCE) } else { INSTRUCTIONS.to_string() };
        let mut params = thread_start(&self.setup.cwd, self.mode, &instructions);
        self.help.tool = !tools.is_empty();
        if !tools.is_empty() {
            params["dynamicTools"] = Value::Array(tools);
        }
        if let Some(config) = self.picture_config() {
            params["config"] = config;
        }
        let asked = link.request("thread/start", params);
        self.sent.insert(asked, Sent::Open { resumed: false });
    }

    pub(crate) fn resume(&mut self, link: &mut dyn Link, id: &str) {
        let mut params = json!({ "threadId": id });
        if let Some(config) = self.picture_config() {
            params["config"] = config;
        }
        let asked = link.request("thread/resume", params);
        self.sent.insert(asked, Sent::Open { resumed: true });
    }

    /// A line the user typed and sent.
    pub fn line(&mut self, link: &mut dyn Link, line: &str) {
        if self.asks.is_empty() {
            self.route(link, line)
        } else {
            self.answer_line(link, line)
        }
        self.team_pump(link);
    }

    /// Send a line where it belongs: a shell line, a slash command, or a message
    /// (a plugin's slash command is a message).
    pub(crate) fn route(&mut self, link: &mut dyn Link, line: &str) {
        let text = line.trim();
        match shell_command(line).filter(|_| self.setup.live) {
            _ if text.is_empty() => {}
            Some("") => {}
            Some(_) if self.must_wait() => self.waiting.push_back(line.to_string()),
            Some(command) => self.shell_line(link, text, command),
            None if self.holds(text) => self.waiting.push_back(line.to_string()),
            None if is_slash_line(text) && !self.sends(text) => self.slash(link, text),
            None if self.must_wait() => self.waiting.push_back(line.to_string()),
            None => self.message(link, text),
        }
    }

    /// True while a request that lists, reverts or forks conversations is in flight.
    pub(crate) fn thread_changing(&self) -> bool {
        self.sent.values().any(|sent| matches!(sent, Sent::Threads | Sent::Rewind { .. } | Sent::Fork { .. } | Sent::Unpictured { .. }))
    }

    /// True while a line for the engine cannot be sent: a turn runs, no
    /// conversation is open yet, or the list of conversations, or an answer
    /// to `/mcp` or `/plugins`, is on its way.
    pub fn must_wait(&self) -> bool {
        self.busy || self.thread.is_none() || self.extending() || self.thread_changing()
    }

    /// True while a step of `/mcp` or `/plugins` waits for the engine's answer, or a logout runs.
    pub(crate) fn extending(&self) -> bool {
        self.servers.logging_out || self.sent.values().any(|sent| matches!(sent, Sent::Extend(_)))
    }

    /// The id of the open conversation, once there is one.
    pub fn thread_id(&self) -> Option<&str> {
        self.thread.as_deref()
    }

    /// The typed lines that wait for the turn in progress to end, oldest first.
    pub fn waiting_lines(&self) -> Vec<String> {
        self.waiting.iter().cloned().collect()
    }

    /// How many typed lines wait for the turn in progress to end.
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    /// Start a turn. `shown` is what the conversation shows, `text` what the model gets.
    pub(crate) fn send(&mut self, link: &mut dyn Link, shown: &str, text: &str) {
        self.log.user(shown);
        self.send_shown(link, text);
    }

    /// Start a turn whose user line is already in the conversation.
    pub(crate) fn send_shown(&mut self, link: &mut dyn Link, text: &str) {
        self.heard();
        self.plan.nudged = false;
        self.mark_message();
        self.hand_over_aside(link);
        let text = self.with_job_reports(text);
        self.start_turn(link, &text);
    }

    /// Pick this turn's working word and mirror its past form into the feed.
    pub(super) fn pick_turn_word(&mut self) {
        self.word = pick_word(&self.setup.words, (self.log.now % 1_000) as f64 / 1_000.0).clone();
        self.feed.word = self.word.done.clone();
    }

    /// Start a turn with `text`, which the conversation already shows in some form.
    pub(crate) fn start_turn(&mut self, link: &mut dyn Link, text: &str) {
        let Some(thread) = self.thread.clone() else { return };
        self.pick_turn_word();
        self.hand_over_reports(link, &thread);
        let effort = levels::sent(&self.model, self.effort.as_deref());
        let mut params = turn_start(&thread, text, self.mode, &self.model, effort);
        self.attach_skill(&mut params, text);
        self.attach_images(&mut params, text);
        self.with_folders(&mut params);
        self.plan.fresh = false;
        self.sent.insert(link.request("turn/start", params), Sent::Other("The message"));
        self.busy = true;
    }

    /// A message that starts with `$name` of an installed skill carries that skill along.
    fn attach_skill(&self, params: &mut Value, text: &str) {
        let named = text.strip_prefix('$').and_then(|rest| rest.split_whitespace().next());
        if let Some(skill) = named.and_then(|name| self.skills.iter().find(|skill| skill.name == name)) {
            let input = json!({ "type": "skill", "name": skill.name, "path": skill.path });
            params["input"].as_array_mut().into_iter().for_each(|items| items.push(input.clone()));
        }
    }

    /// Each `[Image #n]` in the message sends that picture along with it.
    pub(super) fn attach_images(&self, params: &mut Value, text: &str) {
        let mut seen = Vec::new();
        for number in tagged_numbers(text) {
            if !seen.contains(&number) {
                seen.push(number);
            }
        }
        for path in seen.iter().filter_map(|number| number.checked_sub(1).and_then(|at| self.images.get(at))) {
            let input = json!({ "type": "localImage", "path": path.to_string_lossy() });
            params["input"].as_array_mut().into_iter().for_each(|items| items.push(input.clone()));
        }
    }

    /// Attach a picture file; gives the tag that stands for it in the input.
    pub fn attach_image(&mut self, path: PathBuf) -> String {
        self.images.push(path);
        image_tag(self.images.len())
    }

    /// Attach the picture on the clipboard, saved in Triton Code's folder; says so when there is none.
    pub fn paste_clipboard_image(&mut self) -> Option<String> {
        let folder = self.setup.config.home.join("images");
        let file = folder.join(format!("paste-{}-{}.png", self.log.now, self.images.len() + 1));
        if std::fs::create_dir_all(&folder).is_ok() && clipboard_image(&file) {
            return Some(self.attach_image(file));
        }
        let _ = std::fs::remove_file(&file);
        self.say("No picture on the clipboard. Copy a picture or a screenshot first, then press Ctrl+V.");
        None
    }

    /// Run the user's own command through the engine, so the model sees it and what it printed.
    fn shell_line(&mut self, link: &mut dyn Link, shown: &str, command: &str) {
        let Some(thread) = self.thread.clone() else { return };
        self.log.user(shown);
        let asked = link.request("thread/shellCommand", json!({ "threadId": thread, "command": command }));
        self.sent.insert(asked, Sent::Other("The shell command"));
        (self.busy, self.shell) = (true, true);
    }

    /// Route the lines that waited, in the order they were typed, until one starts a turn.
    pub(crate) fn release(&mut self, link: &mut dyn Link) {
        while !self.must_wait() && self.asks.is_empty() {
            let Some(line) = self.waiting.pop_front() else { return };
            self.route(link, &line);
        }
    }

    /// Escape or Ctrl+C: refuse the question being asked, or stop the running
    /// turn, the helper agents and the other agents' work. False when there was nothing to stop.
    pub fn stop(&mut self, link: &mut dyn Link) -> bool {
        if !self.asks.is_empty() {
            self.refuse(link);
            return true;
        }
        let team = self.halt_team(link);
        self.stop_own(link) || team
    }

    /// Stop the conversation's running turn and the helper agents. False when there was nothing to stop.
    pub(crate) fn stop_own(&mut self, link: &mut dyn Link) -> bool {
        let helpers = self.halt_runs(link, true);
        let running = self.thread.clone().zip(self.feed.turn.clone()).filter(|_| self.busy);
        let Some((thread, turn)) = running else { return self.busy || helpers };
        let asked = link.request("turn/interrupt", json!({ "threadId": thread, "turnId": turn }));
        self.sent.insert(asked, Sent::Notice("Stopping the turn"));
        self.stopping = true;
        true
    }

    /// No more lines will come, because the input was a pipe and it ended:
    /// refuse what is asked, and leave once nothing runs or waits.
    pub fn drain(&mut self, link: &mut dyn Link) {
        while !self.asks.is_empty() {
            self.refuse(link);
        }
        if !self.must_wait() && self.waiting.is_empty() && !self.done {
            self.quit();
        }
    }

    /// Shift+Tab: the next mode in the loop.
    pub fn cycle_mode(&mut self) {
        self.set_mode(next_mode(self.mode));
    }

    /// Switch mode. It travels with the next message; plan mode is not kept for the next start.
    pub(crate) fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        if mode != Mode::Plan {
            self.remember("mode", json!(mode.word()));
        }
    }

    /// Save a choice to triton.json; failing to save never stops the session.
    pub(crate) fn remember(&mut self, name: &str, value: Value) {
        let mut patch = Settings::new();
        patch.insert(name.to_string(), value);
        if write_settings(&self.setup.config.home, patch).is_err() {
            self.note("(could not save this choice to triton.json)");
        }
    }

    /// Leave, saying how to come back to this conversation.
    pub fn quit(&mut self) {
        let farewell = self.thread.as_ref().map(|id| format!("Resume this conversation with:\ntriton-code --resume {id}\n"));
        self.done = true;
        self.effects.push(Effect::Quit(farewell.unwrap_or_default()));
    }

    /// Leave because of a failure, putting `message` on the terminal afterwards.
    pub(crate) fn quit_failed(&mut self, message: &str) {
        self.failed = true;
        self.done = true;
        self.effects.push(Effect::Quit(message.to_string()));
    }

    /// Text under the item above, such as a command's answer.
    pub(crate) fn say(&mut self, text: &str) {
        self.log.note(text, None, true);
    }

    /// A grey line of its own.
    pub(crate) fn note(&mut self, text: &str) {
        self.log.note(text, Some(Tone::Grey), false);
    }

    /// A failure: its name in red, the reason under it, then advice when the reason is a known one.
    pub(crate) fn fail(&mut self, what: &str, reason: &str) {
        self.log.note(&format!("{what} failed"), Some(Tone::Bad), false);
        let config = &self.setup.config;
        let hints = crate::hints::failure_hints(reason, &self.model, &config.base_url);
        self.say(&std::iter::once(reason.to_string()).chain(hints).collect::<Vec<_>>().join("\n"));
    }
}
