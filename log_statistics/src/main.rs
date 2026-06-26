use std::collections::HashMap;
use std::thread;
use std::time::Instant;

// ─────────────────────────────────────────────
// 日志解析
// ─────────────────────────────────────────────

/// 解析单行日志，提取 `service=` 与 `level=` 字段，返回 (服务名, 日志级别)。
///
/// 日志格式假设为以空白分隔的 key=value 对，例如：
///   "service=auth level=ERROR msg=login failed"
///
/// 实现思路：
///   1. 按空白切分整行，得到若干 token。
///   2. 对每个 token 以第一个 `=` 为界，分成 key / value。
///   3. 匹配 key 为 "service" 或 "level" 时记录对应值。
///   4. 两者均存在时才返回 Some，否则返回 None（跳过无效行）。
fn parse_log_line(line: &str) -> Option<(&str, &str)> {
    // 使用 &str 而非 String，避免不必要的堆分配
    let mut service: Option<&str> = None;
    let mut level: Option<&str> = None;

    for token in line.split_whitespace() {
        // splitn(2, '=') 最多分出 2 段，防止 value 中含 '=' 时被误切
        let mut kv = token.splitn(2, '=');
        if let (Some(key), Some(value)) = (kv.next(), kv.next()) {
            match key {
                "service" => service = Some(value),
                "level"   => level   = Some(value),
                _         => {}
            }
        }
    }

    // 两个字段都找到才视为有效日志行
    match (service, level) {
        (Some(s), Some(l)) => Some((s, l)),
        _                  => None,
    }
}

// ─────────────────────────────────────────────
// 线程局部统计结构
// ─────────────────────────────────────────────

/// 保存单个线程对其分配分片的统计结果：
///   - `level_count`        : 各日志级别出现次数
///   - `service_error_count`: 各服务的 ERROR 次数
///
/// 每个线程独占一份，无锁写入，最终合并到全局结果。
struct LocalStats {
    level_count:         HashMap<String, u32>,
    service_error_count: HashMap<String, u32>,
}

impl LocalStats {
    fn new() -> Self {
        Self {
            level_count:         HashMap::new(),
            service_error_count: HashMap::new(),
        }
    }

    /// 处理一行日志：
    ///   1. 调用 `parse_log_line` 解析出服务名与级别。
    ///   2. 无论级别，都累加 `level_count`。
    ///   3. 若级别为 "ERROR"，同时累加 `service_error_count`。
    fn process_line(&mut self, line: &str) {
        if let Some((service, level)) = parse_log_line(line) {
            *self.level_count.entry(level.to_string()).or_insert(0) += 1;
            if level == "ERROR" {
                *self.service_error_count.entry(service.to_string()).or_insert(0) += 1;
            }
        }
    }

    /// 将本线程的局部统计合并（累加）到全局 HashMap 中。
    /// 消耗 self（move），避免额外克隆。
    fn merge_into(
        self,
        global_level: &mut HashMap<String, u32>,
        global_error: &mut HashMap<String, u32>,
    ) {
        for (k, v) in self.level_count {
            *global_level.entry(k).or_insert(0) += v;
        }
        for (k, v) in self.service_error_count {
            *global_error.entry(k).or_insert(0) += v;
        }
    }
}

// ─────────────────────────────────────────────
// 单线程统计
// ─────────────────────────────────────────────

/// 在调用线程中顺序遍历全部日志行，统计级别计数与服务错误数。
///
/// 用于与多线程版本做正确性对比及性能基准。
fn single_thread_stats(logs: &[&str]) -> (HashMap<String, u32>, HashMap<String, u32>) {
    let mut level_count         = HashMap::new();
    let mut service_error_count = HashMap::new();

    for line in logs {
        if let Some((service, level)) = parse_log_line(line) {
            *level_count.entry(level.to_string()).or_insert(0) += 1;
            if level == "ERROR" {
                *service_error_count.entry(service.to_string()).or_insert(0) += 1;
            }
        }
    }

    (level_count, service_error_count)
}

// ─────────────────────────────────────────────
// 多线程统计（使用 thread::scope 修复生命周期问题）
// ─────────────────────────────────────────────

