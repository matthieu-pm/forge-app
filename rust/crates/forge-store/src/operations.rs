//! FOR-24 operational monitor storage: job freshness, bounded numeric samples
//! and alert delivery receipts. Aggregates return only operational metadata,
//! never subjects or payloads.
use crate::StoreError;
use chrono::{DateTime, Utc};
use forge_core::operations::monitor::{Finding, Heartbeat, Sample};
use sqlx::PgPool;
use uuid::Uuid;

type HeartbeatRow = (String, Option<DateTime<Utc>>, Option<DateTime<Utc>>);
type MetricRow = (String, f64, DateTime<Utc>, Option<DateTime<Utc>>);

fn millis(value: Option<DateTime<Utc>>) -> Option<f64> {
    value.map(|v| v.timestamp_millis() as f64)
}

#[derive(Clone)]
pub struct MonitorStore {
    pool: PgPool,
    schema: Option<String>,
}

impl MonitorStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool, schema: None }
    }

    /// The isolated operations-acceptance schema (`for30_<32 hex>`). Job
    /// health, alert receipts and the migration journal resolve inside it.
    pub fn isolated(pool: PgPool, schema: &str) -> Result<Self, StoreError> {
        let valid = schema.strip_prefix("for30_").is_some_and(|rest| {
            rest.len() == 32
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        });
        if !valid {
            return Err(StoreError::InvalidInput);
        }
        Ok(Self {
            pool,
            schema: Some(schema.into()),
        })
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    fn sql(&self, text: &str) -> String {
        match &self.schema {
            None => text.into(),
            Some(schema) => text
                .replace(
                    "operational_job_health",
                    &format!("{schema}.operational_job_health"),
                )
                .replace(
                    "operational_alert_deliveries",
                    &format!("{schema}.operational_alert_deliveries"),
                )
                .replace(
                    "drizzle.__drizzle_migrations",
                    &format!("{schema}.__drizzle_migrations"),
                ),
        }
    }

    /// A failure never advances freshness; concurrent completions stay monotonic.
    pub async fn heartbeat(&self, key: &str, success: bool) -> Result<(), StoreError> {
        sqlx::query(&self.sql("INSERT INTO operational_job_health(key,completed_at,failed_at) VALUES($1,CASE WHEN $2 THEN clock_timestamp() END,CASE WHEN NOT $2 THEN clock_timestamp() END) ON CONFLICT(key) DO UPDATE SET completed_at=CASE WHEN $2 THEN clock_timestamp() ELSE operational_job_health.completed_at END,failed_at=CASE WHEN NOT $2 THEN clock_timestamp() ELSE operational_job_health.failed_at END"))
            .bind(key)
            .bind(success)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn heartbeats(&self) -> Result<Vec<Heartbeat>, StoreError> {
        let rows: Vec<HeartbeatRow> = sqlx::query_as(
            &self.sql("SELECT key,completed_at,failed_at FROM operational_job_health"),
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(key, completed, failed)| Heartbeat {
                key,
                completed_at: millis(completed),
                failed_at: millis(failed),
            })
            .collect())
    }

    /// Collects current measurements. A gap in sampling or a recovery breaks
    /// the evidence of sustained backlog, so a new episode gets a new identity.
    pub async fn samples(&self, now: f64) -> Result<Vec<Sample>, StoreError> {
        #[derive(sqlx::FromRow)]
        struct Row {
            oldest_job: Option<DateTime<Utc>>,
            queued_jobs: Option<i32>,
            oldest_event: Option<DateTime<Utc>>,
            oldest_lease: Option<DateTime<Utc>>,
            database_slots: Option<i32>,
        }
        let row: Row = sqlx::query_as(
            r#"SELECT
            (SELECT min(created_at) FROM business_workflow_runs WHERE state IN ('queued','starting')) AS oldest_job,
            (SELECT count(*)::integer FROM business_workflow_runs WHERE state IN ('queued','starting')) AS queued_jobs,
            (SELECT min(created_at) FROM business_workflow_effects WHERE state IN ('pending','sending','failed') AND effect_key LIKE '%:initial:%') AS oldest_event,
            (SELECT min(lease_at) FROM (
              SELECT sync_lease_at AS lease_at FROM call_connections UNION ALL SELECT summary_lease_at FROM calls
            ) leases) AS oldest_lease,
            greatest(0,current_setting('max_connections')::integer
              - current_setting('superuser_reserved_connections')::integer
              - coalesce(nullif(current_setting('reserved_connections',true),''),'0')::integer
              - (SELECT count(*)::integer FROM pg_stat_activity WHERE backend_type='client backend')) AS database_slots"#,
        )
        .fetch_one(&self.pool)
        .await?;
        let age = |key: &str, value: Option<DateTime<Utc>>| {
            let since = millis(value);
            Sample {
                key: key.into(),
                value: Some(since.map_or(0., |s| ((now - s) / 1_000.).max(0.))),
                observed_at: now,
                since,
                high_since: None,
            }
        };
        let backlog = f64::from(row.queued_jobs.unwrap_or(0)) / 10_000.;
        let slots = f64::from(row.database_slots.unwrap_or(0));
        for (key, value, high) in [
            ("backlog", backlog, backlog >= 0.8),
            ("database-slots", slots, slots == 0.),
        ] {
            sqlx::query("INSERT INTO operational_metric_health(key,value,observed_at,high_since) VALUES($1,$2,clock_timestamp(),CASE WHEN $3 THEN clock_timestamp() END) ON CONFLICT(key) DO UPDATE SET value=EXCLUDED.value,observed_at=EXCLUDED.observed_at,high_since=CASE WHEN NOT $3 THEN NULL WHEN operational_metric_health.high_since IS NULL OR operational_metric_health.observed_at < clock_timestamp()-interval '2 minutes' THEN clock_timestamp() ELSE operational_metric_health.high_since END")
                .bind(key)
                .bind(value)
                .bind(high)
                .execute(&self.pool)
                .await?;
        }
        let metrics: Vec<MetricRow> = sqlx::query_as(
            "SELECT key,value,observed_at,high_since FROM operational_metric_health",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut samples = vec![
            age("job-age", row.oldest_job),
            age("event-age", row.oldest_event),
            age("lease-age", row.oldest_lease),
        ];
        samples.extend(
            metrics
                .into_iter()
                .map(|(key, value, observed, high)| Sample {
                    key,
                    value: Some(value),
                    observed_at: observed.timestamp_millis() as f64,
                    since: millis(high),
                    high_since: millis(high),
                }),
        );
        Ok(samples)
    }

    /// FOR-33 outbox freshness and paging findings (dead or reconciliation
    /// jobs), counted without exposing subjects, payloads or idempotency keys.
    pub async fn outbox_health(&self, now: f64) -> Result<(Sample, Vec<Finding>), StoreError> {
        let at = DateTime::from_timestamp_millis(now as i64).ok_or(StoreError::InvalidInput)?;
        let health =
            crate::jobs::outbox::health(&crate::Database::new(self.pool.clone()), at).await?;
        let mut sample: Sample = serde_json::from_value(health["sample"].clone())
            .map_err(|_| StoreError::InvalidInput)?;
        sample.observed_at = now;
        let findings = serde_json::from_value(health["findings"].clone())
            .map_err(|_| StoreError::InvalidInput)?;
        Ok((sample, findings))
    }

    /// One delivery owner per alert episode; an expired owner can be replaced.
    pub async fn claim(&self, id: &str) -> Result<Option<Uuid>, StoreError> {
        let lease = Uuid::new_v4();
        let claimed: Option<Uuid> = sqlx::query_scalar(&self.sql("INSERT INTO operational_alert_deliveries(id,lease_token,lease_until) VALUES($1,$2,clock_timestamp()+interval '30 seconds') ON CONFLICT(id) DO UPDATE SET lease_token=EXCLUDED.lease_token,lease_until=EXCLUDED.lease_until WHERE operational_alert_deliveries.delivered_at IS NULL AND operational_alert_deliveries.lease_until < clock_timestamp() RETURNING lease_token"))
            .bind(id)
            .bind(lease)
            .fetch_optional(&self.pool)
            .await?;
        Ok(claimed.map(|_| lease))
    }

    pub async fn acknowledge(&self, id: &str, lease: Uuid) -> Result<(), StoreError> {
        let acknowledged: Option<String> = sqlx::query_scalar(&self.sql("UPDATE operational_alert_deliveries SET delivered_at=clock_timestamp() WHERE id=$1 AND lease_token=$2 AND delivered_at IS NULL RETURNING id"))
            .bind(id)
            .bind(lease)
            .fetch_optional(&self.pool)
            .await?;
        acknowledged
            .map(|_| ())
            .ok_or(StoreError::Call("Alert delivery ownership changed."))
    }

    pub async fn release(&self, id: &str, lease: Uuid) -> Result<(), StoreError> {
        sqlx::query(&self.sql("UPDATE operational_alert_deliveries SET lease_until=clock_timestamp() WHERE id=$1 AND lease_token=$2 AND delivered_at IS NULL"))
            .bind(id)
            .bind(lease)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Delivered receipts as `(id, deliveredAt)` for acceptance reports.
    pub async fn receipts(&self) -> Result<Vec<(String, DateTime<Utc>)>, StoreError> {
        Ok(sqlx::query_as(&self.sql(
            "SELECT id,delivered_at FROM operational_alert_deliveries WHERE delivered_at IS NOT NULL",
        ))
        .fetch_all(&self.pool)
        .await?)
    }

    /// Exact journal receipts; any query failure reports not ready.
    pub async fn schema_ready(&self) -> bool {
        let rows: Result<Vec<(Option<String>, Option<f64>)>, _> = sqlx::query_as(&self.sql(
            "SELECT hash::text,created_at::double precision FROM drizzle.__drizzle_migrations ORDER BY created_at,id",
        ))
        .fetch_all(&self.pool)
        .await;
        rows.is_ok_and(|rows| forge_core::operations::readiness::schema_ready(&rows))
    }
}
