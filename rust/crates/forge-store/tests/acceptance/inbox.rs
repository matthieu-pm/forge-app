//! Mirrors `apps/forge/src/application/inbox/inbox.postgres.test.ts`.
use super::Fixture;
use super::post_baseline_acceptance::{exclusive, fixture, member, team};
use forge_core::{
    actor::Actor,
    comments::CommentCommand,
    issues::{CreateIssue, EditIssues},
};
use forge_store::{
    StoreError, inbox,
    issues::{self, IssueOptions},
};
use serde_json::{Value, json};
use std::collections::HashSet;
use tokio::time::{Duration, Instant};
use uuid::Uuid;

struct Inbox {
    f: Fixture,
    bob: Actor,
    team: Uuid,
    issue: Value,
}

async fn setup() -> Inbox {
    let f = fixture(&[]).await;
    sqlx::query("DELETE FROM inbox_activation")
        .execute(&f.pool)
        .await
        .unwrap();
    let bob = member(&f, "member").await;
    let team = team(&f, 1).await.id;
    let mut draft = forge_core::issues::blank("todo");
    draft["title"] = json!("Initial snapshot");
    let issue = issues::create(
        &f.database,
        &f.actor,
        &CreateIssue::parse(
            json!({"teamId":team,"commandKey":Uuid::new_v4().to_string(),"draft":draft}),
        )
        .unwrap(),
        IssueOptions::default(),
    )
    .await
    .unwrap()["issue"]
        .clone();
    Inbox {
        f,
        bob,
        team,
        issue,
    }
}

