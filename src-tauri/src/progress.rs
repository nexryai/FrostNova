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
    copied_bytes_per_second: Option<f64>,
    items_per_second: f64,
}

/// Sends progress at most ten times per second, plus a final report.
pub struct Reporter {
    channel: Channel<Progress>,
    state: Progress,
    started: Instant,
    copied_bytes: u64,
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
            started: Instant::now(),
            copied_bytes: 0,
            last: None,
        };
        reporter.send(false);
        reporter
    }

    pub fn current(&mut self, name: &str) {
        name.clone_into(&mut self.state.current);
        self.send(false);
    }

    pub fn advance(&mut self, bytes: u64, items: u64) {
        self.advance_transfer(bytes, items, 0);
    }

    pub fn advance_transfer(&mut self, bytes: u64, items: u64, copied_bytes: u64) {
        let state = &mut self.state;
        state.done_bytes = (state.done_bytes + bytes).min(state.total_bytes);
        state.done_items = (state.done_items + items).min(state.total_items);
        self.copied_bytes += copied_bytes;
        self.send(false);
    }

    pub fn finish(&mut self) {
        self.send(true);
    }

    fn send(&mut self, finished: bool) {
        let now = Instant::now();
        if finished
            || self
                .last
                .is_none_or(|last| now - last >= Duration::from_millis(100))
        {
            self.last = Some(now);
            let mut report = self.state.clone();
            let elapsed = now - self.started;
            if !elapsed.is_zero() {
                let seconds = elapsed.as_secs_f64();
                report.copied_bytes_per_second =
                    (self.copied_bytes > 0).then(|| self.copied_bytes as f64 / seconds);
                report.items_per_second = report.done_items as f64 / seconds;
            }
            if finished {
                report.done_bytes = report.total_bytes;
                report.done_items = report.total_items;
            }
            // The window may have closed; the operation continues regardless.
            let _ = self.channel.send(report);
        }
    }
}
