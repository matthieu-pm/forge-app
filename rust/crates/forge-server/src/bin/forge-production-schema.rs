//! Production promotion preflight: blocks a production build until the
//! database holds every migration receipt this source requires.
use forge_store::schema_readiness::{self, RECEIPTS};
use std::time::Duration;

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let env = std::env::vars().collect();
    let result = schema_readiness::verify_production_schema(&env, |connection| async move {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_secs(4))
            .connect(&connection)
            .await
            .map_err(|_| ())?;
        let rows = tokio::time::timeout(
            Duration::from_secs(4),
            sqlx::query_as::<_, (String, Option<i64>)>(RECEIPTS).fetch_all(&pool),
        )
        .await;
        pool.close().await;
        rows.map_err(|_| ())?.map_err(|_| ())
    })
    .await;
    match result {
        Ok(true) => {
            println!("Verified required production migration receipts.");
            std::process::ExitCode::SUCCESS
        }
        Ok(false) => std::process::ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            std::process::ExitCode::FAILURE
        }
    }
}
