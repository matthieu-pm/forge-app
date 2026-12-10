//! Recoverable delivery of committed command outbox events to registered
//! consumers. There is no cursor: each consumer's retained job identity is its
//! durable delivery tombstone. Provider calls never run on a transaction.
use super::runner::{self, Handler, RunError};
use super::*;
use crate::Database;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::json;
use std::{collections::HashMap, sync::Arc, time::Duration};

pub const KIND: &str = "outbox-delivery-v1";
pub fn kind(consumer: &str) -> String {
    format!("{KIND}:{consumer}")
}
/// Bounded lifetime shared by each provider call; dispatch also needs this
/// margin before a provider-idempotent deadline.
const CALL_LIMIT: Duration = Duration::from_secs(30);
const DISPATCH_MARGIN_MS: i64 = 35_000;

fn token(value: &str, max: usize, extra: &[char]) -> bool {
    (1..=max).contains(&value.len())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || extra.contains(&c))
}
fn reference(value: &str) -> bool {
    token(value, 200, &[])
}
/// `name-vN`: a 1-100 character name and a version without a leading zero.
fn consumer_id(value: &str) -> bool {
    value.rsplit_once("-v").is_some_and(|(name, version)| {
        token(name, 100, &[])
            && version.starts_with(|c: char| ('1'..='9').contains(&c))
            && version.chars().all(|c| c.is_ascii_digit())
    })
}

