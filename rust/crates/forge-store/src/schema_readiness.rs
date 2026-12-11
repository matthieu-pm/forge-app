//! Migration-receipt readiness and the production promotion preflight, ported
//! from the source's `readiness-schema.ts` and `production-schema.ts`.
use serde::Deserialize;
use std::{collections::HashMap, sync::OnceLock};

pub const BLOCKED: &str = "Production schema preflight blocked promotion. Apply the approved migrations for this source through the guarded release process, then retry.";
pub const RECEIPTS: &str =
    "SELECT hash,created_at FROM drizzle.__drizzle_migrations ORDER BY created_at,id";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    hash: String,
    created_at: i64,
}

fn manifest() -> &'static [Entry] {
    static MANIFEST: OnceLock<Vec<Entry>> = OnceLock::new();
    MANIFEST.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../../../apps/forge/src/application/operations/migrations.generated.json"
        ))
        .expect("valid migration manifest")
    })
}

/// A newer expanded schema stays compatible with the prior release. Missing,
/// reordered or edited required receipts are never accepted by a count alone.
pub fn receipts_match(rows: &[(String, Option<i64>)]) -> bool {
    let manifest = manifest();
    rows.len() >= manifest.len()
        && manifest
            .iter()
            .zip(rows)
            .all(|(entry, (hash, at))| *hash == entry.hash && *at == Some(entry.created_at))
}

pub async fn schema_is_ready(pool: &sqlx::PgPool) -> bool {
    match sqlx::query_as::<_, (String, Option<i64>)>(RECEIPTS)
        .fetch_all(pool)
        .await
    {
        Ok(rows) => receipts_match(&rows),
        Err(_) => false,
    }
}

/// Production builds must see every required receipt before promotion. Other
/// environments return `Ok(false)` without connecting.
pub async fn verify_production_schema<F, Fut>(
    env: &HashMap<String, String>,
    receipts: F,
) -> Result<bool, &'static str>
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = Result<Vec<(String, Option<i64>)>, ()>>,
{
    if env.get("VERCEL_ENV").map(String::as_str) != Some("production") {
        return Ok(false);
    }
    let Some(connection) = env.get("DATABASE_URL").filter(|c| !c.is_empty()) else {
        return Err(BLOCKED);
    };
    match receipts(connection.clone()).await {
        Ok(rows) if receipts_match(&rows) => Ok(true),
        _ => Err(BLOCKED),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const DATABASE: &str = "postgresql://fixture:SECRET@private-host/db";
    fn production() -> HashMap<String, String> {
        HashMap::from([
            ("VERCEL_ENV".into(), "production".into()),
            ("DATABASE_URL".into(), DATABASE.into()),
        ])
    }

    #[tokio::test]
    async fn non_production_builds_do_not_connect() {
        for env in [None, Some("development"), Some("preview")] {
            let connected = Cell::new(false);
            let env = env
                .map(|e| HashMap::from([("VERCEL_ENV".to_owned(), e.to_owned())]))
                .unwrap_or_default();
            let result = verify_production_schema(&env, |_| {
                connected.set(true);
                async { Ok(vec![]) }
            })
            .await;
            assert_eq!(result, Ok(false));
            assert!(!connected.get());
        }
    }

    #[tokio::test]
    async fn missing_credentials_block_before_connecting() {
        let connected = Cell::new(false);
        let env = HashMap::from([("VERCEL_ENV".to_owned(), "production".to_owned())]);
        let result = verify_production_schema(&env, |_| {
            connected.set(true);
            async { Ok(vec![]) }
        })
        .await;
        assert_eq!(result, Err(BLOCKED));
        assert!(!connected.get());
    }

    #[tokio::test]
    async fn unapplied_migrations_block_after_one_query() {
        let calls = Cell::new(0);
        let result = verify_production_schema(&production(), |_| {
            calls.set(calls.get() + 1);
            async { Ok(vec![]) }
        })
        .await;
        assert_eq!(result, Err(BLOCKED));
        assert_eq!(calls.get(), 1);
        assert!(RECEIPTS.starts_with("SELECT hash,created_at"));
    }

    #[tokio::test]
    async fn accepts_the_required_prefix_with_later_migrations() {
        let mut rows: Vec<_> = manifest()
            .iter()
            .map(|e| (e.hash.clone(), Some(e.created_at)))
            .collect();
        rows.push(("later-expanded-schema".into(), Some(9_999_999_999_999)));
        let result = verify_production_schema(&production(), |_| async { Ok(rows) }).await;
        assert_eq!(result, Ok(true));
    }

    #[tokio::test]
    async fn edited_or_reordered_receipts_block() {
        let mut rows: Vec<_> = manifest()
            .iter()
            .map(|e| (e.hash.clone(), Some(e.created_at)))
            .collect();
        rows.swap(0, 1);
        assert!(!receipts_match(&rows));
        rows.swap(0, 1);
        rows[3].0 = "edited".into();
        assert!(!receipts_match(&rows));
    }

    #[tokio::test]
    async fn failures_close_without_leaking_credentials() {
        let result = verify_production_schema(&production(), |_| async { Err(()) }).await;
        assert_eq!(result, Err(BLOCKED));
        assert!(BLOCKED.starts_with("Production schema preflight blocked promotion."));
        assert!(!BLOCKED.contains("SECRET"));
    }
}
