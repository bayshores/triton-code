//! Some models of the gateway cannot read a picture that a tool shows them: the
//! engine's picture tool puts it into the tool's output, the gateway refuses
//! that request, and since every later request carries the conversation, the
//! conversation is stuck. Triton then remembers the model (its picture tool
//! stays off in later conversations) and offers to go on in a copy of the
//! conversation that ends just before the message whose turn showed a picture.

use serde_json::{Value, json};

use super::asks::{Ask, Wanted};
use super::rewinding::Rewinding;
use super::{Effect, Sent, Session, Setup};
use crate::approval::{Answer, CardKind, card};
use crate::config::read_settings;
use crate::paths::clip_end;
use crate::protocol::Link;

/// The setting that lists the models that cannot read a tool's picture.
const SETTING: &str = "noToolPictures";
/// What the gateway says when a model refuses a picture in a tool's output.
const REFUSAL: &str = "function_call_output only supports text";

/// True when a turn's error says the model cannot read a picture in a tool's output.
pub fn refuses_tool_pictures(error: &str) -> bool {
    error.contains(REFUSAL)
}

/// The engine settings that turn the picture tool off.
pub(super) fn without_tool() -> Value {
    json!({ "features": { "view_image": false } })
}

impl Session {
    /// What the session started with.
    pub fn setup(&self) -> &Setup {
        &self.setup
    }

    /// The engine settings for a conversation on `model`: the picture tool is
    /// off for a model known to refuse its pictures.
    pub(crate) fn picture_config_for(&self, model: &str) -> Option<Value> {
        self.blind_models().iter().any(|blind| blind == model).then(without_tool)
    }

    /// The engine settings for a conversation that is opened or copied now: the picture tool is
    /// off for a model known to refuse its pictures.
    pub(crate) fn picture_config(&self) -> Option<Value> {
        self.picture_config_for(&self.model)
    }

    pub(super) fn blind_models(&self) -> Vec<String> {
        let settings = read_settings(&self.setup.config.home);
        settings.get(SETTING).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
    }

    /// A turn of the conversation ended; one the model failed for a tool's picture is offered a way on.
    pub(super) fn turn_done(&mut self, link: &mut dyn Link, params: &Value) {
        self.turn_ended(link);
        let error = params["turn"]["error"]["message"].as_str().unwrap_or_default();
        if params["turn"]["status"] == "failed" && refuses_tool_pictures(error) {
            self.picture_refused();
        }
        self.release(link);
    }

    /// Remember the model, then ask whether to go on in a copy without the picture.
    fn picture_refused(&mut self) {
        let mut models = self.blind_models();
        if !models.contains(&self.model) {
            models.push(self.model.clone());
            self.remember(SETTING, json!(models));
        }
        let model = self.model.clone();
        let Some(index) = self.log.points.first_pictured() else {
            return self.say(&format!("{model} cannot read a picture that a tool shows it. Its picture tool is off from the next conversation; /rewind goes back to before the picture, /clear starts over."));
        };
        let said = clip_end(self.log.points.list[index].said.lines().next().unwrap_or_default(), 60);
        let question =
            format!("Go on in a copy of the conversation that ends just before your message \"{said}\"? It comes back to the input. Files stay as they are.");
        let mut made = card(CardKind::Rewind, "Picture", &question);
        made.summary = "Picture".to_string();
        made.note = format!("{model} cannot read the picture a tool showed it, so this conversation is stuck.");
        made.options = vec!["Yes, go on in a copy".to_string(), "No".to_string()];
        made.answers = vec![Answer::Pick, Answer::No];
        self.asks.push_back(Ask::new(made, Wanted::Rewind(Rewinding::Picture { index })));
    }

    /// Go on without the picture: a copy up to the turn before, or a fresh conversation when the picture came first.
    pub(super) fn without_picture(&mut self, link: &mut dyn Link, index: usize) {
        let Some(thread) = self.thread.clone() else { return };
        let Some(before) = index.checked_sub(1).and_then(|at| self.log.points.list.get(at)) else {
            self.reset_state(link);
            self.fresh(link);
            return self.picture_gone(index);
        };
        let params = json!({ "threadId": thread, "lastTurnId": before.turn, "excludeTurns": true, "config": without_tool() });
        let asked = link.request("thread/fork", params);
        self.sent.insert(asked, Sent::Unpictured { index });
    }

    /// The copy without the picture is open: the conversation goes on in it.
    pub(super) fn unpictured(&mut self, link: &mut dyn Link, index: usize, result: &Value) {
        if let Some(copy) = result["thread"]["id"].as_str() {
            self.thread = Some(copy.to_string());
            self.picture_gone(index);
        }
        self.release(link);
    }

    /// Cut the conversation back to before the message at checkpoint `index`, which goes back to the input.
    fn picture_gone(&mut self, index: usize) {
        let Some(point) = self.log.points.list.get(index).cloned() else { return };
        self.log.cut(point.row);
        self.log.points.cut(index);
        self.effects.push(Effect::Fill(point.said));
        let model = self.model.clone();
        self.note(&format!("Went on without the picture. The picture tool is off for {model}; your message is in the input."));
    }
}
