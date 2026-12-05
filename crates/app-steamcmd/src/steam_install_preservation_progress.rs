use std::io;
use std::time::{Duration, Instant};

use app_core::{InstallVerificationProgress, InstallVerificationStage};
use tokio::sync::mpsc;

use super::files::Entry;
use crate::InstallProgressUpdate;

pub(super) async fn run<T: Send + 'static>(
    on_progress: &mut impl FnMut(InstallProgressUpdate),
    work: impl FnOnce(&mut Progress) -> io::Result<T> + Send + 'static,
) -> Result<io::Result<T>, tokio::task::JoinError> {
    let (sender, mut receiver) = mpsc::channel(8);
    let worker = tokio::task::spawn_blocking(move || {
        let mut progress = Progress {
            sender,
            current: None,
            detail: "",
            last_sent: Instant::now(),
            dirty: false,
        };
        let result = work(&mut progress);
        progress.flush();
        result
    });
    while let Some(update) = receiver.recv().await {
        on_progress(update);
    }
    worker.await
}

pub(super) struct Progress {
    sender: mpsc::Sender<InstallProgressUpdate>,
    current: Option<InstallVerificationProgress>,
    detail: &'static str,
    last_sent: Instant,
    dirty: bool,
}

impl Progress {
    pub(super) fn begin(
        &mut self,
        stage: InstallVerificationStage,
        detail: &'static str,
        inventory: Option<&[Entry]>,
    ) {
        self.flush();
        let (mut total_bytes, mut total_files) = (0_u64, 0_u64);
        for file in inventory
            .unwrap_or_default()
            .iter()
            .filter(|e| !e.directory)
        {
            total_bytes = total_bytes.saturating_add(file.bytes);
            total_files += 1;
        }
        self.current = Some(InstallVerificationProgress {
            stage,
            completed_bytes: 0,
            total_bytes,
            completed_files: 0,
            total_files,
        });
        self.detail = detail;
        self.dirty = true;
        self.flush();
    }

    pub(super) fn advance(&mut self, bytes: u64, files: u64) {
        if let Some(current) = &mut self.current {
            current.completed_bytes = current.completed_bytes.saturating_add(bytes);
            current.completed_files += files;
            self.dirty = true;
            if self.last_sent.elapsed() >= Duration::from_millis(300) {
                self.flush();
            }
        }
    }

    fn flush(&mut self) {
        if !self.dirty {
            return;
        }
        if let Some(current) = &self.current {
            // Restoration must finish even when the original UI waiter is dropped.
            let _ = self
                .sender
                .blocking_send(InstallProgressUpdate::verification(
                    self.detail,
                    current.clone(),
                ));
        }
        self.last_sent = Instant::now();
        self.dirty = false;
    }
}
