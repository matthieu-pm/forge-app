use crate::{
    documents::{Payload, document_context as context},
    issues::IssueHttpError,
    state::AppState,
};
use axum::{Json, extract::State, http::HeaderMap};
use forge_core::features::{FeatureMode, FeatureRollouts, ProductFeature};
use forge_store::{StoreError, recurring, templates};
use serde_json::{Value, json};

pub(crate) async fn application_directory(
    State(s): State<AppState>,
    h: HeaderMap,
    p: Payload,
) -> Result<Json<Value>, IssueHttpError> {
    let (db, actor, input) = context(&s, &h, p).await?;
    let options = s
        .template_application
        .unwrap_or_else(forge_store::template_application::Options::from_env);
    Ok(Json(
        forge_store::template_application::directory(db, &actor, input, options).await?,
    ))
}
pub(crate) async fn application_references(
    State(s): State<AppState>,
    h: HeaderMap,
    p: Payload,
) -> Result<Json<Value>, IssueHttpError> {
    let (db, actor, _) = context(&s, &h, p).await?;
    let options = s
        .template_application
        .unwrap_or_else(forge_store::template_application::Options::from_env);
    Ok(Json(
        forge_store::template_application::references(db, &actor, options).await?,
    ))
}
pub(crate) async fn apply(
    State(s): State<AppState>,
    h: HeaderMap,
    p: Payload,
) -> Result<Json<Value>, IssueHttpError> {
    let (db, actor, input) = context(&s, &h, p).await?;
    let options = s
        .template_application
        .unwrap_or_else(forge_store::template_application::Options::from_env);
    Ok(Json(
        forge_store::template_application::apply(db, &actor, input, options).await?,
    ))
}

async fn dispatch(
    state: AppState,
    headers: HeaderMap,
    payload: Payload,
    recurring: bool,
    action: &str,
) -> Result<Json<Value>, IssueHttpError> {
    let (db, actor, input) = context(&state, &headers, payload).await?;
    if recurring {
        let raw = std::env::var("FORGE_FEATURE_ROLLOUTS").ok();
        let rollouts = FeatureRollouts::parse(raw.as_deref()).unwrap_or_default();
        if rollouts.mode(ProductFeature::RecurringIssues, &actor.workspace_id, false)
            != FeatureMode::Enabled
        {
            return Err(StoreError::Forbidden.into());
        }
        return Ok(Json(match action {
            "read" => recurring::load(db, &actor, input).await?,
            // Editor validation returns a message, like the source server function.
            "save" => match recurring::save(db, &actor, input).await {
                Ok(saved) => json!({"ok": true, "id": saved["id"]}),
                Err(StoreError::TemplateApplication(message)) => {
                    json!({"ok": false, "message": message})
                }
                Err(error) => return Err(error.into()),
            },
            "delete" => recurring::delete(db, &actor, input).await?,
            _ => return Err(StoreError::InvalidInput.into()),
        }));
    }
    Ok(Json(match action {
        "read" => templates::read(db, &actor, input, recurring).await?,
        "save" => templates::save(db, &actor, input, recurring).await?,
        "delete" => templates::delete(db, &actor, input, recurring).await?,
        "default" => templates::set_default(db, &actor, input).await?,
        _ => return Err(StoreError::InvalidInput.into()),
    }))
}
pub(crate) async fn read(
    State(s): State<AppState>,
    h: HeaderMap,
    p: Payload,
) -> Result<Json<Value>, IssueHttpError> {
    dispatch(s, h, p, false, "read").await
}
pub(crate) async fn save(
    State(s): State<AppState>,
    h: HeaderMap,
    p: Payload,
) -> Result<Json<Value>, IssueHttpError> {
    dispatch(s, h, p, false, "save").await
}
pub(crate) async fn delete(
    State(s): State<AppState>,
    h: HeaderMap,
    p: Payload,
) -> Result<Json<Value>, IssueHttpError> {
    dispatch(s, h, p, false, "delete").await
}
pub(crate) async fn set_default(
    State(s): State<AppState>,
    h: HeaderMap,
    p: Payload,
) -> Result<Json<Value>, IssueHttpError> {
    dispatch(s, h, p, false, "default").await
}
pub(crate) async fn recurring_read(
    State(s): State<AppState>,
    h: HeaderMap,
    p: Payload,
) -> Result<Json<Value>, IssueHttpError> {
    dispatch(s, h, p, true, "read").await
}
pub(crate) async fn recurring_save(
    State(s): State<AppState>,
    h: HeaderMap,
    p: Payload,
) -> Result<Json<Value>, IssueHttpError> {
    dispatch(s, h, p, true, "save").await
}
pub(crate) async fn recurring_delete(
    State(s): State<AppState>,
    h: HeaderMap,
    p: Payload,
) -> Result<Json<Value>, IssueHttpError> {
    dispatch(s, h, p, true, "delete").await
}
