//! The `triton-code` command.

use std::io::{IsTerminal, Write};
use std::sync::mpsc;

use triton_code::args::{Flags, Mode, parse_args, usage_text};
use triton_code::clipboard::copy_text;
use triton_code::clock::{now_ms, utc_offset};
use triton_code::config::{Config, KEY_NAME, load_config};
use triton_code::engine::Engine;
use triton_code::env::Env;
use triton_code::fault::Fault;
use triton_code::look::NOTICE;
use triton_code::models::fetch_models;
use triton_code::oneshot::{OneShot, Step};
use triton_code::paths::home_dir;
use triton_code::plain::Plain;
use triton_code::protocol::Incoming;
use triton_code::rows::Ctx;
use triton_code::session::{Effect, Session, Setup};
use triton_code::theme::{Theme, color_support};
use triton_code::transcript::Collapse;
use triton_code::words::{own_words, pick_word};

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
    let code = run(&argv, &Env::real()).unwrap_or_else(|fault| {
        println!("{}", fault.message());
        1
    });
    std::process::exit(code);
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
    let config = load_config(env, &flags)?;
    let cwd = working_folder(&flags)?;
    match &flags.print {
        Some(prompt) => one_shot(&config, env, &cwd, prompt, flags.mode.unwrap_or(Mode::Supervised)),
        None => interactive(&config, env, &cwd, &flags),
    }
}

/// What the interactive loop waits for.
enum Event {
    /// A line from the engine.
    Engine(Incoming),
    /// A line the user sent.
    Line(String),
    /// The input ended.
    InputEnd,
    /// The gateway's answer to "which models are there".
    Models(Result<Vec<String>, String>),
}

/// Read the input on its own thread, so the engine's lines are not held up.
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

/// Ask the gateway for its models on another thread; the answer comes back as an event.
fn list_models(config: &Config, env: &Env, sender: mpsc::Sender<Event>) {
    let (base_url, key) = (config.base_url.clone(), env.filled(KEY_NAME).unwrap_or_default().to_string());
    std::thread::spawn(move || {
        let _ = sender.send(Event::Models(fetch_models(&base_url, &key)));
    });
}

/// The session as plain lines: a prompt, a line, the rows it leads to.
fn interactive(config: &Config, env: &Env, cwd: &str, flags: &Flags) -> Result<i32, Fault> {
    let (sender, inbox) = mpsc::channel();
    let to_session = sender.clone();
    let mut engine = Engine::start(config, env, move |incoming| {
        let _ = to_session.send(Event::Engine(incoming));
    })?;
    read_lines(sender.clone());
    let mut out = std::io::stdout();
    let theme = Theme::new(color_support(out.is_terminal(), env));
    let (home, utc_offset) = (home_dir(), utc_offset());
    let setup = Setup { config: config.clone(), cwd: cwd.to_string(), home: home.clone(), utc_offset, words: own_words(), live: false, collapse: Collapse::Looks };
    let mut session = Session::new(setup);
    session.open(&mut engine, env!("CARGO_PKG_VERSION"), flags.resume.as_deref(), flags.continue_last);
    let (mut plain, mut ended) = (Plain::default(), false);
    for event in inbox {
        ended |= matches!(event, Event::InputEnd);
        apply(event, &mut session, &mut engine, &mut plain);
        if ended {
            session.drain(&mut engine);
        }
        let ctx = Ctx { theme, width: terminal_width(), cwd: Some(cwd), home: &home, verbose: false, now: now_ms(), utc_offset };
        plain.draw(&session, &ctx, &mut out);
        if let Some(farewell) = carry_out(&mut session, config, env, &sender, &mut out) {
            print!("{farewell}");
            return Ok(0);
        }
    }
    Ok(1)
}

/// Hand one event to the session.
fn apply(event: Event, session: &mut Session, engine: &mut Engine, plain: &mut Plain) {
    session.log.now = now_ms();
    match event {
        Event::Engine(incoming) => session.incoming(engine, incoming),
        Event::Line(line) => {
            plain.typed();
            session.line(engine, &line);
        }
        Event::InputEnd => {}
        Event::Models(models) => session.models_listed(models),
    }
}

/// Do what the session asked of the interface. Returns the last words when it is time to leave.
fn carry_out(session: &mut Session, config: &Config, env: &Env, sender: &mpsc::Sender<Event>, out: &mut dyn Write) -> Option<String> {
    let mut farewell = None;
    for effect in std::mem::take(&mut session.effects) {
        match effect {
            Effect::Quit(text) => farewell = Some(text),
            Effect::Copy(text) => copy_text(&text, out),
            Effect::ListModels => list_models(config, env, sender.clone()),
            Effect::SetView(_) => {}
        }
    }
    farewell
}

fn terminal_width() -> usize {
    crossterm::terminal::size().map_or(100, |(columns, _)| usize::from(columns)).clamp(20, 200)
}

/// The folder to work in, created when missing, in its real form.
fn working_folder(flags: &Flags) -> Result<String, Fault> {
    let asked = flags.cwd.clone().unwrap_or_else(|| ".".to_string());
    let failed = |error: std::io::Error| Fault::Config(format!("Cannot use the folder {asked}: {error}"));
    std::fs::create_dir_all(&asked).map_err(failed)?;
    Ok(std::fs::canonicalize(&asked).map_err(failed)?.to_string_lossy().into_owned())
}

fn one_shot(config: &Config, env: &Env, cwd: &str, prompt: &str, mode: Mode) -> Result<i32, Fault> {
    let (sender, inbox) = mpsc::channel();
    let mut engine = Engine::start(config, env, move |incoming| {
        let _ = sender.send(incoming);
    })?;
    let mut out = std::io::stdout();
    let theme = Theme::new(color_support(out.is_terminal(), env));
    let width = terminal_width();
    let (home, utc_offset) = (home_dir(), utc_offset());
    let word = pick_word(&own_words(), f64::from(now_ms() as u32 % 1_000) / 1_000.0).done.clone();
    let mut shot = OneShot::begin(&mut engine, cwd, prompt, mode, &config.model, &word);
    for incoming in inbox {
        let ctx = Ctx { theme, width, cwd: Some(cwd), home: &home, verbose: false, now: now_ms(), utc_offset };
        if let Step::Done(code) = shot.handle(&mut engine, incoming, &ctx, &mut out) {
            let _ = out.flush();
            return Ok(code);
        }
    }
    Ok(1)
}
