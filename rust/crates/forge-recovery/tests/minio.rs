//! Qualifies the deletion journal's S3 protocol against a loopback MinIO
//! server: conditional writes (`If-None-Match: *`), listing, deletes and
//! signed records. `node scripts/qualify-recovery-journal-minio.mjs` starts
//! MinIO with throwaway credentials and runs this test. Plain `cargo test`
//! skips it because it needs that server.
use aws_sdk_s3::config::{Credentials, Region};
use forge_core::journal::{
    DeletionJournalBackend, EventBatches, JournalError, JournalSource, RecoveryAction,
    RecoveryEvent,
};
use forge_recovery::{JournalConfig, R2Journal};

const SIGNING_KEY: &str = "CQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQk=";
const OTHER_SIGNING_KEY: &str = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";
const BUCKET: &str = "forge-recovery-deletion-journal";

fn variable(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is set by the qualification script"))
}

fn config(secret: String, signing_key: &str) -> JournalConfig {
    JournalConfig {
        account_id: "0".repeat(32),
        bucket: BUCKET.into(),
        access_key_id: variable("FORGE_RECOVERY_MINIO_ACCESS_KEY"),
        secret_access_key: secret,
        signing_key: signing_key.into(),
    }
}

fn open_journal(secret: String, signing_key: &str) -> R2Journal {
    R2Journal::with_loopback_endpoint(
        config(secret, signing_key),
        &variable("FORGE_RECOVERY_MINIO_ENDPOINT"),
    )
    .unwrap()
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn event(sequence: i64) -> RecoveryEvent {
    let mut key = serde_json::Map::new();
    key.insert("id".into(), uuid::Uuid::new_v4().to_string().into());
    RecoveryEvent {
        id: uuid::Uuid::new_v4().to_string(),
        sequence,
        table: "issues".into(),
        key,
        action: RecoveryAction::Delete,
        patch: None,
        storage_reference: None,
        at: now(),
    }
}

fn batches(batches: Vec<Vec<RecoveryEvent>>) -> EventBatches {
    Box::pin(futures_util::stream::iter(batches.into_iter().map(Ok)))
}

fn sequences(events: &[RecoveryEvent]) -> Vec<i64> {
    events.iter().map(|event| event.sequence).collect()
}

async fn create_bucket() {
    let sdk = aws_sdk_s3::config::Builder::new()
        .behavior_version_latest()
        .region(Region::new("auto"))
        .endpoint_url(variable("FORGE_RECOVERY_MINIO_ENDPOINT"))
        .credentials_provider(Credentials::new(
            variable("FORGE_RECOVERY_MINIO_ACCESS_KEY"),
            variable("FORGE_RECOVERY_MINIO_SECRET_KEY"),
            None,
            None,
            "qualification",
        ))
        .force_path_style(true)
        .build();
    let client = aws_sdk_s3::Client::from_conf(sdk);
    if client.head_bucket().bucket(BUCKET).send().await.is_err() {
        client.create_bucket().bucket(BUCKET).send().await.unwrap();
    }
}

#[tokio::test]
#[ignore = "needs a loopback MinIO; run scripts/qualify-recovery-journal-minio.mjs"]
async fn the_journal_protocol_holds_on_an_s3_compatible_store() {
    create_bucket().await;
    let secret = variable("FORGE_RECOVERY_MINIO_SECRET_KEY");
    let journal = open_journal(secret.clone(), SIGNING_KEY);
    // A fresh source per run, so reruns against one bucket never interact.
    let source = JournalSource {
        branch_id: "br-minio-qualification".into(),
        host: "ep-minio-qualification.local.neon.tech".into(),
        database: format!("forge_{}", uuid::Uuid::new_v4().simple()),
        store_id: "store_minioqualification".into(),
    };

    // Prepared but unpublished work blocks a restore.
    let first = uuid::Uuid::new_v4().to_string();
    journal.prepare(&first, &source).await.unwrap();
    assert!(matches!(
        journal.read_for_restore(&source, &now()).await,
        Err(JournalError::PublicationPending)
    ));

    // Completion writes chunks and the outcome, then drops the pending marker.
    let chunks = vec![vec![event(2), event(1)], vec![event(3)]];
    journal
        .complete(&first, &source, batches(chunks.clone()))
        .await
        .unwrap();
    let restored = journal.read_for_restore(&source, &now()).await.unwrap();
    assert_eq!(sequences(&restored), [1, 2, 3]);

    // A replay with the same effect meets 412 on every object and succeeds.
    journal
        .complete(&first, &source, batches(chunks))
        .await
        .unwrap();
    // A replay with another effect is refused and changes nothing.
    assert!(matches!(
        journal
            .complete(&first, &source, batches(vec![vec![event(9)]]))
            .await,
        Err(JournalError::Conflict)
    ));
    let again = journal.read_for_restore(&source, &now()).await.unwrap();
    assert_eq!(
        again.iter().map(|event| &event.id).collect::<Vec<_>>(),
        restored.iter().map(|event| &event.id).collect::<Vec<_>>()
    );

    // An aborted operation contributes no events and leaves no pending marker.
    let second = uuid::Uuid::new_v4().to_string();
    journal.prepare(&second, &source).await.unwrap();
    journal.abort(&second, &source).await.unwrap();
    assert_eq!(
        sequences(&journal.read_for_restore(&source, &now()).await.unwrap()),
        [1, 2, 3]
    );

    // Records signed with another key are rejected.
    assert!(matches!(
        open_journal(secret, OTHER_SIGNING_KEY)
            .read_for_restore(&source, &now())
            .await,
        Err(JournalError::Signature)
    ));
    // Wrong credentials fail closed.
    assert!(matches!(
        open_journal("x".repeat(40), SIGNING_KEY)
            .prepare(&uuid::Uuid::new_v4().to_string(), &source)
            .await,
        Err(JournalError::Unavailable)
    ));
}
