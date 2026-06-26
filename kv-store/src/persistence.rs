use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use tokio::fs;
use tokio::io::AsyncWriteExt;

use crate::error::KvError;
use crate::store::ValueEntry;

/// AOF (Append-Only File) persistence manager.
///
/// Every write operation (SET/DEL) is appended to a log file;
/// on restart, the log is replayed to recover all data.
pub struct AofPersistence {
    file_path: PathBuf,
}

impl AofPersistence {
    /// Create a new AOF persistence manager.
    pub fn new(file_path: PathBuf) -> Self {
        AofPersistence { file_path }
    }

    /// Log a SET command to the AOF file.
    pub async fn log_set(
        &self,
        key: &str,
        value: &str,
        ttl_seconds: Option<u64>,
    ) -> Result<(), KvError> {
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file_path)
            .await?;

        let escaped_key = key.replace('\n', "\\n").replace(' ', "\\s");
        let escaped_val = value.replace('\n', "\\n").replace(' ', "\\s");

        let line = match ttl_seconds {
            Some(ttl) => format!("SET {escaped_key} {escaped_val} EX {ttl}\n"),
            None => format!("SET {escaped_key} {escaped_val}\n"),
        };

        file.write_all(line.as_bytes()).await?;
        file.flush().await?;
        Ok(())
    }

    /// Log a DEL command to the AOF file.
    pub async fn log_del(&self, key: &str) -> Result<(), KvError> {
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file_path)
            .await?;

        let line = format!("DEL {key}\n");
        file.write_all(line.as_bytes()).await?;
        file.flush().await?;
        Ok(())
    }

    /// Replay data from the AOF file.
    ///
    /// This is a synchronous method because it runs at startup before
    /// the async runtime is fully active.
    pub fn load_from_disk(&self) -> Result<HashMap<String, ValueEntry>, KvError> {
        let mut data = HashMap::<String, ValueEntry>::new();

        let file = match std::fs::File::open(&self.file_path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(data);
            }
            Err(e) => return Err(KvError::Io(e)),
        };

        let reader = BufReader::new(file);
        let now = chrono::Utc::now();

        for line_result in reader.lines() {
            let line = line_result?;
            let line = line.trim().to_string();
            if line.is_empty() {
                continue;
            }

            let parts: Vec<&str> = line.splitn(2, ' ').collect();
            if parts.is_empty() {
                continue;
            }

            match parts[0] {
                "SET" => {
                    let rest = parts.get(1).unwrap_or(&"");
                    let (key, value, ttl_seconds) = parse_aof_set(rest);
                    let expires_at =
                        ttl_seconds.map(|sec| now + chrono::Duration::seconds(sec as i64));
                    data.insert(key, ValueEntry { value, expires_at });
                }
                "DEL" => {
                    let key = parts.get(1).map(|s| s.to_string());
                    if let Some(k) = key {
                        data.remove(&k);
                    }
                }
                _ => {
                    tracing::warn!("Skipping unknown AOF command: {}", parts[0]);
                }
            }
        }

        // Remove expired keys
        data.retain(|_, entry| entry.expires_at.is_none_or(|exp| now <= exp));

        Ok(data)
    }
}

/// Parse the rest of a SET command in the AOF file.
/// Returns (key, value, ttl_seconds).
fn parse_aof_set(rest: &str) -> (String, String, Option<u64>) {
    let mut parts: Vec<&str> = rest.split(' ').collect();
    let mut ttl_seconds: Option<u64> = None;

    if parts.len() >= 3 && parts[parts.len() - 2] == "EX" {
        if let Ok(secs) = parts[parts.len() - 1].parse::<u64>() {
            ttl_seconds = Some(secs);
            parts.truncate(parts.len() - 2);
        }
    }

    let key = parts.first().map(|s| unescape_aof(s)).unwrap_or_default();
    let value = if parts.len() > 1 {
        unescape_aof(&parts[1..].join(" "))
    } else {
        String::new()
    };

    (key, value, ttl_seconds)
}

fn unescape_aof(s: &str) -> String {
    s.replace("\\s", " ").replace("\\n", "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_load_empty_file() {
        let dir = std::env::temp_dir();
        let path = dir.join("test_empty.aof");
        let _ = std::fs::remove_file(&path);

        let aof = AofPersistence::new(path.clone());
        let data = aof.load_from_disk().unwrap();
        assert!(data.is_empty());
    }

    #[test]
    fn test_load_set_and_del() {
        let dir = std::env::temp_dir();
        let path = dir.join("test_set_del.aof");

        use std::io::Write;
        let mut file = std::fs::File::create(&path).unwrap();
        writeln!(file, "SET k1 v1").unwrap();
        writeln!(file, "SET k2 v2 EX 3600").unwrap();
        writeln!(file, "DEL k1").unwrap();
        drop(file);

        let aof = AofPersistence::new(path.clone());
        let data = aof.load_from_disk().unwrap();

        assert!(!data.contains_key("k1"));
        assert!(data.contains_key("k2"));
        assert_eq!(data["k2"].value, "v2");
        assert!(data["k2"].expires_at.is_some());

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn test_parse_aof_set_basic() {
        let (key, value, ttl) = parse_aof_set("mykey myvalue");
        assert_eq!(key, "mykey");
        assert_eq!(value, "myvalue");
        assert_eq!(ttl, None);
    }

    #[test]
    fn test_parse_aof_set_with_ttl() {
        let (key, value, ttl) = parse_aof_set("mykey myvalue EX 120");
        assert_eq!(key, "mykey");
        assert_eq!(value, "myvalue");
        assert_eq!(ttl, Some(120));
    }
}
