# KV-Store

一个迷你 Redis 风格的异步键值存储服务器（TCP 版），使用 Rust + Tokio 构建。

## 项目简介

KV-Store 是一个基于 TCP 协议的内存键值存储服务器，支持字符串类型的读写操作、键过期（TTL）以及 AOF（Append-Only File）日志持久化。服务器启动后可通过 `telnet`（Windows 需先启用）或 PowerShell TCP 脚本直接连接并发送文本命令进行交互，命令格式参考了 Redis 的 inline 命令风格。

本项目为 Rust 课程期末大作业（单人项目），旨在综合运用 Rust 语言的核心特性，包括所有权与借用、枚举与模式匹配、trait、泛型、异步编程、并发控制以及模块化工程组织。

## 功能概览

### 支持的命令

| 命令 | 格式 | 说明 |
|------|------|------|
| `SET` | `SET key value [EX seconds]` | 设置键值对，可选过期时间（秒） |
| `GET` | `GET key` | 获取键对应的值，键不存在或已过期返回空 |
| `MGET` | `MGET key [key ...]` | 批量获取多个键的值 |
| `MSET` | `MSET key value [key value ...]` | 批量设置多个键值对（原子操作） |
| `DEL` | `DEL key` | 删除指定键 |
| `INCR` | `INCR key` | 将键值原子加 1 |
| `INCRBY` | `INCRBY key delta` | 将键值原子加指定值（可为负） |
| `DECR` | `DECR key` | 将键值原子减 1 |
| `DECRBY` | `DECRBY key delta` | 将键值原子减指定值 |
| `EXPIRE` | `EXPIRE key seconds` | 为已有键设置过期时间 |
| `TTL` | `TTL key` | 查看键的剩余存活时间（秒） |
| `EXISTS` | `EXISTS key` | 检查键是否存在 |
| `KEYS` | `KEYS` | 列出当前所有键 |
| `FLUSHDB` | `FLUSHDB` | 清空当前数据库所有键 |
| `DBSIZE` | `DBSIZE` | 返回当前数据库键的数量 |
| `INFO` | `INFO` | 查看服务器运行统计信息 |
| `PING` | `PING [message]` | 测试连接，默认返回 PONG |
| `QUIT` | `QUIT` | 关闭当前连接 |

### 核心特性

- **并发处理**：每个客户端连接分配独立的异步任务（`tokio::spawn`），支持多客户端同时访问
- **线程安全存储**：使用 `Arc<RwLock<HashMap>>` 共享存储引擎，读多写少场景下最大化并发性能
- **原子计数器**：INCR/DECR/INCRBY/DECRBY 在写锁保护下保证原子性
- **批量操作**：MGET/MSET 在单次锁内完成批量读写，减少锁竞争
- **TTL 过期机制**：支持为键设置过期时间，读取时自动判定过期；后台定时任务定期清理过期键（间隔可配）
- **AOF 持久化**：每次写操作（SET/MSET/DEL）先追加写入磁盘日志文件再执行；服务重启时自动重放日志恢复全部数据
- **统计监控**：INFO 命令返回 total_sets/gets/dels/incrs/connections/expired_cleaned 等实时统计
- **配置文件**：支持 TOML 配置文件 + CLI 参数合并，灵活配置绑定地址、AOF 路径、清理间隔等

## 项目结构

```
kv-store/
├── Cargo.toml          # 项目配置与依赖
├── Cargo.lock          # 依赖锁定文件
└── src/
    ├── main.rs         # 程序入口，CLI 参数解析，启动调度
    ├── lib.rs          # 库入口，导出模块供集成测试使用
    ├── config.rs       # 配置管理（TOML 文件 + CLI 合并）
    ├── error.rs        # 自定义错误类型 KvError
    ├── store.rs        # 内存存储引擎（HashMap + RwLock + TTL + 统计）
    ├── protocol.rs     # 命令解析器与 RESP 响应构造
    ├── network.rs      # TCP 服务器（监听、连接处理、命令分发）
    └── persistence.rs  # AOF 日志持久化（追加写 + 启动重放）
└── tests/
    └── integration_test.rs  # 端到端集成测试（启动服务器 + TCP 连接）
```

## 依赖项

本项目依赖以下 Rust crate：

| Crate | 用途 |
|-------|------|
| `tokio` (full) | 异步运行时，TCP 网络 I/O，任务调度 |
| `chrono` | 时间处理（TTL 过期判定） |
| `tracing` + `tracing-subscriber` | 结构化日志 |
| `serde` + `serde_json` | 序列化/反序列化 |
| `thiserror` | 简化错误类型定义 |
| `toml` | TOML 配置文件解析 |

## 编译与运行

### 前置要求

- Rust 工具链 1.80+（需安装 `rustup`）
- Linux / macOS / Windows（需支持 Tokio 平台）

### 编译

```bash
cd kv-store
cargo build
```

### 运行

```bash
# 使用默认配置
cargo run

# 自定义绑定地址
cargo run -- --bind 0.0.0.0:8080

# 自定义 AOF 文件路径
cargo run -- --aof /path/to/data.aof

# 使用 TOML 配置文件
cargo run -- --config kv-store.toml

# 查看帮助
cargo run -- --help
```

### 交互示例

**方式一：Telnet（推荐，需先启用）**

