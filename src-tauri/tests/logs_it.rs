// 集成测试：确认按用户名过滤最近日志只返回该用户自己的记录（只读）。
//
// 默认跳过；本地用 WMS_DB_IT=1 触发。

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

async fn connect() -> Option<MySqlPool> {
    let cfg = config::AppConfig::load();
    if cfg.db_pw.is_empty() {
        return None;
    }
    let options: MySqlConnectOptions = cfg.database_url().parse().ok()?;
    MySqlPool::connect_with(options).await.ok()
}

#[tokio::test]
async fn recent_logs_can_be_scoped_to_one_user() {
    if std::env::var("WMS_DB_IT").as_deref() != Ok("1") {
        eprintln!("skipped: set WMS_DB_IT=1 to run against the real database");
        return;
    }
    let Some(pool) = connect().await else {
        eprintln!("skipped: database unreachable");
        return;
    };

    let all = db::get_recent_logs(&pool, 50).await.expect("all logs");
    println!("all rows = {}", all.len());
    assert!(!all.is_empty(), "最近日志不应为空");
    if let Some(first) = all.first() {
        let mut keys: Vec<String> = first
            .as_object()
            .map(|obj| obj.keys().cloned().collect())
            .unwrap_or_default();
        keys.sort();
        for key in &keys {
            let codes: Vec<String> = key.chars().map(|c| (c as u32).to_string()).collect();
            println!("key len={} codes={}", key.chars().count(), codes.join(","));
        }
    }

    let someone = all
        .iter()
        .find_map(|row| row.get("user_name").and_then(|v| v.as_str()))
        .filter(|name| !name.is_empty())
        .expect("至少有一条带用户名的日志")
        .to_owned();
    println!("filtering by user_name = {someone}");

    let mine = db::get_recent_logs_for(&pool, Some(&someone), 50)
        .await
        .expect("scoped logs");
    println!("scoped rows = {}", mine.len());
    assert!(!mine.is_empty(), "该用户应有今天以内最近的记录");

    for row in &mine {
        let name = row.get("user_name").and_then(|v| v.as_str()).unwrap_or("");
        assert_eq!(name, someone, "过滤结果里不能出现别人的记录");
    }

    // 不存在的用户必须返回空，而不是退化成全部
    let ghost = db::get_recent_logs_for(&pool, Some("__no_such_user__"), 50)
        .await
        .expect("ghost logs");
    println!("ghost rows = {}", ghost.len());
    assert!(ghost.is_empty(), "不存在的用户不能返回任何记录");
}
