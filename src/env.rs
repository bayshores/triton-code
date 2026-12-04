//! Environment variables as a lookup, so tests can pass their own.

use std::collections::HashMap;

/// The variables a function may read.
#[derive(Clone, Debug, Default)]
pub struct Env(HashMap<String, String>);

impl Env {
    /// The variables of this process.
    pub fn real() -> Self {
        Env(std::env::vars().collect())
    }

    /// A fixed set, for tests.
    pub fn of(pairs: &[(&str, &str)]) -> Self {
        Env(pairs.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect())
    }

    /// The value of `name`, when it is set. On Windows, variable names are matched without case.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.lookup(name, cfg!(windows))
    }

    /// The value of `name`, matching without ASCII case when `ignore_case` is true (as on Windows).
    pub fn lookup(&self, name: &str, ignore_case: bool) -> Option<&str> {
        if let Some(value) = self.0.get(name) {
            return Some(value.as_str());
        }
        if !ignore_case {
            return None;
        }
        self.0.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    /// The person's home folder: HOME, or USERPROFILE on Windows.
    pub fn home(&self) -> Option<&str> {
        self.filled("HOME").or(self.filled("USERPROFILE"))
    }

    /// The value of `name`, when it is set and not empty.
    pub fn filled(&self, name: &str) -> Option<&str> {
        self.get(name).filter(|value| !value.is_empty())
    }
}
