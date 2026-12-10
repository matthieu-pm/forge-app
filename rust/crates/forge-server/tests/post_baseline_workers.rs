//! Mirrors `cycle-scheduler.test.ts` and `inbox-worker-handler.test.ts`.
use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode},
    response::Response,
};
use forge_server::{inbox, retention::Settings, sla};
use forge_store::jobs::{Code, Error};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};

fn request(token: &str, method: Method) -> Request<Body> {
    Request::builder()
        .method(method)
        .header("authorization", format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap()
}
fn settings(secret: &str, enabled: bool) -> Settings {
    Settings {
        enabled,
        secret: secret.into(),
    }
}
async fn body(response: Response) -> Value {
    serde_json::from_slice(&to_bytes(response.into_body(), 1000).await.unwrap()).unwrap()
}

#[tokio::test]
async fn cycle_rollover_requires_an_enabled_scheduler_long_secret_and_exact_authentication() {
    let secret = "cycle-scheduler-test-secret-with-32-characters";
    let reached = AtomicBool::new(false);
    for (req, config) in [
        (request(secret, Method::GET), None),
        (request(secret, Method::GET), Some(settings(secret, false))),
        (request("wrong", Method::GET), Some(settings(secret, true))),
        (request(secret, Method::POST), Some(settings(secret, true))),
        (request("short", Method::GET), Some(settings("short", true))),
    ] {
        let response =
            sla::handle_named_scheduler(req, config.as_ref(), "CYCLE_ROLLOVER_FAILED", || async {
                reached.store(true, Ordering::SeqCst);
                Ok(json!({"dispatched":0,"results":[]}))
            })
            .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(response.headers()["cache-control"], "no-store");
    }
    assert!(!reached.load(Ordering::SeqCst));
}

#[tokio::test]
async fn cycle_rollover_reports_bounded_counts_and_treats_deferral_as_a_pause() {
    let secret = "cycle-scheduler-test-secret-with-32-characters";
    let config = settings(secret, true);
    let response = sla::handle_named_scheduler(
        request(secret, Method::GET),
        Some(&config),
        "CYCLE_ROLLOVER_FAILED",
        || async {
            Ok(json!({"dispatched":2,"results":[{"state":"completed","input":"private"},{"state":"retry"}]}))
        },
    )
    .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        body(response).await,
        json!({"dispatched":2,"processed":2,"failed":true})
    );
    let error = sla::handle_named_scheduler(
        request(secret, Method::GET),
        Some(&config),
        "CYCLE_ROLLOVER_FAILED",
        || async { Err(Error::from(Code::JobFailed)) },
    )
    .await;
    assert_eq!(body(error).await, json!({"code":"CYCLE_ROLLOVER_FAILED"}));
    let paused = sla::handle_named_scheduler(
        request(secret, Method::GET),
        Some(&config),
        "CYCLE_ROLLOVER_FAILED",
        || async { Ok(json!({"dispatched":0,"results":[{"state":"deferred"}]})) },
    )
    .await;
    assert_eq!(paused.status(), StatusCode::OK);
}

#[tokio::test]
async fn inbox_delivery_rejects_disabled_unauthenticated_and_wrong_method_requests() {
    let secret = "x".repeat(40);
    let reached = AtomicBool::new(false);
    for (req, config) in [
        (request("bad", Method::POST), settings(&secret, true)),
        (request(&secret, Method::GET), settings(&secret, true)),
        (request(&secret, Method::POST), settings(&secret, false)),
    ] {
        let response = inbox::handle_delivery(req, Some(&config), || async {
            reached.store(true, Ordering::SeqCst);
            Ok(json!({"scheduled":0,"outcomes":[]}))
        })
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
    assert!(!reached.load(Ordering::SeqCst));
}

#[tokio::test]
async fn inbox_delivery_reports_aggregate_outcomes_and_fails_inactive_or_failed_batches() {
    let secret = "x".repeat(40);
    let config = settings(&secret, true);
    for result in [
        json!({"scheduled":2,"outcomes":[{"state":"completed"},{"state":"dead"}]}),
        json!({"scheduled":0,"outcomes":[],"inactive":true}),
    ] {
        let response =
            inbox::handle_delivery(request(&secret, Method::POST), Some(&config), || async {
                Ok(result)
            })
            .await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }
    let response =
        inbox::handle_delivery(request(&secret, Method::POST), Some(&config), || async {
            Ok(json!({"scheduled":1,"outcomes":[{"state":"completed"}]}))
        })
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(
        body(response).await,
        json!({"scheduled":1,"completed":1,"deferred":0,"failed":0,"inactive":false})
    );
    let progress =
        inbox::handle_delivery(request(&secret, Method::POST), Some(&config), || async {
            Ok(json!({"scheduled":1,"outcomes":[{"state":"deferred"}]}))
        })
        .await;
    assert_eq!(progress.status(), StatusCode::OK);
    let progress = body(progress).await;
    assert_eq!(
        (
            &progress["completed"],
            &progress["deferred"],
            &progress["failed"]
        ),
        (&json!(0), &json!(1), &json!(0))
    );
    let error = inbox::handle_delivery(request(&secret, Method::POST), Some(&config), || async {
        Err(Error::from(Code::JobFailed))
    })
    .await;
    assert_eq!(error.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body(error).await, json!({"code":"INBOX_DELIVERY_FAILED"}));
}
