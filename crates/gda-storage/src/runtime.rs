//! Hot runtime store (`RuntimeStore`) backed by Redis with automatic in-memory fallback.

use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use dashmap::DashMap;
use futures::Stream;
use gda_core::{AgentStreamEvent, GdaError, Result, RuntimeHealth};
use redis::AsyncCommands;
use tokio::sync::{RwLock, broadcast};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;
use tracing::{info, warn};

/// Boxed stream of `(event_id, AgentStreamEvent)` items.
pub type EventStream = Pin<Box<dyn Stream<Item = (String, AgentStreamEvent)> + Send + 'static>>;

const MAX_RING_EVENTS_PER_RUN: usize = 2048;
const REDIS_CONNECT_TIMEOUT: Duration = Duration::from_millis(900);
const RUN_STREAM_TTL_SECS: i64 = 86_400;
const SESSION_LOCK_TTL_SECS: u64 = 60;
const CANCEL_KEY_TTL_SECS: u64 = 3600;

/// Unified hot-state runtime abstraction supporting Redis primary and in-memory fallback.
#[async_trait]
pub trait RuntimeStore: Send + Sync {
    /// Reports whether Redis is actively connected or running in memory fallback.
    async fn health(&self) -> RuntimeHealth;

    /// Appends a streaming event for `run_id` and returns its monotonic event ID.
    async fn append_run_event(&self, run_id: &str, event: &AgentStreamEvent) -> Result<String>;

    /// Reads all buffered events for `run_id` strictly after `last_id`.
    async fn read_run_events_since(
        &self,
        run_id: &str,
        last_id: Option<&str>,
    ) -> Result<Vec<(String, AgentStreamEvent)>>;

    /// Subscribes to live future events emitted for `run_id`.
    async fn subscribe_run_events(&self, run_id: &str) -> Result<EventStream>;

    /// Acquires an exclusive lock for `session_id` owned by `run_id`.
    async fn acquire_session_lock(&self, session_id: &str, run_id: &str) -> Result<bool>;

    /// Releases the session lock if currently held by `run_id`.
    async fn release_session_lock(&self, session_id: &str, run_id: &str) -> Result<()>;

    /// Publishes a cancellation signal for `run_id`.
    async fn signal_cancel(&self, run_id: &str) -> Result<()>;

    /// Checks whether a cancellation signal has been recorded for `run_id`.
    async fn is_cancelled(&self, run_id: &str) -> Result<bool>;

    /// Reads a cached JSON string by key.
    async fn cache_get(&self, key: &str) -> Result<Option<String>>;

    /// Writes a cached JSON string with a TTL in seconds.
    async fn cache_set(&self, key: &str, value: &str, ttl_secs: u64) -> Result<()>;
}

struct CachedEntry {
    value: String,
    expires_at: Instant,
}

struct LockEntry {
    run_id: String,
    expires_at: Instant,
}

struct RunBuffer {
    events: VecDeque<(String, AgentStreamEvent)>,
    tx: broadcast::Sender<(String, AgentStreamEvent)>,
}

/// Process-local fallback store using `DashMap`, bounded ring buffers, and `broadcast` channels.
pub struct InMemoryRuntimeStore {
    runs: DashMap<String, RunBuffer>,
    locks: DashMap<String, LockEntry>,
    cancels: DashMap<String, Instant>,
    cache: DashMap<String, CachedEntry>,
    seq: AtomicU64,
    configured_url: RwLock<String>,
    fallback_reason: RwLock<String>,
}

impl InMemoryRuntimeStore {
    /// Creates a new in-memory runtime store with an explanatory fallback reason.
    #[must_use]
    pub fn new(configured_url: String, reason: String) -> Self {
        Self {
            runs: DashMap::new(),
            locks: DashMap::new(),
            cancels: DashMap::new(),
            cache: DashMap::new(),
            seq: AtomicU64::new(1),
            configured_url: RwLock::new(configured_url),
            fallback_reason: RwLock::new(reason),
        }
    }

    async fn set_status(&self, url: String, reason: String) {
        *self.configured_url.write().await = url;
        *self.fallback_reason.write().await = reason;
    }

