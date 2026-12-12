use forge_recovery::{JournalConfig, R2Journal};

fn configuration() -> JournalConfig {
    JournalConfig {
        account_id: "a".repeat(32),
        bucket: "forge-recovery-deletion-journal".into(),
        access_key_id: "b".repeat(32),
        secret_access_key: "c".repeat(40),
        signing_key: "CQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQk=".into(),
    }
}

#[tokio::test]
async fn constructs_an_explicitly_credentialed_client_without_network_access() {
    assert!(R2Journal::new(configuration()).is_ok());
}

#[test]
fn rejects_malformed_credentials_and_unrelated_buckets() {
    let mut config = configuration();
    config.bucket = "another-bucket".into();
    assert!(R2Journal::new(config).is_err());
    let mut config = configuration();
    config.account_id = "not-an-account".into();
    assert!(R2Journal::new(config).is_err());
    let mut config = configuration();
    config.signing_key = "malformed".into();
    assert!(R2Journal::new(config).is_err());
}

#[tokio::test]
async fn only_a_loopback_http_endpoint_replaces_r2() {
    assert!(R2Journal::with_loopback_endpoint(configuration(), "http://127.0.0.1:9000").is_ok());
    for endpoint in [
        "https://127.0.0.1:9000",
        "http://localhost:9000",
        "http://10.0.0.1:9000",
        "http://127.0.0.1",
        "http://127.0.0.1:0",
        "http://127.0.0.1:9000/",
        "http://127.0.0.1:99999",
        "http://127.0.0.1:9000@example.com",
        "https://example.r2.cloudflarestorage.com",
    ] {
        assert!(
            R2Journal::with_loopback_endpoint(configuration(), endpoint).is_err(),
            "{endpoint}"
        );
    }
    let mut config = configuration();
    config.bucket = "another-bucket".into();
    assert!(R2Journal::with_loopback_endpoint(config, "http://127.0.0.1:9000").is_err());
}
