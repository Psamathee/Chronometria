use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Serialize)]
pub struct Status {
    pub phase: &'static str,
    pub mode: &'static str,
    pub path: String,
    pub checked: u64,
    pub dirs: u64,
    pub reused: u64,
    pub previous: u64,
    pub done: u64,
    pub total: u64,
    pub bytes: u64,
    pub size: u64,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            phase: "queued",
            mode: "",
            path: String::new(),
            checked: 0,
            dirs: 0,
            reused: 0,
            previous: 0,
            done: 0,
            total: 0,
            bytes: 0,
            size: 0,
        }
    }
}

// One work item owns the counters. The HTTP body samples them at a bounded
// rate, so scanning a million files cannot queue a million messages.
#[derive(Default)]
pub struct Meter {
    status: Mutex<Status>,
    cancelled: AtomicBool,
}
impl Meter {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
    pub fn check(&self) -> Result<()> {
        ensure!(
            !self.cancelled.load(Ordering::Acquire),
            "index request cancelled"
        );
        Ok(())
    }
    pub fn get(&self) -> Status {
        self.status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
    pub fn update(&self, f: impl FnOnce(&mut Status)) {
        let mut status = self.status.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut status);
    }
}
