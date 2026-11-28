use super::*;

pub(crate) async fn start(
    tx: &mut Tx,
    thread: &Thread,
    run: &Run,
    payload: StartPayload,
    deadline_ms: i64,
    event_sequence: i32,
) -> Result<()> {
    if run.thread_id != thread.id
        || run.initiated_by_user_id != thread.created_by_user_id
        || event_sequence < 1
    {
        return Err(StoreError::Conflict);
    }
    let created: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS (SELECT 1
        FROM public.agent_events
        WHERE thread_id=$1 AND run_id=$2 AND sequence=$3 AND source='forge' AND type='run.created')
        "#,
    )
    .bind(thread.id)
    .bind(run.id)
    .bind(event_sequence)
    .fetch_one(&mut **tx)
    .await?;
    if !created {
        return Err(StoreError::Conflict);
    }
    let previous: Option<Stage> =
        sqlx::query_scalar("SELECT stage FROM forge_hosted.threads WHERE thread_id=$1 FOR UPDATE")
            .bind(thread.id)
            .fetch_optional(&mut **tx)
            .await?;
    match previous {
        None => {
            let legacy: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM public.agent_runs WHERE thread_id=$1 AND id<>$2)",
            )
            .bind(thread.id)
            .bind(run.id)
            .fetch_one(&mut **tx)
            .await?;
            if legacy || thread.runtime_session_id.is_some() {
                return Err(StoreError::Conflict);
            }
            sqlx::query(
                r#"
                INSERT INTO forge_hosted.threads(thread_id,run_id,delivery_id,epoch,stage,start,deadline_ms)
                VALUES($1,$2,$2,1,'starting',$3,$4)
                "#,
            )
            .bind(thread.id)
            .bind(run.id)
            .bind(Json(&payload))
            .bind(deadline_ms)
            .execute(&mut **tx)
            .await?;
        }
        Some(Stage::Idle) => {
            let outstanding: bool = sqlx::query_scalar(
                r#"
                SELECT EXISTS(SELECT 1
                FROM forge_hosted.deliveries
                WHERE thread_id=$1
                AND (final_sequence IS NULL OR (cancel_requested AND NOT cancel_acknowledged)))
                "#,
            )
            .bind(thread.id)
            .fetch_one(&mut **tx)
            .await?;
            if outstanding {
                return Err(StoreError::Conflict);
            }
            sqlx::query(
                r#"
                UPDATE forge_hosted.threads
                SET run_id=$2, delivery_id=$2, epoch=epoch+1, stage='starting', start=$3, deadline_ms=$4,
                lease_token=NULL, lease_until=NULL, plan=NULL, admission=NULL, prior_state=NULL,
                previous_delivery_id=CASE WHEN boundary IS NOT NULL THEN delivery_id END
                WHERE thread_id=$1
                "#,
            )
            .bind(thread.id)
            .bind(run.id)
            .bind(Json(&payload))
            .bind(deadline_ms)
            .execute(&mut **tx)
            .await?;
        }
        Some(_) => return Err(StoreError::Conflict),
    }
    sqlx::query("INSERT INTO forge_hosted.deliveries(id,thread_id,run_id,first_sequence,deadline_ms) VALUES($1,$2,$1,$3,$4)")
        .bind(run.id)
        .bind(thread.id)
        .bind(event_sequence)
        .bind(deadline_ms)
        .execute(&mut **tx).await?;
    Ok(())
}

pub(crate) async fn deadline(tx: &mut Tx, thread: Uuid, run: Uuid) -> Result<i64> {
    sqlx::query_scalar("SELECT deadline_ms FROM forge_hosted.deliveries WHERE thread_id=$1 AND id=$2 AND run_id=$2 AND approval_id IS NULL")
        .bind(thread).bind(run).fetch_optional(&mut **tx).await?.ok_or(StoreError::Conflict)
}

fn lease_duration(ttl_ms: i64) -> Result<i64> {
    if (1..=300_000).contains(&ttl_ms) {
        Ok(ttl_ms)
    } else {
        Err(StoreError::InvalidInput)
    }
}

