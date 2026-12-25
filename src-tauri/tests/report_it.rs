// 只读集成测试：连真实数据库跑一次报表统计，确认 SQL 与口径在真实数据上能跑通。
//
// 仅执行 SELECT；不写库、不访问素材盘。默认跳过（避免 CI 无网络时失败），
// 本地需要时用：WMS_DB_IT=1 cargo test --test report_it -- --nocapture

// 集成测试复用 lib 模块：只调用其中一部分，其余项对本测试二进制而言是死代码。
#![allow(dead_code)]

use std::time::Instant;

use sqlx::mysql::MySqlConnectOptions;
use sqlx::MySqlPool;

#[path = "../src/secret.rs"]
mod secret;
#[path = "../src/config.rs"]
mod config;
#[path = "../src/reports.rs"]
mod reports;

async fn connect() -> Option<MySqlPool> {
    let cfg = config::AppConfig::load();
    if cfg.db_pw.is_empty() {
        return None;
    }
    let options: MySqlConnectOptions = cfg.database_url().parse().ok()?;
    MySqlPool::connect_with(options).await.ok()
}

#[tokio::test]
async fn report_overview_runs_against_real_db() {
    if std::env::var("WMS_DB_IT").as_deref() != Ok("1") {
        eprintln!("skipped: set WMS_DB_IT=1 to run against the real database");
        return;
    }
    let Some(pool) = connect().await else {
        eprintln!("skipped: database unreachable or password missing");
        return;
    };

    // 部门列表从库里取，模拟"全产线"范围
    let departments: Vec<String> = sqlx::query_scalar("SELECT name FROM mcs_by_takuya_departments ORDER BY name")
        .fetch_all(&pool)
        .await
        .expect("query departments");

    let today = chrono::Local::now().date_naive();
    // 本月 1 号（不依赖 chrono 的 Datelike 扩展，避免版本差异）
    let start = chrono::NaiveDate::from_ymd_opt(today.format("%Y").to_string().parse().unwrap_or(2026), today.format("%m").to_string().parse().unwrap_or(1), 1).unwrap_or(today);
    let scope = reports::ReportScope {
        departments,
        start: start.format("%Y-%m-%d").to_string(),
        end: today.format("%Y-%m-%d").to_string(),
    };

    let began = Instant::now();
    let overview = reports::overview(&pool, &scope).await.expect("report query");
    let elapsed = began.elapsed();

    println!(
        "orders={} depts={} elapsed={:?}",
        overview.totals.total,
        overview.totals.by_department.len(),
        elapsed
    );
    for item in overview.totals.by_status.iter().take(5) {
        println!("  status {} = {} ({:.1}%)", item.label, item.count, item.percent);
    }
    for stage in overview.stages.iter().take(5) {
        println!(
            "  stage {} samples={} avg={:.1}h median={:.1}h",
            stage.stage, stage.samples, stage.avg_hours, stage.median_hours
        );
    }
    for person in overview.people.iter().take(5) {
        println!("  people {} ({}) actions={} orders={}", person.name, person.role, person.actions, person.orders);
    }

    // 统计口径自检：各产线计数之和应等于总数
    let sum: i64 = overview.totals.by_department.iter().map(|each| each.count).sum();
    assert_eq!(sum, overview.totals.total, "产线计数之和与总数不一致");
    let status_sum: i64 = overview.totals.by_status.iter().map(|each| each.count).sum();
    assert_eq!(status_sum, overview.totals.total, "状态计数之和与总数不一致");
    // 耗时不允许出现负数
    assert!(overview.stages.iter().all(|each| each.avg_hours >= 0.0));
}