    fn get_or_create_run(
        &self,
        run_id: &str,
    ) -> dashmap::mapref::one::RefMut<'_, String, RunBuffer> {
        self.runs.entry(run_id.to_owned()).or_insert_with(|| {
            let (tx, _) = broadcast::channel(512);
            RunBuffer {
                events: VecDeque::with_capacity(128),
                tx,
            }
        })
    }

    fn push_event_with_id(&self, run_id: &str, event_id: String, event: &AgentStreamEvent) {
        let mut buf = self.get_or_create_run(run_id);
        if buf.events.len() >= MAX_RING_EVENTS_PER_RUN {
            buf.events.pop_front();
        }
        buf.events.push_back((event_id.clone(), event.clone()));
        let _ = buf.tx.send((event_id, event.clone()));
    }
}

#[async_trait]
impl RuntimeStore for InMemoryRuntimeStore {
    async fn health(&self) -> RuntimeHealth {
        RuntimeHealth::MemoryFallback {
            reason: self.fallback_reason.read().await.clone(),
            configured_url: self.configured_url.read().await.clone(),
        }
    }

    async fn append_run_event(&self, run_id: &str, event: &AgentStreamEvent) -> Result<String> {
        let seq = self.seq.fetch_add(1, Ordering::Relaxed);
        let event_id = format!("{}-{seq}", gda_core::now_ms());
        self.push_event_with_id(run_id, event_id.clone(), event);
        Ok(event_id)
    }

    async fn read_run_events_since(
        &self,
        run_id: &str,
        last_id: Option<&str>,
    ) -> Result<Vec<(String, AgentStreamEvent)>> {
        let Some(buf) = self.runs.get(run_id) else {
            return Ok(Vec::new());
        };
        let Some(cursor) = last_id.filter(|s| !s.is_empty()) else {
            return Ok(buf.events.iter().cloned().collect());
        };

        let mut found = false;
        let mut result = Vec::new();
        for (id, ev) in &buf.events {
            if found {
                result.push((id.clone(), ev.clone()));
            } else if id == cursor {
                found = true;
            }
        }
        if !found {
            // Cursor fell outside ring buffer; compare lexicographically as fallback
            result = buf
                .events
                .iter()
                .filter(|(id, _)| id.as_str() > cursor)
                .cloned()
                .collect();
        }
        Ok(result)
    }

    async fn subscribe_run_events(&self, run_id: &str) -> Result<EventStream> {
        let rx = {
            let buf = self.get_or_create_run(run_id);
            buf.tx.subscribe()
        };
        let stream = BroadcastStream::new(rx).filter_map(|item| item.ok());
        Ok(Box::pin(stream))
    }

    async fn acquire_session_lock(&self, session_id: &str, run_id: &str) -> Result<bool> {
        let now = Instant::now();
        let entry = self.locks.entry(session_id.to_owned());
        match entry {
            dashmap::mapref::entry::Entry::Occupied(mut occ) => {
                if occ.get().expires_at <= now || occ.get().run_id == run_id {
                    occ.insert(LockEntry {
                        run_id: run_id.to_owned(),
                        expires_at: now + Duration::from_secs(SESSION_LOCK_TTL_SECS),
                    });
                    Ok(true)
                } else {
                    Ok(false)
                }
            }
            dashmap::mapref::entry::Entry::Vacant(vac) => {
                vac.insert(LockEntry {
                    run_id: run_id.to_owned(),
                    expires_at: now + Duration::from_secs(SESSION_LOCK_TTL_SECS),
                });
                Ok(true)
            }
        }
    }

    async fn release_session_lock(&self, session_id: &str, run_id: &str) -> Result<()> {
        if let Some(existing) = self.locks.get(session_id)
            && existing.run_id == run_id
        {
            drop(existing);
            self.locks.remove(session_id);
        }
        Ok(())
    }

    async fn signal_cancel(&self, run_id: &str) -> Result<()> {
        self.cancels.insert(
            run_id.to_owned(),
            Instant::now() + Duration::from_secs(CANCEL_KEY_TTL_SECS),
        );
        Ok(())
    }

