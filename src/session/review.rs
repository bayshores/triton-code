//! /review: the engine reviews the code, in this conversation.
//! Measured on codex 0.169.0: `review/start` runs the review inline, in the same
//! conversation, as a turn of its own. It starts with an `enteredReviewMode` item and a
//! message of the engine's own, and ends with an `exitedReviewMode` item and an
//! `agentMessage` holding the findings, which is shown as an answer.
//! `turn/interrupt` with the turn id of `turn/started` stops it, like any turn.

use serde_json::json;

use super::{Sent, Session};
use crate::protocol::Link;

impl Session {
    /// /review: the uncommitted changes, or what the words ask for.
    pub(super) fn review_command(&mut self, link: &mut dyn Link, arg: &str) {
        let Some(thread) = self.thread.clone() else { return };
        self.heard();
        self.mark_message();
        self.pick_turn_word();
        let target = if arg.is_empty() { json!({ "type": "uncommittedChanges" }) } else { json!({ "type": "custom", "instructions": arg }) };
        let asked = link.request("review/start", json!({ "threadId": thread, "target": target }));
        self.sent.insert(asked, Sent::Other("The review"));
        self.busy = true;
    }
}
