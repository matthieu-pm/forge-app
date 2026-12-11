//! Reads the retained React UI needs before it can route: auth bootstrap,
//! feature snapshots, default home, team-route state and public release data.
use crate::{
    auth::{AuthError, configuration, cookie_token},
    issues::{IssueHttpError, Payload},
    state::AppState,
};
use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use chrono::{DateTime, SecondsFormat, Utc};
use forge_core::{
    actor::{Actor, Authentication},
    features::{FeatureMode, FeatureRollouts, ProductFeature},
};
use forge_store::{
    Database, StoreError, accounts, authority,
    preferences::{self, PreferenceOptions},
    teams::{self, Selector},
};
use serde_json::{Value, json};
use uuid::Uuid;

fn iso(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn session_id(actor: &Actor) -> &str {
    match &actor.authentication {
        Authentication::Session { session_id } => session_id,
        _ => "",
    }
}

fn rollouts() -> FeatureRollouts {
    // An invalid rollout configuration disables every feature, as in the UI's server.
    FeatureRollouts::parse(std::env::var("FORGE_FEATURE_ROLLOUTS").ok().as_deref())
        .unwrap_or_default()
}

fn billing_enabled(state: &AppState) -> bool {
    state.billing.as_ref().map_or_else(
        || std::env::var("FORGE_BILLING_ENABLED").as_deref() == Ok("true"),
        |billing| billing.enabled,
    )
}

async fn session_actor<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
) -> Result<(&'a Database, Actor), AuthError> {
    let (database, auth) = configuration(state)?;
    let actor = authority::session_actor(database, &cookie_token(headers, auth)?).await?;
    Ok((database, actor))
}

