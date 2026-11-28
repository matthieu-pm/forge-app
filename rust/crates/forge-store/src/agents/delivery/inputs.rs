use super::*;
use forge_core::agents::runtime::IntentState;

pub(crate) async fn approval(
    tx: &mut Tx,
    thread: Uuid,
    approval_id: Uuid,
) -> Result<Option<Input>> {
    Ok(sqlx::query_as(
        r#"
        SELECT id,run_id,request_id,approved,receipt,handoff_id
        FROM forge_hosted.deliveries
        WHERE thread_id=$1 AND approval_id=$2
        "#,
    )
    .bind(thread)
    .bind(approval_id)
    .fetch_optional(&mut **tx)
    .await?)
}

pub(crate) async fn accept(
    tx: &mut Tx,
    thread: Uuid,
    run: Uuid,
    approval_id: Uuid,
    request_id: Uuid,
    approved: bool,
    event_sequence: i32,
) -> Result<Input> {
    // The same transaction owns the public approval and its canonical resolved event.
    // Prove both refer to the original managed Start before accepting a private intent.
    let permitted: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (
        SELECT 1 FROM public.agent_approvals a JOIN public.agent_events e ON e.run_id=a.run_id
        JOIN forge_hosted.deliveries s ON s.id=a.run_id AND s.approval_id IS NULL
        WHERE s.thread_id=$1 AND a.run_id=$2 AND a.id=$3
          AND a.redacted_input_summary->'details'->>'runtimeRequestId'=$4
          AND a.state=$5 AND e.thread_id=$1 AND e.source='forge' AND e.type='approval.resolved'
          AND e.source_event_id=$6 AND e.sequence=$7
    )"#,
    )
    .bind(thread)
    .bind(run)
    .bind(approval_id)
    .bind(request_id.to_string())
    .bind(if approved { "approved" } else { "denied" })
    .bind(format!("approval:{approval_id}:resolved"))
    .bind(event_sequence)
    .fetch_one(&mut **tx)
    .await?;
    if !permitted {
        return Err(StoreError::Conflict);
    }
    if let Some(old) = approval(tx, thread, approval_id).await? {
        if old.run_id == run && old.request_id == request_id && old.approved == approved {
            return Ok(old);
        }
        return Err(StoreError::Conflict);
    }
    sqlx::query("SELECT thread_id FROM forge_hosted.threads WHERE thread_id=$1 FOR UPDATE")
        .bind(thread)
        .fetch_one(&mut **tx)
        .await?;
    let count: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*)
        FROM forge_hosted.deliveries
        WHERE thread_id=$1 AND approval_id IS NOT NULL AND final_sequence IS NULL
        "#,
    )
    .bind(thread)
    .fetch_one(&mut **tx)
    .await?;
    if count >= 128 {
        return Err(StoreError::Conflict);
    }
    let deadline = deadline(tx, thread, run).await?;
    Ok(sqlx::query_as(r#"
        INSERT INTO forge_hosted.deliveries(id, thread_id, run_id, approval_id, request_id, approved,
        first_sequence, deadline_ms)
        VALUES($3,$1,$2,$3,$4,$5,$6,$7)
        RETURNING id,run_id,request_id,approved,receipt,handoff_id
    "#)
        .bind(thread)
        .bind(run)
        .bind(approval_id)
        .bind(request_id)
        .bind(approved)
        .bind(event_sequence)
        .bind(deadline)
        .fetch_one(&mut **tx).await?)
}

pub(crate) async fn pending(tx: &mut Tx, thread: Uuid) -> Result<Vec<Input>> {
    Ok(sqlx::query_as(
        r#"
        SELECT id,run_id,request_id,approved,receipt,handoff_id
        FROM forge_hosted.deliveries
        WHERE thread_id=$1 AND approval_id IS NOT NULL AND final_sequence IS NULL
        ORDER BY position
        "#,
    )
    .bind(thread)
    .fetch_all(&mut **tx)
    .await?)
}

