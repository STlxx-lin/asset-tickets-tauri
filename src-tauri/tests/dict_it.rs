// 集成测试：项目类型 / 项目内容字典能读到非空选项（只读）。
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
async fn order_dictionaries_are_populated() {
    if std::env::var("WMS_DB_IT").as_deref() != Ok("1") {
        eprintln!("skipped: set WMS_DB_IT=1 to run against the real database");
        return;
    }
    let Some(pool) = connect().await else {
        eprintln!("skipped: database unreachable");
        return;
    };

    let types = db::get_project_types(&pool).await.expect("project types");
    let contents = db::get_project_contents(&pool).await.expect("project contents");

    for (label, items) in [("project_types", &types), ("project_contents", &contents)] {
        println!("{label} = {} 项", items.len());
        for item in items.iter().take(5) {
            let codes: Vec<String> = item.chars().map(|c| (c as u32).to_string()).collect();
            println!("   len={} codes={}", item.chars().count(), codes.join(","));
        }
    }

    assert!(!types.is_empty(), "项目类型字典不应为空");
    assert!(!contents.is_empty(), "项目内容字典不应为空");
    assert!(
        types.iter().all(|name| !name.trim().is_empty()),
        "字典里不应出现空名称"
    );
}
