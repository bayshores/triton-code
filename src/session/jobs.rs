//! `/bg`: shell commands that run in the background, through the engine, while
//! the conversation goes on. What they printed goes along with the next message.

use serde_json::Value;

use super::{Sent, Session};
use crate::background::{Job, JobState, SHOW_LINES, decode_base64, exec_params, number_of, process_id};
use crate::protocol::{Link, sandbox_policy};

/// The background commands of a session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Jobs {
    list: Vec<Job>,
}

impl Session {
    /// /bg: list the background commands, show one's output, stop one, or start one.
    pub(crate) fn bg_command(&mut self, link: &mut dyn Link, arg: &str) {
        let (word, rest) = arg.split_once(' ').map_or((arg, ""), |(word, rest)| (word, rest.trim()));
        let number = rest.parse::<u64>().ok();
        match (word, number) {
            ("", _) => self.list_jobs(),
            ("show", Some(number)) => self.show_job(number),
            ("stop", Some(number)) => self.stop_job(link, number),
            ("show" | "stop", None) => self.say(&format!("usage: /bg {word} <n>   (/bg lists the numbers)")),
            _ if !self.setup.live && !self.setup.team => self.say("/bg works when you type at the keyboard, not with piped input."),
            _ => self.start_job(link, arg),
        }
    }

    fn start_job(&mut self, link: &mut dyn Link, command: &str) {
        let number = self.help.jobs.list.len() as u64 + 1;
        let params = exec_params(command, &process_id(number), &self.setup.cwd, sandbox_policy(self.mode));
        let asked = link.request("command/exec", params);
        self.sent.insert(asked, Sent::Job { number, stop: false });
        self.help.jobs.list.push(Job::new(number, command));
        self.say(&format!("Background command {number} started: {command}\n/bg show {number} prints its output, /bg stop {number} ends it."));
    }

    fn list_jobs(&mut self) {
        if self.help.jobs.list.is_empty() {
            return self.say("No background commands. Start one with /bg <command>.");
        }
        let rows: Vec<String> = self.help.jobs.list.iter().map(|job| crate::paths::clip_end(&job.row(), 100)).collect();
        self.say(&format!("{}\n/bg show <n> prints the output, /bg stop <n> ends one.", rows.join("\n")));
    }

    fn job(&self, number: u64) -> Option<&Job> {
        self.help.jobs.list.iter().find(|job| job.number == number)
    }

    fn show_job(&mut self, number: u64) {
        let Some(job) = self.job(number) else { return self.say(&format!("No background command {number}. /bg lists them.")) };
        let lines = job.last_lines(SHOW_LINES);
        let output = if lines.is_empty() { "(no output yet)".to_string() } else { lines.join("\n") };
        let text = format!("Background command {number} ({}): {}\n{output}", job.state_words(), job.command);
        self.say(&text);
    }

    fn stop_job(&mut self, link: &mut dyn Link, number: u64) {
        match self.job(number) {
            None => return self.say(&format!("No background command {number}. /bg lists them.")),
            Some(job) if !job.running() => return self.say(&format!("Background command {number} is not running.")),
            Some(_) => {}
        }
        let asked = link.request("command/exec/terminate", serde_json::json!({ "processId": process_id(number) }));
        self.sent.insert(asked, Sent::Job { number, stop: true });
        self.help.jobs.list.iter_mut().filter(|job| job.number == number).for_each(|job| job.stopping = true);
        self.say(&format!("Stopping background command {number}."));
    }

    /// A piece of a background command's output.
    pub(crate) fn job_output(&mut self, params: &Value) {
        let number = params["processId"].as_str().and_then(number_of);
        let bytes = decode_base64(params["deltaBase64"].as_str().unwrap_or_default());
        if let Some(job) = self.help.jobs.list.iter_mut().find(|job| Some(job.number) == number) {
            job.add_output(&bytes);
        }
    }

    /// The engine's answer about a background command: it ended, or it was told to stop.
    pub(crate) fn job_answered(&mut self, number: u64, stop: bool, outcome: Result<Value, String>) {
        match (stop, outcome) {
            (true, Ok(_)) => {}
            (true, Err(reason)) => self.fail(&format!("Stopping background command {number}"), &reason),
            (false, Ok(result)) => self.job_ended(number, JobState::Ended(result["exitCode"].as_i64().unwrap_or(-1))),
            (false, Err(reason)) => {
                self.job_ended(number, JobState::Failed(reason.clone()));
                self.fail(&format!("Background command {number}"), &reason);
            }
        }
    }

    fn job_ended(&mut self, number: u64, state: JobState) {
        let Some(job) = self.help.jobs.list.iter_mut().find(|job| job.number == number) else { return };
        job.state = state;
        let words = match &job.state {
            JobState::Ended(_) if job.stopping => format!("Background command {number} stopped: {}", job.command),
            JobState::Ended(code) => format!("Background command {number} ended with exit code {code}: {}", job.command),
            _ => return,
        };
        self.note(&words);
    }

    /// How many background commands run.
    pub fn background_running(&self) -> usize {
        self.help.jobs.list.iter().filter(|job| job.running()).count()
    }

    /// `text` with the output of the background commands that ended since the last message after it.
    pub(crate) fn with_job_reports(&mut self, text: &str) -> String {
        let ended: Vec<&mut Job> = self.help.jobs.list.iter_mut().filter(|job| !job.running() && !job.reported).collect();
        if ended.is_empty() {
            return text.to_string();
        }
        let numbers: Vec<String> = ended.iter().map(|job| job.number.to_string()).collect();
        let reports: Vec<String> = ended
            .into_iter()
            .map(|job| {
                job.reported = true;
                job.report()
            })
            .collect();
        let which = if numbers.len() == 1 { "command" } else { "commands" };
        self.note(&format!("Sent along: the output of background {which} {}.", numbers.join(", ")));
        let head = "[The user ran these commands in the background with /bg; they ended since the last message.]";
        format!("{text}\n\n{head}\n\n{}", reports.join("\n\n"))
    }
}
