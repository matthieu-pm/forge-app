//! Gated cycle close with atomic canonical carryover, ported from the source's
//! `cycle-rollover.ts`. The closure, frozen membership, moved issues, receipt,
//! audit and outbox commit on one job checkpoint transaction.
use crate::{
    Database, StoreError,
    jobs::{
        Code, Enqueue, Error, JobStore, Lease,
        runner::{self, Handler, RunError},
    },
};
use chrono::{DateTime, Utc};
use forge_core::{
    cycles::{self as calendar, Settings},
    features::ProductFeature,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use uuid::Uuid;

pub const KIND: &str = "cycle-rollover-v1";

fn failed<E>(_: E) -> Error {
    Code::JobFailed.into()
}
fn enabled(db: &Database, workspace: &str) -> bool {
    db.feature_enabled(ProductFeature::CycleRollover, workspace)
}

/// Enrolls enabled-cycle teams and enqueues one close job per ended cycle.
pub async fn dispatch(db: &Database, store: &JobStore) -> Result<u64, StoreError> {
    let workspaces = db
        .feature_workspaces(ProductFeature::CycleRollover)
        .map_err(|_| Error::from(Code::JobFailed))?;
    if workspaces.is_empty() {
        return Ok(0);
    }
    let mut tx = db.begin().await?;
    tx.prepare().await?;
    sqlx::query("INSERT INTO cycle_rollover_teams(workspace_id,team_id) SELECT t.workspace_id,t.id FROM teams t JOIN product_state p ON p.workspace_id=t.workspace_id AND p.owner_id='workspace' AND p.key='forge:team-cycles:v1:'||t.id::text WHERE t.workspace_id=ANY($1::text[]) AND (p.encoded_value::jsonb #>> '{}')::jsonb->>'enabled'='true' ON CONFLICT DO NOTHING")
        .bind(&workspaces)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let due: Vec<(Uuid, String, Uuid, DateTime<Utc>)> = sqlx::query_as("SELECT c.id,c.workspace_id,c.team_id,((c.end_date::date+1)::timestamp AT TIME ZONE c.timezone) AS due FROM issue_cycles c JOIN cycle_rollover_teams e ON e.team_id=c.team_id AND e.workspace_id=c.workspace_id WHERE c.workspace_id=ANY($1::text[]) AND ((c.end_date::date+1)::timestamp AT TIME ZONE c.timezone)>e.enabled_at AND c.end_date < (clock_timestamp() AT TIME ZONE c.timezone)::date::text AND NOT EXISTS(SELECT 1 FROM cycle_closures x WHERE x.cycle_id=c.id) AND NOT EXISTS(SELECT 1 FROM background_jobs j WHERE j.kind=$2 AND j.scope=c.team_id::text AND j.identity=c.id::text) ORDER BY c.end_date,c.team_id,c.id LIMIT 100")
        .bind(&workspaces)
        .bind(KIND)
        .fetch_all(db.pool())
        .await?;
    for (cycle, workspace, team, due) in &due {
        store
            .enqueue(&Enqueue {
                kind: KIND.into(),
                scope: team.to_string(),
                identity: cycle.to_string(),
                input: json!({"workspaceId": workspace, "teamId": team, "cycleId": cycle}),
                scheduled_at: *due,
                max_attempts: 5,
            })
            .await?;
    }
    Ok(due.len() as u64)
}

struct Input {
    workspace: String,
    team: Uuid,
    cycle: Uuid,
}
fn input(value: &Value) -> Option<Input> {
    let object = value.as_object().filter(|o| o.len() == 3)?;
    let uuid = |key: &str| {
        object
            .get(key)?
            .as_str()
            .filter(|s| s.len() == 36)?
            .parse()
            .ok()
    };
    let workspace = object
        .get("workspaceId")?
        .as_str()
        .filter(|w| (1..=200).contains(&w.encode_utf16().count()))?;
    Some(Input {
        workspace: workspace.into(),
        team: uuid("teamId")?,
        cycle: uuid("cycleId")?,
    })
}

#[derive(sqlx::FromRow)]
struct Closing {
    end_date: String,
    timezone: String,
    now: DateTime<Utc>,
    today: String,
    eligible: bool,
}

const UNFINISHED: &str = "s.status_group NOT IN ('completed','canceled','duplicate')";

async fn close(db: &Database, tx: &mut PgConnection, input: &Input) -> Result<Value, RunError> {
    let (workspace, team, cycle_id) = (&input.workspace, input.team, input.cycle);
    if !enabled(db, workspace) {
        return Err(RunError::Deferred);
    }
    let locked: Option<String> =
        sqlx::query_scalar("SELECT id FROM organization WHERE id=$1 FOR NO KEY UPDATE")
            .bind(workspace)
            .fetch_optional(&mut *tx)
            .await
            .map_err(failed)?;
    if locked.is_none() {
        return Ok(json!({"state":"gone"}));
    }
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended($1,4040)),forge_lock_issue_graph($1)",
    )
    .bind(workspace)
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,4055))")
        .bind(team.to_string())
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    let cycle: Option<Closing> = sqlx::query_as("SELECT c.end_date,c.timezone,clock_timestamp() AS now,(clock_timestamp() AT TIME ZONE c.timezone)::date::text AS today,((c.end_date::date+1)::timestamp AT TIME ZONE c.timezone)>e.enabled_at AS eligible FROM issue_cycles c JOIN cycle_rollover_teams e ON e.team_id=c.team_id AND e.workspace_id=c.workspace_id WHERE c.id=$1 AND c.workspace_id=$2 AND c.team_id=$3")
        .bind(cycle_id)
        .bind(workspace)
        .bind(team)
        .fetch_optional(&mut *tx)
        .await
        .map_err(failed)?;
    let Some(cycle) = cycle else {
        return Ok(json!({"state":"gone"}));
    };
    let closed: Option<Uuid> =
        sqlx::query_scalar("SELECT cycle_id FROM cycle_closures WHERE cycle_id=$1")
            .bind(cycle_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(failed)?;
    if closed.is_some() {
        return Ok(json!({"state":"closed"}));
    }
    if !cycle.eligible {
        return Ok(json!({"state":"excluded"}));
    }
    if cycle.end_date >= cycle.today {
        return Err(RunError::Deferred);
    }
    let config: Option<Option<String>> = sqlx::query_scalar("SELECT encoded_value FROM product_state WHERE workspace_id=$1 AND owner_id='workspace' AND key=$2 FOR SHARE")
        .bind(workspace)
        .bind(format!("forge:team-cycles:v1:{team}"))
        .fetch_optional(&mut *tx)
        .await
        .map_err(failed)?;
    let Some(encoded) = config.flatten().filter(|e| !e.is_empty()) else {
        return Err(RunError::Deferred);
    };
    let raw: String = serde_json::from_str(&encoded).map_err(failed)?;
    let settings = Settings::parse(serde_json::from_str(&raw).map_err(failed)?)
        .map_err(failed)?
        .into_value();
    if settings["enabled"] != true {
        return Err(RunError::Deferred);
    }
    // Lock the latest canonical rows before snapshotting membership.
    sqlx::query("SELECT id FROM issues WHERE workspace_id=$1 AND team_id=$2 AND cycle_id=$3 AND archived_at IS NULL AND deleted_at IS NULL ORDER BY id FOR UPDATE")
        .bind(workspace)
        .bind(team)
        .bind(cycle_id)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    let unfinished: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM issues i JOIN issue_statuses s ON s.workspace_id=i.workspace_id AND s.team_id=i.team_id AND s.id=i.status_id WHERE i.workspace_id=$1 AND i.team_id=$2 AND i.cycle_id=$3 AND i.archived_at IS NULL AND i.deleted_at IS NULL AND {UNFINISHED}"))
        .bind(workspace)
        .bind(team)
        .bind(cycle_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(failed)?;
    let carryover = settings["carryover"].as_bool().unwrap_or(true);
    let mut target: Option<Uuid> = None;
    if carryover && unfinished > 0 {
        target = sqlx::query_scalar("SELECT id FROM issue_cycles c WHERE workspace_id=$1 AND team_id=$2 AND start_date>$3 AND end_date >= (clock_timestamp() AT TIME ZONE c.timezone)::date::text AND NOT EXISTS(SELECT 1 FROM cycle_closures x WHERE x.cycle_id=c.id) ORDER BY start_date LIMIT 1")
            .bind(workspace)
            .bind(team)
            .bind(&cycle.end_date)
            .fetch_optional(&mut *tx)
            .await
            .map_err(failed)?;
        if target.is_none() {
            let latest: String = sqlx::query_scalar(
                "SELECT end_date FROM issue_cycles WHERE team_id=$1 ORDER BY start_date DESC LIMIT 1",
            )
            .bind(team)
            .fetch_one(&mut *tx)
            .await
            .map_err(failed)?;
            let timezone = settings["timezone"]
                .as_str()
                .unwrap_or(&cycle.timezone)
                .to_owned();
            let number = |key: &str| settings[key].as_i64().ok_or(failed(()));
            let start_day = u32::try_from(number("startDay")?).map_err(failed)?;
            let today = calendar::today(&timezone, cycle.now).map_err(failed)?;
            let mut start = calendar::next_date(
                &calendar::add_days(&latest, number("cooldown")? * 7 + 1).map_err(failed)?,
                start_day,
                false,
            )
            .map_err(failed)?;
            if start <= today {
                start = calendar::next_date(&today, start_day, true).map_err(failed)?;
            }
            let end = calendar::add_days(&start, number("duration")? * 7 - 1).map_err(failed)?;
            target = Some(sqlx::query_scalar("INSERT INTO issue_cycles(workspace_id,team_id,start_date,end_date,timezone) VALUES($1,$2,$3,$4,$5) RETURNING id")
                .bind(workspace)
                .bind(team)
                .bind(&start)
                .bind(end)
                .bind(&timezone)
                .fetch_one(&mut *tx)
                .await
                .map_err(failed)?);
        }
    }
    sqlx::query("INSERT INTO cycle_closures(workspace_id,team_id,cycle_id,target_cycle_id,carryover,closed_at) VALUES($1,$2,$3,$4,$5,clock_timestamp())")
        .bind(workspace)
        .bind(team)
        .bind(cycle_id)
        .bind(target)
        .bind(carryover)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    sqlx::query(&format!("INSERT INTO cycle_membership_history(workspace_id,team_id,cycle_id,issue_id,issue_revision,status_group,carried) SELECT i.workspace_id,i.team_id,i.cycle_id,i.id,i.revision,s.status_group,$4::uuid IS NOT NULL AND {UNFINISHED} FROM issues i JOIN issue_statuses s ON s.workspace_id=i.workspace_id AND s.team_id=i.team_id AND s.id=i.status_id WHERE i.workspace_id=$1 AND i.team_id=$2 AND i.cycle_id=$3 AND i.archived_at IS NULL AND i.deleted_at IS NULL"))
        .bind(workspace)
        .bind(team)
        .bind(cycle_id)
        .bind(target)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    let (sla_enabled, identity) = db.sla_gate(workspace);
    sqlx::query("SELECT set_config('forge.sla.workspace',$1,true),set_config('forge.sla.enabled',$2,true),set_config('forge.sla.identity',$3,true)")
        .bind(workspace)
        .bind(if sla_enabled { "on" } else { "off" })
        .bind(identity)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    let moved: Vec<Uuid> = sqlx::query_scalar("UPDATE issues i SET cycle_id=$4::uuid,properties=jsonb_set(i.properties,'{cycle}',to_jsonb($4::text),true) FROM cycle_membership_history h WHERE h.cycle_id=$3 AND h.carried AND h.issue_id=i.id AND i.workspace_id=$1 AND i.team_id=$2 AND i.cycle_id=$3 AND i.revision=h.issue_revision RETURNING i.id")
        .bind(workspace)
        .bind(team)
        .bind(cycle_id)
        .bind(target)
        .fetch_all(&mut *tx)
        .await
        .map_err(failed)?;
    if moved.len() as i64 != if target.is_some() { unfinished } else { 0 } {
        return Err(Error::from(Code::JobFailed).into());
    }
    let command = Uuid::new_v4();
    let canonical =
        json!({"workspaceId": workspace, "teamId": team, "cycleId": cycle_id}).to_string();
    let hash = format!("{:x}", Sha256::digest(canonical.as_bytes()));
    let response =
        json!({"cycleId": cycle_id, "targetCycleId": target, "carried": moved.len()}).to_string();
    sqlx::query("INSERT INTO command_receipts(id,workspace_id,user_id,principal,operation,command_key,input_hash,response_body,response_status,resource_type,resource_id,completed_at) VALUES($1,$2,'system:cycle-rollover','system:cycle-rollover','cycles.close@1',$3,$4,$5,200,'cycle',$3,clock_timestamp())")
        .bind(command)
        .bind(workspace)
        .bind(cycle_id.to_string())
        .bind(hash)
        .bind(response)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    sqlx::query("INSERT INTO command_audit_events(workspace_id,command_id,actor_user_id,operation,resource_type,resource_id) VALUES($1,$2,'system:cycle-rollover','cycles.close@1','cycle',$3)")
        .bind(workspace)
        .bind(command)
        .bind(cycle_id.to_string())
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    sqlx::query("INSERT INTO command_outbox_events(workspace_id,command_id,ordinal,topic,payload,created_at) SELECT $1,$2,(row_number() OVER(ORDER BY issue_id)-1)::int,'issue.cycle.carried',jsonb_build_object('issueId',issue_id,'teamId',team_id,'history',jsonb_build_object('version',1,'origin','system','actor',jsonb_build_object('userId','system:cycle-rollover','name','Forge cycles','kind','system'),'changes',jsonb_build_array(jsonb_build_object('field','cycle','from',$3::text,'to',$4::text)))),clock_timestamp() FROM cycle_membership_history WHERE cycle_id=$3::uuid AND carried")
        .bind(workspace)
        .bind(command)
        .bind(cycle_id.to_string())
        .bind(target.map(|t| t.to_string()))
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    Ok(json!({"state":"closed","carried":moved.len()}))
}

pub struct Rollover {
    db: Database,
}
impl Rollover {
    pub fn new(db: Database) -> Self {
        Self { db }
    }
}
#[async_trait::async_trait]
impl Handler for Rollover {
    async fn run(&self, store: &JobStore, lease: &Lease) -> Result<(), RunError> {
        let input = input(&lease.input).ok_or(Error::permanent(Code::InvalidInput))?;
        if !enabled(&self.db, &input.workspace) {
            return Err(RunError::Deferred);
        }
        let db = self.db.clone();
        store
            .sql_step_control::<RunError, _>(lease, "close", move |tx| {
                Box::pin(async move { close(&db, tx, &input).await })
            })
            .await?;
        Ok(())
    }
}

/// Dispatches, then runs up to twenty rollover jobs.
pub async fn run(db: &Database, store: &JobStore) -> Result<Value, StoreError> {
    let dispatched = dispatch(db, store).await?;
    let handler = Rollover::new(db.clone());
    let mut results = vec![];
    for _ in 0..20 {
        let result = runner::run_next(store, KIND, &handler, None).await?;
        if result["state"] == "idle" {
            break;
        }
        results.push(result);
    }
    Ok(json!({"dispatched":dispatched,"results":results}))
}
