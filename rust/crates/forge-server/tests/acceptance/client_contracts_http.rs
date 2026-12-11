//! Contracts added for the retained React UI's Rust transport (milestone 4a).
use super::*;

async fn member(f: &Fixture, name: &str) -> (String, String, forge_core::actor::Actor) {
    let (_, token, cookie) = f.account().await;
    forge_store::workspaces::create(&f.database, &token, name, &Uuid::new_v4().to_string(), None)
        .await
        .unwrap();
    let actor = forge_store::authority::session_actor(&f.database, &token)
        .await
        .unwrap();
    (token, cookie, actor)
}

fn session_id(actor: &forge_core::actor::Actor) -> String {
    match &actor.authentication {
        forge_core::actor::Authentication::Session { session_id } => session_id.clone(),
        _ => panic!("session actor"),
    }
}

#[tokio::test]
async fn auth_bootstrap_reads_signed_out_unverified_workspace_less_and_active_states() {
    let f = Fixture::new().await;
    let signed_out = json!({"user":null,"session":null,"workspace":null});
    let (status, headers, body) = f
        .request("GET", "/api/workspace/auth-state", None, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, signed_out);
    assert!(
        headers["cache-control"]
            .to_str()
            .unwrap()
            .contains("no-store")
    );

    let (user, _, cookie) = f.account().await;
    let (status, _, body) = f
        .request("GET", "/api/workspace/auth-state", Some(&cookie), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["user"]["id"], user.id);
    assert_eq!(body["user"]["email"], user.email);
    assert_eq!(body["workspace"], Value::Null);
    assert_eq!(body["session"]["activeOrganizationId"], Value::Null);

    sqlx::query("UPDATE \"user\" SET email_verified=false WHERE id=$1")
        .bind(&user.id)
        .execute(&f.pool)
        .await
        .unwrap();
    let (_, _, body) = f
        .request("GET", "/api/workspace/auth-state", Some(&cookie), None)
        .await;
    assert_eq!(body, signed_out);

    let (_, cookie, actor) = member(&f, "Bootstrap workspace").await;
    // A stale active workspace falls back to the first membership and persists it.
    sqlx::query("UPDATE session SET active_organization_id=NULL WHERE id=$1")
        .bind(session_id(&actor))
        .execute(&f.pool)
        .await
        .unwrap();
    let (status, _, body) = f
        .request("GET", "/api/workspace/auth-state", Some(&cookie), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["workspace"]["id"], actor.workspace_id);
    assert_eq!(body["workspace"]["name"], "Bootstrap workspace");
    assert!(body["workspace"]["slug"].is_string());
    assert!(body["workspace"].get("logo").is_some());
    assert_eq!(body["session"]["id"], session_id(&actor));
    assert_eq!(body["session"]["activeOrganizationId"], actor.workspace_id);
    let stored: Option<String> =
        sqlx::query_scalar("SELECT active_organization_id FROM session WHERE id=$1")
            .bind(session_id(&actor))
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(stored.as_deref(), Some(actor.workspace_id.as_str()));
}