/// 将日志切片均分给 `num_threads` 个线程并行处理，最终合并结果。
///
/// # 修复说明（原始版本的 E0521 错误）
///
/// 原实现使用 `thread::spawn`，其闭包要求 `'static`（线程可能在函数返回后
/// 继续运行），但 `logs` 是函数参数借用，生命周期不满足 `'static`，因此
/// 编译器拒绝。
///
/// 修复方案：改用 **`thread::scope`**（Rust 1.63 稳定）。
/// `scope` 保证所有子线程在作用域结束前全部 join，因此编译器可以证明
/// 子线程的生命周期不超过借用 `logs` 的生命周期，无需 `'static` 约束。
/// 这样既无需将 `&str` 转成 `String`（减少分配），也无需 `Arc<Mutex<...>>`
/// 来跨线程共享数据（每个线程直接持有各自 `LocalStats`，join 后在主线程收集）。
///
/// # 并行策略
///
/// 1. 计算每个线程应处理的分片大小（向上取整，最后一个线程可能略少）。
/// 2. 在 scope 内为每个非空分片 spawn 一个线程，线程结束时返回 `LocalStats`。
/// 3. scope 结束时自动 join 所有线程，收集各线程的 `LocalStats`。
/// 4. 依次调用 `merge_into` 将局部结果累加到全局 HashMap。
fn multi_thread_stats(
    logs: &[&str],
    num_threads: usize,
) -> (HashMap<String, u32>, HashMap<String, u32>) {
    // 向上取整切片大小，保证所有行都被覆盖
    let chunk_size = (logs.len() + num_threads - 1) / num_threads;

    // thread::scope 接受一个闭包，闭包内可以 spawn 借用外部栈数据的线程。
    // 所有在 scope 内 spawn 的线程会在闭包结束时自动 join。
    let local_results: Vec<LocalStats> = thread::scope(|s| {
        // 收集每个线程的 JoinHandle，Handle 携带线程返回的 LocalStats
        let handles: Vec<_> = logs
            .chunks(chunk_size)            // 按 chunk_size 切分，得到若干 &[&str]
            .map(|chunk| {
                // spawn 的闭包借用 chunk（&[&str]），生命周期由 scope 保证安全
                s.spawn(move || {
                    let mut stats = LocalStats::new();
                    for line in chunk {
                        stats.process_line(line);
                    }
                    stats  // 将 LocalStats 作为线程返回值
                })
            })
            .collect();

        // 等待所有线程完成，收集各线程返回的 LocalStats
        handles
            .into_iter()
            .map(|h| h.join().expect("子线程 panic"))
            .collect()
    });

    // 主线程串行合并各局部结果（无竞争，无锁）
    let mut global_level_count         = HashMap::new();
    let mut global_service_error_count = HashMap::new();
    for stats in local_results {
        stats.merge_into(&mut global_level_count, &mut global_service_error_count);
    }

    (global_level_count, global_service_error_count)
}

// ─────────────────────────────────────────────
// 结果打印
// ─────────────────────────────────────────────

/// 以排序后的键顺序打印两张统计表，便于结果对比与阅读。
fn print_results(
    level_count:         &HashMap<String, u32>,
    service_error_count: &HashMap<String, u32>,
) {
    println!("level_count:");
    println!("{{");
    let mut levels: Vec<&String> = level_count.keys().collect();
    levels.sort();
    for level in levels {
        println!("  \"{}\": {},", level, level_count[level]);
    }
    println!("}}");

    println!("\nservice_error_count:");
    println!("{{");
    let mut services: Vec<&String> = service_error_count.keys().collect();
    services.sort();
    for service in services {
        println!("  \"{}\": {},", service, service_error_count[service]);
    }
    println!("}}");
}

// ─────────────────────────────────────────────
// 入口
// ─────────────────────────────────────────────

fn main() {
    // 原始日志样本（6 行）
    let logs = vec![
        "service=auth    level=ERROR msg=login failed",
        "service=order   level=WARN  msg=slow query",
        "service=payment level=ERROR msg=timeout",
        "service=auth    level=ERROR msg=password wrong",
        "service=order   level=INFO  msg=create order",
        "service=payment level=WARN  msg=retry",
    ];

    // 重复 10000 倍，放大数据量以使性能差异可见
    let large_logs: Vec<&str> = logs.repeat(10000);
    println!("日志总行数: {}", large_logs.len());

    // ── 单线程 ──
    let t0 = Instant::now();
    let (single_level, single_error) = single_thread_stats(&large_logs);
    let single_duration = t0.elapsed();

    // ── 多线程（4 线程）──
    let t1 = Instant::now();
    let (multi_level, multi_error) = multi_thread_stats(&large_logs, 4);
    let multi_duration = t1.elapsed();

    // ── 正确性验证 ──
    assert_eq!(single_level, multi_level,  "level_count 不一致！");
    assert_eq!(single_error, multi_error,  "service_error_count 不一致！");
    println!("\n结果验证通过：单线程与多线程统计一致。");

    // ── 打印统计结果 ──
    println!("\n--- 统计结果 ---");
    print_results(&single_level, &single_error);

    // ── 性能对比 ──
    println!("\n--- 性能对比 ---");
    println!("单线程耗时: {:?}", single_duration);
    println!("多线程耗时: {:?}", multi_duration);
    println!(
        "加速比: {:.2}x",
        single_duration.as_secs_f64() / multi_duration.as_secs_f64()
    );
}