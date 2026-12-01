//! Updates asked for by hand (/update), and the update row of /status.

use super::{Effect, Session};
use crate::config::read_settings;
use crate::env::Env;
use crate::update::{Found, found_text, how_installed, installs_itself, update_status};

impl Session {
    /// /update: look for a newer version now. The interface runs the check; `update_found` hears each step.
    pub(super) fn update_command(&mut self) {
        self.note("Checking for a newer version…");
        self.effects.push(Effect::Update);
    }

    /// A step of a check started by hand, said in the conversation.
    pub fn update_found(&mut self, found: &Found) {
        let install = how_installed(&Env::real());
        if let Some(text) = found_text(found, env!("CARGO_PKG_VERSION"), install, cfg!(windows)) {
            self.note(&text);
        }
    }

    /// The update row of /status: the running version, what the last check found, and how updates come.
    pub(super) fn update_row(&self) -> String {
        let (env, home) = (Env::real(), &self.setup.config.home);
        let auto = installs_itself(&env, &read_settings(home), cfg!(windows));
        update_status(home, env!("CARGO_PKG_VERSION"), how_installed(&env), auto, self.log.now)
    }
}
