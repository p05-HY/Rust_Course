use std::fmt;
use std::io;

#[derive(Debug)]
pub enum KvError {
    Io(io::Error),
    Parse(String),
    KeyNotFound(String),
    Serialization(String),
    Internal(String),
}

impl fmt::Display for KvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KvError::Io(e) => write!(f, "I/O error: {e}"),
            KvError::Parse(msg) => write!(f, "Parse error: {msg}"),
            KvError::KeyNotFound(key) => write!(f, "Key not found: {key}"),
            KvError::Serialization(msg) => write!(f, "Serialization error: {msg}"),
            KvError::Internal(msg) => write!(f, "Internal error: {msg}"),
        }
    }
}

impl std::error::Error for KvError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            KvError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for KvError {
    fn from(e: io::Error) -> Self {
        KvError::Io(e)
    }
}

impl From<serde_json::Error> for KvError {
    fn from(e: serde_json::Error) -> Self {
        KvError::Serialization(e.to_string())
    }
}
