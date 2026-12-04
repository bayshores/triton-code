//! The `triton-code` command.

use std::io::{IsTerminal, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use crossterm::event::{
    DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste, EnableFocusChange, EnableMouseCapture, Event as TermEvent,
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, supports_keyboard_enhancement};
use triton_code::args::{Flags, Mode, OutputFormat, parse_args, usage_text};
use triton_code::browser::open_address;
use triton_code::clipboard::copy_text;
use triton_code::clock::{now_ms, utc_offset};
use triton_code::config::read_settings;
use triton_code::config::{Config, KEY_NAME, load_config, resolve_home};
use triton_code::engine::{Engine, log_out};
use triton_code::env::Env;
use triton_code::fault::Fault;
use triton_code::keys::{editor_key, mouse_event, set_enhanced_keys};
use triton_code::look::NOTICE;
use triton_code::models::fetch_models;
use triton_code::oneshot::{OneShot, Step};
use triton_code::outside::edit_outside;
use triton_code::paths::{home_dir, plain_path, real_folder};
use triton_code::plain::Plain;
use triton_code::protocol::Incoming;
use triton_code::rows::Ctx;
use triton_code::session::{Effect, Session, Setup};
use triton_code::statusline::{StatusFacts, TIMEOUT as STATUS_TIMEOUT, run_status_line, status_command, status_input};
use triton_code::theme::{Theme, color_support};
use triton_code::transcript::Collapse;
use triton_code::tui::{Tui, View};
use triton_code::update::{
    Found, Install, Installer, Look, fetch_release, footer_text, how_installed, installing, installs_itself, look, notes_to_show, npm_install, stop_install,
    update_command,
};
use triton_code::words::{own_words, pick_word};

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
    let code = run(&argv, &Env::real()).unwrap_or_else(|fault| {
        println!("{}", fault.message());
        1
    });
    stop_update();
    std::process::exit(code);
}

