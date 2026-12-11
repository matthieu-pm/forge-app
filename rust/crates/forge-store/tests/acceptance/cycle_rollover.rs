//! Mirrors `cycle-rollover.postgres.test.ts` (FOR-69).
use super::{
    Fixture,
    post_baseline_acceptance::{exclusive, fixture, team},
};
use forge_core::cycles;
use forge_store::{
    StoreError, issues,
    issues::rollover,
    jobs::{JobStore, runner},
};
use serde_json::{Value, json};
use uuid::Uuid;

struct Rollover {
    f: Fixture,
    team: Uuid,
    settings: Value,
    old: Uuid,
    next: Uuid,
}
async fn window(f: &Fixture, team: Uuid, start: &str, end: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO issue_cycles(workspace_id,team_id,start_date,end_date,timezone) VALUES($1,$2,$3,$4,'Europe/Paris') RETURNING id")
        .bind(&f.actor.workspace_id)
        .bind(team)
        .bind(start)
        .bind(end)
        .fetch_one(&f.pool)
        .await
        .unwrap()
}
impl Rollover {
    async fn new(n: u32, carryover: bool, enrolled: bool) -> Self {
        let f = fixture(&["cycleRollover"]).await;
        let team = team(&f, n).await.id;
        let mut settings = cycles::initial();
        settings["enabled"] = json!(true);
        settings["carryover"] = json!(carryover);
        settings["timezone"] = json!("Europe/Paris");
        sqlx::query("INSERT INTO product_state(workspace_id,owner_id,team_id,key,encoded_value) VALUES($1,'workspace',$2,$3,$4)")
            .bind(&f.actor.workspace_id)
            .bind(team)
            .bind(format!("forge:team-cycles:v1:{team}"))
            .bind(json!(settings.to_string()).to_string())
            .execute(&f.pool)
            .await
            .unwrap();
        if enrolled {
            sqlx::query("INSERT INTO cycle_rollover_teams(workspace_id,team_id,enabled_at) VALUES($1,$2,'2020-01-01')")
                .bind(&f.actor.workspace_id)
                .bind(team)
                .execute(&f.pool)
                .await
                .unwrap();
        }
        let old = window(&f, team, "2025-03-17", "2025-03-30").await;
        let next = window(&f, team, "2099-04-01", "2099-04-14").await;
        Self {
            f,
            team,
            settings,
            old,
            next,
        }
    }
    async fn issue(&self, status: &str, cycle: Uuid) -> Result<(Uuid, i32), sqlx::Error> {
        let mut draft = forge_core::issues::blank(status);
        draft["title"] = json!("Rollover acceptance");
        draft["cycle"] = json!(cycle);
        sqlx::query_as("INSERT INTO issues(workspace_id,team_id,number,title,status_id,cycle_id,properties) SELECT $1,$2,coalesce(max(number),0)+1,'Rollover acceptance',$3,$4,$5 FROM issues WHERE team_id=$2 RETURNING id,revision")
            .bind(&self.f.actor.workspace_id)
            .bind(self.team)
            .bind(status)
            .bind(cycle)
            .bind(draft)
            .fetch_one(&self.f.pool)
            .await
    }
    fn store(&self) -> JobStore {
        JobStore::new(self.f.database.clone())
    }
    async fn job(&self) -> Option<Uuid> {
        sqlx::query_scalar("SELECT id FROM background_jobs WHERE kind=$1 AND identity=$2")
            .bind(rollover::KIND)
            .bind(self.old.to_string())
            .fetch_optional(&self.f.pool)
            .await
            .unwrap()
    }
    async fn run(&self) -> (Uuid, Value) {
        rollover::dispatch(&self.f.database, &self.store())
            .await
            .unwrap();
        let id = self.job().await.expect("dispatched rollover job");
        let result = runner::run_next(
            &self.store(),
            rollover::KIND,
            &rollover::Rollover::new(self.f.database.clone()),
            Some(id),
        )
        .await
        .unwrap();
        (id, result)
    }
    async fn cycle(&self, id: Uuid) -> (Option<Uuid>, i32, Option<String>) {
        sqlx::query_as("SELECT cycle_id,revision,properties->>'cycle' FROM issues WHERE id=$1")
            .bind(id)
            .fetch_one(&self.f.pool)
            .await
            .unwrap()
    }
    async fn snapshot(&self, id: Uuid) -> Value {
        let read = issues::read_cycles(&self.f.database, &self.f.actor, self.team, None)
            .await
            .unwrap();
        read["cycles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == json!(id))
            .cloned()
            .unwrap()
    }
}

#[tokio::test]
async fn rollover_duplicate_runs_keep_identity_membership_progress_audit_and_one_carryover() {
    let _guard = exclusive().await;
    let r = Rollover::new(401, true, true).await;
    let done = r.issue("done", r.old).await.unwrap();
    let pending = r.issue("todo", r.old).await.unwrap();
    let (id, result) = r.run().await;
    assert_eq!(result["state"], "completed");
    let again = runner::run_next(
        &r.store(),
        rollover::KIND,
        &rollover::Rollover::new(r.f.database.clone()),
        Some(id),
    )
    .await
    .unwrap();
    assert_eq!(again["state"], "idle");
    assert_eq!(
        r.cycle(done.0).await,
        (Some(r.old), done.1, Some(r.old.to_string()))
    );
    assert_eq!(
        r.cycle(pending.0).await,
        (Some(r.next), pending.1 + 1, Some(r.next.to_string()))
    );
    let history: i64 =
        sqlx::query_scalar("SELECT count(*) FROM cycle_membership_history WHERE cycle_id=$1")
            .bind(r.old)
            .fetch_one(&r.f.pool)
            .await
            .unwrap();
    assert_eq!(history, 2);
    let closed = r.snapshot(r.old).await;
    assert_eq!(closed["state"], "Closed");
    assert_eq!(closed["issueCount"], 2);
    assert_eq!(closed["completedCount"], 1);
    assert_eq!(closed["closure"]["carriedCount"], 1);
    sqlx::query("UPDATE issues SET status_id='done' WHERE id=$1")
        .bind(pending.0)
        .execute(&r.f.pool)
        .await
        .unwrap();
    assert_eq!(r.snapshot(r.old).await["completedCount"], 1);
    let events: Vec<Value> = sqlx::query_scalar("SELECT payload FROM command_outbox_events WHERE workspace_id=$1 AND topic='issue.cycle.carried'")
        .bind(&r.f.actor.workspace_id)
        .fetch_all(&r.f.pool)
        .await
        .unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["issueId"], json!(pending.0));
    assert_eq!(events[0]["history"]["origin"], "system");
    assert_eq!(
        events[0]["history"]["actor"],
        json!({"userId":"system:cycle-rollover","name":"Forge cycles","kind":"system"})
    );
    assert_eq!(
        events[0]["history"]["changes"],
        json!([{"field":"cycle","from":r.old.to_string(),"to":r.next.to_string()}])
    );
    let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE workspace_id=$1 AND operation='cycles.close@1'")
        .bind(&r.f.actor.workspace_id)
        .fetch_one(&r.f.pool)
        .await
        .unwrap();
    assert_eq!(receipts, 1);
}