管理员 PowerShell 运行一次 `dism /online /Enable-Feature /FeatureName:TelnetClient`，之后：

```powershell
telnet localhost 6379
```

> 注意：telnet 不显示你打的字，盲打命令按回车即可看到响应。

**方式二：PowerShell TCP 脚本（无需安装任何工具）**

```powershell
$c = New-Object Net.Sockets.TcpClient("127.0.0.1", 6379)
$s = $c.GetStream()
$w = New-Object IO.StreamWriter($s); $w.AutoFlush = $true
$r = New-Object IO.StreamReader($s)

function cmd($cmd) {
    $w.WriteLine($cmd)
    $line1 = $r.ReadLine()
    # 数组响应 (*n)：循环读取 n 个元素
    if ($line1 -match '^\*(\d+)$') {
        $count = [int]$Matches[1]
        Write-Host $line1
        for ($i = 0; $i -lt $count; $i++) {
            $elem = $r.ReadLine()
            Write-Host $elem
            # 如果元素是 Bulk String，再读数据行
            if ($elem -match '^\$\d+$') {
                Write-Host $r.ReadLine()
            }
        }
    }
    # Bulk String 响应 ($数字)：再读一行数据
    elseif ($line1 -match '^\$\d+$') {
        Write-Host "$line1`n$($r.ReadLine())"
    }
    # 简单响应（+OK, :1, $-1, -ERR, 文本）
    else {
        Write-Host $line1
    }
}

# 交互示例：
cmd "SET name Alice"   # -> +OK
cmd "GET name"          # -> $5  Alice
cmd "SET city Beijing EX 60"  # -> +OK
cmd "EXISTS name"       # -> :1
cmd "TTL city"          # -> :56
cmd "KEYS"              # -> *2  name  city
cmd "DEL name"          # -> :1
cmd "GET name"          # -> $-1
cmd "PING hello"        # -> hello
cmd "INCR views"        # -> :1
cmd "INCRBY views 9"    # -> :10
cmd "INFO"              # -> 统计信息
cmd "QUIT"              # -> +OK
$c.Close()
```

## 运行测试

```bash
# 运行所有测试（66 单元 + 17 集成 = 83 个测试用例）
cargo test

# 查看测试输出
cargo test -- --nocapture

# 仅运行单元测试
cargo test --lib

# 仅运行集成测试
cargo test --test integration_test

# 运行特定模块的测试
cargo test store
cargo test protocol
cargo test persistence
```

## 代码质量检查

```bash
# 格式化检查
cargo fmt --check

# 自动格式化
cargo fmt

# Clippy 静态检查（零警告）
cargo clippy -- -D warnings
```

## 持久化机制说明

KV-Store 采用 AOF（Append-Only File）持久化策略：

1. **写入时**：每次 `SET` 或 `DEL` 命令执行前，先将命令以文本形式追加写入 AOF 日志文件，并调用 `flush` 确保落盘
2. **恢复时**：服务启动时同步读取 AOF 文件，逐行解析并按时间顺序重放 SET/DEL 操作，恢复内存数据
3. **过期处理**：恢复完成后自动过滤已过期的键

AOF 文件中值的空格和换行符会进行转义处理（空格转 `\s`，换行转 `\n`），保证数据完整性。

## 设计决策

- **为何使用 `RwLock` 而非 `Mutex`**：KV 存储的典型场景是读远多于写。`RwLock` 允许多个读操作并发进行，只有写操作才互斥，比 `Mutex` 在全互斥下有更好的读并发性能
- **为何使用 AOF 而非 RDB 快照**：AOF 实现更简单，每条命令立即落盘，数据安全性更高（最多丢失一条命令）；RDB 需要全量序列化，实现复杂且频率较低时可能丢失更多数据
- **为何在 `persistence.rs` 中使用同步 I/O**：`load_from_disk` 在 `tokio::main` 启动前调用（在 `main` 函数体内但异步运行时尚未完全展开时），使用 `std::fs` 可避免引入不必要的异步复杂度，且启动时阻塞加载不影响运行时性能
- **为何避免生命周期标注**：协议解析器中使用 `String` 而非 `&str` 作为命令字段类型。这样做虽然多几次内存分配，但避免了跨异步任务边界传递引用带来的生命周期复杂性，使代码更易理解和维护

## Rust 核心特性运用

| 特性 | 运用位置 |
|------|----------|
| 所有权与借用 | `Store` 通过 `Arc` 共享所有权，`RwLock` 的 `read()`/`write()` 返回 RAII 守卫 |
| 枚举（enum） | `KvError`（错误变体）、`Command`（17 种命令）、`ParseError`（解析错误） |
| 模式匹配（match） | 命令解析 `match command.as_str()`、错误处理 `match self`、CLI 参数解析 |
| Trait | `Display`、`Error`、`From`、`Default`、`Deserialize` |
| 泛型 | `HashMap<String, ValueEntry>`、`Arc<RwLock<HashMap<...>>>`、`BufReader<TcpStream>` |
| 原子类型 | `AtomicU64`（统计计数器，lock-free 更新） |
| 异步编程 | `async fn` + `tokio::spawn` + `tokio::net::TcpListener` |
| 并发原语 | `Arc`（原子引用计数）+ `RwLock`（读写锁）+ `AtomicU64`（无锁计数器） |
