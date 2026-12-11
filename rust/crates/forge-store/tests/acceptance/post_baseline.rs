//! Shared fixtures for the post-baseline main features. Outbox scheduling,
//! inbox delivery, recurring dispatch and cycle rollover scan every workspace,
//! so these suites use their own database and run one at a time.
use super::{Fixture, team_input};
use forge_core::features::FeatureRollouts;
use forge_store::teams;
use serde_json::{Map, Value, json};
use std::sync::LazyLock;
use tokio::sync::{Mutex, MutexGuard};
use uuid::Uuid;

static GLOBAL: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

pub(super) async fn exclusive() -> MutexGuard<'static, ()> {
    GLOBAL.lock().await
}

/// A fresh workspace whose rollout enables exactly `features`.
pub(super) async fn fixture(features: &[&str]) -> Fixture {
    let mut f = Fixture::using("FORGE_RUST_POST_BASELINE_TEST_DATABASE_URL").await;
    let rollouts: Map<String, Value> = features
        .iter()
        .map(|feature| {
            (
                (*feature).to_owned(),
                json!({"mode":"enabled","workspaceIds":[f.actor.workspace_id]}),
            )
        })
        .collect();
    f.database = f.database.clone().with_feature_rollouts(
        FeatureRollouts::parse(Some(&Value::Object(rollouts).to_string())).unwrap(),
    );
    f
}

pub(super) struct Team {
    pub id: Uuid,
    pub slug: String,
}
pub(super) async fn team(f: &Fixture, n: u32) -> Team {
    let team = teams::create(&f.database, &f.actor, &team_input(n))
        .await
        .unwrap();
    Team {
        id: team.id,
        slug: team.slug,
    }
}

/// A second workspace member with its own active session.
pub(super) async fn member(f: &Fixture, role: &str) -> forge_core::actor::Actor {
    let visitor = Fixture::using("FORGE_RUST_POST_BASELINE_TEST_DATABASE_URL").await;
    sqlx::query("INSERT INTO member(id,organization_id,user_id,role) VALUES($1,$2,$3,$4)")
        .bind(Uuid::new_v4().to_string())
        .bind(&f.actor.workspace_id)
        .bind(&visitor.actor.user_id)
        .bind(role)
        .execute(&f.pool)
        .await
        .unwrap();
    forge_store::workspaces::set_active(
        &visitor.database,
        &visitor.token,
        Some(&f.actor.workspace_id),
    )
    .await
    .unwrap();
    forge_store::authority::session_actor(&f.database, &visitor.token)
        .await
        .unwrap()
}
