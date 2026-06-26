//! Integration tests for KV-Store.
//!
//! These tests start a real server on a random port, connect via TCP,
//! and exercise the full command suite end-to-end.

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use kv_store::persistence::AofPersistence;
use kv_store::store::Store;

/// Start a test server on a random port. Returns the bind address.
async fn start_test_server(store: Store, aof: AofPersistence) -> String {
    let server = kv_store::network::Server::new(store, aof);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("Failed to bind");
    let addr = listener.local_addr().unwrap().to_string();
    let addr_srv = addr.clone();
    tokio::spawn(async move {
        drop(listener);
        let _ = server.run(&addr_srv).await;
    });
    tokio::time::sleep(tokio::time::Duration::from_millis(200)).await;
    addr
}

fn test_setup() -> (Store, AofPersistence) {
    let tmp = std::env::temp_dir().join(format!("itest_{}.aof", uuid()));
    let _ = std::fs::remove_file(&tmp);
    (Store::new(), AofPersistence::new(tmp))
}

fn uuid() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    format!(
        "{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}

/// Send a command and return the server's full RESP response.
/// Handles single-line (Simple String, Integer, Error, Null Bulk)
/// and multi-line Bulk String / Array responses.
async fn command(addr: &str, cmd: &str) -> String {
    let mut stream = TcpStream::connect(addr).await.expect("connect");
    stream
        .write_all(format!("{cmd}\n").as_bytes())
        .await
        .expect("write");
    let mut reader = BufReader::new(&mut stream);

    let mut first = String::new();
    reader.read_line(&mut first).await.expect("read");
    let first = first
        .trim_end_matches('\n')
        .trim_end_matches('\r')
        .to_string();

    // Bulk String: $len\r\ndata\r\n
    if first.starts_with('$') && first != "$-1" {
        let mut data = String::new();
        reader.read_line(&mut data).await.expect("bulk data");
        let data = data
            .trim_end_matches('\n')
            .trim_end_matches('\r')
            .to_string();
        return format!("{first}\n{data}");
    }

    // Array: *count\r\n[element...]
    if first.starts_with('*') {
        let count: usize = first[1..].parse().unwrap_or(0);
        let mut out = first.clone();
        for _ in 0..count {
            let mut hdr = String::new();
            reader.read_line(&mut hdr).await.expect("array hdr");
            let hdr = hdr
                .trim_end_matches('\n')
                .trim_end_matches('\r')
                .to_string();
            out.push('\n');
            out.push_str(&hdr);
            if hdr.starts_with('$') && hdr != "$-1" {
                let mut item = String::new();
                reader.read_line(&mut item).await.expect("array data");
                let item = item
                    .trim_end_matches('\n')
                    .trim_end_matches('\r')
                    .to_string();
                out.push('\n');
                out.push_str(&item);
            }
        }
        return out;
    }

    first
}

// ═══════════════════════════════════════════════════════════════════
// Tests
// ═══════════════════════════════════════════════════════════════════

#[tokio::test]
async fn test_ping_pong() {
    let (s, a) = test_setup();
    let addr = start_test_server(s, a).await;
    assert_eq!(command(&addr, "PING").await, "PONG");
}

#[tokio::test]
async fn test_ping_with_message() {
    let (s, a) = test_setup();
    let addr = start_test_server(s, a).await;
    assert_eq!(command(&addr, "PING hello").await, "hello");
}

#[tokio::test]
async fn test_set_get_del() {
    let (s, a) = test_setup();
    let addr = start_test_server(s, a).await;

    assert_eq!(command(&addr, "SET k v").await, "+OK");
    let get = command(&addr, "GET k").await;
    assert!(get.contains('v'), "GET k = {get}");
    assert_eq!(command(&addr, "DEL k").await, ":1");
    assert_eq!(command(&addr, "GET k").await, "$-1");
}

#[tokio::test]
async fn test_set_with_ttl() {
    let (s, a) = test_setup();
    let addr = start_test_server(s, a).await;

    assert_eq!(command(&addr, "SET tmp val EX 2").await, "+OK");
    let ttl = command(&addr, "TTL tmp").await;
    assert!(ttl.starts_with(':'), "TTL = {ttl}");

    // Wait long enough for the key to expire
    tokio::time::sleep(tokio::time::Duration::from_millis(2500)).await;
    assert_eq!(command(&addr, "GET tmp").await, "$-1");
}

#[tokio::test]
async fn test_exists_keys() {
    let (s, a) = test_setup();
    let addr = start_test_server(s, a).await;

    command(&addr, "SET a 1").await;
    command(&addr, "SET b 2").await;
    assert_eq!(command(&addr, "EXISTS a").await, ":1");
    assert_eq!(command(&addr, "EXISTS nope").await, ":0");
    assert!(command(&addr, "KEYS").await.starts_with('*'));
}

#[tokio::test]
async fn test_incr_decr() {
    let (s, a) = test_setup();
    let addr = start_test_server(s, a).await;

    assert_eq!(command(&addr, "INCR c").await, ":1");
    assert_eq!(command(&addr, "INCRBY c 9").await, ":10");
    assert_eq!(command(&addr, "DECR c").await, ":9");
    assert_eq!(command(&addr, "DECRBY c 4").await, ":5");
    let get = command(&addr, "GET c").await;
    assert!(get.contains('5'), "GET c = {get}");
}

#[tokio::test]
async fn test_incr_on_non_int() {
    let (s, a) = test_setup();
    let addr = start_test_server(s, a).await;
    command(&addr, "SET name Alice").await;
    let resp = command(&addr, "INCR name").await;
    assert!(resp.starts_with("-ERR"), "INC name = {resp}");
}

#[tokio::test]
async fn test_mget_mset() {
    let (s, a) = test_setup();
    let addr = start_test_server(s, a).await;

    assert_eq!(command(&addr, "MSET x 10 y 20").await, "+OK");
    let resp = command(&addr, "MGET x y z").await;
    assert!(resp.contains("10"), "MGET = {resp}");
    assert!(resp.contains("20"), "MGET = {resp}");
    assert!(resp.contains("$-1"), "MGET = {resp}");
}

#[tokio::test]
async fn test_flushdb_dbsize() {
    let (s, a) = test_setup();
    let addr = start_test_server(s, a).await;

    command(&addr, "SET a 1").await;
    command(&addr, "SET b 2").await;
    assert_eq!(command(&addr, "DBSIZE").await, ":2");
    assert_eq!(command(&addr, "FLUSHDB").await, "+OK");
    assert_eq!(command(&addr, "DBSIZE").await, ":0");
}

#[tokio::test]
async fn test_info() {
    let (s, a) = test_setup();
    let addr = start_test_server(s, a).await;
    command(&addr, "SET foo bar").await;
    let resp = command(&addr, "INFO").await;
    assert!(resp.contains("KV-Store"), "INFO = {resp}");
}

#[tokio::test]
async fn test_unknown_cmd() {
    let (s, a) = test_setup();
    let addr = start_test_server(s, a).await;
    let resp = command(&addr, "BOGUS").await;
    assert!(resp.starts_with("-ERR"), "BOGUS = {resp}");
}

#[tokio::test]
async fn test_case_insensitive() {
    let (s, a) = test_setup();
    let addr = start_test_server(s, a).await;
    assert_eq!(command(&addr, "set k v").await, "+OK");
    let get = command(&addr, "GET k").await;
    assert!(get.contains('v'), "GET k = {get}");
}

#[tokio::test]
async fn test_concurrent() {
    let (s, a) = test_setup();
    let addr = start_test_server(s, a).await;

    let mut h = vec![];
    for i in 0..5 {
        let a = addr.clone();
        h.push(tokio::spawn(async move {
            let k = format!("c{i}");
            let v = format!("v{i}");
            assert_eq!(command(&a, &format!("SET {k} {v}")).await, "+OK");
            let get = command(&a, &format!("GET {k}")).await;
            assert!(get.contains(&v), "Client {i}: {get}");
        }));
    }
    for j in h {
        j.await.unwrap();
    }
}

#[tokio::test]
async fn test_del_nonexistent() {
    let (s, a) = test_setup();
    let addr = start_test_server(s, a).await;
    assert_eq!(command(&addr, "DEL ghost").await, ":0");
}

#[tokio::test]
async fn test_ttl_persistent() {
    let (s, a) = test_setup();
    let addr = start_test_server(s, a).await;
    command(&addr, "SET perm val").await;
    assert_eq!(command(&addr, "TTL perm").await, ":-1");
}

#[tokio::test]
async fn test_ttl_missing() {
    let (s, a) = test_setup();
    let addr = start_test_server(s, a).await;
    assert_eq!(command(&addr, "TTL ghost").await, ":-2");
}

#[tokio::test]
async fn test_expire_cmd() {
    let (s, a) = test_setup();
    let addr = start_test_server(s, a).await;
    command(&addr, "SET data val").await;
    assert_eq!(command(&addr, "EXPIRE data 2").await, ":1");
    let ttl = command(&addr, "TTL data").await;
    assert!(ttl.starts_with(':'), "TTL = {ttl}");
}
