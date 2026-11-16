//! 运营 / 销售流程：领取素材、添加产品信息上架。
//!
//! 从 `process.rs` 拆出，行为与拆分前完全一致（仅移动代码位置）。
//! 这两套流程不涉及文件搬动，只有状态推进与外部工单系统同步。

use sqlx::MySqlPool;

use crate::files;
use crate::orders::OrderBrief;
use crate::paths;

use super::{
    key_of, ok, record, run_transfer, set_status_synced, transfer_or_error, Actor, ProcessOutcome,
    Str,
};

// ---------------------------------------------------------------------------
// 运营 / 销售
// ---------------------------------------------------------------------------

/// 运营添加产品信息：仅"待上架"时推进到"已上架"（产品信息本身不落库，与 Python 版一致）。
pub async fn ops_add_product(
    pool: &MySqlPool,
    order: &OrderBrief,
    actor: &Actor,
    title: &str,
    keywords: &str,
    url: &str,
    api_token: &str,
) -> Result<ProcessOutcome, Str> {
    if title.trim().is_empty() {
        return Err(String::from("请填写产品标题"));
    }
    let url = url.trim();
    if !url.is_empty() && !url.starts_with("http://") && !url.starts_with("https://") {
        return Err(String::from("URL 必须以 http:// 或 https:// 开头"));
    }
    if order.status != "待上架" {
        return Err(format!(
            "当前工单状态为【{}】，请先领取素材（状态变为待上架）后再添加产品信息上架。",
            order.status
        ));
    }
    set_status_synced(pool, order, "已上架", api_token).await?;
    let trace = record(
        pool,
        actor,
        "添加产品信息",
        format!(
            "工单ID={}, 角色=运营, 产品标题={}, 关键词={}, URL={}",
            order.id,
            title.trim(),
            keywords.trim(),
            url.trim()
        ),
    )
    .await?;
    let mut outcome = ok(order, trace);
    outcome.new_status = Some(String::from("已上架"));
    Ok(outcome)
}

/// 运营领取素材：推进到「待上架」。素材必须已在分发目录里。
pub async fn ops_claim(
    pool: &MySqlPool,
    order: &OrderBrief,
    actor: &Actor,
    store_dir: &str,
    api_token: &str,
) -> Result<ProcessOutcome, Str> {
    if store_dir.trim().is_empty() {
        return Err(String::from("请先选择存放路径"));
    }
    let key = key_of(order);
    let src = paths::ops_src(&key);
    let items = files::inventory(&src).items;
    if items.is_empty() {
        return Err(format!(
            "素材目录中没有可领取的文件：
{}",
            src.to_string_lossy()
        ));
    }
    let dest = std::path::Path::new(store_dir.trim()).join(key.leaf_name());
    let report = run_transfer(&src, &dest, &items, files::Mode::Move);
    transfer_or_error(&report, "运营领取素材")?;
    set_status_synced(pool, order, "待上架", api_token).await?;
    let trace = record(
        pool,
        actor,
        "运营领取素材",
        format!(
            "工单ID={}, 角色=运营, 源路径={}, 目标路径={}, 文件数={}",
            order.id,
            src.to_string_lossy(),
            dest.to_string_lossy(),
            report.moved
        ),
    )
    .await?;
    let mut outcome = ok(order, trace);
    outcome.new_status = Some(String::from("待上架"));
    Ok(outcome)
}

/// 销售领取素材：只写日志，不改状态（与 Python 版一致）。
pub async fn sales_claim(
    pool: &MySqlPool,
    order: &OrderBrief,
    actor: &Actor,
    store_dir: &str,
) -> Result<ProcessOutcome, Str> {
    if store_dir.trim().is_empty() {
        return Err(String::from("请先选择存放路径"));
    }
    let key = key_of(order);
    let src = paths::sales_src(&key);
    let items = files::inventory(&src).items;
    if items.is_empty() {
        return Err(format!(
            "素材目录中没有可领取的文件：
{}",
            src.to_string_lossy()
        ));
    }
    let dest = std::path::Path::new(store_dir.trim()).join(key.leaf_name());
    let report = run_transfer(&src, &dest, &items, files::Mode::Move);
    transfer_or_error(&report, "销售领取素材")?;
    let trace = record(
        pool,
        actor,
        "销售领取素材",
        format!(
            "工单ID={}, 角色=销售, 源路径={}, 目标路径={}, 文件数={}",
            order.id,
            src.to_string_lossy(),
            dest.to_string_lossy(),
            report.moved
        ),
    )
    .await?;
    Ok(ok(order, trace))
}