#[tokio::test]
async fn rollover_first_enrollment_excludes_ended_cycles_on_the_local_boundary() {
    let _guard = exclusive().await;
    let r = Rollover::new(402, true, false).await;
    r.issue("todo", r.old).await.unwrap();
    rollover::dispatch(&r.f.database, &r.store()).await.unwrap();
    assert!(r.job().await.is_none());
    let enrolled: i64 =
        sqlx::query_scalar("SELECT count(*) FROM cycle_rollover_teams WHERE team_id=$1")
            .bind(r.team)
            .fetch_one(&r.f.pool)
            .await
            .unwrap();
    assert_eq!(enrolled, 1);
    let boundary: chrono::DateTime<chrono::Utc> = sqlx::query_scalar("SELECT ((end_date::date+1)::timestamp AT TIME ZONE timezone) FROM issue_cycles WHERE id=$1")
        .bind(r.old)
        .fetch_one(&r.f.pool)
        .await
        .unwrap();
    assert_eq!(boundary.to_rfc3339(), "2025-03-30T22:00:00+00:00");
    let past = r.snapshot(r.old).await;
    assert_eq!(past["state"], "Past");
    assert_eq!(past["issueCount"], 1);
}

#[tokio::test]
async fn rollover_without_carryover_freezes_history_and_closed_cycles_reject_membership() {
    let _guard = exclusive().await;
    let r = Rollover::new(403, false, true).await;
    let pending = r.issue("todo", r.old).await.unwrap();
    assert_eq!(r.run().await.1["state"], "completed");
    let (cycle, revision, _) = r.cycle(pending.0).await;
    assert_eq!((cycle, revision), (Some(r.old), pending.1));
    let rejected = r.issue("todo", r.old).await.unwrap_err();
    assert_eq!(
        rejected.as_database_error().and_then(|e| e.constraint()),
        Some("issues_cycle_closed")
    );
    let immutable = sqlx::query(
        "UPDATE cycle_membership_history SET status_group='completed' WHERE cycle_id=$1",
    )
    .bind(r.old)
    .execute(&r.f.pool)
    .await
    .unwrap_err();
    assert!(immutable.to_string().contains("immutable"));
}