#[tokio::test]
async fn feature_snapshot_default_home_and_started_assignment_require_a_member_session() {
    let f = Fixture::new().await;
    for path in [
        "/api/workspace/features",
        "/api/workspace/default-home",
        "/api/workspace/preferences/started-assignment",
    ] {
        assert_eq!(
            f.request("GET", path, None, None).await.0,
            StatusCode::UNAUTHORIZED,
            "{path}"
        );
    }
    let (_, cookie, actor) = member(&f, "Features").await;
    let (status, _, body) = f
        .request("GET", "/api/workspace/features", Some(&cookie), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["workspaceId"], actor.workspace_id);
    assert_eq!(body["userId"], actor.user_id);
    assert_eq!(body["sessionId"], session_id(&actor));
    let features = body["features"].as_object().unwrap();
    assert_eq!(features.len(), 15);
    for key in [
        "signals",
        "reviews",
        "insights",
        "billing",
        "applications",
        "integrations",
        "personalPreferenceImport",
        "externalImport",
        "externalExport",
        "sla",
        "teamAgents",
        "agentGuidance",
        "recurringIssues",
        "scheduledUpdates",
        "threadSummaries",
    ] {
        assert!(
            ["disabled", "preview", "enabled"].contains(&features[key].as_str().unwrap()),
            "{key}"
        );
    }
    let (status, _, home) = f
        .request("GET", "/api/workspace/default-home", Some(&cookie), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(["/forge", "/inbox", "/my-issues"].contains(&home.as_str().unwrap()));
    let (status, _, started) = f
        .request(
            "GET",
            "/api/workspace/preferences/started-assignment",
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        started,
        json!(forge_store::issues::IssueOptions::from_env().assign_started)
    );
    let (status, _, refused) = f
        .request(
            "GET",
            "/api/workspace/teams/anything/thread-summaries",
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        refused["message"],
        "Resolved thread summaries is unavailable in this workspace."
    );
}

#[tokio::test]
async fn team_route_state_distinguishes_every_navigation_outcome() {
    let f = Fixture::new().await;
    let (_, _, body) = f
        .request("GET", "/api/workspace/teams/core/route-state", None, None)
        .await;
    assert_eq!(body, json!({"status":"unauthenticated"}));
    let (_, _, cookie) = f.account().await;
    let (_, _, body) = f
        .request(
            "GET",
            "/api/workspace/teams/core/route-state",
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(body, json!({"status":"no-workspace"}));
    let (_, cookie, actor) = member(&f, "Route state").await;
    let team = forge_store::teams::create(
        &f.database,
        &actor,
        &forge_core::teams::CreateTeam::parse(json!({"name":"Core Platform","identifier":"COR","icon":{"kind":"emoji","value":"🛠️","color":"#818cf8"},"timezone":"UTC"})).unwrap(),
    )
    .await
    .unwrap();
    let (status, _, body) = f
        .request(
            "GET",
            &format!(
                "/api/workspace/teams/%20{}%20/route-state",
                team.slug.to_uppercase()
            ),
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "ready");
    assert_eq!(body["team"]["id"], json!(team.id));
    let (_, _, body) = f
        .request(
            "GET",
            "/api/workspace/teams/missing/route-state",
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(body, json!({"status":"not-found"}));
}

#[tokio::test]
async fn public_status_reads_and_session_management_aliases() {
    let f = Fixture::new().await;
    let (status, _, body) = f
        .request("GET", "/api/auth/chatgpt/status", None, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"enabled":false}));
    for (alias, canonical) in [
        ("/api/docs", "/api/v1/docs"),
        ("/api/openapi.json", "/api/v1/openapi.json"),
    ] {
        let response = f
            .app
            .clone()
            .oneshot(Request::get(alias).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let expected = f
            .app
            .clone()
            .oneshot(Request::get(canonical).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{alias}");
        assert_eq!(
            response.into_body().collect().await.unwrap().to_bytes(),
            expected.into_body().collect().await.unwrap().to_bytes()
        );
    }

    let (user, token, cookie) = f.account().await;
    let other = Uuid::new_v4().to_string();
    accounts::create_session(&f.database, &user.id, &other, true, None)
        .await
        .unwrap();
    let (status, _, body) = f
        .request(
            "POST",
            "/api/auth/revoke-other-sessions",
            Some(&cookie),
            Some(json!({})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({"status":true}));
    let remaining: Vec<String> = sqlx::query_scalar("SELECT token FROM session WHERE user_id=$1")
        .bind(&user.id)
        .fetch_all(&f.pool)
        .await
        .unwrap();
    assert_eq!(remaining, vec![token]);
    assert_eq!(
        f.request(
            "POST",
            "/api/auth/revoke-other-sessions",
            None,
            Some(json!({}))
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn promoted_desktop_release_is_public_and_ordered() {
    let f = Fixture::new().await;
    let version = format!("9.{}.0", rand_version());
    let release: Uuid = sqlx::query_scalar(
        "INSERT INTO desktop_releases(version,state,release_notes,promoted_at) VALUES($1,'draft','Notes',now()) RETURNING id",
    )
    .bind(&version)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    for (architecture, kind) in [("x64", "zip"), ("arm64", "zip"), ("arm64", "dmg")] {
        sqlx::query("INSERT INTO desktop_release_artifacts(release_id,platform,architecture,kind,object_key,public_url,sha256,size_bytes) VALUES($1,'darwin',$2,$3,$4,$5,$6,42)")
            .bind(release)
            .bind(architecture)
            .bind(kind)
            .bind(format!("{version}/{architecture}.{kind}"))
            .bind(format!("https://downloads.example.test/{version}/{architecture}.{kind}"))
            .bind("c".repeat(64))
            .execute(&f.pool)
            .await
            .unwrap();
    }
    let promoted: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM desktop_releases WHERE state='promoted'")
            .fetch_optional(&f.pool)
            .await
            .unwrap();
    if promoted.is_none() {
        let (status, _, body) = f
            .request("GET", "/api/desktop/releases/promoted", None, None)
            .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, Value::Null);
        sqlx::query("UPDATE desktop_releases SET state='promoted' WHERE id=$1")
            .bind(release)
            .execute(&f.pool)
            .await
            .unwrap();
        let (status, _, body) = f
            .request("GET", "/api/desktop/releases/promoted", None, None)
            .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["id"], json!(release));
        assert_eq!(body["version"], version);
        assert_eq!(body["releaseNotes"], "Notes");
        assert!(body["promotedAt"].as_str().unwrap().ends_with('Z'));
        let order: Vec<(String, String)> = body["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| {
                assert_eq!(a["sizeBytes"], 42);
                assert_eq!(a["sha256"], "c".repeat(64));
                (
                    a["architecture"].as_str().unwrap().into(),
                    a["kind"].as_str().unwrap().into(),
                )
            })
            .collect();
        assert_eq!(
            order,
            vec![
                ("arm64".into(), "dmg".into()),
                ("arm64".into(), "zip".into()),
                ("x64".into(), "zip".into())
            ]
        );
    }
    sqlx::query("DELETE FROM desktop_releases WHERE id=$1")
        .bind(release)
        .execute(&f.pool)
        .await
        .unwrap();
}

fn rand_version() -> u32 {
    Uuid::new_v4().as_u128() as u32 % 1_000_000
}

#[tokio::test]
async fn custom_emojis_follow_member_ownership_and_unique_names() {
    let f = Fixture::new().await;
    let (_, cookie, _) = member(&f, "Emoji workspace").await;
    let png = "data:image/png;base64,iVBORw0KGgoAAAA=";
    let (status, _, list) = f
        .request("GET", "/api/workspace/emojis", Some(&cookie), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list, json!([]));
    let (status, _, list) = f
        .request(
            "POST",
            "/api/workspace/emojis",
            Some(&cookie),
            Some(json!({"name":" Party ","image":png})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let emoji = &list[0];
    assert_eq!(emoji["name"], "party");
    assert_eq!(emoji["sourceName"], "Test account");
    assert_eq!(emoji["canRemove"], true);
    assert_eq!(
        emoji["value"],
        forge_core::emojis::value(emoji["id"].as_str().unwrap())
    );
    let (status, _, duplicate) = f
        .request(
            "POST",
            "/api/workspace/emojis",
            Some(&cookie),
            Some(json!({"name":"party","image":png})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        duplicate["message"],
        "An emoji with this name already exists."
    );
    assert_eq!(
        f.request(
            "POST",
            "/api/workspace/emojis",
            Some(&cookie),
            Some(json!({"name":"jpeg","image":"data:image/jpeg;base64,AAAA"})),
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let (status, _, list) = f
        .request(
            "POST",
            "/api/workspace/emojis/remove",
            Some(&cookie),
            Some(json!({"id":emoji["id"]})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list, json!([]));
    let (status, _, again) = f
        .request(
            "POST",
            "/api/workspace/emojis/remove",
            Some(&cookie),
            Some(json!({"id":emoji["id"]})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        again["message"]
            .as_str()
            .unwrap()
            .starts_with("This emoji could not be removed.")
    );
}

#[tokio::test]
async fn issue_detail_files_and_import_preview_context_use_bound_sessions() {
    let f = Fixture::new().await;
    let (_, cookie, actor) = member(&f, "Issue files").await;
    let team = forge_store::teams::create(
        &f.database,
        &actor,
        &forge_core::teams::CreateTeam::parse(json!({"name":"Files","identifier":"FIL","icon":{"kind":"emoji","value":"🛠️","color":"#818cf8"},"timezone":"UTC"})).unwrap(),
    )
    .await
    .unwrap();
    let bind = |mut value: Value| {
        value["workspaceId"] = json!(actor.workspace_id);
        value["sessionId"] = json!(session_id(&actor));
        value
    };
    let mut draft = forge_core::issues::blank("todo");
    draft["title"] = json!("Attachments");
    let (status, _, created) = f
        .request(
            "POST",
            "/api/workspace/issues",
            Some(&cookie),
            Some(bind(
                json!({"teamId":team.id,"commandKey":Uuid::new_v4(),"draft":draft}),
            )),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let issue = created["issue"]["id"].clone();

    let (status, _, detail) = f
        .request(
            "POST",
            "/api/workspace/issues/detail",
            Some(&cookie),
            Some(bind(json!({"id":issue}))),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail.as_array().unwrap().len(), 1);
    assert_eq!(detail[0]["issue"]["id"], issue);
    let (_, _, missing) = f
        .request(
            "POST",
            "/api/workspace/issues/detail",
            Some(&cookie),
            Some(bind(json!({"id":Uuid::new_v4()}))),
        )
        .await;
    assert_eq!(missing, json!([]));
    let mut wrong = bind(json!({"id":issue}));
    wrong["sessionId"] = json!("another-session");
    assert_eq!(
        f.request(
            "POST",
            "/api/workspace/issues/detail",
            Some(&cookie),
            Some(wrong)
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    let file = Uuid::new_v4();
    let checksum = "a".repeat(64);
    let storage = format!("files/{file}");
    sqlx::query("INSERT INTO file_upload_intents(id,workspace_id,user_id,command_key,input_hash,target,name,content_type,size_bytes,checksum,storage_reference,state,expires_at,result) VALUES($1,$2,$3,$4,$5,$6,'hello.txt','text/plain',5,$7,$8,'ready',now()+interval '1 day',$9)")
        .bind(file).bind(&actor.workspace_id).bind(&actor.user_id).bind(Uuid::new_v4()).bind("b".repeat(64)).bind(json!({"kind":"issue","id":issue})).bind(&checksum).bind(&storage).bind(json!({"checksum":checksum,"sizeBytes":5,"contentType":"text/plain"})).execute(&f.pool).await.unwrap();
    sqlx::query("INSERT INTO resource_files(id,workspace_id,created_by_user_id,issue_id,attachment_state,name,content_type,size_bytes,checksum,storage_reference) VALUES($1,$2,$3,$4::uuid,'unbound','hello.txt','text/plain',5,$5,$6)").bind(file).bind(&actor.workspace_id).bind(&actor.user_id).bind(issue.as_str().unwrap()).bind(&checksum).bind(&storage).execute(&f.pool).await.unwrap();
    let attach = bind(
        json!({"commandKey":Uuid::new_v4(),"teamId":team.id,"issueId":issue,"action":"attach","fileIds":[file]}),
    );
    let (status, _, attached) = f
        .request(
            "POST",
            "/api/workspace/issues/files",
            Some(&cookie),
            Some(attach.clone()),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{attached}");
    assert_eq!(attached["status"], "saved");
    assert_eq!(attached["replayed"], false);
    assert_eq!(
        attached["records"][0]["issue"]["attachments"][0]["fileId"],
        json!(file)
    );
    assert_eq!(
        attached["records"][0]["issue"]["attachments"][0]["data"],
        ""
    );
    let (_, _, replayed) = f
        .request(
            "POST",
            "/api/workspace/issues/files",
            Some(&cookie),
            Some(attach),
        )
        .await;
    assert_eq!(replayed["replayed"], true);
    let (_, _, rejected) = f
        .request(
            "POST",
            "/api/workspace/issues/files",
            Some(&cookie),
            Some(bind(json!({"commandKey":Uuid::new_v4(),"teamId":team.id,"issueId":issue,"action":"attach","fileIds":[file]}))),
        )
        .await;
    assert_eq!(rejected["status"], "rejected");
    assert_eq!(rejected["records"], json!([]));
    let (_, _, recovery) = f
        .request(
            "POST",
            "/api/workspace/issues/files",
            Some(&cookie),
            Some(bind(json!({"commandKey":Uuid::new_v4(),"teamId":team.id,"issueId":issue,"action":"attach","fileIds":[Uuid::new_v4()],"creationKey":"lost","creationIndex":0}))),
        )
        .await;
    assert_eq!(
        recovery,
        json!({"status":"rejected","message":"The pending file job changed or was discarded. Reload the issue.","records":[]})
    );
    let (status, _, detached) = f
        .request(
            "POST",
            "/api/workspace/issues/files",
            Some(&cookie),
            Some(bind(json!({"commandKey":Uuid::new_v4(),"teamId":team.id,"issueId":issue,"action":"detach","fileIds":[file]}))),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{detached}");
    assert_eq!(detached["status"], "saved");
    assert_eq!(detached["records"][0]["issue"]["attachments"], json!([]));
    let state: String =
        sqlx::query_scalar("SELECT attachment_state FROM resource_files WHERE id=$1")
            .bind(file)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(state, "detached");
    assert_eq!(
        f.request(
            "POST",
            "/api/workspace/issues/files",
            Some(&cookie),
            Some(bind(json!({"commandKey":Uuid::new_v4(),"teamId":team.id,"issueId":issue,"action":"detach","fileIds":[file,file]}))),
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );

    let (status, _, context) = f
        .request(
            "GET",
            "/api/workspace/imports/preview-context",
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{context}");
    assert_eq!(context["actorId"], actor.user_id);
    assert_eq!(context["sessionId"], session_id(&actor));
    assert_eq!(context["workspace"]["id"], actor.workspace_id);
    assert_eq!(context["workspace"]["name"], "Issue files");
    assert!(
        context["accountLabel"]
            .as_str()
            .unwrap()
            .starts_with("Test account (")
    );
    assert_eq!(
        context["teams"],
        json!([{"id":team.id,"name":"Files","visibility":"workspace"}])
    );
    let definitions = context["definitions"].as_array().unwrap();
    assert!(definitions[0]["teamId"].is_null());
    assert_eq!(definitions.len(), 2);
}

#[tokio::test]
async fn disabled_profile_edits_are_refused_rather_than_internal_errors() {
    let f = Fixture::new().await;
    let (_, cookie, actor) = member(&f, "Contracts").await;
    let (status, _, loaded) = f
        .request("GET", "/api/account/profile", Some(&cookie), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(loaded, json!({"status":"disabled"}));
    let command = json!({"commandKey":Uuid::new_v4(),"sessionId":session_id(&actor),"expectedWorkspaceId":actor.workspace_id,"expectedRevision":"2026-01-01T00:00:00.000Z","patch":{"title":"Disabled"}});
    let (status, _, refused) = f
        .request("POST", "/api/account/profile", Some(&cookie), Some(command))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["message"], "Profile editing is unavailable.");
}
