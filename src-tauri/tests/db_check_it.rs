// 数据库检查的真库集成测试：直接调用 db::check_database，验证它能跑通并给出合理结论。
//
// 默认跳过；本地用 WMS_DB_IT=1 触发。
//   $env:WMS_DB_IT='1'; cargo test --test db_check_it -- --nocapture
//
// 这个测试存在的理由：上一版检查代码用手写 SQL 在 Python 里验证过，
// 但真实运行时报了 "BIGINT UNSIGNED is not compatible with i64" ——
// 说明必须让 Rust 自己跑一遍解码路径。

#![allow(dead_code)]

use sqlx::mysql::MySqlConnectOptions;
use sqlx::MySqlPool;

#[path = "../src/secret.rs"]
mod secret;
#[path = "../src/config.rs"]
mod config;
#[path = "../src/db.rs"]
mod db;
#[path = "../src/progress.rs"]
mod progress;
// db.rs 依赖 crate::orders（系统设置 / 工单字段写库层），测试 crate 必须一并声明。
#[path = "../src/orders.rs"]
mod orders;

use config::AppConfig;

fn db_it_enabled() -> bool {
    matches!(std::env::var("WMS_DB_IT"), Ok(v) if v == "1")
}

#[tokio::test]
async fn check_database_runs_against_real_schema() {
    if !db_it_enabled() {
        eprintln!("跳过：设置 WMS_DB_IT=1 启用真实库测试");
        return;
    }
    let cfg = AppConfig::load();
    if cfg.db_pw.is_empty() {
        eprintln!("跳过：未配置 {}（.env 或凭据管理器）", cfg.db_pw_key);
        return;
    }
    let options: MySqlConnectOptions = cfg
        .database_url()
        .parse()
        .expect("连接串应可解析");
    let pool = MySqlPool::connect_with(options)
        .await
        .expect("应能连接数据库");

    let report = db::check_database(&pool, &cfg.db_name, &cfg.db_host)
        .await
        .expect("数据库检查不应失败（含 BIGINT UNSIGNED 解码）");

    println!("库: {}@{}", report.db_name, report.db_host);
    println!(
        "异常 {} / 注意 {} / 正常 {}",
        report.error_count, report.warn_count, report.ok_count
    );
    for item in &report.items {
        println!("  [{}] {} :: {}", item.level, item.name, item.detail);
    }
    println!("表规模:");
    for stat in &report.tables {
        println!(
            "  {} rows={} data={:.1}MB index={:.1}MB per_row={}B",
            stat.table, stat.rows, stat.data_mb, stat.index_mb, stat.bytes_per_row
        );
    }

    // 必需表全部存在时，不应有 error 级结论（error 专指会导致功能不可用的问题）
    let missing_tables: Vec<&str> = report
        .items
        .iter()
        .filter(|i| i.group == "表结构" && i.level == "error")
        .map(|i| i.name.as_str())
        .collect();
    assert!(
        missing_tables.is_empty(),
        "必需表缺失: {missing_tables:?}"
    );

    // 表规模必须能解码出来（这是上一版报错的地方）
    assert!(!report.tables.is_empty(), "应至少返回一张表的规模");
    assert!(
        report.tables.iter().any(|t| t.table == "mcs_by_takuya_logs"),
        "日志表应出现在规模列表里"
    );

    // 版本与字符集应可读
    assert!(!report.server_version.is_empty(), "应读到 MySQL 版本");

    pool.close().await;
}

/// 修复逻辑：幂等 + 不改业务数据。
/// 这里不真的删表/删索引去制造故障（会破坏生产库），而是验证：
///   1) 已修好的项再次调用返回「无需修复」，且不报错；
///   2) 修复已存在的索引不会重复创建；
///   3) 非法 key 被拒绝（白名单）。
#[tokio::test]
async fn fixes_are_idempotent_and_whitelisted() {
    if !db_it_enabled() {
        eprintln!("跳过：设置 WMS_DB_IT=1 启用真实库测试");
        return;
    }
    let cfg = AppConfig::load();
    if cfg.db_pw.is_empty() {
        eprintln!("跳过：未配置 {}", cfg.db_pw_key);
        return;
    }
    let options: MySqlConnectOptions = cfg.database_url().parse().expect("连接串应可解析");
    let pool = MySqlPool::connect_with(options).await.expect("应能连接数据库");

    // 1) 白名单：非法 key 解析为 None
    assert!(db::FixKind::parse("drop_database").is_none());
    assert!(db::FixKind::parse("mcs_by_takuya_users").is_none());
    assert!(db::FixKind::parse("").is_none());
    assert!(db::FixKind::parse("audit_table").is_some());
    assert!(db::FixKind::parse("logs_order_time_index").is_some());

    // 2) 幂等：对全部可修复项连续调用两次
    for kind in db::FIXABLE {
        let first = db::apply_fix(&pool, kind).await.expect("首次修复不应失败");
        println!("fix {} => applied={} {}", first.key, first.applied, first.message);
        let second = db::apply_fix(&pool, kind)
            .await
            .expect("重复修复不应失败（幂等）");
        assert!(
            !second.applied,
            "第二次调用应报告无需修复: {} / {}",
            second.key, second.message
        );
    }

    // 3) 修复后检查项应全部为 ok（结构类）
    let report = db::check_database(&pool, &cfg.db_name, &cfg.db_host)
        .await
        .expect("检查应成功");
    let remaining: Vec<&str> = report
        .items
        .iter()
        .filter(|i| i.fix_key.is_some())
        .map(|i| i.name.as_str())
        .collect();
    assert!(
        remaining.is_empty(),
        "修复后不应再有可修复项，剩余: {remaining:?}"
    );

    pool.close().await;
}
