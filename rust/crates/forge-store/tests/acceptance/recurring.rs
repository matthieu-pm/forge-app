//! Mirrors `recurring-issues.postgres.test.ts` (FOR-68).
use super::{
    Fixture,
    post_baseline_acceptance::{Team, exclusive, fixture, member, team},
};
use forge_core::{
    actor::Actor,
    recurrence::{self, Schedule},
    templates as contract,
};
use forge_store::{
    StoreError,
    jobs::{JobStore, runner},
    recurring,
};
use serde_json::{Value, json};
use uuid::Uuid;

/// `(id, status, assignee, properties, parent)` of a generated issue.
type GeneratedIssue = (Uuid, String, Option<String>, Value, Option<Uuid>);

struct Recurring {
    f: Fixture,
    team: Team,
}
impl Recurring {
    async fn new(n: u32) -> Self {
        let f = fixture(&["recurringIssues"]).await;
        let team = team(&f, n).await;
        Self { f, team }
    }
    fn draft(&self) -> Value {
        let mut p = contract::empty_recurring(
            &self.team.id.to_string(),
            "Europe/Paris",
            "2026-03-01T12:00:00Z".parse().unwrap(),
        )
        .unwrap();
        p["title"] = json!("Recurring review");
        p["firstDue"] = json!("2026-03-22");
        p["unit"] = json!("day");
        p
    }
    async fn save(&self, actor: &Actor, input: Value) -> Result<Value, StoreError> {
        let mut input = input;
        input["slug"] = json!(self.team.slug);
        input["commandKey"] = json!(Uuid::new_v4());
        recurring::save(&self.f.database, actor, input).await
    }
    /// Creates, then rewinds activation to model downtime after an earlier start.
    async fn create(&self, payload: Value) -> Uuid {
        let saved = self
            .save(&self.f.actor, json!({"payload": payload}))
            .await
            .unwrap();
        let id: Uuid = saved["id"].as_str().unwrap().parse().unwrap();
        sqlx::query("DELETE FROM recurring_issue_events WHERE schedule_id=$1 AND reason='before-activation'")
            .bind(id)
            .execute(&self.f.pool)
            .await
            .unwrap();
        let start = recurrence::occurrence_at(&Schedule::from_value(&payload).unwrap(), 0).unwrap();
        sqlx::query("UPDATE team_recurring_issues SET skipped_count=0,activated_at=$2 WHERE id=$1")
            .bind(id)
            .bind(start)
            .execute(&self.f.pool)
            .await
            .unwrap();
        id
    }
    async fn row(&self, id: Uuid) -> Value {
        recurring::load(
            &self.f.database,
            &self.f.actor,
            json!({"slug": self.team.slug}),
        )
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == json!(id))
        .cloned()
        .unwrap()
    }
    async fn edit(&self, id: Uuid, patch: Value, actor: &Actor) -> Result<Value, StoreError> {
        let saved = self.row(id).await;
        let mut input =
            json!({"id": id, "updatedAt": saved["updatedAt"], "payload": saved["payload"]});
        for (key, value) in patch.as_object().unwrap() {
            input[key] = value.clone();
        }
        self.save(actor, input).await
    }
    async fn due(&self, id: Uuid) {
        sqlx::query("UPDATE team_recurring_issues SET payload=jsonb_set(payload,'{firstDue}',to_jsonb('2026-03-22'::text)),next_index=1,next_at='2026-03-23T08:00Z' WHERE id=$1")
            .bind(id)
            .execute(&self.f.pool)
            .await
            .unwrap();
    }
    async fn count(&self, id: Uuid, state: &str) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM recurring_issue_occurrences WHERE schedule_id=$1 AND state=$2",
        )
        .bind(id)
        .bind(state)
        .fetch_one(&self.f.pool)
        .await
        .unwrap()
    }
    fn store(&self) -> JobStore {
        JobStore::new(self.f.database.clone())
    }
}

#[tokio::test]
async fn recurring_first_issue_is_immediate_and_duplicate_saves_share_one_schedule() {
    let _guard = exclusive().await;
    let r = Recurring::new(301).await;
    let mut payload = r.draft();
    payload["firstDue"] = json!("2027-01-31");
    let input = json!({"slug": r.team.slug, "commandKey": Uuid::new_v4(), "payload": payload});
    let (a, b) = tokio::join!(
        recurring::save(&r.f.database, &r.f.actor, input.clone()),
        recurring::save(&r.f.database, &r.f.actor, input)
    );
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!(a["id"], b["id"]);
    let id: Uuid = a["id"].as_str().unwrap().parse().unwrap();
    let due: Vec<String> = sqlx::query_scalar("SELECT i.properties->>'dueDate' FROM recurring_issue_occurrences o JOIN issues i ON i.id=o.issue_id WHERE o.schedule_id=$1")
        .bind(id)
        .fetch_all(&r.f.pool)
        .await
        .unwrap();
    assert_eq!(due, ["2027-01-31"]);
    assert_eq!(r.row(id).await["nextAt"], "2027-02-01T08:00:00.000Z");
}

