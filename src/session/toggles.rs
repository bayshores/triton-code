//! `/notify` and `/statusline`: settings of the live interface, shown and changed.

use serde_json::json;

use super::Session;
use crate::config::read_settings;
use crate::notify::{Notify, notify_setting};

impl Session {
    /// /notify or /statusline.
    pub(crate) fn toggle_command(&mut self, name: &str, arg: &str) {
        if name == "notify" { self.notify_command(arg) } else { self.statusline_command() }
    }

    /// /notify: say what the terminal is told when a long turn ends or a question waits, or change it.
    /// The live interface reads the choice from triton.json when it tells the terminal.
    fn notify_command(&mut self, arg: &str) {
        let usage = "usage: /notify on (a desktop notification and the bell) | bell | off";
        if arg.is_empty() {
            if self.setup.live {
                return self.open_notify_panel();
            }
            return self.say(&format!("notify: {}\n{usage}", notify_setting(&self.setup.config.home).word()));
        }
        let Some(notify) = Notify::from_word(&arg.to_ascii_lowercase()) else { return self.say(usage) };
        self.remember("notify", json!(notify.word()));
        let live = if self.setup.live { "" } else { " (the live interface only)" };
        self.say(&format!("notify: {}{live}", notify.word()));
    }

    /// /statusline: the command whose output is shown under the input, and how to set it.
    fn statusline_command(&mut self) {
        let home = self.setup.config.home.clone();
        let settings = read_settings(&home);
        let now = settings.get("statusLine").and_then(|value| value.as_str()).map_or("(not set)".to_string(), str::to_string);
        let file = home.join("triton.json");
        self.say(&format!("statusLine: {now}\nSet it in {}: \"statusLine\": \"<shell command>\"\n{}", file.display(), crate::statusline::ABOUT));
    }
}
