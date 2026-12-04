//! `/hooks`, carried out: list the hooks the engine knows, and trust or stop
//! trusting one by writing the engine's settings.

use serde_json::{Value, json};

use super::Session;
use super::extend::Step;
use crate::hooks::{HookAsk, Trust, hook_note, hooks_from, hooks_text, parse_hooks, pick_hook, trust_write, untrust_write};
use crate::paths::clip_end;
use crate::protocol::Link;

/// From when a change to a hook counts. Measured: not in the conversation that is open.
const FROM_NOW: &str = "This counts for conversations started from now on; /clear starts one.";

impl Session {
    /// /hooks: list the hooks, or trust or stop trusting the one with a number.
    pub(crate) fn hooks_command(&mut self, link: &mut dyn Link, arg: &str) {
        match parse_hooks(arg) {
            Ok(HookAsk::List) if self.setup.live && arg.trim().is_empty() => self.open_hooks_panel(link),
            Ok(ask) => self.list_hooks(link, ask),
            Err(usage) => self.say(&usage),
        }
    }

    fn list_hooks(&mut self, link: &mut dyn Link, ask: HookAsk) {
        self.ask_engine(link, "hooks/list", json!({ "cwds": [self.setup.cwd] }), Step::Hooks { ask });
    }

    /// The hooks are listed: show them, or change the one that was named.
    pub(crate) fn hooks_listed(&mut self, link: &mut dyn Link, ask: HookAsk, result: &Value) {
        let hooks = hooks_from(result);
        let (number, trust) = match ask {
            HookAsk::List => return self.say(&hooks_text(&hooks)),
            HookAsk::Trust(number) => (number, true),
            HookAsk::Untrust(number) => (number, false),
        };
        let hook = match pick_hook(&hooks, number) {
            Ok(hook) => hook,
            Err(reason) => return self.say(&reason),
        };
        let command = clip_end(&hook.command, 160);
        let (write, done) = match (trust, hook.trust) {
            (true, Trust::Trusted) => return self.say(&format!("Hook {number} is trusted already.")),
            (false, Trust::Untrusted) => return self.say(&format!("Hook {number} is not trusted; it does not run.")),
            (true, _) => (trust_write(hook), format!("Hook {number} of {} may run now: {command}\n{FROM_NOW}", hook.from)),
            (false, _) => (untrust_write(hook), format!("Hook {number} of {} does not run any more: {command}\n{FROM_NOW}", hook.from)),
        };
        self.ask_engine(link, "config/value/write", write, Step::HookWritten { done });
    }

    /// The engine's settings were written: say so and list the hooks again.
    pub(crate) fn hook_written(&mut self, link: &mut dyn Link, done: &str) {
        self.say(done);
        self.list_hooks(link, HookAsk::List);
    }

    /// The engine says a hook has run. Said only when the hook blocked, failed, or has something to say.
    pub(crate) fn hook_ended(&mut self, params: &Value) {
        if let Some(note) = hook_note(&params["run"]) {
            self.note(&note);
        }
    }
}