/// Stop any active background npm update and wait briefly for it to release `update.lock`.
fn stop_update() {
    stop_install();
    if installing() {
        let handle = UPDATE_THREAD.lock().ok().and_then(|mut slot| slot.take());
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

fn run(argv: &[&str], env: &Env) -> Result<i32, Fault> {
    let flags = parse_args(argv)?;
    if flags.help {
        println!("{}\n\n{NOTICE}", usage_text());
        return Ok(0);
    }
    if flags.version {
        println!("triton-code {}\n{NOTICE}", env!("CARGO_PKG_VERSION"));
        return Ok(0);
    }
    if flags.update {
        return Ok(update_command(&resolve_home(env), env, env!("CARGO_PKG_VERSION"), now_ms()));
    }
    let config = load_config(env, &flags)?;
    prepare_console();
    let (cwd, home) = (working_folder(&flags)?, home_dir());
    let folders = flags.add_dirs.iter().map(|asked| real_folder(asked, &cwd, &home).map_err(Fault::Config)).collect::<Result<Vec<_>, _>>()?;
    let theme = Theme::new(color_support(std::io::stdout().is_terminal(), env));
    let place = Place { config: &config, env, cwd: &cwd, home, utc_offset: utc_offset(), theme, folders };
    let terminal = std::io::stdin().is_terminal() && std::io::stdout().is_terminal() && env.get("TERM") != Some("dumb");
    match &flags.print {
        Some(prompt) => one_shot(&place, prompt, flags.mode.unwrap_or(Mode::Supervised), flags.output_format),
        None if terminal && !flags.plain => live(&place, &flags),
        None => plain(&place, &flags),
    }
}

/// The folder to work in, created when missing, in its real form.
fn working_folder(flags: &Flags) -> Result<String, Fault> {
    let asked = flags.cwd.clone().unwrap_or_else(|| ".".to_string());
    let failed = |error: std::io::Error| Fault::Config(format!("Cannot use the folder {asked}: {error}"));
    std::fs::create_dir_all(&asked).map_err(failed)?;
    let real = std::fs::canonicalize(&asked).map_err(failed)?;
    Ok(plain_path(&real.to_string_lossy()).to_string())
}

/// Where and how this run works: the same for every way of running.
struct Place<'a> {
    config: &'a Config,
    env: &'a Env,
    cwd: &'a str,
    home: String,
    utc_offset: i64,
    theme: Theme,
    /// More folders the agent may work in (`--add-dir`), in their real form.
    folders: Vec<String>,
}

impl Place<'_> {
    /// What rows are drawn with, now.
    fn ctx(&self) -> Ctx<'_> {
        let (theme, utc_offset) = (self.theme, self.utc_offset);
        Ctx { theme, width: terminal_size().0, cwd: Some(self.cwd), home: &self.home, verbose: false, now: now_ms(), utc_offset }
    }

    /// A session in this place; `live` when a person is at the keyboard of the live interface.
    fn session(&self, live: bool) -> Session {
        let (config, cwd, home) = (self.config.clone(), self.cwd.to_string(), self.home.clone());
        // Teams need a person: the live interface, or the plain one in a terminal.
        let team = live || std::io::stdin().is_terminal();
        let mut session = Session::new(Setup { config, cwd, home, utc_offset: self.utc_offset, words: own_words(), live, team, collapse: Collapse::Looks });
        self.folders.iter().for_each(|folder| session.add_folder(folder.clone()));
        session
    }

    /// Start the engine; its lines arrive as events.
    fn engine(&self, sender: &mpsc::Sender<Event>) -> Result<Engine, Fault> {
        let sender = sender.clone();
        Engine::start(self.config, self.env, move |incoming| {
            let _ = sender.send(Event::Engine(incoming));
        })
    }

    /// Ask the gateway for its models on another thread; the answer comes back as an event.
    fn list_models(&self, sender: &mpsc::Sender<Event>) {
        let (base_url, key) = (self.config.base_url.clone(), self.env.filled(KEY_NAME).unwrap_or_default().to_string());
        let sender = sender.clone();
        std::thread::spawn(move || {
            let _ = sender.send(Event::Models(fetch_models(&base_url, &key)));
        });
    }

    /// Look for a newer version on another thread, and install it when this copy
    /// may update itself; what happened comes back as an event.
    /// `by_hand` (/update) asks the release page even when it was asked a moment ago, and installs
    /// with npm even when automatic updates are off. Each step is sent as it happens.
    fn look_for_update(&self, sender: &mpsc::Sender<Event>, by_hand: bool) {
        let (home, sender) = (self.config.home.clone(), sender.clone());
        let npm = how_installed(self.env) == Install::Npm && !cfg!(windows);
        let installs = if by_hand { npm } else { installs_itself(self.env, &read_settings(&home), cfg!(windows)) };
        LAST_LOOK.store(now_ms(), Ordering::Relaxed);
        let handle = std::thread::spawn(move || {
            let tell = |found: Found| drop(sender.send(Event::Update(found, by_hand)));
            tell(Found::Checking);
            let install = |version: &str| npm_install(&home, version, now_ms());
            let install: Option<Installer> = if installs { Some(&install) } else { None };
            let look_now = Look { force: by_hand, fetch: &fetch_release, install, progress: &tell };
            let found = look(&home, env!("CARGO_PKG_VERSION"), now_ms(), &look_now);
            tell(if by_hand || found != Found::Unreachable { found } else { Found::Newest });
        });
        if let Ok(mut slot) = UPDATE_THREAD.lock() {
            *slot = Some(handle);
        }
    }

    /// The things that run now and then while the session is open: the status line, and an hourly look for a newer version.
    fn now_and_then(&self, tui: &mut Tui, session: &Session, sender: &mpsc::Sender<Event>) {
        self.status_line(tui, session, sender);
        if !session.working() && now_ms().saturating_sub(LAST_LOOK.load(Ordering::Relaxed)) >= LOOK_AGAIN_MS {
            self.look_for_update(sender, false);
        }
    }

    /// Under the header, the running version's notes once; then look for a newer version.
    fn updates(&self, session: &mut Session, sender: &mpsc::Sender<Event>) {
        if let Some(notes) = notes_to_show(&self.config.home, env!("CARGO_PKG_VERSION")) {
            session.log.note(&notes, None, false);
        }
        self.look_for_update(sender, false);
    }

    /// Run the engine's logout command on another thread; what it printed comes back as an event.
    fn log_out(&self, sender: &mpsc::Sender<Event>, name: String) {
        let (config, env, sender) = (self.config.clone(), self.env.clone(), sender.clone());
        std::thread::spawn(move || {
            let outcome = log_out(&config, &env, &name);
            let _ = sender.send(Event::LoggedOut(name, outcome));
        });
    }

    /// Do what the session asked of the interface. Returns the last words when it is time to leave.
    fn carry_out(&self, session: &mut Session, sender: &mpsc::Sender<Event>, out: &mut dyn Write) -> Option<String> {
        let mut farewell = None;
        for effect in std::mem::take(&mut session.effects) {
            match effect {
                Effect::Quit(text) => farewell = Some(text),
                Effect::Copy(text) => copy_text(&text, out),
                Effect::ListModels => self.list_models(sender),
                Effect::Open(address) => {
                    open_address(self.env, &address);
                }
                Effect::Logout(name) => self.log_out(sender, name),
                Effect::Update => self.look_for_update(sender, true),
                Effect::SetView(_) | Effect::Watch(_) | Effect::Fill(_) => {}
            }
        }
        farewell
    }

    /// Run the status line command on another thread when it is due; the line comes back as an event.
    fn status_line(&self, tui: &mut Tui, session: &Session, sender: &mpsc::Sender<Event>) {
        let context = session.feed.context.filter(|(_, window)| *window > 0).map(|(used, window)| used * 100 / window);
        let (model, mode, branch, thread) = (&session.model, session.mode.word(), tui.branch(), session.thread_id());
        let facts = StatusFacts { model, mode, cwd: self.cwd, context, tokens: session.feed.turn_tokens(), branch, thread, version: env!("CARGO_PKG_VERSION") };
        let input = status_input(&facts);
        if !tui.status.due(now_ms(), &input, session.busy) {
            return;
        }
        let Some(command) = status_command(&self.config.home) else { return tui.status.finished(None) };
        let (cwd, sender) = (self.cwd.to_string(), sender.clone());
        std::thread::spawn(move || {
            let _ = sender.send(Event::StatusLine(run_status_line(&command, &cwd, &input, STATUS_TIMEOUT)));
        });
    }

    /// The view the settings file asks for; full screen when it does not say.
    fn view(&self) -> View {
        View::from_setting(read_settings(&self.config.home).get("tui").and_then(|view| view.as_str()))
    }
}

