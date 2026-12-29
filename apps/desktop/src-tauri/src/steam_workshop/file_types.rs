use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use dom_query::Document;
use serde_json::Value;
use tokio::sync::{OnceCell, Semaphore};

use super::{extract_u32_field, extract_u64_field, read_workshop_response};

const TYPE_CACHE_LIMIT: usize = 1024;
const TYPE_CACHE_TTL: Duration = Duration::from_secs(15 * 60);
const TYPE_LOOKUP_QUEUE_LIMIT: usize = 1024;

type SharedTypeLookup = OnceCell<Result<u32, String>>;

struct TypeLookupCoordinator {
    pending: Mutex<HashMap<String, Weak<SharedTypeLookup>>>,
    permit: Semaphore,
}

impl TypeLookupCoordinator {
    fn new() -> Self {
        Self {
            pending: Mutex::new(HashMap::new()),
            // All windows and lookup batches share one Community HTML request.
            permit: Semaphore::new(1),
        }
    }

    fn pending_lookup(&self, id: &str) -> Result<Arc<SharedTypeLookup>, String> {
        let mut pending = self
            .pending
            .lock()
            .map_err(|_| String::from("Workshop type lookup queue is unavailable."))?;
        pending.retain(|_, lookup| lookup.strong_count() > 0);
        if let Some(lookup) = pending.get(id).and_then(Weak::upgrade) {
            return Ok(lookup);
        }
        if pending.len() >= TYPE_LOOKUP_QUEUE_LIMIT {
            return Err(String::from(
                "Too many Workshop type lookups are pending. Please retry.",
            ));
        }
        let lookup = Arc::new(OnceCell::new());
        pending.insert(id.to_string(), Arc::downgrade(&lookup));
        Ok(lookup)
    }

    async fn resolve<F, Fut>(&self, id: &str, fetch: F) -> Result<u32, String>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<u32, String>>,
    {
        let lookup = self.pending_lookup(id)?;
        lookup
            .get_or_init(|| async {
                let _permit = self
                    .permit
                    .acquire()
                    .await
                    .map_err(|_| String::from("Workshop type lookup queue is unavailable."))?;
                // A browse response or another batch may have verified this ID
                // while it waited. Only Steam-supplied type evidence is reused.
                if let Some(file_type) = cached_file_type(id)? {
                    return Ok(file_type);
                }
                let file_type = fetch().await?;
                remember_file_type(id, file_type)?;
                Ok(file_type)
            })
            .await
            .clone()
    }
}

fn lookup_coordinator() -> &'static TypeLookupCoordinator {
    static COORDINATOR: OnceLock<TypeLookupCoordinator> = OnceLock::new();
    COORDINATOR.get_or_init(TypeLookupCoordinator::new)
}

struct TypeCacheEntry {
    id: String,
    file_type: u32,
    expires_at: Instant,
}

fn type_cache() -> &'static Mutex<VecDeque<TypeCacheEntry>> {
    static CACHE: OnceLock<Mutex<VecDeque<TypeCacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(VecDeque::new()))
}

pub(super) fn cached_file_type(id: &str) -> Result<Option<u32>, String> {
    let cache = type_cache()
        .lock()
        .map_err(|_| String::from("Workshop type cache is unavailable."))?;
    Ok(cache
        .iter()
        .find(|entry| entry.id == id && entry.expires_at > Instant::now())
        .map(|entry| entry.file_type))
}

pub(super) fn remember_file_type(id: &str, file_type: u32) -> Result<(), String> {
    let mut cache = type_cache()
        .lock()
        .map_err(|_| String::from("Workshop type cache is unavailable."))?;
    let now = Instant::now();
    cache.retain(|entry| entry.id != id && entry.expires_at > now);
    while cache.len() >= TYPE_CACHE_LIMIT {
        cache.pop_front();
    }
    cache.push_back(TypeCacheEntry {
        id: id.to_string(),
        file_type,
        expires_at: now + TYPE_CACHE_TTL,
    });
    Ok(())
}

pub(super) fn item_kind(file_type: Option<u32>) -> &'static str {
    // Steam's EWorkshopFileType: Community=0, Collection=2, WebGuide=9,
    // IntegratedGuide=10, GameManagedItem=15. Other shared files are not game UGC.
    match file_type {
        Some(0 | 15) => "item",
        Some(2) => "collection",
        Some(9 | 10) => "guide",
        None => "unknown",
        _ => "unsupported",
    }
}

fn unresolved_type_ids(
    ids: &[String],
    details: &mut HashMap<String, Value>,
    collections: &HashMap<String, Vec<String>>,
) -> Result<Vec<String>, String> {
    // Prioritize the user's selections before expanding collections. An
    // overlapping child should consume at most one slot in the shared budget.
    let children = ids.iter().filter_map(|id| collections.get(id)).flatten();
    let mut seen = HashSet::new();
    let mut missing = Vec::new();
    for id in ids.iter().chain(children) {
        let Some(detail) = details.get_mut(id) else {
            continue;
        };
        if !seen.insert(id) || extract_u64_field(detail, "result") != Some(1) {
            continue;
        }
        let file_type = if let Some(file_type) = extract_u32_field(detail, "file_type") {
            remember_file_type(id, file_type)?;
            Some(file_type)
        } else if collections.contains_key(id) {
            Some(2)
        } else {
            cached_file_type(id)?
        };
        if let Some(file_type) = file_type {
            detail["file_type"] = Value::from(file_type);
        } else {
            missing.push(id.clone());
        }
    }
    Ok(missing)
}

