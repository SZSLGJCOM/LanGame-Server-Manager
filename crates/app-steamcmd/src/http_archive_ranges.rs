use std::collections::BTreeMap;
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::Poll;

use super::*;

const BLOCK: u64 = 256 * 1024;
const CONCURRENCY: usize = 8;
const MAX_BUFFERED_BLOCKS: usize = 32;
const MAX_STALLS: usize = 6;
const MAX_ATTEMPTS: usize = 32;
const SLOW_BYTES_PER_SECOND: u64 = 32 * 1024;
pub(super) const SLOW_WINDOW: Duration = Duration::from_secs(12);

struct Block {
    offset: u64,
    bytes: Vec<u8>,
    from_other_mirror: bool,
}

type BlockResult = Result<Option<Block>, SteamCmdError>;
type BlockRead<'a> = Pin<Box<dyn Future<Output = BlockResult> + Send + 'a>>;

pub(super) struct Plan<'a> {
    request: DownloadRequest<'a>,
    candidate: &'a str,
    mirrors: &'a [String],
    version: ArchiveVersion,
    total: u64,
    deadline: InstallDeadline,
}

impl<'a> Plan<'a> {
    pub(super) fn for_slow_stream(
        request: DownloadRequest<'a>,
        candidate: &'a str,
        transfer: &FileTransfer<'a>,
        elapsed: Duration,
        received: u64,
        budget: FileBudget,
    ) -> Option<Self> {
        if transfer.tried_ranges
            || !transfer.accepts_ranges
            || transfer.mirrors.len() < 2
            || elapsed < request.slow_window
            || received >= SLOW_BYTES_PER_SECOND * elapsed.as_secs().max(1)
        {
            return None;
        }
        let total = transfer.integrity.resumable_size()?;
        let version = transfer.version.as_ref()?;
        if total - transfer.size < BLOCK * CONCURRENCY as u64
            || (version.etag.is_none() && version.last_modified.is_none())
        {
            return None;
        }
        Some(Self {
            request,
            candidate,
            mirrors: transfer.mirrors,
            version: version.clone(),
            total,
            // The owner enforces the active share while polling. In-flight
            // requests may continue when passing halfway earns more time.
            deadline: budget.after_half.map_or(budget.initial, |(_, limit)| limit),
        })
    }

    pub(super) async fn download(
        self,
        transfer: &mut FileTransfer<'_>,
        file: &mut tokio::fs::File,
        path: &Path,
        budget: FileBudget,
        deadline: &mut InstallDeadline,
        on_progress: &mut impl FnMut(u64, Option<u64>),
    ) -> Result<(), SteamCmdError> {
        let received = AtomicU64::new(transfer.size);
        let mut active: Vec<BlockRead<'_>> = Vec::with_capacity(CONCURRENCY);
        let mut ready = BTreeMap::new();
        let mut next = transfer.size;
        let mut published = next;
        let mut last_progress = tokio::time::Instant::now();
        let mut index = 0;
        while transfer.size < self.total {
            // Refill each free slot immediately. A gap can hold back writes,
            // but pending and completed payloads together never exceed 8 MiB.
            while next < self.total
                && active.len() < CONCURRENCY
                && active.len() + ready.len() < MAX_BUFFERED_BLOCKS
            {
                active.push(Box::pin(self.block(next, index, &received)));
                next += BLOCK;
                index += 1;
            }
            // Poll in the installation task so cancellation, a terminal HTTP
            // status or a disk error drops every socket before returning.
            let (slot, result) = deadline
                .run(poll_fn(|cx| {
                    let bytes = received.load(Ordering::Relaxed);
                    if bytes > published
                        && bytes < self.total
                        && last_progress.elapsed() >= Duration::from_millis(200)
                    {
                        on_progress(bytes, Some(self.total));
                        published = bytes;
                        last_progress = tokio::time::Instant::now();
                    }
                    for (slot, future) in active.iter_mut().enumerate() {
                        if let Poll::Ready(result) = future.as_mut().poll(cx) {
                            return Poll::Ready((slot, result));
                        }
                    }
                    Poll::Pending
                }))
                .await
                .map_err(|_| operation_timeout(*deadline))?;
            drop(active.swap_remove(slot));
            let Some(block) = result? else {
                return Ok(());
            };
            ready.insert(block.offset, block);
            while let Some(block) = ready.remove(&transfer.size) {
                transfer
                    .append(file, path, &block.bytes, budget, deadline)
                    .await?;
                // Only committed bytes can taint a candidate's full-file digest.
                transfer.inherited |= block.from_other_mirror;
            }
        }
        Ok(())
    }

    // A short read retains this block's bytes. Only its missing suffix is
    // requested from the next equivalent mirror. None returns to streaming.
    async fn block(&self, start: u64, index: usize, received: &AtomicU64) -> BlockResult {
        let end = (start + BLOCK).min(self.total);
        let length = (end - start) as usize;
        let mut bytes = Vec::with_capacity(length);
        let mut from_other_mirror = false;
        let mut stalls = 0;
        // Bound consecutive outages separately from peers that repeatedly
        // return just a few bytes. A successful read keeps its entire prefix.
        for attempt in 0..MAX_ATTEMPTS {
            if stalls >= MAX_STALLS {
                break;
            }
            stalls += 1;
            let url = &self.mirrors[(index + attempt) % self.mirrors.len()];
            let offset = start + bytes.len() as u64;
            let range = ArchiveRange {
                start: offset,
                end,
                total: self.total,
            };
            let mut response = match response_with_budget(
                self.request.client,
                url,
                self.deadline,
                self.request.header_budget,
                Some(range),
            )
            .await
            {
                Ok(response) => response,
                Err(error) if !permits_source_fallback(&error) => return Err(error),
                Err(error) if source_unavailable(&error) => continue,
                Err(_) => return Ok(None),
            };
            if response.status() != StatusCode::PARTIAL_CONTENT
                || response.content_length() != Some(end - offset)
                || ArchiveVersion::from_mirror(self.mirrors, &response).as_ref()
                    != Some(&self.version)
            {
                return Ok(None);
            }
            let foreign = url != self.candidate || response.url().as_str() != self.candidate;
            while bytes.len() < length {
                match next_chunk(&mut response, url, self.deadline).await {
                    Ok(Some(chunk)) if !chunk.is_empty() && bytes.len() + chunk.len() <= length => {
                        bytes.extend_from_slice(&chunk);
                        from_other_mirror |= foreign;
                        received.fetch_add(chunk.len() as u64, Ordering::Relaxed);
                        stalls = 0;
                    }
                    Ok(Some(_)) => return Ok(None),
                    Ok(None) | Err(SteamCmdError::HttpDownloadInterrupted { .. }) => break,
                    Err(error) => return Err(error),
                }
            }
            if bytes.len() == length {
                return Ok(Some(Block {
                    offset: start,
                    bytes,
                    from_other_mirror,
                }));
            }
        }
        Ok(None)
    }
}
