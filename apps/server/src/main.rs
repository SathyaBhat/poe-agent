//! poe-agent server.
//!
//! ```text
//! DATABASE_URL=postgres://... API_TOKEN=... cargo run -p poe-agent-server
//! poe-agent-server healthcheck   # exit 0 if GET /health answers 200
//! ```
//!
//! `BIND_ADDR` defaults to `0.0.0.0:8080`.

use std::net::{Ipv4Addr, SocketAddr};
use std::process::ExitCode;
use std::time::Duration;

use poe_agent_server::auth::ApiToken;
use poe_agent_server::config::Config;
use poe_agent_server::{AppState, MIGRATOR, healthcheck, router};
use sqlx::postgres::PgPoolOptions;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        return healthcheck_command();
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env()?;
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(5))
        .connect(&config.database_url)
        .await
        .map_err(|e| format!("connecting to Postgres: {e}"))?;
    MIGRATOR
        .run(&pool)
        .await
        .map_err(|e| format!("applying migrations: {e}"))?;
    tracing::info!("migrations applied");

    let app = router(AppState { pool }, ApiToken::new(&config.api_token));
    let listener = tokio::net::TcpListener::bind(config.bind_addr).await?;
    tracing::info!(addr = %config.bind_addr, "listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

fn healthcheck_command() -> ExitCode {
    let port = std::env::var("BIND_ADDR")
        .ok()
        .and_then(|v| v.parse::<SocketAddr>().ok())
        .map_or(8080, |a| a.port());
    if healthcheck::probe(SocketAddr::from((Ipv4Addr::LOCALHOST, port))) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Resolves on Ctrl+C, or SIGTERM from `docker stop`.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
    tracing::info!("shutting down");
}
