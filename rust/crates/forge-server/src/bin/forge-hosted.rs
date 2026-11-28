//! Install or verify the native hosted-delivery schema on an explicit database.
use forge_server::operator;
use forge_store::agents::delivery;
use std::process::ExitCode;

async fn run() -> Result<(), &'static str> {
    let mut args = std::env::args().skip(1);
    let command = args.next().ok_or("INVALID_COMMAND")?;
    if !matches!(command.as_str(), "migrate" | "verify") || args.next().is_some() {
        return Err("INVALID_COMMAND");
    }
    let environment = std::env::vars().collect();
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
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(code) => {
            eprintln!("{}", serde_json::json!({"code":code}));
            ExitCode::FAILURE
        }
    }
}
