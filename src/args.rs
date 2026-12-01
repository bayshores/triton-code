//! Command-line flags for triton-code.

use crate::fault::Fault;

/// How much the agent may do without asking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Reading is free; every change asks.
    #[default]
    Supervised,
    /// Changes inside the working folder are free; the rest asks.
    Edits,
    /// As `Edits`, and a second model answers the questions.
    Auto,
    /// Nothing asks.
    Full,
    /// Read-only: the agent asks questions and writes a plan.
    Plan,
}

/// Every mode, in the order the help text lists them.
pub const MODES: [Mode; 5] = [Mode::Supervised, Mode::Edits, Mode::Auto, Mode::Full, Mode::Plan];

impl Mode {
    /// The word used on the command line and in triton.json.
    pub fn word(self) -> &'static str {
        match self {
            Mode::Supervised => "supervised",
            Mode::Edits => "edits",
            Mode::Auto => "auto",
            Mode::Full => "full",
            Mode::Plan => "plan",
        }
    }

    /// The mode a word names, if any.
    pub fn from_word(word: &str) -> Option<Mode> {
        MODES.into_iter().find(|mode| mode.word() == word)
    }
}

/// What the command line asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    /// Work in this folder.
    pub cwd: Option<String>,
    /// Start in this mode.
    pub mode: Option<Mode>,
    /// Use this gateway model.
    pub model: Option<String>,
    /// Reopen the session with this id.
    pub resume: Option<String>,
    /// Reopen the folder's newest session.
    pub continue_last: bool,
    /// One-shot: run one turn with this text and exit.
    pub print: Option<String>,
    /// Plain lines instead of the live interface.
    pub plain: bool,
    /// Show the help text.
    pub help: bool,
    /// Show the version.
    pub version: bool,
    /// `triton-code update`: install a newer version, if there is one.
    pub update: bool,
    /// More folders the agent may write in, as typed; `--add-dir` can be given more than once.
    pub add_dirs: Vec<String>,
}

/// Set a flag that takes no value; false when `token` is not one.
fn set_switch(flags: &mut Flags, token: &str) -> bool {
    match token {
        "-c" | "--continue" => flags.continue_last = true,
        "--plain" => flags.plain = true,
        "-h" | "--help" => flags.help = true,
        "-v" | "--version" => flags.version = true,
        "update" => flags.update = true,
        _ => return false,
    }
    true
}

/// Set a flag that takes a value.
fn set_value(flags: &mut Flags, token: &str, value: String) -> Result<(), Fault> {
    match token {
        "-C" | "--cwd" => flags.cwd = Some(value),
        "--mode" => flags.mode = Some(parse_mode(&value)?),
        "--model" => flags.model = Some(value),
        "--resume" => flags.resume = Some(value),
        "-p" | "--print" => flags.print = Some(value),
        "--add-dir" => flags.add_dirs.push(value),
        _ => return Err(Fault::Usage(format!("Unknown flag: {token}"))),
    }
    Ok(())
}

/// Parse the arguments after the program name; anything unknown is a usage fault.
pub fn parse_args(argv: &[&str]) -> Result<Flags, Fault> {
    let mut flags = Flags::default();
    let mut tokens = argv.iter();
    while let Some(token) = tokens.next() {
        if set_switch(&mut flags, token) {
            continue;
        }
        if !takes_value(token) {
            return Err(Fault::Usage(format!("Unknown flag: {token}")));
        }
        let value = tokens.next().ok_or_else(|| Fault::Usage(format!("{token} needs a value")))?;
        set_value(&mut flags, token, value.to_string())?;
    }
    Ok(flags)
}

fn takes_value(token: &str) -> bool {
    matches!(token, "-C" | "--cwd" | "--mode" | "--model" | "--resume" | "-p" | "--print" | "--add-dir")
}

fn parse_mode(value: &str) -> Result<Mode, Fault> {
    let words: Vec<&str> = MODES.iter().map(|mode| mode.word()).collect();
    Mode::from_word(value).ok_or_else(|| Fault::Usage(format!("Unknown mode: {value} (use {})", words.join(", "))))
}

/// Help text listing every flag.
pub fn usage_text() -> String {
    [
        "Usage: triton-code [options]",
        "  -C, --cwd <dir>     work in <dir>",
        "  --add-dir <dir>     let the agent also work in <dir>; give it again for more",
        "  --mode <mode>       supervised | edits | auto | full | plan",
        "  --model <name>      gateway model (default: api-deepseek-4.1-flash)",
        "  --resume <id>       resume a session",
        "  -c, --continue      continue the most recent session",
        "  -p, --print <text>  one-shot: run one turn and exit",
        "  --plain             plain lines instead of the live interface",
        "  -h, --help          show this help",
        "  -v, --version       show the version",
        "  update              install a newer version, if there is one",
    ]
    .join("\n")
}