impl Inbox {
    fn document(&self, text: &str, mention: bool) -> Value {
        let mut content = vec![json!({"type":"text","text":text})];
        if mention {
            content.push(json!({"type":"mention","attrs":{"id":self.bob.user_id,"label":"Bob"}}));
        }
        json!({"type":"doc","content":[{"type":"paragraph","content":content}]})
    }
    async fn comment(&self, mention: bool, text: &str) -> Uuid {
        let comment = Uuid::new_v4();
        let input = json!({"action":"create","commandKey":Uuid::new_v4(),"teamId":self.team,"issueId":self.issue["id"],"commentId":comment,"document":self.document(text, mention)});
        issues::comment(
            &self.f.database,
            &self.f.actor,
            &CommentCommand::parse(input).unwrap(),
        )
        .await
        .unwrap();
        comment
    }
    async fn subscribe(&self, subscribed: bool) {
        issues::engagement(
            &self.f.database,
            &self.bob,
            json!({"action":"subscription","commandKey":Uuid::new_v4(),"teamId":self.team,"issueId":self.issue["id"],"subscribed":subscribed}),
        )
        .await
        .unwrap();
    }
    async fn edit(&self, changes: Value) {
        let revision: i32 = sqlx::query_scalar("SELECT revision FROM issues WHERE id=$1")
            .bind(Uuid::parse_str(self.issue["id"].as_str().unwrap()).unwrap())
            .fetch_one(&self.f.pool)
            .await
            .unwrap();
        let input = EditIssues::parse(json!({"teamId":self.team,"commandKey":Uuid::new_v4(),"edits":[{"issueId":self.issue["id"],"expectedRevision":revision,"changes":changes}]})).unwrap();
        let result = issues::edit(
            &self.f.database,
            &self.f.actor,
            &input,
            IssueOptions::default(),
        )
        .await
        .unwrap();
        assert_eq!(result["status"], "saved", "{result}");
    }
    /// Outbox events for this workspace as `(id, topic)` in commit order.
    async fn events(&self) -> Vec<(Uuid, String)> {
        sqlx::query_as("SELECT id,topic FROM command_outbox_events WHERE workspace_id=$1 ORDER BY created_at,ordinal,id")
            .bind(&self.f.actor.workspace_id)
            .fetch_all(&self.f.pool)
            .await
            .unwrap()
    }
    async fn deliver(&self, event: Uuid) -> Result<bool, forge_store::jobs::runner::RunError> {
        inbox::deliver_event(
            &self.f.database,
            event,
            None,
            Instant::now() + Duration::from_secs(30),
        )
        .await
    }
    async fn drain(&self) -> Value {
        let result = inbox::run(&self.f.database, 100).await.unwrap();
        let outcomes = result["outcomes"].as_array().unwrap();
        assert!(
            outcomes.iter().all(|o| o["state"] == "completed"),
            "{result}"
        );
        result
    }
    async fn read(&self, actor: &Actor, cursor: Option<&str>) -> Result<Value, StoreError> {
        inbox::query(&self.f.database, actor, cursor, true).await
    }
    async fn entries(&self, actor: &Actor) -> Vec<Value> {
        self.read(actor, None).await.unwrap()["entries"]
            .as_array()
            .unwrap()
            .clone()
    }
    fn kinds(entry: &Value) -> Vec<&str> {
        entry["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["kind"].as_str().unwrap())
            .collect()
    }
}

#[tokio::test]
async fn inbox_activation_excludes_history_survives_restart_and_does_not_move_on_retries() {
    let _guard = exclusive().await;
    let t = setup().await;
    t.subscribe(true).await;
    t.comment(true, "Historical private text ").await;
    assert_eq!(
        inbox::run(&t.f.database, 100).await.unwrap()["inactive"],
        true
    );
    let activation = inbox::activate(&t.f.database).await.unwrap();
    assert_eq!(inbox::activate(&t.f.database).await.unwrap(), activation);
    t.drain().await;
    assert!(t.entries(&t.bob).await.is_empty());
    t.comment(true, "New activity ").await;
    t.drain().await;
    assert_eq!(
        t.entries(&t.bob).await[0]["events"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn inbox_disabled_rollout_reads_an_empty_inbox() {
    let _guard = exclusive().await;
    let t = setup().await;
    inbox::activate(&t.f.database).await.unwrap();
    t.comment(true, "Hidden while disabled ").await;
    t.drain().await;
    assert_eq!(t.entries(&t.bob).await.len(), 1);
    let disabled = inbox::query(&t.f.database, &t.bob, None, false)
        .await
        .unwrap();
    assert_eq!(disabled["entries"], json!([]));
    assert_eq!(disabled["nextCursor"], Value::Null);
}

#[tokio::test]
async fn inbox_paginates_authorized_activity_without_loss_and_binds_cursors_to_the_principal() {
    let _guard = exclusive().await;
    let t = setup().await;
    inbox::activate(&t.f.database).await.unwrap();
    t.subscribe(true).await;
    for i in 0..103 {
        t.comment(false, &format!("Activity {i}")).await;
    }
    for (event, topic) in t.events().await {
        if topic == "issue.comment.created" {
            while !t.deliver(event).await.unwrap() {}
        }
    }
    let first = t.read(&t.bob, None).await.unwrap();
    assert_eq!(first["entries"][0]["events"].as_array().unwrap().len(), 100);
    let cursor = first["nextCursor"].as_str().unwrap().to_owned();
    let second = t.read(&t.bob, Some(&cursor)).await.unwrap();
    assert_eq!(second["entries"][0]["events"].as_array().unwrap().len(), 3);
    assert_eq!(second["nextCursor"], Value::Null);
    let ids: HashSet<String> = [&first, &second]
        .iter()
        .flat_map(|page| page["entries"][0]["events"].as_array().unwrap().clone())
        .map(|e| e["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids.len(), 103);
    assert!(t.read(&t.f.actor, Some(&cursor)).await.is_err());
}

#[tokio::test]
async fn inbox_at01_duplicate_out_of_order_delivery_groups_a_subscribed_mention_once() {
    let _guard = exclusive().await;
    let t = setup().await;
    inbox::activate(&t.f.database).await.unwrap();
    t.subscribe(true).await;
    t.comment(true, "First ").await;
    t.comment(false, "Second ").await;
    t.edit(json!({"title":"Newest snapshot"})).await;
    let committed: Vec<Uuid> = t
        .events()
        .await
        .into_iter()
        .filter(|(_, topic)| topic != "issue.subscription.changed")
        .map(|(id, _)| id)
        .collect();
    for event in committed.iter().rev() {
        while !t.deliver(*event).await.unwrap() {}
    }
    let duplicates = committed
        .iter()
        .flat_map(|event| [t.deliver(*event), t.deliver(*event)]);
    for result in futures_util::future::join_all(duplicates).await {
        result.unwrap();
    }
    let entries = t.entries(&t.bob).await;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["issue"]["title"], "Newest snapshot");
    let prefix: String = sqlx::query_scalar("SELECT identifier FROM teams WHERE id=$1")
        .bind(t.team)
        .fetch_one(&t.f.pool)
        .await
        .unwrap();
    assert_eq!(entries[0]["issue"]["identifier"], format!("{prefix}-1"));
    assert_eq!(Inbox::kinds(&entries[0]), ["mention", "comment", "update"]);
    let events = entries[0]["events"].as_array().unwrap();
    let ids: HashSet<&str> = events.iter().map(|e| e["id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), 3);
    let times: Vec<&str> = events
        .iter()
        .map(|e| e["createdAt"].as_str().unwrap())
        .collect();
    let mut sorted = times.clone();
    sorted.sort();
    assert_eq!(times, sorted);
    assert!(t.entries(&t.f.actor).await.is_empty());
    t.drain().await;
    assert_eq!(t.entries(&t.bob).await, entries);
}

#[tokio::test]
async fn inbox_at02_revoked_private_team_access_before_delivery_creates_no_activity() {
    let _guard = exclusive().await;
    let t = setup().await;
    inbox::activate(&t.f.database).await.unwrap();
    sqlx::query("UPDATE teams SET visibility='private' WHERE id=$1")
        .bind(t.team)
        .execute(&t.f.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO team_members(id,workspace_id,team_id,user_id) VALUES($1,$2,$3,$4)")
        .bind(Uuid::new_v4())
        .bind(&t.f.actor.workspace_id)
        .bind(t.team)
        .bind(&t.bob.user_id)
        .execute(&t.f.pool)
        .await
        .unwrap();
    t.subscribe(true).await;
    t.comment(true, "PRIVATE-UPDATE ").await;
    sqlx::query("DELETE FROM team_members WHERE team_id=$1 AND user_id=$2")
        .bind(t.team)
        .bind(&t.bob.user_id)
        .execute(&t.f.pool)
        .await
        .unwrap();
    t.drain().await;
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM inbox_activity WHERE user_id=$1")
        .bind(&t.bob.user_id)
        .fetch_one(&t.f.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
    assert!(t.entries(&t.bob).await.is_empty());
}

#[tokio::test]
async fn inbox_previous_delivery_is_hidden_after_deletion_access_loss_and_membership_removal() {
    let _guard = exclusive().await;
    let t = setup().await;
    inbox::activate(&t.f.database).await.unwrap();
    let comment = t.comment(true, "PRIVATE-BODY ").await;
    t.drain().await;
    assert!(
        t.read(&t.bob, None)
            .await
            .unwrap()
            .to_string()
            .contains("PRIVATE-BODY")
    );
    let delete = json!({"action":"delete","commandKey":Uuid::new_v4(),"teamId":t.team,"issueId":t.issue["id"],"commentId":comment,"expectedVersion":0});
    issues::comment(
        &t.f.database,
        &t.f.actor,
        &CommentCommand::parse(delete).unwrap(),
    )
    .await
    .unwrap();
    assert!(
        !t.read(&t.bob, None)
            .await
            .unwrap()
            .to_string()
            .contains("PRIVATE-BODY")
    );
    sqlx::query("UPDATE teams SET visibility='private' WHERE id=$1")
        .bind(t.team)
        .execute(&t.f.pool)
        .await
        .unwrap();
    assert!(t.entries(&t.bob).await.is_empty());
    sqlx::query("DELETE FROM member WHERE organization_id=$1 AND user_id=$2")
        .bind(&t.f.actor.workspace_id)
        .bind(&t.bob.user_id)
        .execute(&t.f.pool)
        .await
        .unwrap();
    assert!(t.read(&t.bob, None).await.is_err());
}

#[tokio::test]
async fn inbox_unsubscribe_suppresses_updates_while_mentions_and_assignments_remain() {
    let _guard = exclusive().await;
    let t = setup().await;
    inbox::activate(&t.f.database).await.unwrap();
    t.subscribe(true).await;
    t.subscribe(false).await;
    t.comment(false, "Please review ").await;
    t.comment(true, "Please review ").await;
    t.edit(json!({"assignee":t.bob.user_id})).await;
    t.drain().await;
    assert_eq!(
        Inbox::kinds(&t.entries(&t.bob).await[0]),
        ["mention", "assignment"]
    );
}

#[tokio::test]
async fn inbox_failed_fanout_rolls_back_recipients_and_receipt_then_retries_once() {
    let _guard = exclusive().await;
    let t = setup().await;
    inbox::activate(&t.f.database).await.unwrap();
    t.comment(true, "Please review ").await;
    let (event, _) = t
        .events()
        .await
        .into_iter()
        .find(|(_, topic)| topic == "issue.comment.mentioned")
        .unwrap();
    for statement in [
        "DROP TRIGGER IF EXISTS rust_inbox_fail_delivery ON inbox_activity",
        "CREATE OR REPLACE FUNCTION rust_inbox_fail_delivery() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'fixture fault'; END $$",
        "CREATE TRIGGER rust_inbox_fail_delivery BEFORE INSERT ON inbox_activity FOR EACH ROW EXECUTE FUNCTION rust_inbox_fail_delivery()",
    ] {
        sqlx::query(statement).execute(&t.f.pool).await.unwrap();
    }
    let failed = t.deliver(event).await;
    for statement in [
        "DROP TRIGGER rust_inbox_fail_delivery ON inbox_activity",
        "DROP FUNCTION rust_inbox_fail_delivery()",
    ] {
        sqlx::query(statement).execute(&t.f.pool).await.unwrap();
    }
    assert!(failed.is_err());
    let receipts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM inbox_deliveries WHERE event_id=$1")
            .bind(event)
            .fetch_one(&t.f.pool)
            .await
            .unwrap();
    assert_eq!(receipts, 0);
    while !t.deliver(event).await.unwrap() {}
    t.deliver(event).await.unwrap();
    assert_eq!(
        t.entries(&t.bob).await[0]["events"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
