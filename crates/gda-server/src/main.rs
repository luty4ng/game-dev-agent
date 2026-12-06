//! Standalone binary entrypoint for running `gda-server` outside Tauri.

use anyhow::Result;
use gda_server::{ServerConfig, start_server};
use tracing::info;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "gda_server=info,gda_agent=info".into()),
        )
        .init();

    let port = std::env::var("GDA_PORT")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let token = std::env::var("GDA_TOKEN").ok();

    let handle = start_server(ServerConfig {
        port,
        token,
        ..ServerConfig::default()
    })
    .await?;

    info!(
        base_url = %handle.base_url,
        "standalone gda-server ready (press Ctrl+C to stop)"
    );

    tokio::signal::ctrl_c().await?;
    handle.shutdown();
    Ok(())
}
