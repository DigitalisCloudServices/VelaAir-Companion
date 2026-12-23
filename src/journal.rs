// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Keeps the last few log messages, so a screen can show them.

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use tracing_subscriber::fmt::MakeWriter;

const KEPT: usize = 50;

/// The last messages, oldest first. Every clone is the same journal.
#[derive(Debug, Clone, Default)]
pub struct Journal(Arc<Mutex<VecDeque<String>>>);

impl Journal {
    /// The messages, oldest first.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).iter().cloned().collect()
    }

    fn add(&self, text: &str) {
        let mut lines = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
            if lines.len() == KEPT {
                lines.pop_front();
            }
            lines.push_back(line.to_owned());
        }
    }
}

/// Writes one log message into a journal.
#[derive(Debug)]
pub struct JournalWriter(Journal);

impl io::Write for JournalWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.add(&String::from_utf8_lossy(bytes));
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl MakeWriter<'_> for Journal {
    type Writer = JournalWriter;

    fn make_writer(&self) -> JournalWriter {
        JournalWriter(self.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn log_messages_reach_the_journal() {
        let journal = Journal::default();
        let log = tracing_subscriber::fmt().with_writer(journal.clone()).with_ansi(false).finish();
        tracing::subscriber::with_default(log, || tracing::warn!("no network"));
        let lines = journal.lines();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("no network"), "{lines:?}");
    }

    #[test]
    fn only_the_last_messages_are_kept() {
        let journal = Journal::default();
        let mut writer = journal.make_writer();
        for number in 0..KEPT + 2 {
            write!(writer, "{number}\n\n").unwrap();
        }
        writer.flush().unwrap();
        assert_eq!(journal.lines().len(), KEPT);
        assert_eq!(journal.lines()[0], "2");
    }
}