pub(crate) async fn claim(tx: &mut Tx, thread: Uuid, ttl_ms: i64) -> Result<Option<Lease>> {
    Ok(sqlx::query_as(
        r#"
        UPDATE forge_hosted.threads c
        SET lease_token=$2,lease_until=clock_timestamp()+$3::bigint*interval '1 millisecond'
        WHERE thread_id=$1 AND (lease_until IS NULL OR lease_until<=clock_timestamp())
        AND (stage<>'idle' OR EXISTS(SELECT 1
        FROM forge_hosted.deliveries d
        WHERE d.thread_id=c.thread_id
        AND (d.final_sequence IS NULL OR (d.cancel_requested AND NOT d.cancel_acknowledged))))
        RETURNING thread_id,delivery_id,run_id,epoch,lease_token AS token
        "#,
    )
    .bind(thread)
    .bind(Uuid::new_v4())
    .bind(lease_duration(ttl_ms)?)
    .fetch_optional(&mut **tx)
    .await?)
}

pub(crate) async fn guard(tx: &mut Tx, lease: &Lease) -> Result<Current> {
    let current: Current = sqlx::query_as(
        r#"
        SELECT *
        FROM forge_hosted.threads
        WHERE thread_id=$1
        AND lease_token=$2
        AND lease_until>clock_timestamp()
        FOR UPDATE
        "#,
    )
    .bind(lease.thread_id)
    .bind(lease.token)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(StoreError::Conflict)?;
    if current.epoch != lease.epoch
        || current.run_id != lease.run_id
        || current.delivery_id != lease.delivery_id
    {
        return Err(StoreError::Conflict);
    }
    Ok(current)
}

pub(crate) async fn renew(tx: &mut Tx, lease: &Lease, ttl_ms: i64) -> Result<()> {
    affected(
        sqlx::query(
            r#"
            UPDATE forge_hosted.threads
            SET lease_until=clock_timestamp()+$6::bigint*interval '1 millisecond'
            WHERE thread_id=$1 AND epoch=$2 AND delivery_id=$3 AND run_id=$4
            AND lease_token=$5
            AND lease_until>clock_timestamp()
            "#,
        )
        .bind(lease.thread_id)
        .bind(lease.epoch)
        .bind(lease.delivery_id)
        .bind(lease.run_id)
        .bind(lease.token)
        .bind(lease_duration(ttl_ms)?)
        .execute(&mut **tx)
        .await?
        .rows_affected(),
    )
}

