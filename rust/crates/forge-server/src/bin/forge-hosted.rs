//! Install or verify the native hosted-delivery schema on an explicit database,
//! and run the operator import of EVE conversations (`eve-import`).
use forge_server::{eve_import, files::storage::Storage, operator};
use forge_store::agents::delivery;
use std::{collections::HashMap, process::ExitCode, sync::Arc};

async fn connect(url: &str, error: &'static str) -> Result<sqlx::PgPool, &'static str> {
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(4)
        .connect(url)
        .await
        .map_err(|_| error)
}

#[derive(Default)]
struct Flags {
    selection: eve_import::Selection,
    max_batches: Option<usize>,
    allow_diverged: bool,
    without_bytes: bool,
    skip_parity: bool,
    confirm: Option<String>,
}
fn flags(args: impl Iterator<Item = String>) -> Result<Flags, &'static str> {
    let mut flags = Flags::default();
    flags.selection.batch_size = 100;
    let mut args = args.peekable();
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or("INVALID_COMMAND");
        match flag.as_str() {
            "--workspace" => flags.selection.workspace = Some(value()?),
            "--thread" => flags
                .selection
                .threads
                .push(value()?.parse().map_err(|_| "INVALID_COMMAND")?),
            "--after" => {
                flags.selection.after = Some(value()?.parse().map_err(|_| "INVALID_COMMAND")?)
            }
            "--batch-size" => {
                flags.selection.batch_size = value()?
                    .parse()
                    .ok()
                    .filter(|n| (1..=1000).contains(n))
                    .ok_or("INVALID_COMMAND")?
            }
            "--max-batches" => {
                flags.max_batches = Some(
                    value()?
                        .parse()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or("INVALID_COMMAND")?,
                )
            }
            "--allow-diverged" => flags.allow_diverged = true,
            "--without-attachment-bytes" => flags.without_bytes = true,
            "--skip-parity" => flags.skip_parity = true,
            "--confirm-environment" => flags.confirm = Some(value()?),
            _ => return Err("INVALID_COMMAND"),
        }
    }
    Ok(flags)
}

async fn eve_import(
    mut args: impl Iterator<Item = String>,
    environment: &HashMap<String, String>,
) -> Result<bool, &'static str> {
    let command = args.next().ok_or("INVALID_COMMAND")?;
    let pool = connect(
        operator::database_url(environment)?,
        "HOSTED_DATABASE_UNAVAILABLE",
    )
    .await?;
    if matches!(command.as_str(), "migrate" | "verify") {
        if args.next().is_some() {
            return Err("INVALID_COMMAND");
        }
        let result = if command == "migrate" {
            eve_import::install(&pool).await
        } else {
            eve_import::verify(&pool).await
        };
        pool.close().await;
        result.map_err(|e| e.0)?;
        println!(
            "{}",
            serde_json::json!({"command":command,"schema":"forge_eve_import","ok":true})
        );
        return Ok(true);
    }
    let flags = flags(args)?;
    let operation = match command.as_str() {
        "plan" => eve_import::Command::Plan,
        "apply" => eve_import::Command::Apply,
        "parity" => eve_import::Command::Parity,
        "rollback" => eve_import::Command::Rollback {
            allow_diverged: flags.allow_diverged,
        },
        _ => return Err("INVALID_COMMAND"),
    };
    let mutating = matches!(
        operation,
        eve_import::Command::Apply | eve_import::Command::Rollback { .. }
    );
    // Writes outside development need the target environment typed twice.
    let target = environment["FORGE_ENVIRONMENT"].as_str();
    if mutating && target != "development" && flags.confirm.as_deref() != Some(target) {
        return Err("ENVIRONMENT_NOT_CONFIRMED");
    }
    if mutating {
        eve_import::verify(&pool).await.map_err(|e| e.0)?;
    }
    let runtime_url = environment
        .get("FORGE_RUST_RUNTIME_DATABASE_URL")
        .ok_or("INVALID_CONFIGURATION")?;
    let runtime_pool = connect(runtime_url, "RUNTIME_DATABASE_UNAVAILABLE").await?;
    forge_agent_runtime::journal::Store::verify(&runtime_pool)
        .await
        .map_err(|_| "RUNTIME_SCHEMA_UNAVAILABLE")?;
    let blobs: Option<Arc<dyn forge_core::agents::files::Blobs>> =
        if operation == eve_import::Command::Apply && !flags.without_bytes {
            Some(Arc::new(
                Storage::from_config(environment).map_err(|_| "ATTACHMENT_STORAGE_UNAVAILABLE")?,
            ))
        } else {
            None
        };
    let importer = eve_import::Importer {
        app: pool.clone(),
        runtime: forge_agent_runtime::journal::Store::new(runtime_pool.clone()),
        blobs,
        verify_after_apply: !flags.skip_parity,
    };
    let mut selection = flags.selection;
    let mut batches = Vec::new();
    let mut clean = true;
    loop {
        let batch = importer
            .batch(operation, &selection)
            .await
            .map_err(|e| e.0)?;
        for thread in &batch.threads {
            clean &= !matches!(thread.action, "failed" | "mismatch")
                && thread.parity.as_deref().is_none_or(|p| p == "ok");
            println!("{}", serde_json::to_string(thread).unwrap());
        }
        println!(
            "{}",
            serde_json::json!({"command":command,"batch":batches.len()+1,"threads":batch.threads.len(),"next":batch.next})
        );
        selection.after = batch.next;
        batches.push(batch);
        if selection.after.is_none() || flags.max_batches.is_some_and(|n| batches.len() >= n) {
            break;
        }
    }
    println!("{}", eve_import::summary(&command, &batches));
    pool.close().await;
    runtime_pool.close().await;
    Ok(clean)
}

async fn run() -> Result<bool, &'static str> {
    let mut args = std::env::args().skip(1);
    let command = args.next().ok_or("INVALID_COMMAND")?;
    let environment: HashMap<String, String> = std::env::vars().collect();
    if command == "eve-import" {
        return eve_import(args, &environment).await;
    }
    if !matches!(command.as_str(), "migrate" | "verify") || args.next().is_some() {
        return Err("INVALID_COMMAND");
    }
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(operator::database_url(&environment)?)
        .await
        .map_err(|_| "HOSTED_DATABASE_UNAVAILABLE")?;
    let result = match command.as_str() {
        "migrate" => delivery::install(&pool).await,
        _ => delivery::verify(&pool).await,
    };
    pool.close().await;
    result.map_err(|_| "HOSTED_SCHEMA_UNAVAILABLE")?;
    println!(
        "{}",
        serde_json::json!({"command":command,"schema":"forge_hosted","ok":true})
    );
    Ok(true)
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(true) => ExitCode::SUCCESS,
        // Completed, but at least one thread failed or did not match.
        Ok(false) => ExitCode::from(2),
        Err(code) => {
            eprintln!("{}", serde_json::json!({"code":code}));
            ExitCode::FAILURE
        }
    }
}
