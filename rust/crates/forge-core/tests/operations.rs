//! Parity with the owning operations/observability sources, evaluated by
//! `scripts/rust-operations-reference.mjs` on a fixed case grid.
use forge_core::operations::Fault;
use forge_core::operations::{
    Env, acceptance, check, config, monitor, objectives, readiness, rehearsal, telemetry, time,
};
use serde_json::{Value, json};
use std::sync::LazyLock;

static REFERENCE: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/operations-reference.json")).unwrap()
});

fn env(value: &Value) -> Env {
    value
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
        .collect()
}
fn cases(path: &[&str]) -> &'static Vec<Value> {
    let mut value = &*REFERENCE;
    for key in path {
        value = &value[*key];
    }
    value.as_array().unwrap()
}
fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}
/// Compares numbers by value: Rust emits doubles where JavaScript has integers.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .zip(y)
                    .all(|((ka, va), (kb, vb))| ka == kb && same(va, vb))
        }
        _ => a == b,
    }
}

#[test]
fn monitor_findings_match_the_accepted_thresholds() {
    let all = cases(&["monitor", "evaluate"]);
    assert!(all.len() > 600);
    for case in all {
        let input = &case["input"];
        let heartbeats: Vec<monitor::Heartbeat> =
            serde_json::from_value(input["heartbeats"].clone()).unwrap();
        let samples: Vec<monitor::Sample> =
            serde_json::from_value(input["samples"].clone()).unwrap();
        let findings = monitor::evaluate(&monitor::Input {
            now: input["now"].as_f64().unwrap(),
            jobs: &strings(&input["jobs"]),
            heartbeats: &heartbeats,
            samples: &samples,
            required_signals: &strings(&input["requiredSignals"]),
        });
        assert!(
            same(&serde_json::to_value(&findings).unwrap(), &case["output"]),
            "{case}"
        );
    }
}

#[test]
fn alert_envelopes_keep_source_delivery_identity_and_runbook() {
    for case in cases(&["monitor", "envelopes"]) {
        let finding: monitor::Finding = serde_json::from_value(case["finding"].clone()).unwrap();
        let output = monitor::envelope(
            &finding,
            case["environment"].as_str().unwrap(),
            case["revision"].as_str(),
        );
        match (&output, case["output"]["ok"].as_bool().unwrap()) {
            (Ok(value), true) => assert!(same(value, &case["output"]["value"]), "{case}"),
            (Err(_), false) => {}
            _ => panic!("{case}"),
        }
    }
    let warning = monitor::Finding::new(
        "SWEEP_STALE",
        "agent.retention",
        "warning",
        Some(1.),
        Some(2_000.),
        Some(1_800.),
    );
    let retried = monitor::Finding {
        value: Some(2_100.),
        ..warning.clone()
    };
    let page = monitor::Finding {
        severity: "page".into(),
        ..warning.clone()
    };
    let id = |f: &monitor::Finding| monitor::envelope(f, "staging", None).unwrap()["id"].clone();
    assert_eq!(id(&warning), id(&retried));
    assert_ne!(id(&warning), id(&page));
}

#[test]
fn webhook_destination_jobs_and_environment_follow_the_source() {
    for case in cases(&["monitor", "destinations"]) {
        assert_eq!(
            monitor::destination(&env(&case["env"])).is_ok(),
            case["valid"].as_bool().unwrap(),
            "{case}"
        );
    }
    for case in cases(&["monitor", "jobs"]) {
        match monitor::monitored_jobs(&env(&case["env"])) {
            Ok(jobs) => assert_eq!(json!(jobs), case["output"]["value"], "{case}"),
            Err(_) => assert_eq!(case["output"]["ok"], false, "{case}"),
        }
    }
    for case in cases(&["monitor", "environments"]) {
        assert_eq!(
            monitor::environment(&env(&case["env"])),
            case["output"].as_str().unwrap()
        );
    }
}