pub(crate) async fn release(tx: &mut Tx, lease: &Lease) -> Result<()> {
    // If a takeover already won, the old token cannot release the new owner's lease.
    sqlx::query(
        r#"
        UPDATE forge_hosted.threads
        SET lease_until=NULL,lease_token=NULL
        WHERE thread_id=$1 AND epoch=$2
        AND lease_token=$3
        "#,
    )
    .bind(lease.thread_id)
    .bind(lease.epoch)
    .bind(lease.token)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(crate) async fn admit(tx: &mut Tx, lease: &Lease, receipt: &DeliveryReceipt) -> Result<()> {
    let saved = guard(tx, lease).await?;
    if !receipt.current_delivery || receipt.run_id != lease.run_id {
        return Err(StoreError::Conflict);
    }
    match saved.stage {
        Stage::Starting if receipt.handoff_id.is_none() && receipt.stream_start_index == 0 => (),
        Stage::Activating if saved.plan.as_ref().map(|p| p.id) == receipt.handoff_id => (),
        // Recover returns a generation-only receipt. Preserve the original handoff
        // and its start offset once a matching admission has been recorded.
        Stage::Active | Stage::Draining
            if saved.admission.as_ref().is_some_and(|old| {
                old.run_id == receipt.run_id
                    && old.input_generation == receipt.input_generation
                    && receipt.handoff_id.is_none_or(|h| Some(h) == old.handoff_id)
            }) =>
        {
            return Ok(());
        }
        _ => return Err(StoreError::Conflict),
    }
    let expected_generation = saved
        .plan
        .as_ref()
        .map_or(Some(0), |p| p.conversation.generation.checked_add(1))
        .ok_or(StoreError::Conflict)?;
    if receipt.input_generation != expected_generation {
        return Err(StoreError::Conflict);
    }
    sqlx::query(
        "UPDATE forge_hosted.threads SET stage='active',admission=$2,start=NULL WHERE thread_id=$1",
    )
    .bind(lease.thread_id)
    .bind(Json(receipt))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(crate) async fn draining(tx: &mut Tx, lease: &Lease) -> Result<()> {
    let saved = guard(tx, lease).await?;
    if !matches!(saved.stage, Stage::Active | Stage::Draining) {
        return Err(StoreError::Conflict);
    }
    sqlx::query("UPDATE forge_hosted.threads SET stage='draining' WHERE thread_id=$1")
        .bind(lease.thread_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(crate) async fn park(
    tx: &mut Tx,
    lease: &Lease,
    boundary: &DrainBoundary,
    final_cursor: &str,
) -> Result<()> {
    let saved = guard(tx, lease).await?;
    if saved.stage == Stage::Parked
        && saved.boundary.as_ref() == Some(boundary)
        && saved.final_cursor.as_deref() == Some(final_cursor)
    {
        return Ok(());
    }
    let admission = saved.admission.ok_or(StoreError::Conflict)?;
    if !matches!(saved.stage, Stage::Active | Stage::Draining)
        || boundary.conversation.conversation_id != saved.thread_id
        || boundary.delivery.run_id != lease.run_id
        || boundary.delivery.input_generation != admission.input_generation
        || boundary.delivery.next_index < admission.stream_start_index
        || final_cursor.is_empty()
        || final_cursor.len() > 4096
    {
        return Err(StoreError::Conflict);
    }
    let ids = saved
        .plan
        .map_or_else(|| vec![lease.delivery_id], |p| p.intent_ids);
    let updates = sqlx::query(
        r#"
        UPDATE forge_hosted.deliveries d
        SET final_sequence=coalesce(d.final_sequence,(SELECT max(e.sequence)
        FROM public.agent_events e
        WHERE e.run_id=d.run_id))
        WHERE d.thread_id=$1 AND d.id=ANY($2)
        "#,
    )
    .bind(lease.thread_id)
    .bind(&ids)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if updates != ids.len() as u64 {
        return Err(StoreError::Conflict);
    }
    sqlx::query(
        r#"
        UPDATE forge_hosted.threads
        SET stage='parked', boundary=$2, final_cursor=$3, prior_state=NULL, prior_completed_at=NULL,
        previous_delivery_id=NULL
        WHERE thread_id=$1
        "#,
    )
    .bind(lease.thread_id)
    .bind(Json(boundary))
    .bind(final_cursor)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// A native cancellation can advance the journal after an earlier Parked frame.
/// Resume at that exact certified position without extending subscriptions which
/// already ended at the original boundary.
pub(crate) async fn redrain(tx: &mut Tx, lease: &Lease) -> Result<()> {
    let current = guard(tx, lease).await?;
    if !matches!(current.stage, Stage::Parked | Stage::Idle) {
        return Err(StoreError::Conflict);
    }
    let boundary = current.boundary.ok_or(StoreError::Conflict)?;
    if boundary.delivery.run_id != lease.run_id || current.final_cursor.is_none() {
        return Err(StoreError::Conflict);
    }
    let receipt = DeliveryReceipt {
        run_id: lease.run_id,
        input_generation: boundary.delivery.input_generation,
        stream_start_index: boundary.delivery.next_index,
        current_delivery: true,
        replayed: true,
        handoff_id: current.plan.as_ref().map(|p| p.id),
    };
    sqlx::query("UPDATE forge_hosted.threads SET stage='draining',admission=$2 WHERE thread_id=$1")
        .bind(lease.thread_id)
        .bind(Json(receipt))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(crate) async fn ack(tx: &mut Tx, lease: &Lease, boundary: &DrainBoundary) -> Result<()> {
    let saved = guard(tx, lease).await?;
    if !matches!(saved.stage, Stage::Parked | Stage::Idle)
        || saved.boundary.as_ref() != Some(boundary)
    {
        return Err(StoreError::Conflict);
    }
    if saved.stage == Stage::Idle {
        return Ok(());
    }
    let ids = saved
        .plan
        .map_or_else(|| vec![lease.delivery_id], |plan| plan.intent_ids);
    let rows = sqlx::query(
        "UPDATE forge_hosted.deliveries SET acknowledged=true WHERE thread_id=$1 AND id=ANY($2) AND final_sequence IS NOT NULL"
    )
    .bind(lease.thread_id)
    .bind(&ids)
    .execute(&mut **tx)
    .await?.rows_affected();
    if rows != ids.len() as u64 {
        return Err(StoreError::Conflict);
    }
    sqlx::query(
        "UPDATE forge_hosted.threads SET stage='idle',plan=NULL,admission=NULL WHERE thread_id=$1",
    )
    .bind(lease.thread_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Called only with a definitive native receipt that this Start did not execute.
/// Restore the last certified delivery so its queued approvals can still run.
pub(crate) async fn cancel_unadmitted(tx: &mut Tx, lease: &Lease) -> Result<()> {
    let current = guard(tx, lease).await?;
    if current.stage != Stage::Starting || current.admission.is_some() {
        return Err(StoreError::Conflict);
    }
    let previous_run = current
        .boundary
        .as_ref()
        .map_or(current.run_id, |b| b.delivery.run_id);
    let previous_deadline = deadline(tx, lease.thread_id, previous_run).await?;
    sqlx::query(
        r#"
        UPDATE forge_hosted.deliveries d
        SET acknowledged=true,cancel_acknowledged=cancel_requested,final_sequence=(SELECT max(sequence)
        FROM public.agent_events
        WHERE run_id=d.run_id)
        WHERE id=$1 AND thread_id=$2 AND approval_id IS NULL
        "#,
    )
    .bind(lease.delivery_id)
    .bind(lease.thread_id)
    .execute(&mut **tx)
    .await?;
    sqlx::query(r#"
        UPDATE forge_hosted.threads
        SET stage='idle', start=NULL, run_id=$2, deadline_ms=$3, delivery_id=coalesce(previous_delivery_id,
        delivery_id), epoch=epoch+1, previous_delivery_id=NULL, lease_token=NULL, lease_until=NULL
        WHERE thread_id=$1
    "#)
        .bind(lease.thread_id).bind(previous_run).bind(previous_deadline).execute(&mut **tx).await?;
    Ok(())
}

/// The canonical cancellation and this obligation commit together. A retry after
/// acknowledgement keeps the existing receipt, including on a historical run.
pub(crate) async fn request_cancel(tx: &mut Tx, thread: Uuid, run: Uuid) -> Result<()> {
    affected(
        sqlx::query(
            r#"
            UPDATE forge_hosted.deliveries
            SET cancel_requested=true
            WHERE thread_id=$1 AND id=$2 AND run_id=$2 AND approval_id IS NULL
            "#,
        )
        .bind(thread)
        .bind(run)
        .execute(&mut **tx)
        .await?
        .rows_affected(),
    )
}

pub(crate) async fn pending_cancellations(tx: &mut Tx, thread: Uuid) -> Result<Vec<Uuid>> {
    Ok(sqlx::query_scalar(
        r#"
        SELECT run_id
        FROM forge_hosted.deliveries
        WHERE thread_id=$1 AND cancel_requested AND NOT cancel_acknowledged
        ORDER BY position
        "#,
    )
    .bind(thread)
    .fetch_all(&mut **tx)
    .await?)
}

pub(crate) async fn record_cancelled(tx: &mut Tx, lease: &Lease, run: Uuid) -> Result<()> {
    guard(tx, lease).await?;
    affected(
        sqlx::query(
            r#"
            UPDATE forge_hosted.deliveries
            SET cancel_acknowledged=true
            WHERE thread_id=$1 AND id=$2 AND run_id=$2 AND cancel_requested
            "#,
        )
        .bind(lease.thread_id)
        .bind(run)
        .execute(&mut **tx)
        .await?
        .rows_affected(),
    )
}
