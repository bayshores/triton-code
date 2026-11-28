//! Mistakes the user can fix. The command prints the message with no stack trace.

/// What went wrong before or while starting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The command line cannot be understood.
    Usage(String),
    /// The setup is wrong.
    Config(String),
    /// TRITONAI_API_KEY is not set.
    MissingKey(String),
}

impl Fault {
    /// The text to print.
    pub fn message(&self) -> &str {
        match self {
            Fault::Usage(text) | Fault::Config(text) | Fault::MissingKey(text) => text,
        }
    }
}
