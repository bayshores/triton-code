//! The `triton-code` command.

use std::io::{IsTerminal, Write};
use std::sync::mpsc;

use triton_code::args::{Flags, Mode, parse_args, usage_text};
use triton_code::clock::{now_ms, utc_offset};
use triton_code::config::{Config, load_config};
use triton_code::engine::Engine;
use triton_code::env::Env;
use triton_code::fault::Fault;
use triton_code::look::{NAME, NOTICE};
use triton_code::oneshot::{OneShot, Step};
use triton_code::paths::home_dir;
use triton_code::rows::Ctx;
use triton_code::theme::{Theme, color_support};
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
        None => Err(Fault::Usage(format!("{NAME} is being built: only -p \"text\" works so far."))),
    }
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
    let width = crossterm::terminal::size().map_or(100, |(columns, _)| usize::from(columns)).clamp(20, 200);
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