/// The screen's columns and rows; 100 by 30 when the terminal does not say.
fn terminal_size() -> (usize, usize) {
    let (columns, rows) = crossterm::terminal::size().unwrap_or((100, 30));
    (usize::from(columns).clamp(20, 200), usize::from(rows).max(5))
}

fn one_shot(place: &Place, prompt: &str, mode: Mode, format: OutputFormat) -> Result<i32, Fault> {
    let started = now_ms();
    let (sender, inbox) = mpsc::channel();
    let mut engine = place.engine(&sender)?;
    let mut out = std::io::stdout();
    let word = pick_word(&own_words(), f64::from(now_ms() as u32 % 1_000) / 1_000.0).done.clone();
    let config = &place.config;
    let mut shot = OneShot::begin(&mut engine, place.cwd, prompt, mode, &config.model, config.effort.as_deref(), &word)
        .with_output(format, started)
        .with_home(config.home.clone());
    shot.add_folders(place.folders.clone());
    for event in inbox {
        let Event::Engine(incoming) = event else { continue };
        if let Step::Done(code) = shot.handle(&mut engine, incoming, &place.ctx(), &mut out) {
            let _ = out.flush();
            return Ok(code);
        }
    }
    Ok(1)
}

/// What the interactive loops wait for.
enum Event {
    /// A line from the engine.
    Engine(Incoming),
    /// A line the user sent (plain mode).
    Line(String),
    /// The input ended (plain mode).
    InputEnd,
    /// A key, a paste or a new window size (live interface).
    Terminal(TermEvent),
    /// The gateway's answer to "which models are there".
    Models(Result<Vec<String>, String>),
    /// The engine's logout command ended, for this MCP server.
    LoggedOut(String, Result<String, String>),
    /// The look for a newer version ended.
    /// A step of a look for a newer version, and whether it was asked for by hand.
    Update(Found, bool),
    /// The status line command ended: the line it printed, or none.
    StatusLine(Option<String>),
}