pub(super) async fn populate_file_types(
    client: &reqwest::Client,
    ids: &[String],
    details: &mut HashMap<String, Value>,
    collections: &HashMap<String, Vec<String>>,
    preference: app_network::SourcePreference,
    deadline: tokio::time::Instant,
    html_error: Option<&str>,
) -> Result<HashMap<String, String>, String> {
    let missing_ids = unresolved_type_ids(ids, details, collections)?;
    // A failed details page already exhausted this request's Community attempt.
    // Reuse authoritative API/cache evidence, but never retry its HTML restriction
    // via root or child type lookups while returning the retained metadata.
    if let Some(error) = html_error {
        return Ok(missing_ids
            .into_iter()
            .map(|id| (id, error.to_string()))
            .collect());
    }
    Ok(populate_missing_types(
        details,
        missing_ids,
        tokio::time::sleep_until(deadline),
        |id| async move {
            lookup_coordinator()
                .resolve(&id, || fetch_file_type(client, &id, preference))
                .await
        },
    )
    .await)
}

async fn populate_missing_types<F, Fut, Deadline>(
    details: &mut HashMap<String, Value>,
    missing_ids: Vec<String>,
    deadline: Deadline,
    fetch: F,
) -> HashMap<String, String>
where
    F: Fn(String) -> Fut,
    Fut: Future<Output = Result<u32, String>>,
    Deadline: Future<Output = ()>,
{
    // The Community gate serializes reads across windows. Awaiting one at a
    // time preserves order and drops the current read on timeout or cancellation.
    let mut errors = HashMap::new();
    let mut ids = missing_ids.into_iter();
    tokio::pin!(deadline);
    while let Some(id) = ids.next() {
        let result = tokio::select! {
            biased;
            () = &mut deadline => {
                let error = super::network_error::workshop_network_error(
                    "item_type",
                    &app_network::NetworkError::Deadline {
                        attempts: 0,
                        origin: String::from("https://steamcommunity.com"),
                    },
                );
                for pending in std::iter::once(id).chain(ids) {
                    errors.insert(pending, error.clone());
                }
                break;
            }
            result = fetch(id.clone()) => result,
        };
        apply_type_result(details, &mut errors, id, result);
    }
    errors
}

fn apply_type_result(
    details: &mut HashMap<String, Value>,
    errors: &mut HashMap<String, String>,
    id: String,
    result: Result<u32, String>,
) {
    match result {
        Ok(file_type) => {
            if let Some(detail) = details.get_mut(&id) {
                detail["file_type"] = Value::from(file_type);
            }
        }
        Err(error) => {
            errors.insert(id, error);
        }
    }
}

async fn fetch_file_type(
    client: &reqwest::Client,
    id: &str,
    preference: app_network::SourcePreference,
) -> Result<u32, String> {
    let request = client
        .get("https://steamcommunity.com/sharedfiles/filedetails/")
        .query(&[("id", id), ("l", "english")])
        .build()
        .map_err(|error| format!("failed to prepare Workshop type request: {error}"))?;
    let response = read_workshop_response(client, request, preference).await?;
    let requested_id = id.to_owned();
    let file_type = tokio::task::spawn_blocking(move || {
        let html = std::str::from_utf8(&response.bytes)
            .map_err(|error| format!("Workshop item type response was not UTF-8: {error}"))?;
        parse_file_type(&Document::from(html), &requested_id)
    })
    .await
    .map_err(|error| format!("Workshop type parser failed: {error}"))??;
    app_network::record_success(response.url.as_str());
    Ok(file_type)
}

pub(super) fn parse_file_type(document: &Document, id: &str) -> Result<u32, String> {
    // Only Steam's action for this item is evidence. Page text, descriptions
    // and scripts may quote the same action and are never evaluated.
    let mut verified = None;
    for element in document.select("[onclick]").iter() {
        let Some(action) = element.attr("onclick") else {
            continue;
        };
        let Some(arguments) = action
            .trim_start()
            .strip_prefix("PublishedFileAward(")
            .and_then(|args| args.split_once(')'))
            .map(|(args, _)| args)
        else {
            continue;
        };
        let mut args = arguments.split(',').map(str::trim);
        if args.next().map(|value| value.trim_matches('\'')) != Some(id)
            || element.is("#highlightContent, #highlightContent *")
        {
            continue;
        }
        if let Some(kind) = args.next().and_then(|value| value.parse::<u32>().ok()) {
            if verified.is_some_and(|old| old != kind) {
                return Err(format!(
                    "Steam returned conflicting Workshop types for {id}."
                ));
            }
            verified = Some(kind);
        }
    }
    verified.ok_or_else(|| format!(
        "Steam did not provide a verifiable Workshop item type for {id}. Please retry or inspect the item in Steam."
    ))
}

#[cfg(test)]
#[path = "file_types_tests.rs"]
mod tests;
