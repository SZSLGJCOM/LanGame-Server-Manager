use std::time::{Duration, Instant};

use app_core::{InstallVerificationProgress, InstallVerificationStage};

pub(super) struct Progress<'a> {
    callback: &'a mut dyn FnMut(InstallVerificationProgress),
    current: Option<InstallVerificationProgress>,
    dirty: bool,
    last_sent: Instant,
    interval: Duration,
}

impl<'a> Progress<'a> {
    pub(super) fn new(callback: &'a mut dyn FnMut(InstallVerificationProgress)) -> Self {
        Self {
            callback,
            current: None,
            dirty: false,
            last_sent: Instant::now(),
            interval: Duration::from_millis(300),
        }
    }

    pub(super) fn begin(
        &mut self,
        stage: InstallVerificationStage,
        (total_bytes, total_files): (u64, u64),
    ) {
        self.flush();
        self.current = Some(InstallVerificationProgress {
            stage,
            completed_bytes: 0,
            total_bytes,
            completed_files: 0,
            total_files,
        });
        self.dirty = true;
        self.flush();
    }

    pub(super) fn advance(&mut self, bytes: u64, files: u64) {
        if let Some(current) = &mut self.current {
            current.completed_bytes = current.completed_bytes.saturating_add(bytes);
            current.completed_files = current.completed_files.saturating_add(files);
            self.dirty = true;
            if self.last_sent.elapsed() >= self.interval {
                self.flush();
            }
        }
    }

    #[cfg(test)]
    pub(super) fn report_every_chunk(&mut self) {
        self.interval = Duration::ZERO;
    }

    pub(super) fn flush(&mut self) {
        if self.dirty
            && let Some(current) = &self.current
        {
            self.dirty = false;
            self.last_sent = Instant::now();
            (self.callback)(current.clone());
        }
    }
}

impl Drop for Progress<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.flush();
        }
    }
}
