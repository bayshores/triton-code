//! Every symbol and fixed phrase on screen, in one place. The look is Triton's
//! own: a trident prompt, a gold bar beside what you sent, brackets around a
//! tool step, and a wave while the agent works.

/// The product's name.
pub const NAME: &str = "Triton Code";

/// Shown in the header, in `--version` and at the top of the README.
pub const NOTICE: &str =
    "Unofficial. Not affiliated with or endorsed by UC San Diego, the TritonAI team, OpenAI or Anthropic.";

/// The trident before the input.
pub const PROMPT: &str = "ψ";

/// The bar beside a message the user sent.
pub const SENT: &str = "▌";

/// Opens a tool step.
pub const STEP_OPEN: &str = "┌";

/// Closes a tool step, before its outcome.
pub const STEP_CLOSE: &str = "└";

/// Before the working row and the closing line of a turn.
pub const WAVE: &str = "≈";

/// The working row's mark steps through these while the agent works.
pub const WAVE_FRAMES: [&str; 4] = ["∼", "≈", "≋", "≈"];

/// Marks a cut in text that did not fit.
pub const CUT: &str = "…";
