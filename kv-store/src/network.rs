use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::RwLock;

use crate::error::KvError;
use crate::persistence::AofPersistence;
use crate::protocol::{self, Command};
use crate::store::Store;

pub struct Server {
    store: Store,
    aof: Arc<RwLock<AofPersistence>>,
}

impl Server {
    pub fn new(store: Store, aof: AofPersistence) -> Self {
        Server {
            store,
            aof: Arc::new(RwLock::new(aof)),
        }
    }

    pub async fn run(&self, bind_addr: &str) -> Result<(), KvError> {
        let listener = TcpListener::bind(bind_addr).await?;
        tracing::info!("Server listening on {}", bind_addr);

        loop {
            let (socket, addr) = listener.accept().await?;
            tracing::debug!(%addr, "New connection");
            // Track connection count
            self.store
                .stats_ref()
                .total_connections
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);

            let store = self.store.clone();
            let aof = self.aof.clone();

            tokio::spawn(async move {
                if let Err(e) = handle_connection(socket, store, aof).await {
                    tracing::error!(%addr, error = %e, "Connection error");
                }
                tracing::debug!(%addr, "Connection closed");
            });
        }
    }
}

async fn handle_connection(
    mut socket: tokio::net::TcpStream,
    store: Store,
    aof: Arc<RwLock<AofPersistence>>,
) -> Result<(), KvError> {
    let mut buf = vec![0u8; 4096];
    let mut pending = String::new();

    loop {
        let n = socket.read(&mut buf).await?;
        if n == 0 {
            break;
        }

        pending.push_str(&String::from_utf8_lossy(&buf[..n]));

        while let Some(pos) = pending.find('\n') {
            let line = pending[..pos].trim().to_string();
            pending = pending[pos + 1..].to_string();

            if line.is_empty() {
                continue;
            }

            let response = process_command(&line, &store, &aof).await;
            let response = protocol::format_response(response);
            socket.write_all(response.as_bytes()).await?;

            // If QUIT, close connection
            if let Ok(cmd) = protocol::parse_command(&line) {
                if cmd == Command::Quit {
                    return Ok(());
                }
            }
        }
    }

    Ok(())
}