/// The committed event a consumer receives; payload is the consumer's parse.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub id: Uuid,
    pub workspace_id: String,
    pub command_id: Uuid,
    pub ordinal: i32,
    pub topic: String,
    pub event_version: i64,
    pub created_at: String,
    pub payload: Value,
}
impl Event {
    pub fn to_value(&self) -> Value {
        json!({"version":1,"id":self.id,"workspaceId":self.workspace_id,"commandId":self.command_id,"ordinal":self.ordinal,"topic":self.topic,"eventVersion":self.event_version,"createdAt":self.created_at,"payload":self.payload})
    }
}
#[derive(Clone, Debug)]
pub struct Identity {
    pub event_id: Uuid,
    pub consumer_id: String,
    pub provider_id: String,
    pub idempotency_key: String,
    /// Stored provider deduplication deadline; `None` for reconcile-only effects.
    pub deadline: Option<DateTime<Utc>>,
    /// The shared call budget; consumers must not continue past it.
    pub expires: tokio::time::Instant,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub reference: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reconciliation {
    Accepted(Receipt),
    Absent,
    /// Includes ambiguous lookups and any malformed provider answer.
    Unknown,
}
#[derive(Clone, Copy, Debug)]
pub enum Policy {
    ProviderIdempotent { window_ms: i64 },
    Reconcile,
}

#[async_trait]
pub trait Consumer: Send + Sync {
    /// Version this ID whenever topic, payload semantics or destination changes.
    fn id(&self) -> &str;
    fn provider_id(&self) -> &str;
    fn topic(&self) -> &str;
    fn event_version(&self) -> i64;
    fn starts_at(&self) -> DateTime<Utc>;
    fn policy(&self) -> Policy;
    fn parse(&self, payload: &Value) -> std::result::Result<Value, ()>;
    /// Authoritative lookup of the exact effect, including delayed requests.
    async fn reconcile(&self, identity: &Identity)
    -> std::result::Result<Reconciliation, RunError>;
    /// Enforce the supplied deadline/key on every request and internal retry.
    async fn deliver(
        &self,
        event: &Event,
        identity: &Identity,
    ) -> std::result::Result<Receipt, RunError>;
}

#[derive(Clone)]
pub struct Registry(Arc<HashMap<String, Arc<dyn Consumer>>>);
impl Registry {
    pub fn new(consumers: Vec<Arc<dyn Consumer>>) -> Result<Self> {
        if consumers.len() > 100 {
            return Err(Error::permanent(Code::InvalidInput));
        }
        let mut result = HashMap::new();
        for consumer in consumers {
            let valid = consumer_id(consumer.id())
                && !result.contains_key(consumer.id())
                && reference(consumer.provider_id())
                && token(consumer.topic(), 200, &[':', '.'])
                && (1..=9_007_199_254_740_991).contains(&consumer.event_version())
                && match consumer.policy() {
                    Policy::ProviderIdempotent { window_ms } => {
                        (60_000..=9_007_199_254_740_991).contains(&window_ms)
                    }
                    Policy::Reconcile => true,
                };
            if !valid {
                return Err(Error::permanent(Code::InvalidInput));
            }
            result.insert(consumer.id().to_owned(), consumer);
        }
        Ok(Self(Arc::new(result)))
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    fn ordered(&self) -> Vec<&Arc<dyn Consumer>> {
        let mut consumers: Vec<_> = self.0.values().collect();
        consumers.sort_by(|a, b| a.id().cmp(b.id()));
        consumers
    }
}

/// Enqueue one durable delivery per consumer for committed matching events.
pub async fn schedule(
    db: &Database,
    store: &JobStore,
    registry: &Registry,
    limit: i64,
) -> Result<Vec<Uuid>> {
    if !(1..=100).contains(&limit) {
        return Err(Code::InvalidInput.into());
    }
    if registry.is_empty() {
        return Ok(vec![]);
    }
    let consumers: Vec<Value> = registry
        .ordered()
        .into_iter()
        .map(|c| json!({"id":c.id(),"topic":c.topic(),"starts_at":date(c.starts_at())}))
        .collect();
    let events: Vec<(Uuid, String, DateTime<Utc>, String)> = sqlx::query_as(
        "SELECT e.id,e.workspace_id,e.created_at,c.id AS consumer_id
         FROM command_outbox_events e JOIN jsonb_to_recordset($1::jsonb)
           AS c(id text,topic text,starts_at timestamptz)
           ON e.topic=c.topic AND e.created_at>=c.starts_at
         WHERE NOT EXISTS (SELECT 1 FROM background_jobs j
           WHERE j.kind=$2 || ':' || c.id AND j.scope='outbox'
           AND j.identity=c.id || ':' || e.id::text)
         ORDER BY e.created_at,e.id,c.id LIMIT $3",
    )
    .bind(Value::Array(consumers))
    .bind(KIND)
    .bind(limit)
    .fetch_all(db.pool())
    .await
    .map_err(failed)?;
    let mut ids = vec![];
    for (event, workspace, created_at, consumer) in events {
        let consumer = registry.0.get(&consumer).ok_or(Code::JobFailed)?;
        ids.push(
            store
                .enqueue(&Enqueue {
                    kind: kind(consumer.id()),
                    scope: "outbox".into(),
                    identity: format!("{}:{event}", consumer.id()),
                    scheduled_at: created_at,
                    max_attempts: 5,
                    input: json!({"version":1,"eventId":event,"workspaceId":workspace,"consumerId":consumer.id(),"providerId":consumer.provider_id(),"topic":consumer.topic(),"eventVersion":consumer.event_version()}),
                })
                .await?,
        );
    }
    Ok(ids)
}

pub struct Delivery {
    db: Database,
    registry: Registry,
}
impl Delivery {
    pub fn new(db: Database, registry: Registry) -> Self {
        Self { db, registry }
    }
}
async fn bounded<T>(
    identity: &Identity,
    call: impl Future<Output = std::result::Result<T, RunError>>,
) -> std::result::Result<T, RunError> {
    tokio::time::timeout_at(identity.expires, call)
        .await
        .map_err(|_| RunError::Failed(Code::JobFailed.into()))?
}
fn reconciliation_required() -> RunError {
    RunError::Failed(Code::ReconciliationRequired.into())
}
#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    workspace_id: String,
    command_id: Uuid,
    ordinal: i32,
    topic: String,
    payload: Value,
    created_at: DateTime<Utc>,
}

#[async_trait]
impl Handler for Delivery {
    async fn run(&self, store: &JobStore, lease: &Lease) -> std::result::Result<(), RunError> {
        let input = &lease.input;
        let event_id = input["eventId"]
            .as_str()
            .filter(|_| input["version"] == 1)
            .and_then(|id| uuid(id).ok())
            .filter(|_| input["workspaceId"].is_string() && input["consumerId"].is_string())
            .ok_or(Error::permanent(Code::InvalidInput))?;
        let workspace = input["workspaceId"].as_str().unwrap_or_default().to_owned();
        let consumer = self
            .registry
            .0
            .get(input["consumerId"].as_str().unwrap_or_default())
            .filter(|c| {
                lease.kind == kind(c.id())
                    && input["topic"] == c.topic()
                    && input["eventVersion"] == c.event_version()
                    && input["providerId"] == c.provider_id()
            })
            .ok_or(Error::permanent(Code::IdentityConflict))?
            .clone();
        store.heartbeat(lease).await?;
        let policy = match consumer.policy() {
            Policy::ProviderIdempotent { window_ms } => ExternalPolicy::ProviderIdempotent {
                valid_until: Utc::now() + chrono::Duration::milliseconds(window_ms),
            },
            Policy::Reconcile => ExternalPolicy::Reconcile,
        };
        let db = &self.db;
        store
            .external_step_control(
                lease,
                "deliver-v1",
                policy,
                |idempotency_key, deadline| async move {
                    let identity = Identity {
                        event_id,
                        consumer_id: consumer.id().to_owned(),
                        provider_id: consumer.provider_id().to_owned(),
                        idempotency_key,
                        deadline,
                        expires: tokio::time::Instant::now() + CALL_LIMIT,
                    };
                    let dispatchable = || async {
                        if tokio::time::Instant::now() >= identity.expires {
                            return Err(RunError::Failed(Code::JobFailed.into()));
                        }
                        if deadline.is_some_and(|d| {
                            Utc::now() + chrono::Duration::milliseconds(DISPATCH_MARGIN_MS) >= d
                        }) {
                            return Err(reconciliation_required());
                        }
                        store.heartbeat(lease).await.map_err(RunError::from)
                    };
                    dispatchable().await?;
                    let receipt = match bounded(&identity, consumer.reconcile(&identity)).await? {
                        Reconciliation::Accepted(receipt) => receipt,
                        Reconciliation::Unknown => return Err(reconciliation_required()),
                        Reconciliation::Absent => {
                            let row: Option<Row> = sqlx::query_as(
                                "SELECT id,workspace_id,command_id,ordinal,topic,payload,created_at
                                 FROM command_outbox_events WHERE id=$1 AND workspace_id=$2 AND topic=$3",
                            )
                            .bind(event_id)
                            .bind(&workspace)
                            .bind(consumer.topic())
                            .fetch_optional(db.pool())
                            .await
                            .map_err(failed)?;
                            match row {
                                None => match bounded(&identity, consumer.reconcile(&identity))
                                    .await?
                                {
                                    Reconciliation::Accepted(receipt) => receipt,
                                    Reconciliation::Absent => {
                                        return Err(Error::permanent(Code::InvalidInput).into());
                                    }
                                    Reconciliation::Unknown => {
                                        return Err(reconciliation_required());
                                    }
                                },
                                Some(row) => {
                                    let payload = consumer
                                        .parse(&row.payload)
                                        .map_err(|_| Error::permanent(Code::InvalidInput))?;
                                    dispatchable().await?;
                                    let event = Event {
                                        id: row.id,
                                        workspace_id: row.workspace_id,
                                        command_id: row.command_id,
                                        ordinal: row.ordinal,
                                        topic: row.topic,
                                        event_version: consumer.event_version(),
                                        created_at: date(row.created_at),
                                        payload,
                                    };
                                    bounded(&identity, consumer.deliver(&event, &identity))
                                        .await?
                                }
                            }
                        }
                    };
                    if !reference(&receipt.reference) {
                        return Err(reconciliation_required());
                    }
                    let provider_reference = receipt.reference.clone();
                    let recorded = store
                        .sql_step(lease, "provider-reference-v1", move |_| {
                            Box::pin(async move { Ok(json!({"reference":provider_reference})) })
                        })
                        .await?;
                    if recorded["reference"] != receipt.reference.as_str() {
                        return Err(reconciliation_required());
                    }
                    Ok(())
                },
            )
            .await
    }
}

/// Schedule, recover expired leases and run due deliveries for these consumers.
pub async fn run(db: &Database, registry: &Registry, limit: i64) -> Result<Value> {
    if registry.is_empty() {
        return Err(Code::InvalidInput.into());
    }
    let store = JobStore::new(db.clone());
    let handler = Delivery::new(db.clone(), registry.clone());
    let scheduled = schedule(db, &store, registry, limit).await?;
    let kinds: Vec<String> = registry.ordered().iter().map(|c| kind(c.id())).collect();
    for kind in &kinds {
        store.reap(Some(kind), None).await?;
    }
    let mut outcomes = vec![];
    for _ in 0..limit {
        let next: Option<(Uuid, String)> = sqlx::query_as(
            "SELECT id,kind FROM background_jobs WHERE kind=ANY($1::text[])
             AND state IN ('queued','retry') AND available_at<=clock_timestamp() AND attempts<max_attempts
             ORDER BY available_at,id LIMIT 1",
        )
        .bind(&kinds)
        .fetch_optional(db.pool())
        .await
        .map_err(failed)?;
        let Some((id, kind)) = next else { break };
        let result = runner::run_next(&store, &kind, &handler, Some(id)).await?;
        if result["state"] != "idle" {
            outcomes.push(result);
        }
    }
    Ok(json!({"scheduled":scheduled.len(),"outcomes":outcomes}))
}

/// Outbox freshness sample and paging findings for the operations monitor.
pub async fn health(db: &Database, now: DateTime<Utc>) -> std::result::Result<Value, sqlx::Error> {
    let oldest: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT min(scheduled_at) FROM background_jobs WHERE kind LIKE 'outbox-delivery-v1:%' AND state<>'completed'",
    )
    .fetch_one(db.pool())
    .await?;
    let failures: Vec<(String, Option<DateTime<Utc>>, i32)> = sqlx::query_as(
        "SELECT state,min(updated_at) AS oldest,count(*)::int AS failures FROM background_jobs
         WHERE kind LIKE 'outbox-delivery-v1:%' AND state IN ('dead','reconcile') GROUP BY state",
    )
    .fetch_all(db.pool())
    .await?;
    let now_ms = now.timestamp_millis();
    let since = oldest.map(|at| at.timestamp_millis());
    let findings: Vec<Value> = failures
        .into_iter()
        .map(|(state, oldest, count)| {
            json!({"code":if state=="dead" {"OUTBOX_DEAD"} else {"OUTBOX_RECONCILIATION_REQUIRED"},"signal":format!("outbox.{state}"),"severity":"page","since":oldest.map(|at|at.timestamp_millis()),"value":count,"threshold":null})
        })
        .collect();
    Ok(json!({
        "sample":{"key":"outbox-age","value":since.map_or(0.,|s|((now_ms-s) as f64/1000.).max(0.)),"observedAt":now_ms,"since":since},
        "findings":findings
    }))
}