    async fn is_cancelled(&self, run_id: &str) -> Result<bool> {
        if let Some(exp) = self.cancels.get(run_id) {
            return Ok(*exp > Instant::now());
        }
        Ok(false)
    }

    async fn cache_get(&self, key: &str) -> Result<Option<String>> {
        if let Some(entry) = self.cache.get(key) {
            if entry.expires_at > Instant::now() {
                return Ok(Some(entry.value.clone()));
            }
            drop(entry);
            self.cache.remove(key);
        }
        Ok(None)
    }

    async fn cache_set(&self, key: &str, value: &str, ttl_secs: u64) -> Result<()> {
        self.cache.insert(
            key.to_owned(),
            CachedEntry {
                value: value.to_owned(),
                expires_at: Instant::now() + Duration::from_secs(ttl_secs),
            },
        );
        Ok(())
    }
}

struct RedisBackend {
    url: String,
    conn: redis::aio::ConnectionManager,
}

/// Hybrid runtime store that uses Redis when available and seamlessly falls back to memory.
pub struct HybridRuntimeStore {
    redis: RwLock<Option<RedisBackend>>,
    memory: Arc<InMemoryRuntimeStore>,
}

impl HybridRuntimeStore {
    /// Connects to Redis if `enabled` and reachable within timeout; otherwise starts in memory mode.
    pub async fn connect(url: &str, enabled: bool) -> Self {
        let memory = Arc::new(InMemoryRuntimeStore::new(
            url.to_owned(),
            if enabled {
                "initializing".to_owned()
            } else {
                "Redis disabled in settings".to_owned()
            },
        ));
        let store = Self {
            redis: RwLock::new(None),
            memory,
        };
        let _ = store.reconfigure(url, enabled).await;
        store
    }

    /// Creates a pure in-memory store (convenient for unit tests).
    #[must_use]
    pub fn memory_only() -> Self {
        Self {
            redis: RwLock::new(None),
            memory: Arc::new(InMemoryRuntimeStore::new(
                "redis://127.0.0.1:6379/0".to_owned(),
                "Memory-only test mode".to_owned(),
            )),
        }
    }

    /// Tests and hot-switches the Redis connection string without restarting the app.
    pub async fn reconfigure(&self, url: &str, enabled: bool) -> RuntimeHealth {
        if !enabled || url.trim().is_empty() {
            *self.redis.write().await = None;
            let reason = "Redis disabled in settings".to_owned();
            self.memory.set_status(url.to_owned(), reason.clone()).await;
            return RuntimeHealth::MemoryFallback {
                reason,
                configured_url: url.to_owned(),
            };
        }

        match try_connect_redis(url).await {
            Ok((conn, latency_ms)) => {
                info!(url = %url, latency_ms = latency_ms, "connected to Redis runtime store");
                *self.redis.write().await = Some(RedisBackend {
                    url: url.to_owned(),
                    conn,
                });
                RuntimeHealth::RedisConnected {
                    latency_ms,
                    url: url.to_owned(),
                }
            }
            Err(reason) => {
                warn!(url = %url, reason = %reason, "Redis unavailable; falling back to in-memory runtime store");
                *self.redis.write().await = None;
                self.memory.set_status(url.to_owned(), reason.clone()).await;
                RuntimeHealth::MemoryFallback {
                    reason,
                    configured_url: url.to_owned(),
                }
            }
        }
    }

    async fn cloned_conn(&self) -> Option<(String, redis::aio::ConnectionManager)> {
        self.redis
            .read()
            .await
            .as_ref()
            .map(|b| (b.url.clone(), b.conn.clone()))
    }
}

