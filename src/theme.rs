//! Terminal colors. UC San Diego's gold, aqua and navy for accents, with quiet
//! blue-greys around them. The words themselves keep the terminal's own text
//! color so they stay readable.

use crate::env::Env;

/// What a piece of text is, which decides its color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Gold: the prompt, the bar beside a sent message, the product name.
    Accent,
    /// Secondary text.
    Grey,
    /// Lines that divide the screen.
    Rule,
    /// Barely visible: hints behind the input.
    Faint,
    /// Stronger than the terminal's text color.
    White,
    /// Aqua: links, code, the edits mode.
    Info,
    /// Green: something worked.
    Ok,
    /// Red: an error, or the full-access mode.
    Bad,
    /// Orange: a warning.
    Warn,
    /// The plan mode.
    Plan,
    /// A shell line typed with `!`.
    Shell,
    /// The sign of an added line in a diff.
    Added,
    /// The text of an added line.
    AddedText,
    /// The sign of a removed line in a diff.
    Removed,
    /// The text of a removed line.
    RemovedText,
    /// Dimmed text.
    Dim,
    /// Bold text.
    Bold,
    /// Italic text.
    Italic,
}

/// The color behind a whole row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    /// A shell line typed with `!`.
    Shell,
    /// The row under the pointer or the selected row of a list.
    Chosen,
}

/// How many colors the terminal takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorDepth {
    /// No color codes at all.
    None,
    /// The 256-color palette.
    Indexed,
    /// 24-bit color.
    TrueColor,
}

/// One color: red;green;blue, and the nearest entry of the 256-color palette.
type Shade = (&'static str, u8);

const NAVY: Shade = ("24;43;73", 17);
const ADDED_BEHIND: Shade = ("14;44;30", 22);
const REMOVED_BEHIND: Shade = ("58;20;24", 52);
const DIFF_TEXT: Shade = ("240;244;248", 255);

const RESET: &str = "\u{1b}[0m";

/// The text color of a tone and, for diff tones, the color behind it.
fn shades(tone: Tone) -> (Shade, Option<Shade>) {
    match tone {
        Tone::Accent => (("255;205;0", 220), None),
        Tone::Grey => (("142;154;170", 247), None),
        Tone::Rule => (("96;112;136", 60), None),
        Tone::Faint => (("70;82;100", 240), None),
        Tone::White => (("255;255;255", 231), None),
        Tone::Info => (("0;198;215", 44), None),
        Tone::Ok => (("110;190;90", 113), None),
        Tone::Bad => (("224;82;82", 203), None),
        Tone::Warn => (("252;137;0", 208), None),
        Tone::Plan => (("120;170;120", 108), None),
        Tone::Shell => (("0;156;190", 38), None),
        Tone::Added => (("110;190;90", 113), Some(ADDED_BEHIND)),
        Tone::AddedText => (DIFF_TEXT, Some(ADDED_BEHIND)),
        Tone::Removed => (("224;82;82", 203), Some(REMOVED_BEHIND)),
        Tone::RemovedText => (DIFF_TEXT, Some(REMOVED_BEHIND)),
        Tone::Dim | Tone::Bold | Tone::Italic => (("", 0), None),
    }
}

/// Paints text for one color depth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    /// How many colors the terminal takes.
    pub depth: ColorDepth,
}

/// A theme that leaves text unchanged.
pub const PLAIN: Theme = Theme { depth: ColorDepth::None };

impl Theme {
    /// A theme for the given color depth.
    pub fn new(depth: ColorDepth) -> Self {
        Theme { depth }
    }

    /// The numbers that select one color: 38 for the text, 48 for behind it.
    fn shade(&self, (rgb, indexed): Shade, layer: u8) -> String {
        match self.depth {
            ColorDepth::TrueColor => format!("{layer};2;{rgb}"),
            _ => format!("{layer};5;{indexed}"),
        }
    }

    fn code(&self, tone: Tone) -> String {
        match tone {
            Tone::Dim => return "\u{1b}[2m".to_string(),
            Tone::Bold => return "\u{1b}[1m".to_string(),
            Tone::Italic => return "\u{1b}[3m".to_string(),
            _ => {}
        }
        let (text, behind) = shades(tone);
        let behind = behind.map(|shade| format!(";{}", self.shade(shade, 48))).unwrap_or_default();
        format!("\u{1b}[{}{behind}m", self.shade(text, 38))
    }

    /// `text` in the color of `tone`; unchanged without color or when empty.
    pub fn paint(&self, tone: Tone, text: &str) -> String {
        if self.depth == ColorDepth::None || text.is_empty() {
            return text.to_string();
        }
        format!("{}{text}{RESET}", self.code(tone))
    }

    /// A color behind a whole row; the colors inside the row are kept.
    pub fn band(&self, kind: Band, text: &str) -> String {
        if self.depth == ColorDepth::None {
            return text.to_string();
        }
        let shade = match kind {
            Band::Shell => NAVY,
            Band::Chosen => ("36;56;90", 24),
        };
        let behind = format!("\u{1b}[{}m", self.shade(shade, 48));
        let row = format!("{behind}{}{RESET}", text.replace(RESET, &format!("{RESET}{behind}")));
        row.replacen(&format!("{behind}{RESET}"), RESET, 1)
    }
}

/// How much color the output can take. NO_COLOR turns it off, FORCE_COLOR turns it
/// on, and otherwise only a real terminal gets color, so piped output stays clean.
pub fn color_support(is_terminal: bool, env: &Env) -> ColorDepth {
    if env.filled("NO_COLOR").is_some() {
        return ColorDepth::None;
    }
    let forced = env.get("FORCE_COLOR").is_some_and(|value| value != "0");
    if !forced && (!is_terminal || env.get("TERM") == Some("dumb")) {
        return ColorDepth::None;
    }
    match env.get("COLORTERM") {
        Some("truecolor") | Some("24bit") => ColorDepth::TrueColor,
        // Windows Terminal shows every color and does not say so in COLORTERM.
        _ if env.filled("WT_SESSION").is_some() => ColorDepth::TrueColor,
        _ => ColorDepth::Indexed,
    }
}

/// Remove color codes, leaving the words.
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("\u{1b}[") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let numbers = after.bytes().take_while(|byte| byte.is_ascii_digit() || *byte == b';').count();
        if after[numbers..].starts_with('m') {
            rest = &after[numbers + 1..];
        } else {
            out.push_str("\u{1b}[");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}
