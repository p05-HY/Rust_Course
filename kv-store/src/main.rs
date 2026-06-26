//! KV-Store: A mini Redis-like async key-value store server over TCP.
//!
//! Supports: SET, GET, DEL, EXPIRE, TTL, EXISTS, KEYS, PING, QUIT.
//! Uses Tokio async runtime for concurrency and AOF logs for persistence.
//!
//! ## Usage
//!
//! ```bash
//! cargo run
//! # In another terminal:
//! nc localhost 6379
//! SET hello world
//! GET hello
//! ```

mod config;
mod error;
mod network;
mod persistence;
mod protocol;
mod store;

use crate::config::{apply_cli_overrides, load_config, AppConfig};
use crate::error::KvError;
use crate::network::Server;
use crate::persistence::AofPersistence;
use crate::store::Store;
use std::path::PathBuf;

#[tokio::main]
async fn main() -> Result<(), KvError> {
    tracing_subscriber::fmt::init();

    tracing::info!("KV-Store starting...");

    // Load configuration: defaults -> optional config file -> CLI overrides
    let config = load_and_merge_config()?;

    tracing::info!(
        bind_addr = %config.server.bind_addr,
        aof_path = %config.persistence.aof_path,
        cleanup_interval = config.cleanup.interval_secs,
        "Configuration loaded"
    );

    // Try to recover data from AOF file
    let aof_path = PathBuf::from(&config.persistence.aof_path);
    let persistence = AofPersistence::new(aof_path);
    let store = match persistence.load_from_disk() {
        Ok(data) => {
            let count = data.len();
            tracing::info!(keys_loaded = count, "Data recovered from AOF");
            Store::from_data(data)
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to load AOF, starting with empty store");
            Store::new()
        }
    };

    // Background task to clean up expired keys periodically
    let cleanup_store = store.clone();
    let cleanup_interval = config.cleanup.interval_secs;
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(tokio::time::Duration::from_secs(cleanup_interval)).await;
            let cleaned = cleanup_store.cleanup_expired().await;
            if cleaned > 0 {
                tracing::info!(expired_keys_cleaned = cleaned);
            }
        }
    });

    // Start server
    let server = Server::new(store, persistence);
    server.run(&config.server.bind_addr).await
}

/// Load configuration: defaults → TOML file → CLI overrides.
fn load_and_merge_config() -> Result<AppConfig, KvError> {
    let args: Vec<String> = std::env::args().collect();

    // Parse CLI flags
    let cli = parse_cli_args(&args)?;

    // Load base config (defaults + optional file)
    let mut config = load_config(cli.config_file.as_deref())
        .map_err(|e| KvError::Internal(format!("Config error: {e}")))?;

    // Apply CLI overrides
    apply_cli_overrides(
        &mut config,
        cli.bind_addr.as_deref(),
        cli.aof_path.as_deref(),
    );

    Ok(config)
}

/// Parsed CLI arguments.
struct CliArgs {
    config_file: Option<String>,
    bind_addr: Option<String>,
    aof_path: Option<String>,
}

/// Parse CLI arguments without calling process::exit.
fn parse_cli_args(args: &[String]) -> Result<CliArgs, KvError> {
    let mut cli = CliArgs {
        config_file: None,
        bind_addr: None,
        aof_path: None,
    };

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--config" | "-c" => {
                if i + 1 < args.len() {
                    cli.config_file = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    return Err(KvError::Internal(
                        "--config requires a file path argument".into(),
                    ));
                }
            }
            "--bind" | "-b" => {
                if i + 1 < args.len() {
                    cli.bind_addr = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    return Err(KvError::Internal(
                        "--bind requires an address argument".into(),
                    ));
                }
            }
            "--aof" => {
                if i + 1 < args.len() {
                    cli.aof_path = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    return Err(KvError::Internal(
                        "--aof requires a file path argument".into(),
                    ));
                }
            }
            "--help" | "-h" => {
                print_usage(&args[0]);
                std::process::exit(0);
            }
            unknown => {
                return Err(KvError::Internal(format!("Unknown argument: {unknown}")));
            }
        }
    }

    Ok(cli)
}

fn print_usage(program: &str) {
    eprintln!(
        "KV-Store - A mini Redis-like async key-value store\n\n\
         Usage:\n  {program} [OPTIONS]\n\n\
         Options:\n\
           -c, --config FILE  Config file path (TOML format)\n\
           -b, --bind ADDR    Bind address (default: 127.0.0.1:6379)\n\
           --aof PATH         AOF file path (default: kv-store.aof)\n\
           -h, --help         Print this help message\n\n\
         Commands (connect with nc or telnet):\n\
           SET key value [EX seconds]\n\
           GET key\n\
           MGET key [key ...]\n\
           MSET key value [key value ...]\n\
           DEL key\n\
           INCR key\n\
           INCRBY key delta\n\
           DECR key\n\
           DECRBY key delta\n\
           EXPIRE key seconds\n\
           TTL key\n\
           EXISTS key\n\
           KEYS\n\
           FLUSHDB\n\
           DBSIZE\n\
           INFO\n\
           PING [message]\n\
           QUIT\n"
    );
}