/// Hand one event to the plain session; true when the input ended.
fn plain_event(event: Event, plain: &mut Plain, session: &mut Session, engine: &mut Engine) -> bool {
    match event {
        Event::Engine(incoming) => session.incoming(engine, incoming),
        Event::Line(line) => {
            plain.typed();
            session.line(engine, &line);
        }
        Event::InputEnd => return true,
        Event::Models(models) => session.models_listed(models),
        Event::LoggedOut(name, outcome) => session.logged_out(engine, &name, outcome),
        Event::Update(found, by_hand) => tell_update(session, &found, by_hand),
        Event::Terminal(_) | Event::StatusLine(_) => {}
    }
    false
}

/// Plain lines: what the look for a newer version found, as a line of its own.
/// One asked for by hand (/update) says each step; one of its own only says how it ended.
fn tell_update(session: &mut Session, found: &Found, by_hand: bool) {
    if by_hand {
        return session.update_found(found);
    }
    if let Some((text, tone)) = footer_text(found).filter(|_| !matches!(found, Found::Checking | Found::Installing(_))) {
        session.log.note(&text, Some(tone), false);
    }
}

/// Read the input's lines on their own thread, so the engine's lines are not held up.
fn read_lines(sender: mpsc::Sender<Event>) {
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if sender.send(Event::Line(line)).is_err() {
                return;
            }
        }
        let _ = sender.send(Event::InputEnd);
    });
}

/// The session as plain lines: a prompt, a line, the rows it leads to.
fn plain(place: &Place, flags: &Flags) -> Result<i32, Fault> {
    let (sender, inbox) = mpsc::channel();
    let mut engine = place.engine(&sender)?;
    read_lines(sender.clone());
    let mut out = std::io::stdout();
    let mut session = place.session(false);
    session.open(&mut engine, env!("CARGO_PKG_VERSION"), flags.resume.as_deref(), flags.continue_last);
    place.updates(&mut session, &sender);
    let (mut plain, mut ended) = (Plain::default(), false);
    for event in inbox {
        session.log.now = now_ms();
        ended |= plain_event(event, &mut plain, &mut session, &mut engine);
        if ended {
            session.drain(&mut engine);
        }
        plain.draw(&session, &place.ctx(), &mut out);
        if let Some(farewell) = place.carry_out(&mut session, &sender, &mut out) {
            print!("{farewell}");
            return Ok(i32::from(session.failed));
        }
    }
    Ok(1)
}

/// The terminal as the live interface needs it: keys arrive one by one, and a
/// paste arrives whole. Dropping it gives the terminal back.
struct RawTerminal {
    /// Windows only: the console is reporting the mouse.
    mouse: bool,
    /// The terminal is on the alternate screen buffer (`\x1b[?1049h`).
    alt_screen: bool,
    /// The terminal was asked to tell Shift+Return from Return, and must be told to stop.
    keyboard: bool,
    /// The terminal is taken; false while another program has it.
    held: bool,
}

impl RawTerminal {
    fn enter() -> Result<RawTerminal, Fault> {
        let mut raw = RawTerminal { mouse: false, alt_screen: false, keyboard: false, held: false };
        raw.take()?;
        Ok(raw)
    }

