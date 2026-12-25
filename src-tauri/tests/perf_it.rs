// 对比：旧实现（逐单全量扫日志）与新实现（按 order_id 预分桶）的真实耗时。
//
// 默认跳过；本地用 WMS_DB_IT=1 触发。
//   $env:WMS_DB_IT='1'; cargo test --test perf_it -- --nocapture --test-threads=1

#![allow(dead_code)]

use std::time::Instant;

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

use progress::{calculate_art_status, calculate_edit_status, LogEvidence};

async fn connect() -> Option<MySqlPool> {
    let cfg = config::AppConfig::load();
    if cfg.db_pw.is_empty() {
        return None;
    }
    let options: MySqlConnectOptions = cfg.database_url().parse().ok()?;
    MySqlPool::connect_with(options).await.ok()
}

/// 旧写法：每张工单都扫一遍全部日志。
fn scan_per_order(
    orders: &[serde_json::Value],
    logs: &[LogEvidence],
) -> Vec<(String, String)> {
    orders
        .iter()
        .map(|order| {
            let input = db::to_progress_input(order);
            let marker = format!("工单ID={}", input.id);
            let own: Vec<LogEvidence> = logs
                .iter()
                .filter(|log| log.details.as_ref().is_some_and(|text| text.contains(&marker)))
                .cloned()
                .collect();
            (
                calculate_art_status(&input, &own),
                calculate_edit_status(&input, &own),
            )
        })
        .collect()
}

/// 新写法：先按 `order_id` 分桶，再逐单取。
fn bucket_by_order(
    orders: &[serde_json::Value],
    logs: &[LogEvidence],
) -> Vec<(String, String)> {
    let mut by_order: std::collections::HashMap<&str, Vec<LogEvidence>> =
        std::collections::HashMap::with_capacity(orders.len());
    for log in logs {
        if let Some(order_id) = log.order_id.as_deref() {
            by_order.entry(order_id).or_default().push(log.clone());
        }
    }
    orders
        .iter()
        .map(|order| {
            let input = db::to_progress_input(order);
            let own = by_order
                .get(input.id.as_str())
                .map(Vec::as_slice)
                .unwrap_or_default();
            (
                calculate_art_status(&input, own),
                calculate_edit_status(&input, own),
            )
        })
        .collect()
}

#[tokio::test]
async fn measure_work_orders_pipeline() {
    if std::env::var("WMS_DB_IT").as_deref() != Ok("1") {
        eprintln!("skipped: set WMS_DB_IT=1 to run against the real database");
        return;
    }
    let Some(pool) = connect().await else {
        eprintln!("skipped: database unreachable");
        return;
    };
    let cfg = config::AppConfig::load();
    println!("db = {}/{}", cfg.db_user, cfg.db_name);

    let departments = db::get_departments(&pool).await.expect("departments");
    let began = Instant::now();
    let orders = db::get_work_orders(&pool, &departments)
        .await
        .expect("work_orders");
    println!("orders rows = {} in {:?}", orders.len(), began.elapsed());

    let ids: Vec<String> = orders
        .iter()
        .filter_map(|row| row.get("id").and_then(|v| v.as_str()).map(str::to_string))
        .collect();
    let began = Instant::now();
    let logs = db::get_logs_by_order_ids(&pool, &ids)
        .await
        .expect("logs");
    println!("logs rows = {} in {:?}", logs.len(), began.elapsed());

    let began = Instant::now();
    let old = scan_per_order(&orders, &logs);
    let old_ms = began.elapsed();

    let began = Instant::now();
    let new = bucket_by_order(&orders, &logs);
    let new_ms = began.elapsed();

    println!("old scan-per-order = {old_ms:?}");
    println!("new bucket-by-id   = {new_ms:?}");
    let diff = old.iter().zip(new.iter()).filter(|(a, b)| a != b).count();
    println!("results identical  = {}", diff == 0);
    println!("differing orders   = {diff}");
    assert_eq!(diff, 0, "分桶不能改变进度判定结果");
}