#[tokio::test]
async fn rollover_gate_defers_processing_and_rejects_forged_carryover_settings() {
    let _guard = exclusive().await;
    let r = Rollover::new(404, true, true).await;
    let pending = r.issue("todo", r.old).await.unwrap();
    rollover::dispatch(&r.f.database, &r.store()).await.unwrap();
    let id = r.job().await.unwrap();
    let gated = forge_store::Database::new(r.f.pool.clone());
    let deferred = runner::run_next(
        &JobStore::new(gated.clone()),
        rollover::KIND,
        &rollover::Rollover::new(gated.clone()),
        Some(id),
    )
    .await
    .unwrap();
    assert_eq!(deferred["state"], "deferred");
    assert_eq!(r.cycle(pending.0).await.0, Some(r.old));
    let mut forged = r.settings.clone();
    forged["carryover"] = json!(false);
    let input = json!({"teamId":r.team,"kind":"cycles","commandKey":Uuid::new_v4(),"expectedRevision":0,"value":forged.to_string()});
    assert!(matches!(
        issues::save_team_settings(&gated, &r.f.actor, input).await,
        Err(StoreError::IssueRejected(m)) if m.contains("unavailable")
    ));
    sqlx::query(
        "UPDATE background_jobs SET available_at=clock_timestamp()-interval '1 second' WHERE id=$1",
    )
    .bind(id)
    .execute(&r.f.pool)
    .await
    .unwrap();
    let completed = runner::run_next(
        &r.store(),
        rollover::KIND,
        &rollover::Rollover::new(r.f.database.clone()),
        Some(id),
    )
    .await
    .unwrap();
    assert_eq!(completed["state"], "completed");
}

