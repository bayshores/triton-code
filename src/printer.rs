//! Prints a conversation once, top to bottom, into something that cannot be
//! drawn again: a pipe, or a terminal's own scrollback. A row is printed when
//! it will not change any more.

use std::io::Write;

use crate::rows::{Ctx, spaced_rows, stable_count};
use crate::transcript::{Item, Transcript, is_settled};

/// Where printing stands.
#[derive(Clone, Copy, Debug, Default)]
pub struct Printer {
    /// The first item not printed in full.
    next: usize,
    /// How many of its rows are out.
    printed: usize,
    epoch: u64,
}

impl Printer {
    /// Print the rows that are final. Returns the rows after them, which can still change.
    pub fn flush(&mut self, log: &Transcript, ctx: &Ctx, out: &mut dyn Write) -> Vec<String> {
        self.start_over(log);
        let entries = &log.entries;
        while self.next < entries.len() {
            let stable = stable_count(entries, self.next, ctx);
            let rows = spaced_rows(entries, self.next, ctx);
            emit(out, rows.get(self.printed..stable).unwrap_or_default());
            self.printed = self.printed.max(stable);
            if self.next == entries.len() - 1 || !is_settled(&entries[self.next].item) {
                break;
            }
            self.next += 1;
            self.printed = 0;
        }
        self.pending(log, ctx)
    }

    /// After a clear only the header is left, and it is already out.
    fn start_over(&mut self, log: &Transcript) {
        if self.epoch == log.epoch {
            return;
        }
        self.epoch = log.epoch;
        let first = log.entries.iter().position(|entry| !matches!(entry.item, Item::Banner(_)));
        self.next = self.next.min(first.unwrap_or(log.entries.len()));
        self.printed = 0;
    }

    fn pending(&self, log: &Transcript, ctx: &Ctx) -> Vec<String> {
        let rows = |index: usize| {
            let rows = spaced_rows(&log.entries, index, ctx);
            if index == self.next { rows.into_iter().skip(self.printed).collect() } else { rows }
        };
        (self.next..log.entries.len()).flat_map(rows).collect()
    }
}

fn emit(out: &mut dyn Write, rows: &[String]) {
    if !rows.is_empty() {
        let _ = writeln!(out, "{}", rows.join("\n"));
    }
}
