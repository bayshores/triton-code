//! The plan the agent writes in plan mode. A plan that is only a placeholder
//! (some models write one before they have looked at anything) is not put to the
//! user to approve: the agent is asked, once per message of the user's, to go on.

use super::Session;
use crate::protocol::Link;

/// The fewest words a plan has; fewer is a placeholder.
const FEWEST_WORDS: usize = 12;

/// What the agent is told after a placeholder plan.
const GO_ON: &str = "That was a placeholder, not a plan. Do the work the plan needs first (read the files, run the helper agents you meant to run), then write the complete plan in one proposed plan block.";

/// The plan the agent handed over, and what became of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Plan {
    /// Its text.
    pub(crate) text: String,
    /// It arrived in the turn that runs now, and was not put to the user yet.
    pub(crate) fresh: bool,
    /// The agent was already asked to go on after a placeholder, since the user's last message.
    pub(crate) nudged: bool,
}

/// True when a plan is only a placeholder: empty, very short, or one bracketed line.
pub fn is_placeholder(plan: &str) -> bool {
    let text = plan.trim();
    let bracketed = text.starts_with('[') && text.ends_with(']') && !text.contains('\n');
    text.split_whitespace().count() < FEWEST_WORDS || bracketed
}

impl Session {
    /// A turn in plan mode ended with a plan: put it to the user, or after a placeholder ask the agent to go on, once.
    pub(super) fn plan_arrived(&mut self, link: &mut dyn Link) {
        if !is_placeholder(&self.plan.text) {
            return self.ask_plan();
        }
        if std::mem::replace(&mut self.plan.nudged, true) {
            self.note("Again no real plan. Tell the agent what to do next.");
            return self.release(link);
        }
        self.note("The agent wrote a placeholder instead of a plan; it is asked to go on.");
        self.start_turn(link, GO_ON);
    }
}
