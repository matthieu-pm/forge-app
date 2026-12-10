//! Shared inbox reads plus the inbox-delivery and cycle-rollover worker routes.
use crate::{
    auth,
    issues::{IssueHttpError, Payload, context},
    retention, sla,
    state::AppState,
};
use axum::{
    Json,
    extract::{Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use forge_store::{
    inbox,
    issues::rollover,
    jobs::{Code, Error, JobStore},
};
use serde_json::{Value, json};

fn delivery_enabled(state: &AppState) -> bool {
    state.inbox_delivery.as_ref().is_some_and(|s| s.enabled)
}

/// One page of the caller's shared inbox, bound to the active session.
pub(crate) async fn read(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Payload,
) -> Result<Response, IssueHttpError> {
    let (db, actor, input) = context(&state, &headers, payload).await?;
    let object = input.as_object().ok_or_else(auth::invalid_body)?;
    if object.keys().any(|key| key != "cursor") {
        return Err(auth::invalid_body().into());
    }
    let cursor = match object.get("cursor") {
        None => None,
        Some(Value::String(cursor)) if cursor.encode_utf16().count() <= 4096 => {
            Some(cursor.as_str())
        }
        Some(_) => return Err(auth::invalid_body().into()),
    };
    let page = inbox::query(db, &actor, cursor, delivery_enabled(&state)).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(page)).into_response())
}

fn worker_failure() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"code":"INBOX_DELIVERY_FAILED"})),
    )
        .into_response()
}

/// POST worker that delivers one outbox batch into the shared inbox.
pub(crate) async fn delivery(State(state): State<AppState>, request: Request) -> Response {
    handle_delivery(request, state.inbox_delivery.as_deref(), || async {
        let db = state.pool.as_ref().ok_or(Error::from(Code::JobFailed))?;
        inbox::run(db, 1)
            .await
            .map_err(|_| Error::from(Code::JobFailed))
    })
    .await
}

/// Authenticates before any work, then reports aggregate outcomes without job data.
pub async fn handle_delivery<F, Fut>(
    request: Request,
    settings: Option<&retention::Settings>,
    run: F,
) -> Response
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<Value, Error>>,
{
    if !retention::authorized_for(&request, settings, &Method::POST) {
        return (StatusCode::NOT_FOUND, [(header::CACHE_CONTROL, "no-store")]).into_response();
    }
    let Ok(result) = run().await else {
        return worker_failure();
    };
    let Some(outcomes) = result["outcomes"].as_array() else {
        return worker_failure();
    };
    let failed = outcomes
        .iter()
        .filter(|o| !matches!(o["state"].as_str(), Some("completed" | "deferred")))
        .count();
    let deferred = outcomes.iter().filter(|o| o["state"] == "deferred").count();
    let inactive = result["inactive"] == true;
    (
        if failed > 0 || inactive {
            StatusCode::SERVICE_UNAVAILABLE
        } else {
            StatusCode::OK
        },
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({
            "scheduled": result["scheduled"],
            "completed": outcomes.len() - failed - deferred,
            "deferred": deferred,
            "failed": failed,
            "inactive": inactive,
        })),
    )
        .into_response()
}

/// GET cron route that closes ended cycles with canonical carryover.
pub(crate) async fn cycle_rollover(State(state): State<AppState>, request: Request) -> Response {
    sla::handle_named_scheduler(
        request,
        state.cycle_rollover.as_deref(),
        "CYCLE_ROLLOVER_FAILED",
        || async {
            let db = state.pool.as_ref().ok_or(Error::from(Code::JobFailed))?;
            rollover::run(db, &JobStore::new(db.clone()))
                .await
                .map_err(|_| Error::from(Code::JobFailed))
        },
    )
    .await
}
