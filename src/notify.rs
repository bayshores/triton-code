//! Telling the terminal that the agent needs the user: a long turn ended, or a
//! question waits. The terminal shows a desktop notification (the OSC 9 code)
//! and rings its bell. Set with `"notify"` in triton.json or `/notify`.

use std::path::Path;

use crate::config::read_settings;

/// A turn that ran at least this long is told when it ends.
pub const LONG_TURN_MS: u64 = 10_000;

/// What the terminal is told.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Notify {
    /// A desktop notification and the bell.
    #[default]
    On,
    /// The bell only.
    Bell,
    /// Nothing.
    Off,
}

impl Notify {
    /// The word used in triton.json and by `/notify`.
    pub fn word(self) -> &'static str {
        match self {
            Notify::On => "on",
            Notify::Bell => "bell",
            Notify::Off => "off",
        }
    }

    /// The choice a word names, if any.
    pub fn from_word(word: &str) -> Option<Notify> {
        [Notify::On, Notify::Bell, Notify::Off].into_iter().find(|notify| notify.word() == word)
    }

    /// The choice the setting names; on when it names none.
    pub fn from_setting(setting: Option<&str>) -> Notify {
        setting.and_then(Notify::from_word).unwrap_or_default()
    }
}

/// The choice saved in triton.json in Triton's `home`.
pub fn notify_setting(home: &Path) -> Notify {
    Notify::from_setting(read_settings(home).get("notify").and_then(|value| value.as_str()))
}

/// The codes that tell the terminal `text`. Control characters are left out of
/// the text, so it cannot end the notification early.
pub fn notify_codes(notify: Notify, text: &str) -> String {
    let clean: String = text.chars().filter_map(|character| if character == '\n' { Some(' ') } else { Some(character).filter(|c| !c.is_control()) }).collect();
    match notify {
        Notify::On => format!("\u{1b}]9;{clean}\u{7}\u{7}"),
        Notify::Bell => "\u{7}".to_string(),
        Notify::Off => String::new(),
    }
}
