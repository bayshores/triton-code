//! How each mode is named and colored on screen, the order Shift+Tab steps
//! through them, and what each one means to the engine.

use crate::args::Mode;
use crate::theme::Tone;

/// How a mode is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModeLook {
    /// The mode's color. Full access is red because nothing asks first.
    pub tone: Tone,
    /// What the mode allows, in a few words.
    pub hint: &'static str,
}

/// The color and the short description of a mode.
pub fn mode_look(mode: Mode) -> ModeLook {
    let (tone, hint) = match mode {
        Mode::Supervised => (Tone::Grey, "every change asks"),
        Mode::Edits => (Tone::Info, "changes in this folder are free"),
        Mode::Auto => (Tone::Accent, "a reviewer answers the questions"),
        Mode::Plan => (Tone::Plan, "read-only, then a plan"),
        Mode::Full => (Tone::Bad, "nothing asks"),
    };
    ModeLook { tone, hint }
}

/// Shift+Tab: auto, supervised, edits, plan, and round again. Full access is not
/// in the loop, so it cannot be reached by accident.
pub fn next_mode(mode: Mode) -> Mode {
    match mode {
        Mode::Auto | Mode::Full => Mode::Supervised,
        Mode::Supervised => Mode::Edits,
        Mode::Edits => Mode::Plan,
        Mode::Plan => Mode::Auto,
    }
}

/// Where commands may write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sandbox {
    /// Nowhere.
    ReadOnly,
    /// Inside the working folder, without the network.
    Workspace,
    /// Anywhere, with the network.
    Open,
}

/// A mode in the engine's terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EngineMode {
    /// Where commands may write.
    pub sandbox: Sandbox,
    /// Whether leaving the sandbox asks first.
    pub asks: bool,
    /// Whether a second model answers those questions instead of the user.
    pub reviewed: bool,
    /// Whether the engine's plan mode is on.
    pub plan: bool,
}

/// What a mode means to the engine. The engine decides by sandbox, not by tool.
pub fn engine_mode(mode: Mode) -> EngineMode {
    let (sandbox, asks, reviewed, plan) = match mode {
        Mode::Supervised => (Sandbox::ReadOnly, true, false, false),
        Mode::Edits => (Sandbox::Workspace, true, false, false),
        Mode::Auto => (Sandbox::Workspace, true, true, false),
        Mode::Plan => (Sandbox::ReadOnly, true, false, true),
        Mode::Full => (Sandbox::Open, false, false, false),
    };
    EngineMode { sandbox, asks, reviewed, plan }
}
