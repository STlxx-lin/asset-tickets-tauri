// 只读集成测试：验证仪表盘工单查询在真实数据库上能跑通（不改库、不碰素材盘）。
//
// 默认跳过；本地用 WMS_DB_IT=1 触发：
//   $env:WMS_DB_IT='1'; cargo test --test dashboard_it -- --nocapture

// 集成测试复用 lib 模块：只调用其中一部分，其余项对本测试二进制而言是死代码。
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
async fn work_orders_query_runs_against_real_db() {
    if std::env::var("WMS_DB_IT").as_deref() != Ok("1") {
        eprintln!("skipped: set WMS_DB_IT=1 to run against the real database");
        return;
    }
    let Some(pool) = connect().await else {
        eprintln!("skipped: database unreachable");
        return;
    };

    let departments = db::get_departments(&pool).await.expect("departments");
    println!("departments = {}", departments.len());

    let orders = db::get_work_orders(&pool, &departments)
        .await
        .expect("work_orders");
    println!("orders = {}", orders.len());
    if let Some(first) = orders.first() {
        println!("first row keys = {:?}", first.as_object().map(serde_json::Map::len));
        println!(
            "first = id:{:?} dept:{:?} status:{:?} created:{:?}",
            first.get("id"),
            first.get("department"),
            first.get("status"),
            first.get("created_at")
        );
        let input = db::to_progress_input(first);
        println!("progress input id={} status={}", input.id, input.status);
        assert!(!input.id.is_empty(), "工单 id 不应为空");
    }

    // 空部门必须返回空（权限口径）
    assert!(db::get_work_orders(&pool, &[]).await.expect("empty").is_empty());

    // 单张工单详情
    if let Some(first) = orders.first().and_then(|row| row.get("id")).and_then(|v| v.as_str()) {
        let detail = db::get_work_order_by_id(&pool, first).await.expect("detail");
        println!("detail found = {}", detail.is_some());
        let logs = db::get_order_logs(&pool, first).await.expect("logs");
        println!("logs = {}", logs.len());
    }
}