#[tokio::test]
async fn recurring_overlapping_dispatch_and_workers_create_only_the_latest_occurrence_once() {
    let _guard = exclusive().await;
    let r = Recurring::new(302).await;
    let id = r.create(r.draft()).await;
    r.due(id).await;
    let store = r.store();
    let (a, b) = tokio::join!(
        recurring::dispatch(&r.f.database, &store),
        recurring::dispatch(&r.f.database, &store)
    );
    a.unwrap();
    b.unwrap();
    let pending: Vec<Option<Uuid>> = sqlx::query_scalar(
        "SELECT job_id FROM recurring_issue_occurrences WHERE schedule_id=$1 AND state='pending'",
    )
    .bind(id)
    .fetch_all(&r.f.pool)
    .await
    .unwrap();
    assert_eq!(pending.len(), 1);
    let job = pending[0].unwrap();
    let handler = recurring::Generation::new(r.f.database.clone());
    let (a, b) = tokio::join!(
        runner::run_next(&store, recurring::KIND, &handler, Some(job)),
        runner::run_next(&store, recurring::KIND, &handler, Some(job))
    );
    let mut states = vec![
        a.unwrap()["state"].as_str().unwrap().to_owned(),
        b.unwrap()["state"].as_str().unwrap().to_owned(),
    ];
    states.sort();
    assert_eq!(states, ["completed", "idle"]);
    assert_eq!(r.count(id, "created").await, 2);
    assert!(r.row(id).await["skippedCount"].as_i64().unwrap() > 6);
    let downtime: i64 = sqlx::query_scalar("SELECT count(*) FROM recurring_issue_events WHERE schedule_id=$1 AND reason='downtime-latest-only'")
        .bind(id)
        .fetch_one(&r.f.pool)
        .await
        .unwrap();
    assert_eq!(downtime, 1);
}

#[tokio::test]
async fn recurring_disabled_work_is_skipped_and_not_backfilled_when_reenabled() {
    let _guard = exclusive().await;
    let r = Recurring::new(303).await;
    let id = r.create(r.draft()).await;
    r.due(id).await;
    let store = r.store();
    recurring::dispatch(&r.f.database, &store).await.unwrap();
    r.edit(id, json!({"enabled": false}), &r.f.actor)
        .await
        .unwrap();
    recurring::run(&r.f.database, &store).await.unwrap();
    assert_eq!(r.count(id, "pending").await, 0);
    r.edit(id, json!({"enabled": true}), &r.f.actor)
        .await
        .unwrap();
    recurring::run(&r.f.database, &store).await.unwrap();
    assert_eq!(r.count(id, "created").await, 1);
}

#[tokio::test]
async fn recurring_owner_revocation_pauses_and_an_admin_can_take_ownership() {
    let _guard = exclusive().await;
    let r = Recurring::new(304).await;
    let admin = member(&r.f, "admin").await;
    let id = r.create(r.draft()).await;
    r.due(id).await;
    let store = r.store();
    recurring::dispatch(&r.f.database, &store).await.unwrap();
    sqlx::query("DELETE FROM member WHERE organization_id=$1 AND user_id=$2")
        .bind(&r.f.actor.workspace_id)
        .bind(&r.f.actor.user_id)
        .execute(&r.f.pool)
        .await
        .unwrap();
    recurring::run(&r.f.database, &store).await.unwrap();
    let paused = recurring::load(&r.f.database, &admin, json!({"slug": r.team.slug}))
        .await
        .unwrap();
    let row = paused
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == json!(id))
        .unwrap();
    assert_eq!(row["state"], "paused");
    assert_eq!(row["lastReason"], "owner-access-lost");
    let mut input = json!({"id": id, "updatedAt": row["updatedAt"], "payload": row["payload"], "enabled": true, "takeOwnership": true});
    input["slug"] = json!(r.team.slug);
    input["commandKey"] = json!(Uuid::new_v4());
    recurring::save(&r.f.database, &admin, input).await.unwrap();
    let resumed = recurring::load(&r.f.database, &admin, json!({"slug": r.team.slug}))
        .await
        .unwrap();
    let row = resumed
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == json!(id))
        .unwrap();
    assert_eq!(row["state"], "active");
    assert_eq!(row["ownerId"], json!(admin.user_id));
}

#[tokio::test]
async fn recurring_legacy_definitions_stay_inactive_until_explicit_activation() {
    let _guard = exclusive().await;
    let r = Recurring::new(305).await;
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO team_recurring_issues(id,workspace_id,team_id,created_by_user_id,payload) VALUES($1,$2,$3,$4,$5)")
        .bind(id)
        .bind(&r.f.actor.workspace_id)
        .bind(r.team.id)
        .bind(&r.f.actor.user_id)
        .bind(r.draft())
        .execute(&r.f.pool)
        .await
        .unwrap();
    recurring::run(&r.f.database, &r.store()).await.unwrap();
    assert_eq!(r.row(id).await["state"], "inactive");
    r.edit(id, json!({}), &r.f.actor).await.unwrap();
    assert_eq!(r.row(id).await["state"], "disabled");
    r.edit(id, json!({"enabled": true}), &r.f.actor)
        .await
        .unwrap();
    assert_eq!(r.count(id, "created").await, 1);
}