#[tokio::test]
async fn rollover_concurrent_workers_share_one_closure_and_create_a_missing_future_window() {
    let _guard = exclusive().await;
    let r = Rollover::new(405, true, true).await;
    let pending = r.issue("todo", r.old).await.unwrap();
    sqlx::query("DELETE FROM issue_cycles WHERE id=$1")
        .bind(r.next)
        .execute(&r.f.pool)
        .await
        .unwrap();
    rollover::dispatch(&r.f.database, &r.store()).await.unwrap();
    let id = r.job().await.unwrap();
    let store = r.store();
    let handler = rollover::Rollover::new(r.f.database.clone());
    let results = futures_util::future::join_all(
        (0..4).map(|_| runner::run_next(&store, rollover::KIND, &handler, Some(id))),
    )
    .await;
    let completed = results
        .into_iter()
        .filter(|r| r.as_ref().unwrap()["state"] == "completed")
        .count();
    assert_eq!(completed, 1);
    let closures: i64 = sqlx::query_scalar("SELECT count(*) FROM cycle_closures WHERE cycle_id=$1")
        .bind(r.old)
        .fetch_one(&r.f.pool)
        .await
        .unwrap();
    assert_eq!(closures, 1);
    let start: String = sqlx::query_scalar(
        "SELECT c.start_date FROM issue_cycles c JOIN issues i ON i.cycle_id=c.id WHERE i.id=$1",
    )
    .bind(pending.0)
    .fetch_one(&r.f.pool)
    .await
    .unwrap();
    assert!(start > chrono::Utc::now().format("%Y-%m-%d").to_string());
    let windows: i64 = sqlx::query_scalar("SELECT count(*) FROM issue_cycles WHERE team_id=$1")
        .bind(r.team)
        .fetch_one(&r.f.pool)
        .await
        .unwrap();
    assert_eq!(windows, 2);
}

#[tokio::test]
async fn rollover_rejects_cross_tenant_targets_and_defers_premature_closure() {
    let _guard = exclusive().await;
    let r = Rollover::new(406, true, true).await;
    let foreign = Rollover::new(407, true, true).await;
    let error = sqlx::query("INSERT INTO cycle_closures(workspace_id,team_id,cycle_id,target_cycle_id,carryover) VALUES($1,$2,$3,$4,true)")
        .bind(&r.f.actor.workspace_id)
        .bind(r.team)
        .bind(r.old)
        .bind(foreign.next)
        .execute(&r.f.pool)
        .await
        .unwrap_err();
    assert_eq!(
        error.as_database_error().and_then(|e| e.constraint()),
        Some("cycle_closure_target_fk")
    );
    let pending = r.issue("todo", r.next).await.unwrap();
    let id = r
        .store()
        .enqueue(&forge_store::jobs::Enqueue {
            kind: rollover::KIND.into(),
            scope: r.team.to_string(),
            identity: r.next.to_string(),
            input: json!({"workspaceId":r.f.actor.workspace_id,"teamId":r.team,"cycleId":r.next}),
            scheduled_at: "2000-01-01T00:00:00Z".parse().unwrap(),
            max_attempts: 5,
        })
        .await
        .unwrap();
    let deferred = runner::run_next(
        &r.store(),
        rollover::KIND,
        &rollover::Rollover::new(r.f.database.clone()),
        Some(id),
    )
    .await
    .unwrap();
    assert_eq!(deferred["state"], "deferred");
    assert_eq!(r.cycle(pending.0).await.0, Some(r.next));
}

#[tokio::test]
async fn rollover_preserves_an_opted_out_policy_when_an_older_client_saves() {
    let _guard = exclusive().await;
    for (n, enabled) in [(408, true), (409, false)] {
        let r = Rollover::new(n, false, true).await;
        let database = if enabled {
            r.f.database.clone()
        } else {
            forge_store::Database::new(r.f.pool.clone())
        };
        let mut legacy = r.settings.clone();
        legacy.as_object_mut().unwrap().remove("carryover");
        legacy["duration"] = json!(3);
        let input = json!({"teamId":r.team,"kind":"cycles","commandKey":Uuid::new_v4(),"expectedRevision":0,"value":legacy.to_string()});
        issues::save_team_settings(&database, &r.f.actor, input.clone())
            .await
            .unwrap();
        let read = issues::read_cycles(&database, &r.f.actor, r.team, None)
            .await
            .unwrap();
        assert_eq!(read["settings"]["duration"], 3);
        assert_eq!(read["settings"]["carryover"], false);
        let replay = issues::save_team_settings(&database, &r.f.actor, input)
            .await
            .unwrap();
        assert_eq!(replay["replayed"], true);
        let read = issues::read_cycles(&database, &r.f.actor, r.team, None)
            .await
            .unwrap();
        assert_eq!(read["settings"]["carryover"], false);
    }
}
