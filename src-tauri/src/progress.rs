//! Progress reports for long file operations.

use serde::Serialize;
use std::time::{Duration, Instant};
use tauri::ipc::Channel;

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    done_bytes: u64,
    total_bytes: u64,
    done_items: u64,
    total_items: u64,
    current: String,
}

/// Sends progress at most ten times per second, plus a final report.
pub struct Reporter {
    channel: Channel<Progress>,
    state: Progress,
    last: Option<Instant>,
}

impl Reporter {
    pub fn new(channel: Channel<Progress>, total_bytes: u64, total_items: u64) -> Self {
        let mut reporter = Self {
            channel,
            state: Progress {
                total_bytes,
                total_items,
                ..Progress::default()
            },
            last: None,
        };
        reporter.send(true);
        reporter
    }

    pub fn current(&mut self, name: &str) {
        name.clone_into(&mut self.state.current);
        self.send(false);
    }

    pub fn advance(&mut self, bytes: u64, items: u64) {
        let state = &mut self.state;
        state.done_bytes = (state.done_bytes + bytes).min(state.total_bytes);
        state.done_items = (state.done_items + items).min(state.total_items);
        self.send(false);
    }

    pub fn finish(&mut self) {
        self.state.done_bytes = self.state.total_bytes;
        self.state.done_items = self.state.total_items;
        self.send(true);
    }

    fn send(&mut self, force: bool) {
        let now = Instant::now();
        if force
            || self
                .last
                .is_none_or(|last| now - last >= Duration::from_millis(100))
        {
            self.last = Some(now);
            // The window may have closed; the operation continues regardless.
            let _ = self.channel.send(self.state.clone());
        }
    }
}