async fn try_connect_redis(
    url: &str,
) -> std::result::Result<(redis::aio::ConnectionManager, u64), String> {
    let client = redis::Client::open(url).map_err(|e| format!("invalid redis URL: {e}"))?;
    let start = Instant::now();
    let cfg = redis::aio::ConnectionManagerConfig::new()
        .set_connection_timeout(REDIS_CONNECT_TIMEOUT)
        .set_response_timeout(REDIS_CONNECT_TIMEOUT)
        .set_number_of_retries(0);

    let mut conn = tokio::time::timeout(
        REDIS_CONNECT_TIMEOUT + Duration::from_millis(300),
        redis::aio::ConnectionManager::new_with_config(client, cfg),
    )
    .await
    .map_err(|_| "connection timed out".to_owned())?
    .map_err(|e| e.to_string())?;

    let pong: String = tokio::time::timeout(
        REDIS_CONNECT_TIMEOUT,
        redis::cmd("PING").query_async(&mut conn),
    )
    .await
    .map_err(|_| "PING timed out".to_owned())?
    .map_err(|e| e.to_string())?;

    if pong.eq_ignore_ascii_case("PONG") {
        let ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(1);
        Ok((conn, ms))
    } else {
        Err(format!("unexpected PING response: {pong}"))
    }
}

#[async_trait]
impl RuntimeStore for HybridRuntimeStore {
    async fn health(&self) -> RuntimeHealth {
        if let Some((url, mut conn)) = self.cloned_conn().await {
            let start = Instant::now();
            let ping: std::result::Result<String, _> =
                redis::cmd("PING").query_async(&mut conn).await;
            if ping.is_ok() {
                let latency_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(1);
                return RuntimeHealth::RedisConnected { latency_ms, url };
            }
            warn!("Redis health ping failed; degrading to memory fallback");
            *self.redis.write().await = None;
            self.memory
                .set_status(url, "Redis ping failed; fell back to memory".to_owned())
                .await;
        }
        self.memory.health().await
    }

    async fn append_run_event(&self, run_id: &str, event: &AgentStreamEvent) -> Result<String> {
        let payload = serde_json::to_string(event)
            .map_err(|e| GdaError::Storage(format!("serializing stream event: {e}")))?;

        if let Some((_, mut conn)) = self.cloned_conn().await {
            let key = format!("gda:run:{run_id}:stream");
            let xadd: std::result::Result<String, _> = redis::cmd("XADD")
                .arg(&key)
                .arg("MAXLEN")
                .arg("~")
                .arg(MAX_RING_EVENTS_PER_RUN)
                .arg("*")
                .arg("data")
                .arg(&payload)
                .query_async(&mut conn)
                .await;

            if let Ok(event_id) = xadd {
                let _: std::result::Result<(), _> = conn.expire(&key, RUN_STREAM_TTL_SECS).await;
                self.memory
                    .push_event_with_id(run_id, event_id.clone(), event);
                return Ok(event_id);
            }
            warn!(run_id = %run_id, "Redis XADD failed; using memory stream");
        }

        self.memory.append_run_event(run_id, event).await
    }

    async fn read_run_events_since(
        &self,
        run_id: &str,
        last_id: Option<&str>,
    ) -> Result<Vec<(String, AgentStreamEvent)>> {
        if let Some((_, mut conn)) = self.cloned_conn().await {
            let key = format!("gda:run:{run_id}:stream");
            let start = match last_id.filter(|s| !s.is_empty()) {
                Some(id) => format!("({id}"),
                None => "-".to_owned(),
            };
            let reply: std::result::Result<redis::streams::StreamRangeReply, _> =
                conn.xrange(&key, start, "+").await;
            if let Ok(range) = reply {
                let mut out = Vec::with_capacity(range.ids.len());
                for item in range.ids {
                    if let Some(redis::Value::BulkString(bytes)) = item.map.get("data")
                        && let Ok(ev) = serde_json::from_slice::<AgentStreamEvent>(bytes)
                    {
                        out.push((item.id, ev));
                    }
                }
                return Ok(out);
            }
        }
        self.memory.read_run_events_since(run_id, last_id).await
    }

    async fn subscribe_run_events(&self, run_id: &str) -> Result<EventStream> {
        // In-process broadcast is always mirrored on append_run_event for sub-millisecond delivery.
        self.memory.subscribe_run_events(run_id).await
    }