pub(crate) async fn record_enqueue(
    tx: &mut Tx,
    lease: &Lease,
    receipt: &IntentReceipt,
) -> Result<()> {
    let saved = guard(tx, lease).await?;
    let input = approval(tx, lease.thread_id, receipt.intent_id)
        .await?
        .ok_or(StoreError::Conflict)?;
    if receipt.conversation.conversation_id != lease.thread_id
        || receipt.sequence == 0
        || receipt.sequence > 9_007_199_254_740_991
        || receipt.request_id != input.request_id
        || receipt.original_run_id != input.run_id
        || receipt.approved != input.approved
    {
        return Err(StoreError::Conflict);
    }
    if let Some(old) = &input.receipt {
        if old.sequence != receipt.sequence
            || matches!(
                old.state,
                IntentState::Activated | IntentState::Cancelled | IntentState::Expired
            ) && old.state != receipt.state
        {
            return Err(StoreError::Conflict);
        }
    } else {
        // An ambiguous POST must be reconciled before a later input is acknowledged.
        let earliest:Option<Uuid>=sqlx::query_scalar(r#"
        SELECT id
        FROM forge_hosted.deliveries
        WHERE thread_id=$1 AND approval_id IS NOT NULL AND final_sequence IS NULL AND receipt IS NULL
        ORDER BY position
        LIMIT 1
    "#)
            .bind(lease.thread_id).fetch_optional(&mut **tx).await?;
        if earliest != Some(input.id) {
            return Err(StoreError::Conflict);
        }
    }
    let closed = matches!(receipt.state, IntentState::Cancelled | IntentState::Expired);
    let invalidated = saved.stage == Stage::Activating
        && input.handoff_id.is_some()
        && saved.plan.as_ref().map(|p| p.id) == input.handoff_id
        && (closed
            || receipt.state == IntentState::Queued && receipt.handoff_id.is_none()
            || receipt.state == IntentState::Prepared
                && receipt.handoff_id.is_some()
                && receipt.handoff_id != input.handoff_id);
    sqlx::query(
        r#"
        UPDATE forge_hosted.deliveries d
        SET receipt=$3, acknowledged=(acknowledged OR $5), invalidated=(invalidated OR $4), final_sequence=CASE WHEN $5 THEN
        coalesce(final_sequence, (SELECT max(sequence)
        FROM public.agent_events
        WHERE run_id=d.run_id)) ELSE final_sequence END
        WHERE thread_id=$1 AND id=$2
        "#,
    )
    .bind(lease.thread_id)
    .bind(input.id)
    .bind(Json(receipt))
    .bind(invalidated)
    .bind(closed)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(crate) async fn activate(
    tx: &mut Tx,
    lease: &Lease,
    plan: &HandoffPlan,
    prior_state: RunState,
    prior_completed_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<Lease> {
    let current = guard(tx, lease).await?;
    if current.stage != Stage::Idle
        || current.boundary.as_ref() != Some(&plan.boundary)
        || plan.conversation != plan.boundary.conversation
        || plan.conversation.conversation_id != lease.thread_id
        || plan.anchor_intent_id != *plan.intent_ids.first().ok_or(StoreError::Conflict)?
        || plan.intent_ids.len() > 128
        || matches!(prior_state, RunState::Failed | RunState::Cancelled)
    {
        return Err(StoreError::Conflict);
    }
    let outstanding = pending(tx, lease.thread_id).await?;
    let prefix: Vec<_> = outstanding.iter().take(plan.intent_ids.len()).collect();
    if prefix
        .iter()
        .map(|i| i.id)
        .ne(plan.intent_ids.iter().copied())
    {
        return Err(StoreError::Conflict);
    }
    for (index, input) in prefix.iter().enumerate() {
        let receipt = input.receipt.as_ref().ok_or(StoreError::Conflict)?;
        if !matches!(receipt.state, IntentState::Queued | IntentState::Prepared)
            || receipt.handoff_id.is_some_and(|id| id != plan.id)
            || index > 0
                && prefix[index - 1]
                    .receipt
                    .as_ref()
                    .is_none_or(|prior| prior.sequence >= receipt.sequence)
        {
            return Err(StoreError::Conflict);
        }
    }
    let last = prefix.last().ok_or(StoreError::Conflict)?;
    if last.run_id != plan.activation_run_id
        || last
            .receipt
            .as_ref()
            .is_none_or(|r| r.sequence != plan.prefix_end_sequence)
    {
        return Err(StoreError::Conflict);
    }
    let deadline = deadline(tx, lease.thread_id, plan.activation_run_id).await?;
    sqlx::query("UPDATE forge_hosted.deliveries SET handoff_id=$2,invalidated=false WHERE thread_id=$1 AND id=ANY($3)")
        .bind(lease.thread_id).bind(plan.id).bind(&plan.intent_ids).execute(&mut **tx).await?;
    Ok(sqlx::query_as(r#"
        UPDATE forge_hosted.threads
        SET previous_delivery_id=delivery_id, delivery_id=$2, run_id=$3, epoch=epoch+1, stage='activating',
        plan=$4, admission=NULL, deadline_ms=$5, prior_state=$6, prior_completed_at=$7
        WHERE thread_id=$1
        RETURNING thread_id,delivery_id,run_id,epoch,lease_token AS token
    "#)
        .bind(lease.thread_id)
        .bind(plan.anchor_intent_id)
        .bind(plan.activation_run_id)
        .bind(Json(plan))
        .bind(deadline)
        .bind(prior_state)
        .bind(prior_completed_at)
        .fetch_one(&mut **tx).await?)
}

pub(crate) async fn invalidate(tx: &mut Tx, lease: &Lease) -> Result<Lease> {
    let current = guard(tx, lease).await?;
    if current.stage != Stage::Activating {
        return Err(StoreError::Conflict);
    }
    let plan = current.plan.ok_or(StoreError::Conflict)?;
    // Only a post-plan receipt from the native journal can establish that a
    // frozen batch was invalidated. An interrupted Activate call cannot.
    let disproved:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM forge_hosted.deliveries WHERE thread_id=$1 AND handoff_id=$2 AND invalidated)")
        .bind(lease.thread_id).bind(plan.id).fetch_one(&mut **tx).await?;
    if !disproved {
        return Err(StoreError::Conflict);
    }
    sqlx::query("UPDATE forge_hosted.deliveries SET handoff_id=NULL,invalidated=false WHERE thread_id=$1 AND handoff_id=$2")
        .bind(lease.thread_id).bind(plan.id).execute(&mut **tx).await?;
    let run = plan.boundary.delivery.run_id;
    let deadline = deadline(tx, lease.thread_id, run).await?;
    Ok(sqlx::query_as(r#"
        UPDATE forge_hosted.threads
        SET stage='idle', delivery_id=previous_delivery_id, run_id=$2, epoch=epoch+1,
        previous_delivery_id=NULL, prior_state=NULL, prior_completed_at=NULL, plan=NULL, admission=NULL,
        deadline_ms=$3
        WHERE thread_id=$1
        RETURNING thread_id,delivery_id,run_id,epoch,lease_token AS token
    "#)
        .bind(lease.thread_id).bind(run).bind(deadline).fetch_one(&mut **tx).await?)
}