#[test]
fn service_configuration_reports_match_every_profile() {
    let all = cases(&["config"]);
    assert!(all.len() > 90);
    for case in all {
        let report = config::inspect(
            &env(&case["env"]),
            case["service"].as_str().unwrap(),
            config::Options {
                job: case["options"]["job"].as_str(),
                operation: case["options"]["operation"].as_str(),
            },
        );
        assert_eq!(report.to_value(), case["output"], "{}", case["env"]);
        for value in case["env"].as_object().unwrap().values() {
            let value = value.as_str().unwrap();
            if value.len() > 12 && value.contains("private") {
                assert!(!report.to_value().to_string().contains(value));
            }
        }
    }
    for case in cases(&["storage"]) {
        let (adapter, issues) = config::file_storage(&env(&case["env"]));
        assert_eq!(
            json!({"adapter": adapter, "issues": issues}),
            case["output"],
            "{case}"
        );
    }
}

#[tokio::test]
async fn operator_probes_deny_before_collection_and_redact_failures() {
    let now = REFERENCE["now"].as_i64().unwrap();
    for case in cases(&["probes"]) {
        let configuration = &case["configuration"];
        let authority = check::Authority {
            token_sha256: configuration["tokenSha256"].as_str(),
            expires_at: configuration["expiresAt"].as_str(),
        };
        let mut collected = false;
        let reply = check::handle(
            case["authorization"].as_str(),
            case["challenge"].as_str(),
            authority,
            now,
            |challenge| {
                collected = true;
                async move { Ok(json!({"challenge": challenge})) }
            },
        )
        .await;
        assert_eq!(
            u64::from(reply.status),
            case["status"].as_u64().unwrap(),
            "{case}"
        );
        assert_eq!(
            reply.body.unwrap_or_default(),
            case["body"].as_str().unwrap(),
            "{case}"
        );
        assert_eq!(collected, reply.status == 200);
    }
    let failed = check::handle(
        Some(&format!("Bearer {}", "a".repeat(43))),
        Some(&"b".repeat(32)),
        check::Authority {
            token_sha256: Some("6e3c5a8b6d6aa1e6d0d0b0b5f4f9a0e2d2e8d4c0a2c4b9b7f6e4e2d1c0b9a8f7"),
            expires_at: Some("2999-01-01T00:00:00Z"),
        },
        now,
        |_| async { Err(Fault) },
    )
    .await;
    assert_eq!(failed.status, 404);
    let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(
        "a".repeat(43).as_bytes(),
    ));
    let failed = check::handle(
        Some(&format!("Bearer {}", "a".repeat(43))),
        Some(&"b".repeat(32)),
        check::Authority {
            token_sha256: Some(&digest),
            expires_at: Some("2999-01-01T00:00:00Z"),
        },
        now,
        |_| async { Err(Fault) },
    )
    .await;
    assert_eq!(
        (failed.status, failed.body.as_deref()),
        (503, Some(r#"{"error":"Environment check failed"}"#))
    );
    for case in cases(&["dates"]) {
        assert_eq!(
            time::parse(case["value"].as_str().unwrap()),
            case["output"].as_i64(),
            "{case}"
        );
    }
}

#[test]
fn telemetry_records_are_bounded_projections() {
    for case in cases(&["telemetry"]) {
        const PLACEHOLDER: &str = "99999999-9999-4999-8999-999999999999";
        let mut current = telemetry::Correlation::default();
        for (k, v) in case["current"].as_object().unwrap() {
            current.set(k, v.as_str().unwrap());
        }
        // The reference's ambient context always holds a correlation ID.
        if current
            .get("correlationId")
            .is_none_or(|v| !telemetry::valid_id(v))
        {
            current.set("correlationId", PLACEHOLDER);
        }
        let mut data = telemetry::Data::default();
        for (key, value) in case["data"].as_object().unwrap() {
            match (key.as_str(), value) {
                ("errorCode", Value::String(s)) => data.error_code = Some(s.clone()),
                ("outcome", Value::String(s)) => data.outcome = Some(s.clone()),
                (k, Value::String(s)) => data.correlation.set(k, s.clone()),
                (k, Value::Number(n)) => {
                    let key = telemetry::MEASURES.iter().find(|m| **m == k).unwrap();
                    data.measures.push((key, n.as_f64().unwrap()));
                }
                _ => unreachable!(),
            }
        }
        let record = telemetry::record(
            case["event"].as_str().unwrap(),
            case["operation"].as_str().unwrap(),
            &data,
            &current,
            &env(&case["env"]),
            "fixed",
        );
        let record = record.map(|mut r| {
            let object = r.as_object_mut().unwrap();
            object.shift_remove("timestamp");
            if object["correlationId"] == PLACEHOLDER {
                object["correlationId"] = json!("<generated>");
            }
            r
        });
        assert!(
            same(&record.unwrap_or(Value::Null), &case["record"]),
            "{case}"
        );
    }
    for case in cases(&["projections"]) {
        let mut input = telemetry::Correlation::default();
        for (k, v) in case["input"].as_object().unwrap() {
            input.set(k, v.as_str().unwrap());
        }
        assert_eq!(input.project().to_value(), case["output"]);
    }
    for case in cases(&["errorCodes"]) {
        assert_eq!(
            telemetry::bounded_error_code(
                case["value"].as_str(),
                case["fallback"].as_str().unwrap_or("INTERNAL_ERROR")
            ),
            case["output"].as_str().unwrap()
        );
    }
}

#[tokio::test]
async fn telemetry_transport_correlates_operations_requests_and_streams() {
    #[derive(Debug)]
    struct Failed(&'static str);
    impl telemetry::Failure for Failed {
        fn code(&self) -> Option<&str> {
            Some(self.0)
        }
        fn status(&self) -> Option<u16> {
            Some(409)
        }
    }
    let supplied = "11111111-1111-4111-8111-111111111111";
    let ((response, identity), lines) = telemetry::capture(telemetry::observe_request(
        Some(supplied),
        "http",
        |status: &u16| *status,
        async {
            let nested =
                telemetry::observe_request(None, "http", |s: &u16| *s, async { 200u16 }).await;
            assert!(nested.1.is_none());
            let _ = telemetry::observe_command("issues.write", async {
                Err::<(), _>(Failed(acceptance::FIXTURES[0]))
            })
            .await;
            let _ = telemetry::observe_operation("jobs.run", Default::default(), async {
                Ok::<_, Failed>(json!({"ok": false, "code": "CONFLICT"}))
            })
            .await;
            503u16
        },
    ))
    .await;
    assert_eq!(response, 503);
    let identity = identity.unwrap();
    assert_eq!(identity.correlation_id, supplied);
    let records: Vec<Value> = lines
        .iter()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let events: Vec<_> = records
        .iter()
        .map(|r| r["event"].as_str().unwrap())
        .collect();
    assert_eq!(
        events,
        [
            "forge.operation.started",
            "forge.operation.failed",
            "forge.operation.started",
            "forge.operation.rejected",
            "forge.request.failed"
        ]
    );
    assert!(
        records
            .iter()
            .all(|r| r["correlationId"] == supplied
                && r["requestId"] == identity.request_id.as_str())
    );
    assert_eq!(records[1]["errorCode"], "INTERNAL_ERROR");
    assert_eq!(records[1]["status"], 409);
    assert!(records[1]["commandId"].is_string());
    assert_eq!(records[3]["errorCode"], "CONFLICT");
    assert_eq!(records[4]["errorCode"], "INTERNAL_ERROR");
    for line in &lines {
        for fixture in acceptance::FIXTURES {
            assert!(!line.contains(fixture));
        }
    }

    use futures_util::StreamExt;
    let run = "22222222-2222-4222-8222-222222222222";
    let stream = telemetry::correlate(
        futures_util::stream::iter([Ok(1), Err(Failed("TIMEOUT"))]),
        telemetry::Correlation::default().with("runId", run),
    );
    let (items, lines) = telemetry::capture(stream.collect::<Vec<_>>()).await;
    assert_eq!(items.len(), 2);
    let failure: Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(
        (
            failure["event"].as_str(),
            failure["runId"].as_str(),
            failure["correlationId"].as_str()
        ),
        (Some("forge.run.failed"), Some(run), Some(run))
    );
    assert_eq!(failure["errorCode"], "TIMEOUT");
    assert!(telemetry::run_job("jobs.run", async { Ok::<_, Failed>(()) }).await);
}

#[tokio::test]
async fn acceptance_contracts_match_the_isolated_operator_and_observability_sources() {
    for case in cases(&["acceptance"]) {
        let output = acceptance::envelope(&case["input"]);
        assert_eq!(
            output.is_ok(),
            case["output"]["ok"].as_bool().unwrap(),
            "{case}"
        );
        if let Ok(value) = output {
            assert_eq!(value.to_string(), case["output"]["value"].to_string());
        }
    }
    for case in cases(&["schemas"]) {
        let mut env = Env::new();
        if let Some(value) = case["value"].as_str() {
            env.insert("FORGE_OPERATIONS_CHECK_SCHEMA".into(), value.into());
        }
        assert_eq!(
            acceptance::health_check_schema(&env).is_ok(),
            case["output"]["ok"].as_bool().unwrap()
        );
    }
    let now = REFERENCE["now"].as_i64().unwrap();
    for case in cases(&["inbox"]) {
        let env = env(&case["env"]);
        let token = format!("Bearer {}", "a".repeat(43));
        let challenge = "c".repeat(32);
        let mut logged = Vec::new();
        let reply = if acceptance::staging_gate(
            "POST",
            &env,
            "runtime",
            "FORGE_OPERATIONS_CHECK_EXPIRES_AT",
            now,
        ) {
            let authority = check::Authority::from_env(
                &env,
                "FORGE_OPERATIONS_CHECK_TOKEN_SHA256",
                "FORGE_OPERATIONS_CHECK_EXPIRES_AT",
            );
            let body = case["body"].as_str().unwrap();
            check::handle(
                Some(&token),
                Some(&challenge),
                authority,
                now,
                |challenge| {
                    let result = acceptance::receive_operator_alert(body, &env, &challenge).map(
                        |(receipt, reply)| {
                            logged.push(receipt.to_string());
                            reply
                        },
                    );
                    async move { result }
                },
            )
            .await
        } else {
            check::Reply::denied()
        };
        assert_eq!(
            u64::from(reply.status),
            case["status"].as_u64().unwrap(),
            "{}",
            case["label"]
        );
        assert_eq!(
            reply.body.unwrap_or_default(),
            case["response"].as_str().unwrap(),
            "{}",
            case["label"]
        );
        assert_eq!(json!(logged), case["logged"], "{}", case["label"]);
        assert!(!logged.concat().contains("PRIVATE-FIXTURE"));
    }
    for case in cases(&["runs"]) {
        let output = rehearsal::schema(case["value"].as_str().unwrap());
        assert_eq!(
            output.ok().map(Value::from),
            case["output"]["value"].as_str().map(Value::from)
        );
    }
    let envelope = json!({"correlationId": "11111111-1111-4111-8111-111111111111", "requestId": "22222222-2222-4222-8222-222222222222", "commandId": "33333333-3333-4333-8333-333333333333", "runId": "44444444-4444-4444-8444-444444444444"});
    let (worker, lines) =
        telemetry::capture(acceptance::fail_synthetic_issue_write(envelope.clone())).await;
    assert!(acceptance::confirmed(&worker, &envelope));
    let failed: Value = serde_json::from_str(&lines[1]).unwrap();
    assert_eq!(
        (
            failed["event"].as_str(),
            failed["service"].as_str(),
            failed["errorCode"].as_str()
        ),
        (
            Some("forge.operation.failed"),
            Some("runtime"),
            Some("WORKER_EXECUTION_FAILED")
        )
    );
    assert_eq!(failed["correlationId"], envelope["correlationId"]);
    assert_eq!(failed["runId"], envelope["runId"]);
    for fixture in acceptance::FIXTURES {
        assert!(!lines.concat().contains(fixture));
    }
}

#[test]
fn offline_evidence_assessments_match_the_source_contracts() {
    for case in cases(&["objectives"]) {
        assert_eq!(
            objectives::assess(&case["input"], &case["candidate"]),
            case["output"],
            "{}",
            case["input"]
        );
    }
    for case in cases(&["policies"]) {
        assert_eq!(
            forge_core::agents::policy::assess(case["input"].clone(), case["candidate"].clone()),
            case["output"],
            "{}",
            case["input"]
        );
    }
}

#[test]
fn offline_clis_print_and_exit_like_the_source_scripts() {
    for (kind, run) in [
        (
            "objectives",
            forge_core::operations::cli::objectives
                as fn(&[String], &dyn Fn(&str) -> Result<String, ()>) -> _,
        ),
        ("policies", forge_core::operations::cli::agent_policy),
    ] {
        for case in cases(&["cli", kind]) {
            let files = &case["files"];
            let read = |path: &str| {
                files
                    .get(path)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or(())
            };
            let outcome = run(&strings(&case["args"]), &read);
            assert_eq!(
                outcome.stdout,
                strings(&case["stdout"]),
                "{kind} {}",
                case["args"]
            );
            assert_eq!(
                outcome.stderr,
                strings(&case["stderr"]),
                "{kind} {}",
                case["args"]
            );
            assert_eq!(
                outcome.success,
                case["status"] == 0,
                "{kind} {}",
                case["args"]
            );
        }
    }
}

#[test]
fn readiness_contract_checks_ordered_migration_receipts() {
    let rows: Vec<_> = readiness::manifest()
        .iter()
        .map(|m| (Some(m.hash.clone()), Some(m.created_at as f64)))
        .collect();
    assert!(readiness::schema_ready(&rows));
    let mut expanded = rows.clone();
    expanded.push((Some("new-expansion".into()), Some(9e12)));
    assert!(readiness::schema_ready(&expanded));
    assert!(!readiness::schema_ready(&rows[..rows.len() - 1]));
    let mut reversed = rows.clone();
    reversed.reverse();
    assert!(!readiness::schema_ready(&reversed));
    let mut edited = rows.clone();
    edited[0].0 = Some("wrong".into());
    assert!(!readiness::schema_ready(&edited));
    assert_eq!(
        readiness::Code::Ready.body(),
        json!({"status":"ok","code":"READY"})
    );
    assert_eq!(readiness::Code::SchemaNotReady.status(), 503);
    for value in ["false", " OFF ", "no", "0"] {
        assert!(readiness::disabled(Some(value)));
    }
    assert!(!readiness::disabled(Some("true")) && !readiness::disabled(None));
}

#[tokio::test]
async fn readiness_bounds_hung_checks_and_stops_at_the_first_failure() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let schema_called = AtomicBool::new(false);
    let code = readiness::code(
        readiness::Checks {
            configuration: readiness::check(|| async { Ok(true) }),
            database: readiness::check(std::future::pending),
            schema: readiness::check(|| async {
                schema_called.store(true, Ordering::SeqCst);
                Ok(true)
            }),
            ..Default::default()
        },
        std::time::Duration::from_millis(10),
    )
    .await;
    assert_eq!(code, readiness::Code::DatabaseUnavailable);
    assert!(!schema_called.load(Ordering::SeqCst));
    for (index, failure) in [
        readiness::Code::ConfigurationInvalid,
        readiness::Code::DatabaseUnavailable,
        readiness::Code::SchemaNotReady,
        readiness::Code::RuntimeUnavailable,
        readiness::Code::StorageUnavailable,
    ]
    .into_iter()
    .enumerate()
    {
        let ok = |i: usize| {
            readiness::check(move || async move { if i == index { Err(Fault) } else { Ok(true) } })
        };
        let code = readiness::code(
            readiness::Checks {
                configuration: ok(0),
                database: ok(1),
                schema: ok(2),
                runtime: ok(3),
                storage: ok(4),
            },
            readiness::DEFAULT_TIMEOUT,
        )
        .await;
        assert_eq!(code, failure);
        assert!(!code.body().to_string().contains("SECRET"));
    }
}

#[test]
fn rehearsal_inputs_and_numbers_are_bounded_before_queries() {
    assert!(
        rehearsal::schema("public;DROP SCHEMA public")
            .unwrap_err()
            .contains("UUID")
    );
    for (id, ok) in [
        (0., false),
        (1., true),
        (1000., true),
        (1001., false),
        (1.5, false),
        (f64::NAN, false),
    ] {
        assert_eq!(
            rehearsal::validate("old", &rehearsal::Input { id, value: None }).is_ok(),
            ok
        );
    }
    assert!(
        rehearsal::validate(
            "future",
            &rehearsal::Input {
                id: 1.,
                value: None
            }
        )
        .is_err()
    );
    assert!(
        rehearsal::validate(
            "new",
            &rehearsal::Input {
                id: 1.,
                value: Some(String::new())
            }
        )
        .is_err()
    );
    assert!(
        rehearsal::validate(
            "new",
            &rehearsal::Input {
                id: 1.,
                value: Some("x".repeat(201))
            }
        )
        .is_err()
    );
    for (input, output) in [
        (None, 0.),
        (Some(""), 0.),
        (Some(" 5 "), 5.),
        (Some("0x10"), 16.),
        (Some("1e2"), 100.),
        (Some(".5"), 0.5),
    ] {
        assert_eq!(rehearsal::js_number(input), output);
    }
    for input in ["inf", "NaN", "1x", "0x", "--1"] {
        assert!(rehearsal::js_number(Some(input)).is_nan());
    }
}