    /// Take the terminal: raw keys, whole pastes, and Shift+Return told apart where the terminal can.
    fn take(&mut self) -> Result<(), Fault> {
        let failed = |error: std::io::Error| Fault::Config(format!("Cannot take over the terminal: {error}. Try --plain."));
        enable_raw_mode().map_err(failed)?;
        // An old Windows console has no whole-paste mode; a paste then arrives as typed keys.
        let _ = crossterm::execute!(std::io::stdout(), EnableBracketedPaste);
        // The terminal says when the window gains or loses focus, so a notification waits for when it has none.
        let _ = crossterm::execute!(std::io::stdout(), EnableFocusChange);
        // Terminals that know the enhanced key codes then report Shift+Return as itself.
        self.keyboard = supports_keyboard_enhancement().unwrap_or(false)
            && crossterm::execute!(std::io::stdout(), PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)).is_ok();
        set_enhanced_keys(self.keyboard);
        self.held = true;
        Ok(())
    }

    /// Give the terminal back as it was; nothing when it is not taken.
    fn release(&mut self) {
        if !std::mem::replace(&mut self.held, false) {
            return;
        }
        self.mouse(false);
        let mut out = std::io::stdout();
        // Sync-output off, mouse reports off, cursor visible; leave alt screen before popping main-screen keys.
        let mut reset = String::from("\u{1b}[?2026l\u{1b}[?1006l\u{1b}[?1002l\u{1b}[?1000l\u{1b}[?25h");
        if std::mem::replace(&mut self.alt_screen, false) {
            if self.keyboard {
                reset.push_str("\u{1b}[<u");
            }
            reset.push_str("\u{1b}[?1049l");
        }
        let _ = out.write_all(reset.as_bytes()).and_then(|()| out.flush());
        if self.keyboard {
            let _ = crossterm::execute!(out, PopKeyboardEnhancementFlags);
        }
        let _ = crossterm::execute!(out, DisableBracketedPaste, DisableFocusChange);
        let _ = disable_raw_mode();
    }

    /// Write a frame, and say whether the mouse is wanted after it.
    fn show(&mut self, text: &str, mouse: bool) {
        match (text.rfind("\u{1b}[?1049h"), text.rfind("\u{1b}[?1049l")) {
            (Some(on), Some(off)) => self.alt_screen = on > off,
            (Some(_), None) => self.alt_screen = true,
            (None, Some(_)) => self.alt_screen = false,
            (None, None) => {}
        }
        let mut out = std::io::stdout();
        let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
        self.mouse(mouse);
    }

    /// Windows reports the mouse through the console, not through codes written
    /// to the screen, so it is switched here whenever the view changes.
    fn mouse(&mut self, wanted: bool) {
        if cfg!(windows) && wanted != self.mouse {
            let mut out = std::io::stdout();
            let _ = if wanted { crossterm::execute!(out, EnableMouseCapture) } else { crossterm::execute!(out, DisableMouseCapture) };
        }
        self.mouse = wanted;
    }
}

/// Windows only: let the console understand color and cursor codes.
#[cfg(windows)]
fn prepare_console() {
    let _ = crossterm::ansi_support::supports_ansi();
}

#[cfg(not(windows))]
fn prepare_console() {}

impl Drop for RawTerminal {
    fn drop(&mut self) {
        self.release();
    }
}

/// How long the key reader waits for a key before it lets go of the terminal for a moment.
const READ_WAIT: Duration = Duration::from_millis(50);

/// Read keys on their own thread. The reader holds the gate it returns while it reads, so
/// whoever holds the gate instead (the editor of Ctrl+G) gets the keys.
fn read_terminal(sender: mpsc::Sender<Event>) -> Arc<Mutex<()>> {
    let gate = Arc::new(Mutex::new(()));
    let reader_gate = Arc::clone(&gate);
    std::thread::spawn(move || {
        loop {
            let read = {
                let _reading = reader_gate.lock();
                match crossterm::event::poll(READ_WAIT) {
                    Ok(true) => crossterm::event::read().map(Some),
                    Ok(false) => Ok(None),
                    Err(error) => Err(error),
                }
            };
            match read {
                Ok(Some(event)) => {
                    if sender.send(Event::Terminal(event)).is_err() {
                        return;
                    }
                }
                // A short pause, so a thread waiting for the gate gets it.
                Ok(None) => std::thread::sleep(Duration::from_millis(1)),
                Err(_) => return,
            }
        }
    });
    gate
}

/// Ctrl+G: hand the terminal to the person's own editor and wait for it, then take
/// the terminal back and put what was written in the input.
fn write_outside(place: &Place, tui: &mut Tui, session: &mut Session, raw: &mut RawTerminal, gate: &Mutex<()>) {
    let Some(text) = tui.take_outside() else { return };
    let _keys_wait = gate.lock();
    raw.show(&tui.suspend(), false);
    raw.release();
    let outcome = edit_outside(&place.config.home, &text, place.env, cfg!(windows));
    if let Err(fault) = raw.take() {
        session.log.note(fault.message(), None, false);
    }
    tui.resume();
    tui.outside_done(outcome, session);
}