/// The navigation auth state. Never fails for a missing, expired or unverified
/// session; those read as signed out, exactly like the React bootstrap expects.
pub(crate) async fn auth_state(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, AuthError> {
    let signed_out = json!({"user":null,"session":null,"workspace":null});
    let (database, auth) = configuration(&state)?;
    let Ok(token) = cookie_token(&headers, auth) else {
        return Ok(Json(signed_out));
    };
    let Some((session, user)) = accounts::session_and_user(database, &token, false, true).await?
    else {
        return Ok(Json(signed_out));
    };
    if !user.email_verified {
        return Ok(Json(signed_out));
    }
    let workspace_id = match authority::session_actor(database, &token).await {
        Ok(actor) => Some(actor.workspace_id),
        Err(StoreError::NoActiveWorkspace | StoreError::Forbidden) => None,
        Err(StoreError::Unauthenticated | StoreError::EmailNotVerified) => {
            return Ok(Json(signed_out));
        }
        Err(error) => return Err(error.into()),
    };
    let workspace: Option<Value> = match &workspace_id {
        Some(id) => sqlx::query_scalar(
            "SELECT jsonb_build_object('id',id,'name',name,'slug',slug,'logo',logo) FROM organization WHERE id=$1",
        )
        .bind(id)
        .fetch_optional(database.pool())
        .await
        .map_err(StoreError::from)?,
        None => None,
    };
    let active = workspace
        .as_ref()
        .map(|workspace| workspace["id"].clone())
        .unwrap_or_else(|| json!(session.active_organization_id));
    Ok(Json(json!({
        "user": {"id":user.id,"email":user.email,"name":user.name,"image":user.image},
        "session": {"id":session.id,"activeOrganizationId":active},
        "workspace": workspace,
    })))
}

/// The active workspace's product feature snapshot.
pub(crate) async fn features(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, AuthError> {
    let (_, actor) = session_actor(&state, &headers).await?;
    let features = rollouts().snapshot(&actor.workspace_id, billing_enabled(&state));
    Ok(Json(json!({
        "workspaceId": actor.workspace_id,
        "userId": actor.user_id,
        "sessionId": session_id(&actor),
        "features": features,
    })))
}

/// Resolves a stored home preference against the currently available homes.
pub fn default_home(preference: Option<&str>, agent: bool) -> &'static str {
    match preference {
        Some("agent") if agent => "/forge",
        Some("inbox") => "/inbox",
        Some("my-issues") => "/my-issues",
        _ if agent => "/forge",
        _ => "/inbox",
    }
}

fn agent_ui(state: &AppState) -> bool {
    let features = state.agents.as_ref().map_or_else(
        || forge_core::agents::policy::features(&std::env::vars().collect()),
        |agents| agents.features.clone(),
    );
    features["agent_ui"] == true
}

/// The route a default open lands on, from fresh preference and feature state.
pub(crate) async fn home(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, IssueHttpError> {
    let (database, actor) = session_actor(&state, &headers).await?;
    let options = PreferenceOptions::from_env(&actor);
    let preference = if options.enabled {
        preferences::read(database, &actor, "account", options).await?["values"]
            ["general.defaultHomeView"]
            .as_str()
            .map(str::to_owned)
    } else {
        None
    };
    Ok(Json(json!(default_home(
        preference.as_deref(),
        agent_ui(&state)
    ))))
}

/// Whether a protected team route can render, and why not when it cannot.
pub(crate) async fn team_route(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
) -> Result<Json<Value>, AuthError> {
    let (database, auth) = configuration(&state)?;
    let actor = match cookie_token(&headers, auth) {
        Ok(token) => authority::session_actor(database, &token).await,
        Err(_) => Err(StoreError::Unauthenticated),
    };
    let status = match actor {
        Ok(actor) => {
            let slug = forge_core::text::trim(&slug).to_lowercase();
            return Ok(Json(
                match teams::get(database, &actor, &Selector::Slug(slug)).await? {
                    Some(team) => json!({"status":"ready","team":team}),
                    None => json!({"status":"not-found"}),
                },
            ));
        }
        Err(StoreError::Unauthenticated) => "unauthenticated",
        Err(StoreError::NoActiveWorkspace) => "no-workspace",
        Err(StoreError::Forbidden) => "forbidden",
        Err(error) => return Err(error.into()),
    };
    Ok(Json(json!({"status":status})))
}

/// Resolved thread summaries stay behind their product feature ceiling.
pub(crate) async fn thread_summaries(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(_slug): Path<String>,
) -> Result<Json<Value>, AuthError> {
    session_actor(&state, &headers).await?;
    // `threadSummaries` has a disabled ceiling, so no rollout configuration can
    // enable it; the source refuses this read before any team or plan lookup.
    debug_assert_eq!(
        rollouts().mode(ProductFeature::ThreadSummaries, "any", true),
        FeatureMode::Disabled
    );
    Err(AuthError(
        axum::http::StatusCode::FORBIDDEN,
        "FORBIDDEN",
        "Resolved thread summaries is unavailable in this workspace.",
    ))
}

/// Whether ChatGPT sign-in is configured. Public; it reveals no credentials.
pub(crate) async fn chatgpt_status(State(state): State<AppState>) -> Json<Value> {
    Json(json!({"enabled": state.oauth.is_some()}))
}

/// Whether starting an issue assigns it to its starter in this deployment.
pub(crate) async fn started_assignment(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, AuthError> {
    session_actor(&state, &headers).await?;
    Ok(Json(json!(
        forge_store::issues::IssueOptions::from_env().assign_started
    )))
}

#[derive(sqlx::FromRow)]
struct PromotedRelease {
    id: Uuid,
    version: String,
    release_notes: String,
    created_at: DateTime<Utc>,
    promoted_at: Option<DateTime<Utc>>,
}

/// The promoted macOS release for the public download page, or null.
pub(crate) async fn promoted_release(
    State(state): State<AppState>,
) -> Result<Json<Value>, AuthError> {
    let (database, _) = configuration(&state)?;
    let release: Option<PromotedRelease> =
        sqlx::query_as(
            "SELECT id,version,release_notes,created_at,promoted_at FROM desktop_releases WHERE state='promoted' ORDER BY promoted_at DESC LIMIT 1",
        )
        .fetch_optional(database.pool())
        .await
        .map_err(StoreError::from)?;
    let Some(release) = release else {
        return Ok(Json(Value::Null));
    };
    let artifacts: Vec<(String, String, String, String, i64)> = sqlx::query_as(
        "SELECT architecture,kind,public_url,sha256,size_bytes FROM desktop_release_artifacts WHERE release_id=$1 ORDER BY architecture,kind",
    )
    .bind(release.id)
    .fetch_all(database.pool())
    .await
    .map_err(StoreError::from)?;
    Ok(Json(json!({
        "id": release.id,
        "version": release.version,
        "releaseNotes": release.release_notes,
        "promotedAt": iso(release.promoted_at.unwrap_or(release.created_at)),
        "artifacts": artifacts
            .into_iter()
            .map(|(architecture, kind, url, sha256, size)| json!({
                "architecture": architecture,
                "kind": kind,
                "url": url,
                "sha256": sha256,
                "sizeBytes": size,
            }))
            .collect::<Vec<_>>(),
    })))
}

/// Account, workspace, member teams and definitions for a legacy import preview.
pub(crate) async fn import_preview_context(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, IssueHttpError> {
    let (database, actor) = session_actor(&state, &headers).await?;
    let account: Option<(String, String, String)> = sqlx::query_as(
        r#"SELECT u.name,u.email,o.name FROM "user" u JOIN organization o ON o.id=$2 WHERE u.id=$1"#,
    )
    .bind(&actor.user_id)
    .bind(&actor.workspace_id)
    .fetch_optional(database.pool())
    .await
    .map_err(StoreError::from)?;
    let (name, email, workspace) = account.ok_or(StoreError::Forbidden)?;
    let directory = teams::directory(database, &actor, false).await?;
    let mut scopes = forge_store::definitions::read_all(database, &actor).await?;
    if scopes["workspaceId"] != json!(actor.workspace_id)
        || scopes["userId"] != json!(actor.user_id)
        || scopes["sessionId"] != json!(session_id(&actor))
    {
        return Err(
            StoreError::Planning("The active account changed. Reload and try again.").into(),
        );
    }
    let mut definitions = scopes["snapshots"]
        .take()
        .as_array()
        .cloned()
        .unwrap_or_default();
    definitions.sort_by(|a, b| {
        let key = |v: &Value| v["teamId"].as_str().unwrap_or("").to_owned();
        key(a).cmp(&key(b))
    });
    let teams = directory["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter(|team| team["isMember"] == true)
                .map(|team| json!({"id":team["id"],"name":team["name"],"visibility":team["visibility"]}))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Ok(Json(json!({
        "actorId": actor.user_id,
        "accountLabel": if name.is_empty() { email } else { format!("{name} ({email})") },
        "sessionId": session_id(&actor),
        "workspace": {"id":actor.workspace_id,"name":workspace},
        "teams": teams,
        "definitions": definitions,
    })))
}

pub(crate) async fn list_emojis(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, IssueHttpError> {
    let (database, actor) = session_actor(&state, &headers).await?;
    Ok(Json(forge_store::emojis::list(database, &actor).await?))
}

pub(crate) async fn add_emoji(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Payload,
) -> Result<Json<Value>, IssueHttpError> {
    let Json(input) = payload.map_err(|_| crate::auth::invalid_body())?;
    let (database, actor) = session_actor(&state, &headers).await?;
    Ok(Json(
        forge_store::emojis::add(database, &actor, input).await?,
    ))
}

pub(crate) async fn remove_emoji(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Payload,
) -> Result<Json<Value>, IssueHttpError> {
    let Json(input) = payload.map_err(|_| crate::auth::invalid_body())?;
    let (database, actor) = session_actor(&state, &headers).await?;
    Ok(Json(
        forge_store::emojis::remove(database, &actor, input).await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::default_home;

    #[test]
    fn default_home_matches_the_react_resolver() {
        assert_eq!(default_home(Some("agent"), true), "/forge");
        assert_eq!(default_home(Some("agent"), false), "/inbox");
        assert_eq!(default_home(Some("inbox"), true), "/inbox");
        assert_eq!(default_home(Some("my-issues"), false), "/my-issues");
        assert_eq!(default_home(Some("unknown"), true), "/forge");
        assert_eq!(default_home(None, false), "/inbox");
    }
}