    async fn acquire_session_lock(&self, session_id: &str, run_id: &str) -> Result<bool> {
        if let Some((_, mut conn)) = self.cloned_conn().await {
            let key = format!("gda:session:{session_id}:lock");
            let res: std::result::Result<Option<String>, _> = redis::cmd("SET")
                .arg(&key)
                .arg(run_id)
                .arg("NX")
                .arg("EX")
                .arg(SESSION_LOCK_TTL_SECS)
                .query_async(&mut conn)
                .await;
            if let Ok(opt) = res {
                return Ok(opt.is_some());
            }
        }
        self.memory.acquire_session_lock(session_id, run_id).await
    }

    async fn release_session_lock(&self, session_id: &str, run_id: &str) -> Result<()> {
        if let Some((_, mut conn)) = self.cloned_conn().await {
            let key = format!("gda:session:{session_id}:lock");
            let current: std::result::Result<Option<String>, _> = conn.get(&key).await;
            if let Ok(Some(owner)) = current
                && owner == run_id
            {
                let _: std::result::Result<(), _> = conn.del(&key).await;
            }
        }
        self.memory.release_session_lock(session_id, run_id).await
    }

    async fn signal_cancel(&self, run_id: &str) -> Result<()> {
        if let Some((_, mut conn)) = self.cloned_conn().await {
            let key = format!("gda:run:{run_id}:cancel");
            let _: std::result::Result<(), _> = conn.set_ex(&key, "1", CANCEL_KEY_TTL_SECS).await;
            let _: std::result::Result<(), _> = conn.publish(&key, "cancel").await;
        }
        self.memory.signal_cancel(run_id).await
    }

    async fn is_cancelled(&self, run_id: &str) -> Result<bool> {
        if self.memory.is_cancelled(run_id).await? {
            return Ok(true);
        }
        if let Some((_, mut conn)) = self.cloned_conn().await {
            let key = format!("gda:run:{run_id}:cancel");
            let exists: std::result::Result<bool, _> = conn.exists(&key).await;
            if let Ok(true) = exists {
                return Ok(true);
            }
        }
        Ok(false)
    }

    async fn cache_get(&self, key: &str) -> Result<Option<String>> {
        if let Some((_, mut conn)) = self.cloned_conn().await {
            let full_key = format!("gda:{key}");
            let res: std::result::Result<Option<String>, _> = conn.get(&full_key).await;
            if let Ok(val) = res {
                return Ok(val);
            }
        }
        self.memory.cache_get(key).await
    }

    async fn cache_set(&self, key: &str, value: &str, ttl_secs: u64) -> Result<()> {
        if let Some((_, mut conn)) = self.cloned_conn().await {
            let full_key = format!("gda:{key}");
            let res: std::result::Result<(), _> = conn.set_ex(&full_key, value, ttl_secs).await;
            if res.is_ok() {
                return Ok(());
            }
        }
        self.memory.cache_set(key, value, ttl_secs).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gda_core::FinishReason;

    #[tokio::test]
    async fn memory_fallback_replays_events_and_enforces_lock() {
        let store = HybridRuntimeStore::memory_only();
        assert!(matches!(
            store.health().await,
            RuntimeHealth::MemoryFallback { .. }
        ));

        assert!(store.acquire_session_lock("s1", "r1").await.unwrap());
        assert!(!store.acquire_session_lock("s1", "r2").await.unwrap());
        store.release_session_lock("s1", "r1").await.unwrap();
        assert!(store.acquire_session_lock("s1", "r2").await.unwrap());

        let id1 = store
            .append_run_event(
                "r2",
                &AgentStreamEvent::TextDelta {
                    delta: "hello".to_owned(),
                },
            )
            .await
            .unwrap();
        let _id2 = store
            .append_run_event(
                "r2",
                &AgentStreamEvent::RunFinished {
                    finish_reason: FinishReason::Stop,
                    error: None,
                },
            )
            .await
            .unwrap();

        let all = store.read_run_events_since("r2", None).await.unwrap();
        assert_eq!(all.len(), 2);

        let after_first = store.read_run_events_since("r2", Some(&id1)).await.unwrap();
        assert_eq!(after_first.len(), 1);
    }
}