/// How often the working row moves.
const TICK: Duration = Duration::from_millis(100);
/// How long a running session waits before it looks for a newer version again.
const LOOK_AGAIN_MS: u64 = 60 * 60 * 1_000;
/// When the last look for a newer version started, in milliseconds.
static LAST_LOOK: AtomicU64 = AtomicU64::new(0);
/// The most recent background update thread, joined on exit if an install is in progress.
static UPDATE_THREAD: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);
/// How long the loop sleeps when nothing runs.
const IDLE: Duration = Duration::from_millis(1_000);

/// The live interface: full screen, or the conversation in the terminal's scrollback with the input area under it.
fn live(place: &Place, flags: &Flags) -> Result<i32, Fault> {
    let (sender, inbox) = mpsc::channel();
    let mut engine = place.engine(&sender)?;
    let mut raw = RawTerminal::enter()?;
    let gate = read_terminal(sender.clone());
    let (mut out, mut session) = (std::io::stdout(), place.session(true));
    let (mut tui, mut ticked) = (Tui::new(&place.config.home, place.cwd, place.view(), raw.keyboard), Instant::now());
    session.set_collapse(tui.collapse());
    session.open(&mut engine, env!("CARGO_PKG_VERSION"), flags.resume.as_deref(), flags.continue_last);
    place.updates(&mut session, &sender);
    loop {
        let first = inbox.recv_timeout(if session.working() { TICK } else { IDLE }).ok();
        for event in first.into_iter().chain(inbox.try_iter()) {
            session.log.now = now_ms();
            live_event(event, &mut tui, &mut session, &mut engine);
        }
        place.now_and_then(&mut tui, &session, &sender);
        if ticked.elapsed() >= TICK {
            (_, ticked) = (tui.tick(), Instant::now());
        }
        follow(place, &mut tui, &mut session);
        write_outside(place, &mut tui, &mut session, &mut raw, &gate);
        let farewell = place.carry_out(&mut session, &sender, &mut out);
        let text = if farewell.is_some() { tui.close(&session, &place.ctx()) } else { tui.draw(&session, &place.ctx(), terminal_size().1) };
        raw.show(&text, farewell.is_none() && tui.owns_screen());
        if let Some(farewell) = farewell {
            drop(raw);
            print!("{}{farewell}", if farewell.is_empty() { "" } else { "\n" });
            return Ok(i32::from(session.failed));
        }
    }
}

/// What the session asks of the interface itself: another view, or an agent's chat.
fn follow(place: &Place, tui: &mut Tui, session: &mut Session) {
    if session.effects.iter().any(|effect| matches!(effect, Effect::SetView(_))) {
        tui.set_view(place.view(), session);
    }
    if let Some(Effect::Watch(id)) = session.effects.iter().find(|effect| matches!(effect, Effect::Watch(_))) {
        tui.open_chat(Some(*id), session);
    }
    if let Some(Effect::Fill(text)) = session.effects.iter().find(|effect| matches!(effect, Effect::Fill(_))) {
        tui.editor.set_text(text);
    }
}

/// Hand one event to the live interface or the session.
fn live_event(event: Event, tui: &mut Tui, session: &mut Session, engine: &mut Engine) {
    match event {
        Event::Engine(incoming) => session.incoming(engine, incoming),
        Event::Terminal(TermEvent::Key(key)) => {
            if let Some(key) = editor_key(&key) {
                tui.key(key, session, engine, now_ms());
            }
        }
        Event::Terminal(TermEvent::Mouse(mouse)) => {
            if let Some((mouse, at)) = mouse_event(&mouse) {
                tui.mouse(mouse, at, session, engine, now_ms());
            }
        }
        Event::Terminal(TermEvent::Paste(text)) => tui.paste(&text, session, now_ms()),
        Event::Terminal(TermEvent::Resize(..)) => tui.resized(),
        Event::Terminal(TermEvent::FocusGained) => tui.focus(true),
        Event::Terminal(TermEvent::FocusLost) => tui.focus(false),
        Event::Models(models) => session.models_listed(models),
        Event::LoggedOut(name, outcome) => session.logged_out(engine, &name, outcome),
        Event::Update(found, by_hand) => {
            if by_hand {
                session.update_found(&found);
            }
            tui.update = found;
        }
        Event::StatusLine(line) => tui.status.finished(line),
        Event::Line(_) | Event::InputEnd => {}
    }
}
