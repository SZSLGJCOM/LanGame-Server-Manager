//! Share only in-flight public metadata. Each caller still validates its own installation.
use crate::InstallCancellation;
use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::watch;

pub struct StartupQueries<K, V> {
    state: Registry<K, V>,
}

type Registry<K, V> = Arc<Mutex<BTreeMap<K, Arc<Entry<V>>>>>;
type PendingBatch<K, V> = (Arc<Mutex<Batch>>, BTreeMap<K, Arc<Entry<V>>>);
impl<K, V> Default for StartupQueries<K, V> {
    fn default() -> Self {
        Self {
            state: Arc::default(),
        }
    }
}

struct Batch {
    listeners: usize,
    cancellation: InstallCancellation,
}

struct Entry<V> {
    result: watch::Sender<Option<V>>,
    batch: Arc<Mutex<Batch>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

// Dropping a waiter releases just its item subscriptions. When no caller needs
// any item in a batch, the provider can stop and release its native/HTTP resources.
struct Subscription<V> {
    receiver: watch::Receiver<Option<V>>,
    batch: Arc<Mutex<Batch>>,
}

impl<V> Drop for Subscription<V> {
    fn drop(&mut self) {
        let mut batch = lock(&self.batch);
        batch.listeners -= 1;
        if batch.listeners == 0 {
            batch.cancellation.cancel();
        }
    }
}

struct Publisher<K: Ord, V> {
    entries: BTreeMap<K, Arc<Entry<V>>>,
    state: Registry<K, V>,
}

impl<K: Ord, V> Publisher<K, V> {
    fn complete(&mut self, mut values: BTreeMap<K, V>) {
        let mut active = lock(&self.state);
        for (key, entry) in std::mem::take(&mut self.entries) {
            if active
                .get(&key)
                .is_some_and(|current| Arc::ptr_eq(current, &entry))
            {
                active.remove(&key);
            }
            if let Some(value) = values.remove(&key) {
                entry.result.send_replace(Some(value));
            }
        }
    }
}

impl<K: Ord, V> Drop for Publisher<K, V> {
    fn drop(&mut self) {
        // Also wake waiters when a provider task panics or the runtime stops.
        if !self.entries.is_empty() {
            self.complete(BTreeMap::new());
        }
    }
}

impl<K, V> StartupQueries<K, V>
where
    K: Clone + Ord + Send + 'static,
    V: Clone + Send + Sync + 'static,
{
    /// A provider receives all keys in this request that nobody is querying yet.
    /// Missing results remain unknown. Completed and failed requests are never cached.
    pub async fn query<F, Fut>(&self, keys: &[K], fetch: F) -> BTreeMap<K, V>
    where
        F: FnOnce(Vec<K>, InstallCancellation) -> Fut + Send + 'static,
        Fut: Future<Output = BTreeMap<K, V>> + Send + 'static,
    {
        let mut fetch = Some(fetch);
        self.query_with_batches(keys, std::num::NonZeroUsize::MAX, || {
            fetch.take().expect("only one unlimited query batch")
        })
        .await
    }

    pub async fn query_batched<F, Fut>(
        &self,
        keys: &[K],
        limit: std::num::NonZeroUsize,
        fetch: F,
    ) -> BTreeMap<K, V>
    where
        F: FnOnce(Vec<K>, InstallCancellation) -> Fut + Clone + Send + 'static,
        Fut: Future<Output = BTreeMap<K, V>> + Send + 'static,
    {
        self.query_with_batches(keys, limit, || fetch.clone()).await
    }

    async fn query_with_batches<F, Fut>(
        &self,
        keys: &[K],
        limit: std::num::NonZeroUsize,
        mut worker: impl FnMut() -> F,
    ) -> BTreeMap<K, V>
    where
        F: FnOnce(Vec<K>, InstallCancellation) -> Fut + Send + 'static,
        Fut: Future<Output = BTreeMap<K, V>> + Send + 'static,
    {
        let mut subscriptions = BTreeMap::new();
        let mut batches: Vec<PendingBatch<K, V>> = Vec::new();
        {
            let mut active = lock(&self.state);
            for key in keys {
                if subscriptions.contains_key(key) {
                    continue;
                }
                let entry = active
                    .get(key)
                    .and_then(|entry| {
                        let mut batch = lock(&entry.batch);
                        if batch.cancellation.is_cancelled() {
                            return None;
                        }
                        batch.listeners += 1;
                        Some(entry.clone())
                    })
                    .unwrap_or_else(|| {
                        if batches
                            .last()
                            .is_none_or(|(_, entries)| entries.len() == limit.get())
                        {
                            batches.push((
                                Arc::new(Mutex::new(Batch {
                                    listeners: 0,
                                    cancellation: InstallCancellation::new(),
                                })),
                                BTreeMap::new(),
                            ));
                        }
                        let (new_batch, owned) = batches.last_mut().expect("pending query batch");
                        lock(new_batch).listeners += 1;
                        let entry = Arc::new(Entry {
                            result: watch::channel(None).0,
                            batch: new_batch.clone(),
                        });
                        active.insert(key.clone(), entry.clone());
                        owned.insert(key.clone(), entry.clone());
                        entry
                    });
                subscriptions.insert(
                    key.clone(),
                    Subscription {
                        receiver: entry.result.subscribe(),
                        batch: entry.batch.clone(),
                    },
                );
            }
        }
        for (batch, owned) in batches {
            let cancellation = lock(&batch).cancellation.clone();
            let keys = owned.keys().cloned().collect();
            let mut publisher = Publisher {
                entries: owned,
                state: self.state.clone(),
            };
            let fetch = worker();
            tokio::spawn(async move {
                let result = fetch(keys, cancellation).await;
                publisher.complete(result);
            });
        }
        let mut results = BTreeMap::new();
        for (key, mut sub) in subscriptions {
            if let Ok(value) = sub.receiver.wait_for(Option::is_some).await
                && let Some(value) = value.as_ref()
            {
                results.insert(key, value.clone());
            }
        }
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::poll_fn;
    use std::pin::Pin;
    use std::task::Poll;
    use tokio::sync::oneshot;

    async fn wait_pending<F: Future>(mut operation: Pin<&mut F>) {
        poll_fn(|cx| {
            assert!(operation.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
    }

    #[tokio::test]
    async fn overlapping_batches_share_only_pending_ids_and_retry_missing_results() {
        let queries = StartupQueries::default();
        let (send, release) = oneshot::channel();
        let mut first = Box::pin(queries.query(&[1, 2, 2], move |ids, _| async move {
            assert_eq!(ids, [1, 2]);
            release.await.unwrap();
            BTreeMap::from([(1, 10), (2, 20)])
        }));
        wait_pending(first.as_mut()).await;
        let mut overlapping = Box::pin(queries.query(&[2, 3], |ids, _| async move {
            assert_eq!(ids, [3]);
            BTreeMap::new()
        }));
        wait_pending(overlapping.as_mut()).await;
        send.send(()).unwrap();
        assert_eq!(overlapping.await, BTreeMap::from([(2, 20)]));
        assert_eq!(first.await, BTreeMap::from([(1, 10), (2, 20)]));
        let later = queries
            .query(&[2, 3], |ids, _| async move {
                assert_eq!(ids, [2, 3]);
                BTreeMap::from([(2, 21), (3, 31)])
            })
            .await;
        assert_eq!(later, BTreeMap::from([(2, 21), (3, 31)]));
    }

    #[tokio::test]
    async fn overlapping_workshop_batches_claim_all_ids_before_any_http_chunk_completes() {
        let queries = StartupQueries::default();
        let (release, wait) = watch::channel(false);
        let requests = Arc::new(Mutex::new(Vec::new()));
        let observed = requests.clone();
        let limit = std::num::NonZeroUsize::new(2).unwrap();
        let mut first = Box::pin(queries.query_batched(&[1, 2, 3, 4], limit, move |ids, _| {
            let mut wait = wait.clone();
            let observed = observed.clone();
            async move {
                lock(&observed).push(ids.clone());
                wait.wait_for(|done| *done).await.unwrap();
                ids.into_iter().map(|id| (id, id * 10)).collect()
            }
        }));
        wait_pending(first.as_mut()).await;
        let mut second = Box::pin(
            queries.query_batched(&[4, 1, 5], limit, |ids, _| async move {
                assert_eq!(ids, [5]);
                BTreeMap::from([(5, 50)])
            }),
        );
        wait_pending(second.as_mut()).await;
        release.send_replace(true);
        assert_eq!(second.await, BTreeMap::from([(1, 10), (4, 40), (5, 50)]));
        assert_eq!(first.await.len(), 4);
        let mut batches = lock(&requests).clone();
        batches.sort();
        assert_eq!(batches, [vec![1, 2], vec![3, 4]]);
    }

    #[tokio::test]
    async fn cancelling_callers_preserves_other_waiters_and_abandoned_queries_restart() {
        let queries = StartupQueries::default();
        let (token_tx, token_rx) = oneshot::channel();
        let (finished, finish) = oneshot::channel();
        let mut first = Box::pin(queries.query(&[7], move |_, token| async move {
            token_tx.send(token.clone()).unwrap();
            token.cancelled().await;
            finish.await.unwrap();
            BTreeMap::from([(7, 10)])
        }));
        wait_pending(first.as_mut()).await;
        let token = token_rx.await.unwrap();
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let observer = calls.clone();
        let mut second = Box::pin(queries.query(&[7], move |_, _| async move {
            observer.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            BTreeMap::from([(7, 99)])
        }));
        wait_pending(second.as_mut()).await;
        drop(first);
        assert!(!token.is_cancelled());
        drop(second);
        assert!(token.is_cancelled());
        let (send, release) = oneshot::channel();
        let mut restarted = Box::pin(queries.query(&[7], move |_, _| async move {
            release.await.unwrap();
            BTreeMap::from([(7, 21)])
        }));
        wait_pending(restarted.as_mut()).await;
        finished.send(()).unwrap();
        send.send(()).unwrap();
        assert_eq!(restarted.await.get(&7), Some(&21));
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 0);
    }
}
