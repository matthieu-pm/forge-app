//! Mirrors `outbox.postgres.test.ts` (FOR-33) with an in-process provider.
use super::{
    Fixture,
    post_baseline_acceptance::{exclusive, fixture},
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use forge_store::jobs::{
    Code, Error, JobStore, Recovery,
    outbox::{self, Consumer, Event, Identity, Policy, Receipt, Reconciliation, Registry},
    runner::{self, Handler, RunError},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};
use uuid::Uuid;

#[derive(Default)]
struct Provider {
    accepted: Mutex<HashMap<String, String>>,
    posts: AtomicUsize,
    lookups: AtomicUsize,
    fails: AtomicBool,
    unknown: AtomicBool,
}

#[derive(Clone)]
struct Fake {
    id: String,
    provider_id: String,
    topic: String,
    version: i64,
    starts_at: DateTime<Utc>,
    provider: Arc<Provider>,
}
#[async_trait]
impl Consumer for Fake {
    fn id(&self) -> &str {
        &self.id
    }
    fn provider_id(&self) -> &str {
        &self.provider_id
    }
    fn topic(&self) -> &str {
        &self.topic
    }
    fn event_version(&self) -> i64 {
        self.version
    }
    fn starts_at(&self) -> DateTime<Utc> {
        self.starts_at
    }
    fn policy(&self) -> Policy {
        Policy::ProviderIdempotent {
            window_ms: 86_400_000,
        }
    }
    fn parse(&self, payload: &Value) -> Result<Value, ()> {
        payload["value"]
            .as_f64()
            .map(|value| json!({ "value": value }))
            .ok_or(())
    }
    async fn reconcile(&self, identity: &Identity) -> Result<Reconciliation, RunError> {
        self.provider.lookups.fetch_add(1, Ordering::SeqCst);
        if self.provider.unknown.load(Ordering::SeqCst) {
            return Ok(Reconciliation::Unknown);
        }
        Ok(
            match self
                .provider
                .accepted
                .lock()
                .unwrap()
                .get(&identity.idempotency_key)
            {
                Some(reference) => Reconciliation::Accepted(Receipt {
                    reference: reference.clone(),
                }),
                None => Reconciliation::Absent,
            },
        )
    }
    async fn deliver(&self, event: &Event, identity: &Identity) -> Result<Receipt, RunError> {
        assert!(!event.to_value().to_string().contains("PRIVATE-PAYLOAD"));
        assert!(
            identity
                .deadline
                .is_some_and(|d| Utc::now() + chrono::Duration::seconds(35) < d)
        );
        self.provider.posts.fetch_add(1, Ordering::SeqCst);
        if self.provider.fails.load(Ordering::SeqCst) {
            return Err(Error::from(Code::JobFailed).into());
        }
        let mut accepted = self.provider.accepted.lock().unwrap();
        let next = format!("effect_{}", accepted.len() + 1);
        let reference = accepted
            .entry(identity.idempotency_key.clone())
            .or_insert(next)
            .clone();
        Ok(Receipt { reference })
    }
}

struct Outbox {
    f: Fixture,
    consumer: Fake,
}
impl Outbox {
    async fn new() -> Self {
        let f = fixture(&[]).await;
        let topic = format!("for33.t{}.v1", Uuid::new_v4().simple());
        let consumer = Fake {
            id: format!("fixture{}-v1", &Uuid::new_v4().simple().to_string()[..12]),
            provider_id: "local_fixture_account".into(),
            topic,
            version: 1,
            starts_at: "2020-01-01T00:00:00Z".parse().unwrap(),
            provider: Arc::default(),
        };
        Self { f, consumer }
    }
    fn provider(&self) -> &Provider {
        &self.consumer.provider
    }
    fn store(&self) -> JobStore {
        JobStore::new(self.f.database.clone())
    }
    fn registry(&self, consumers: Vec<Fake>) -> Registry {
        Registry::new(
            consumers
                .into_iter()
                .map(|c| Arc::new(c) as Arc<dyn Consumer>)
                .collect(),
        )
        .unwrap()
    }
    async fn event(&self, topic: &str, payload: Value) -> Uuid {
        let mut tx = self.f.pool.begin().await.unwrap();
        let key = Uuid::new_v4().to_string();
        let command: Uuid = sqlx::query_scalar("INSERT INTO command_receipts(workspace_id,user_id,principal,operation,command_key,input_hash,response_body,response_status,resource_type,resource_id,completed_at) VALUES($1,'fixture','fixture','fixture',$2,$3,'{}',200,'fixture',$2,clock_timestamp()) RETURNING id")
            .bind(&self.f.actor.workspace_id)
            .bind(&key)
            .bind("a".repeat(64))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        sqlx::query("INSERT INTO command_audit_events(workspace_id,command_id,actor_user_id,operation,resource_type,resource_id) SELECT workspace_id,id,user_id,operation,resource_type,resource_id FROM command_receipts WHERE id=$1")
            .bind(command)
            .execute(&mut *tx)
            .await
            .unwrap();
        let id = sqlx::query_scalar("INSERT INTO command_outbox_events(workspace_id,command_id,ordinal,topic,payload) VALUES($1,$2,0,$3,$4) RETURNING id")
            .bind(&self.f.actor.workspace_id)
            .bind(command)
            .bind(topic)
            .bind(payload)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        id
    }
    async fn fixture_event(&self) -> Uuid {
        self.event(
            &self.consumer.topic.clone(),
            json!({"value":1,"private":"PRIVATE-PAYLOAD"}),
        )
        .await
    }
    async fn schedule(&self) -> Vec<Uuid> {
        outbox::schedule(
            &self.f.database,
            &self.store(),
            &self.registry(vec![self.consumer.clone()]),
            100,
        )
        .await
        .unwrap()
    }
    async fn run_with(&self, consumer: Fake, id: Uuid) -> Value {
        let handler = outbox::Delivery::new(self.f.database.clone(), self.registry(vec![consumer]));
        runner::run_next(
            &self.store(),
            &outbox::kind(&self.consumer.id),
            &handler,
            Some(id),
        )
        .await
        .unwrap()
    }
    async fn run(&self, id: Uuid) -> Value {
        self.run_with(self.consumer.clone(), id).await
    }
    async fn due(&self, id: Uuid) {
        sqlx::query("UPDATE background_jobs SET available_at=clock_timestamp()-interval '1 second' WHERE id=$1")
            .bind(id)
            .execute(&self.f.pool)
            .await
            .unwrap();
    }
    async fn expire(&self, id: Uuid) {
        sqlx::query("UPDATE background_jobs SET lease_until=clock_timestamp()-interval '1 second' WHERE id=$1")
            .bind(id)
            .execute(&self.f.pool)
            .await
            .unwrap();
        self.store()
            .reap(Some(&outbox::kind(&self.consumer.id)), Some(id))
            .await
            .unwrap();
        self.due(id).await;
    }
    async fn generation(&self, id: Uuid) -> Value {
        self.store().inspect(Some(id)).await.unwrap()["jobs"][0]["generation"].clone()
    }
    async fn replay(&self, id: Uuid) -> forge_store::jobs::Result<Value> {
        let input = json!({"jobId":id,"generation":self.generation(id).await,"requestId":Uuid::new_v4(),"operatorId":Uuid::new_v4(),"reason":"provider-confirmed","action":"replay"});
        self.store().recover(&Recovery::parse(input).unwrap()).await
    }
    async fn resolve(&self, id: Uuid, outcome: &str) {
        let input = json!({"jobId":id,"generation":self.generation(id).await,"requestId":Uuid::new_v4(),"operatorId":Uuid::new_v4(),"reason":"provider-confirmed","action":"resolve","step":"deliver-v1","outcome":outcome,"quiesced":true,"evidence":"FOR-33-fixture"});
        self.store()
            .recover(&Recovery::parse(input).unwrap())
            .await
            .unwrap();
    }
    async fn findings(&self) -> Vec<String> {
        outbox::health(&self.f.database, Utc::now()).await.unwrap()["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["code"].as_str().unwrap().to_owned())
            .collect()
    }
    /// Removes this workspace's jobs so global health stays scoped to one test.
    async fn cleanup(&self) {
        for sql in [
            "DELETE FROM background_job_steps WHERE job_id IN (SELECT id FROM background_jobs WHERE input->>'workspaceId'=$1)",
            "DELETE FROM background_job_recoveries WHERE job_id IN (SELECT id FROM background_jobs WHERE input->>'workspaceId'=$1)",
            "DELETE FROM background_jobs WHERE input->>'workspaceId'=$1",
        ] {
            sqlx::query(sql)
                .bind(&self.f.actor.workspace_id)
                .execute(&self.f.pool)
                .await
                .unwrap();
        }
    }
}

#[tokio::test]
async fn outbox_schedules_committed_matching_events_in_bounded_deduplicated_batches() {
    let _guard = exclusive().await;
    let o = Outbox::new().await;
    o.event("unregistered.v1", json!({"value":1})).await;
    for _ in 0..3 {
        o.fixture_event().await;
    }
    let store = o.store();
    let one = outbox::schedule(
        &o.f.database,
        &store,
        &o.registry(vec![o.consumer.clone()]),
        1,
    )
    .await
    .unwrap();
    assert_eq!(one.len(), 1);
    futures_util::future::join_all((0..5).map(|_| o.schedule())).await;
    let jobs: i64 =
        sqlx::query_scalar("SELECT count(*) FROM background_jobs WHERE input->>'workspaceId'=$1")
            .bind(&o.f.actor.workspace_id)
            .fetch_one(&o.f.pool)
            .await
            .unwrap();
    assert_eq!(jobs, 3);
    let mut uncommitted = o.f.pool.begin().await.unwrap();
    sqlx::query("INSERT INTO command_outbox_events(workspace_id,command_id,ordinal,topic,payload) SELECT workspace_id,id,1,$2,'{\"value\":2}'::jsonb FROM command_receipts WHERE workspace_id=$1 LIMIT 1")
        .bind(&o.f.actor.workspace_id)
        .bind(&o.consumer.topic)
        .execute(&mut *uncommitted)
        .await
        .unwrap();
    assert!(o.schedule().await.is_empty());
    uncommitted.rollback().await.unwrap();
    let second = Fake {
        id: format!("second{}-v1", &Uuid::new_v4().simple().to_string()[..12]),
        ..o.consumer.clone()
    };
    let scheduled = outbox::schedule(
        &o.f.database,
        &store,
        &o.registry(vec![second.clone()]),
        100,
    )
    .await
    .unwrap();
    assert_eq!(scheduled.len(), 3);
    let future = Fake {
        id: format!("future{}-v1", &Uuid::new_v4().simple().to_string()[..12]),
        starts_at: "2099-01-01T00:00:00Z".parse().unwrap(),
        ..o.consumer.clone()
    };
    assert!(
        outbox::schedule(&o.f.database, &store, &o.registry(vec![future]), 100)
            .await
            .unwrap()
            .is_empty()
    );
    let inputs: Vec<Value> =
        sqlx::query_scalar("SELECT input FROM background_jobs WHERE input->>'workspaceId'=$1")
            .bind(&o.f.actor.workspace_id)
            .fetch_all(&o.f.pool)
            .await
            .unwrap();
    let serialized = json!(inputs).to_string();
    assert!(!serialized.contains("PRIVATE-PAYLOAD"));
    assert!(!serialized.contains("\"payload\""));
    assert!(
        outbox::schedule(
            &o.f.database,
            &store,
            &o.registry(vec![o.consumer.clone()]),
            101
        )
        .await
        .is_err()
    );
    let run = outbox::run(&o.f.database, &o.registry(vec![o.consumer.clone()]), 2)
        .await
        .unwrap();
    assert_eq!(run["outcomes"].as_array().unwrap().len(), 2);
    let queued: i64 =
        sqlx::query_scalar("SELECT count(*) FROM background_jobs WHERE kind=$1 AND state='queued'")
            .bind(outbox::kind(&second.id))
            .fetch_one(&o.f.pool)
            .await
            .unwrap();
    assert_eq!(queued, 3);
    o.cleanup().await;
}

#[tokio::test]
async fn outbox_exhausted_retries_page_then_recover_through_operator_resolution() {
    let _guard = exclusive().await;
    let o = Outbox::new().await;
    o.fixture_event().await;
    let id = o.schedule().await[0];
    o.provider().fails.store(true, Ordering::SeqCst);
    for n in 0..5 {
        let result = o.run(id).await;
        assert_eq!(result["state"], if n == 4 { "dead" } else { "retry" });
        o.due(id).await;
    }
    let inspection = o.store().inspect(Some(id)).await.unwrap();
    assert_eq!(inspection["jobs"][0]["state"], "dead");
    assert_eq!(inspection["jobs"][0]["attempts"], 5);
    assert!(!inspection.to_string().contains("PRIVATE-"));
    o.provider().fails.store(false, Ordering::SeqCst);
    assert!(o.findings().await.contains(&"OUTBOX_DEAD".to_owned()));
    assert!(o.replay(id).await.is_err());
    o.resolve(id, "retry-safe").await;
    o.replay(id).await.unwrap();
    assert_eq!(o.run(id).await["state"], "completed");
    assert_eq!(o.provider().accepted.lock().unwrap().len(), 1);
    o.cleanup().await;
}

#[tokio::test]
async fn outbox_ambiguous_lookup_stops_for_operator_reconciliation_without_dispatch() {
    let _guard = exclusive().await;
    let o = Outbox::new().await;
    o.fixture_event().await;
    let id = o.schedule().await[0];
    o.provider().unknown.store(true, Ordering::SeqCst);
    assert_eq!(o.run(id).await["state"], "reconcile");
    assert_eq!(o.provider().posts.load(Ordering::SeqCst), 0);
    assert!(
        o.findings()
            .await
            .contains(&"OUTBOX_RECONCILIATION_REQUIRED".to_owned())
    );
    o.resolve(id, "completed").await;
    o.replay(id).await.unwrap();
    assert_eq!(o.run(id).await["state"], "completed");
    assert_eq!(o.provider().posts.load(Ordering::SeqCst), 0);
    o.cleanup().await;
}

#[tokio::test]
async fn outbox_rejects_changed_identity_and_invalid_payload_without_dispatch() {
    let _guard = exclusive().await;
    let o = Outbox::new().await;
    o.fixture_event().await;
    let id = o.schedule().await[0];
    let changed = Fake {
        provider_id: "different_provider_account".into(),
        ..o.consumer.clone()
    };
    assert_eq!(o.run_with(changed, id).await["state"], "dead");
    assert_eq!(o.provider().lookups.load(Ordering::SeqCst), 0);
    let version = Fake {
        version: 2,
        ..o.consumer.clone()
    };
    o.replay(id).await.unwrap();
    assert_eq!(o.run_with(version, id).await["state"], "dead");
    assert_eq!(o.provider().lookups.load(Ordering::SeqCst), 0);
    o.event(&o.consumer.topic.clone(), json!({"malformed":true}))
        .await;
    let invalid = o.schedule().await[0];
    assert_eq!(o.run(invalid).await["state"], "dead");
    assert_eq!(o.provider().posts.load(Ordering::SeqCst), 0);
    o.cleanup().await;
}

#[tokio::test]
async fn outbox_fences_overlapping_workers_and_keeps_a_lost_workers_receipt() {
    let _guard = exclusive().await;
    let o = Outbox::new().await;
    o.fixture_event().await;
    let id = o.schedule().await[0];
    let results = futures_util::future::join_all((0..6).map(|_| o.run(id))).await;
    assert_eq!(
        results.iter().filter(|r| r["state"] == "completed").count(),
        1
    );
    assert_eq!(o.provider().posts.load(Ordering::SeqCst), 1);
    o.fixture_event().await;
    let other = o.schedule().await[0];
    let store = o.store();
    let lease = store
        .claim(&outbox::kind(&o.consumer.id), Some(other))
        .await
        .unwrap()
        .unwrap();
    let handler = outbox::Delivery::new(o.f.database.clone(), o.registry(vec![o.consumer.clone()]));
    handler.run(&store, &lease).await.unwrap();
    assert_eq!(o.provider().posts.load(Ordering::SeqCst), 2);
    o.expire(other).await;
    assert_eq!(o.run(other).await["state"], "completed");
    assert_eq!(o.provider().posts.load(Ordering::SeqCst), 2);
    assert_eq!(o.provider().lookups.load(Ordering::SeqCst), 2);
    o.cleanup().await;
}

#[tokio::test]
async fn outbox_registry_rejects_invalid_consumers() {
    let o = Outbox::new().await;
    let registry = |c: Fake| Registry::new(vec![Arc::new(c) as Arc<dyn Consumer>]);
    for consumer in [
        Fake {
            id: "missing-version".into(),
            ..o.consumer.clone()
        },
        Fake {
            id: "leading-v0".into(),
            ..o.consumer.clone()
        },
        Fake {
            topic: "bad topic".into(),
            ..o.consumer.clone()
        },
        Fake {
            version: 0,
            ..o.consumer.clone()
        },
    ] {
        assert!(registry(consumer).is_err());
    }
    assert!(
        Registry::new(vec![
            Arc::new(o.consumer.clone()) as Arc<dyn Consumer>,
            Arc::new(o.consumer.clone()) as Arc<dyn Consumer>,
        ])
        .is_err()
    );
}