async fn process_command(
    input: &str,
    store: &Store,
    aof: &Arc<RwLock<AofPersistence>>,
) -> Result<String, String> {
    let cmd = protocol::parse_command(input).map_err(|e| e.to_string())?;

    match cmd {
        Command::Ping { message } => {
            let msg = message.unwrap_or_else(|| "PONG".to_string());
            Ok(format!("{msg}\r\n"))
        }

        Command::Set {
            key,
            value,
            ttl_seconds,
        } => {
            {
                let aof = aof.read().await;
                aof.log_set(&key, &value, ttl_seconds)
                    .await
                    .map_err(|e| e.to_string())?;
            }
            store.set(key, value, ttl_seconds).await;
            Ok("+OK\r\n".to_string())
        }

        Command::Get { key } => match store.get(&key).await {
            Some(value) => Ok(format!("${}\r\n{value}\r\n", value.len())),
            None => Ok("$-1\r\n".to_string()),
        },

        Command::Del { key } => {
            {
                let aof = aof.read().await;
                aof.log_del(&key).await.map_err(|e| e.to_string())?;
            }
            match store.del(&key).await {
                Ok(()) => Ok(":1\r\n".to_string()),
                Err(KvError::KeyNotFound(_)) => Ok(":0\r\n".to_string()),
                Err(e) => Err(e.to_string()),
            }
        }

        Command::Expire { key, seconds } => {
            if !store.exists(&key).await {
                return Err(format!("Key not found: {key}"));
            }
            if let Some(value) = store.get(&key).await {
                {
                    let aof = aof.read().await;
                    aof.log_set(&key, &value, Some(seconds))
                        .await
                        .map_err(|e| e.to_string())?;
                }
                store.set(key, value, Some(seconds)).await;
                Ok(":1\r\n".to_string())
            } else {
                Err(format!("Key expired: {key}"))
            }
        }

        Command::Ttl { key } => match store.ttl(&key).await {
            Some(remaining) => Ok(format!(":{remaining}\r\n")),
            None => {
                if store.exists(&key).await {
                    Ok(":-1\r\n".to_string())
                } else {
                    Ok(":-2\r\n".to_string())
                }
            }
        },

        Command::Exists { key } => {
            if store.exists(&key).await {
                Ok(":1\r\n".to_string())
            } else {
                Ok(":0\r\n".to_string())
            }
        }

        Command::Keys => {
            let keys = store.keys().await;
            let mut response = format!("*{}\r\n", keys.len());
            for key in keys {
                response.push_str(&format!("${}\r\n{key}\r\n", key.len()));
            }
            Ok(response)
        }

        // ── Counter commands ──
        Command::Incr { key } => match store.incr(&key).await {
            Ok(new_val) => Ok(format!(":{new_val}\r\n")),
            Err(e) => Err(format!("{e}")),
        },

        Command::IncrBy { key, delta } => match store.incr_by(&key, delta).await {
            Ok(new_val) => Ok(format!(":{new_val}\r\n")),
            Err(e) => Err(format!("{e}")),
        },

        Command::Decr { key } => match store.decr(&key).await {
            Ok(new_val) => Ok(format!(":{new_val}\r\n")),
            Err(e) => Err(format!("{e}")),
        },

        Command::DecrBy { key, delta } => match store.decr_by(&key, delta).await {
            Ok(new_val) => Ok(format!(":{new_val}\r\n")),
            Err(e) => Err(format!("{e}")),
        },

        // ── Batch commands ──
        Command::MGet { keys } => {
            let results = store.mget(&keys).await;
            let mut response = format!("*{}\r\n", results.len());
            for val in results {
                match val {
                    Some(v) => response.push_str(&format!("${}\r\n{v}\r\n", v.len())),
                    None => response.push_str("$-1\r\n"),
                }
            }
            Ok(response)
        }

        Command::MSet { pairs } => {
            // Log each pair to AOF
            {
                let aof = aof.read().await;
                for (key, value) in &pairs {
                    aof.log_set(key, value, None)
                        .await
                        .map_err(|e| e.to_string())?;
                }
            }
            store.mset(pairs).await;
            Ok("+OK\r\n".to_string())
        }

        // ── Database-level commands ──
        Command::FlushDb => {
            let _removed = store.flushdb().await;
            Ok("+OK\r\n".to_string())
        }

        Command::Info => {
            let stats = store.stats_ref().snapshot();
            let mut body = String::from("KV-Store Server Info\n");
            let mut keys: Vec<&String> = stats.keys().collect();
            keys.sort();
            for k in keys {
                body.push_str(&format!("{k}:{}\n", stats[k]));
            }
            let body = body.trim_end().to_string();
            Ok(format!("${}\r\n{body}\r\n", body.len()))
        }

        Command::DbSize => {
            let size = store.dbsize().await;
            Ok(format!(":{size}\r\n"))
        }

        Command::Quit => Ok("+OK\r\n".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::AofPersistence;

    /// Helper: create a temporary Store + AofPersistence for testing.
    fn test_setup() -> (Store, Arc<RwLock<AofPersistence>>) {
        let tmp = std::env::temp_dir().join(format!("test_aof_{}.aof", uuid()));
        let _ = std::fs::remove_file(&tmp);
        let store = Store::new();
        let aof = Arc::new(RwLock::new(AofPersistence::new(tmp)));
        (store, aof)
    }

    fn uuid() -> String {
        use std::time::{SystemTime, UNIX_EPOCH};
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        format!("{ts}")
    }

    #[tokio::test]
    async fn test_process_ping() {
        let (store, aof) = test_setup();
        let result = process_command("PING", &store, &aof).await;
        assert_eq!(result.unwrap(), "PONG\r\n");
    }

    #[tokio::test]
    async fn test_process_set_and_get() {
        let (store, aof) = test_setup();
        let result = process_command("SET hello world", &store, &aof).await;
        assert_eq!(result.unwrap(), "+OK\r\n");

        let result = process_command("GET hello", &store, &aof).await;
        assert_eq!(result.unwrap(), "$5\r\nworld\r\n");
    }

    #[tokio::test]
    async fn test_process_incr_decr() {
        let (store, aof) = test_setup();
        let result = process_command("INCR hits", &store, &aof).await;
        assert_eq!(result.unwrap(), ":1\r\n");

        let result = process_command("INCRBY hits 9", &store, &aof).await;
        assert_eq!(result.unwrap(), ":10\r\n");

        let result = process_command("DECR hits", &store, &aof).await;
        assert_eq!(result.unwrap(), ":9\r\n");

        let result = process_command("DECRBY hits 4", &store, &aof).await;
        assert_eq!(result.unwrap(), ":5\r\n");
    }

    #[tokio::test]
    async fn test_process_mget_mset() {
        let (store, aof) = test_setup();
        let result = process_command("MSET a 1 b 2 c 3", &store, &aof).await;
        assert_eq!(result.unwrap(), "+OK\r\n");

        let result = process_command("MGET a b c d", &store, &aof).await;
        let expected = "*4\r\n$1\r\n1\r\n$1\r\n2\r\n$1\r\n3\r\n$-1\r\n";
        assert_eq!(result.unwrap(), expected);
    }

    #[tokio::test]
    async fn test_process_flushdb() {
        let (store, aof) = test_setup();
        process_command("SET x y", &store, &aof).await.unwrap();
        let result = process_command("FLUSHDB", &store, &aof).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_process_info() {
        let (store, aof) = test_setup();
        process_command("SET a b", &store, &aof).await.unwrap();
        let result = process_command("INFO", &store, &aof).await;
        let info = result.unwrap();
        assert!(info.contains("KV-Store"));
    }

    #[tokio::test]
    async fn test_process_dbsize() {
        let (store, aof) = test_setup();
        process_command("SET k1 v1", &store, &aof).await.unwrap();
        process_command("SET k2 v2", &store, &aof).await.unwrap();
        let result = process_command("DBSIZE", &store, &aof).await;
        assert_eq!(result.unwrap(), ":2\r\n");
    }

    #[tokio::test]
    async fn test_process_del_nonexistent() {
        let (store, aof) = test_setup();
        let result = process_command("DEL missing", &store, &aof).await;
        assert_eq!(result.unwrap(), ":0\r\n");
    }
}