#[tokio::test]
async fn recurring_nested_issues_keep_independent_fields_through_canonical_commands() {
    let _guard = exclusive().await;
    let r = Recurring::new(306).await;
    let admin = member(&r.f, "admin").await;
    let mut payload = r.draft();
    let mut properties = payload["properties"].clone();
    properties["status"] = json!("Todo");
    properties["priority"] = json!("High");
    properties["assignee"] = json!(admin.user_id);
    payload["subIssues"] = json!([{"id":"child","title":"Follow up","content":{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Nested detail"}]}]},"properties":properties}]);
    let id = r.create(payload).await;
    let generated: Vec<GeneratedIssue> = sqlx::query_as("SELECT i.id,i.status_id,i.assignee_id,i.properties,i.parent_id FROM issues i WHERE i.workspace_id=$1 AND (i.id IN (SELECT issue_id FROM recurring_issue_occurrences WHERE schedule_id=$2) OR i.parent_id IN (SELECT issue_id FROM recurring_issue_occurrences WHERE schedule_id=$2)) ORDER BY i.number")
        .bind(&r.f.actor.workspace_id)
        .bind(id)
        .fetch_all(&r.f.pool)
        .await
        .unwrap();
    assert_eq!(generated.len(), 2);
    let child = &generated[1];
    assert_eq!(child.4, Some(generated[0].0));
    assert_eq!(child.1, "todo");
    assert_eq!(child.2.as_deref(), Some(admin.user_id.as_str()));
    assert_eq!(child.3["description"], "Nested detail");
    assert_eq!(child.3["priority"], "High");
}

#[tokio::test]
async fn recurring_invalid_references_roll_back_all_work_and_stale_edits_are_rejected() {
    let _guard = exclusive().await;
    let r = Recurring::new(307).await;
    let mut payload = r.draft();
    let mut properties = payload["properties"].clone();
    properties["assignee"] = json!("not-a-member");
    payload["subIssues"] =
        json!([{"id":"child","title":"Invalid child","content":null,"properties":properties}]);
    let issues = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM issues WHERE workspace_id=$1")
            .bind(&r.f.actor.workspace_id)
            .fetch_one(&r.f.pool)
            .await
            .unwrap()
    };
    let before = issues().await;
    assert!(
        r.save(&r.f.actor, json!({"payload": payload}))
            .await
            .is_err()
    );
    assert_eq!(issues().await, before);
    let schedules: i64 =
        sqlx::query_scalar("SELECT count(*) FROM team_recurring_issues WHERE team_id=$1")
            .bind(r.team.id)
            .fetch_one(&r.f.pool)
            .await
            .unwrap();
    assert_eq!(schedules, 0);
    let id = r.create(r.draft()).await;
    let saved = r.row(id).await;
    r.edit(id, json!({}), &r.f.actor).await.unwrap();
    let stale = r
        .save(
            &r.f.actor,
            json!({"id": id, "updatedAt": saved["updatedAt"], "payload": saved["payload"]}),
        )
        .await;
    assert!(
        matches!(stale, Err(StoreError::TemplateApplication(ref m)) if m.contains("another window"))
    );
}

#[tokio::test]
async fn recurring_gates_execution_and_deleted_schedules_produce_no_pending_work() {
    let _guard = exclusive().await;
    let r = Recurring::new(308).await;
    let id = r.create(r.draft()).await;
    r.due(id).await;
    // Without the rollout neither dispatch nor writes reach this workspace.
    let gated = Recurring {
        f: Fixture {
            database: forge_store::Database::new(r.f.pool.clone()),
            pool: r.f.pool.clone(),
            actor: r.f.actor.clone(),
            token: r.f.token.clone(),
        },
        team: Team {
            id: r.team.id,
            slug: r.team.slug.clone(),
        },
    };
    assert_eq!(
        recurring::dispatch(&gated.f.database, &gated.store())
            .await
            .unwrap(),
        0
    );
    assert!(matches!(
        gated
            .save(&gated.f.actor, json!({"payload": r.draft()}))
            .await,
        Err(StoreError::Forbidden)
    ));
    let saved = r.row(id).await;
    recurring::delete(
        &r.f.database,
        &r.f.actor,
        json!({"slug": r.team.slug, "id": id, "updatedAt": saved["updatedAt"]}),
    )
    .await
    .unwrap();
    recurring::dispatch(&r.f.database, &r.store())
        .await
        .unwrap();
    assert_eq!(r.count(id, "pending").await, 0);
    assert!(
        recurring::load(&r.f.database, &r.f.actor, json!({"slug": r.team.slug}))
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["id"] != json!(id))
    );
}
