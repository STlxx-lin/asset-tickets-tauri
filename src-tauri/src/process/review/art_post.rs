//! 美工后期审批：运营 / 销售两侧各自审批，两侧都通过时置「美工已完成」。

use serde::Serialize;
use sqlx::MySqlPool;

use crate::db;
use crate::files;
use crate::orders::{self, FieldValue, OrderBrief, OrderField};
use crate::paths;

use super::super::{
    key_of, notify_department, ok, record, run_transfer, set_local_fields, transfer_or_error,
    Actor, ProcessOutcome, Str,
};

#[derive(Debug, Serialize)]
pub struct ArtReviewContext {
    pub enabled: bool,
    pub gate_ok: bool,
    pub gate_message: Option<Str>,
    pub transit_ops: paths::NodeStock,
    pub transit_sales: paths::NodeStock,
    pub target_ops: paths::NodeStock,
    pub target_sales: paths::NodeStock,
    pub approved_sides: Vec<Str>,
}

pub async fn art_post_review_context(
    pool: &MySqlPool,
    order: &OrderBrief,
) -> Result<ArtReviewContext, Str> {
    let key = key_of(order);
    let transit = paths::art_post_transit(&key);
    let enabled = orders::feature_enabled(pool, "art_post_review_enabled", "1").await;
    let in_scope = order.art_status.as_deref() == Some("美工后期审核中");
    // 4 个目录的递归统计是同步 IO，放进阻塞线程池
    let scan_key = key.clone();
    let scan_transit = transit.clone();
    let (transit_ops, transit_sales, target_ops, target_sales) =
        tauri::async_runtime::spawn_blocking(move || {
            (
                paths::scan_stock("待审批-运营", &scan_transit.join("01运营")),
                paths::scan_stock("待审批-销售", &scan_transit.join("02销售")),
                paths::scan_stock("运营目录", &paths::art_dist_ops(&scan_key)),
                paths::scan_stock("销售目录", &paths::art_dist_sales(&scan_key)),
            )
        })
        .await
        .map_err(|err| format!("美工后期审批上下文线程异常: {err}"))?;
    Ok(ArtReviewContext {
        enabled,
        gate_ok: enabled && in_scope,
        gate_message: if !enabled {
            Some(String::from("美工后期审批功能未开启"))
        } else if !in_scope {
            Some(format!(
                "当前美工状态为【{}】，不在审批范围",
                order.art_status.clone().unwrap_or_else(|| String::from("未设置"))
            ))
        } else {
            None
        },
        transit_ops,
        transit_sales,
        target_ops,
        target_sales,
        approved_sides: orders::approved_art_sides(pool, &order.id).await,
    })
}

/// 美工后期审批：单侧通过。两侧都通过（或另一侧本来就没有成品）时置「美工已完成」。
pub async fn art_post_approve(
    pool: &MySqlPool,
    order: &OrderBrief,
    actor: &Actor,
    side: &str,
) -> Result<ProcessOutcome, Str> {
    let ctx = art_post_review_context(pool, order).await?;
    if !ctx.gate_ok {
        return Err(ctx.gate_message.unwrap_or_else(|| String::from("当前状态不可审批")));
    }
    let key = key_of(order);
    let (label, side_dir, target_dir, this_side, other_side) = match side {
        "ops" => (
            "运营",
            paths::art_post_transit(&key).join("01运营"),
            paths::art_dist_ops(&key),
            &ctx.transit_ops,
            &ctx.transit_sales,
        ),
        "sales" => (
            "销售",
            paths::art_post_transit(&key).join("02销售"),
            paths::art_dist_sales(&key),
            &ctx.transit_sales,
            &ctx.transit_ops,
        ),
        other => return Err(format!("未知审批侧: {other}")),
    };
    let fallback = this_side.file_count() == 0;
    if fallback {
        let other_target = if side == "ops" {
            &ctx.target_ops
        } else {
            &ctx.target_sales
        };
        if other_target.file_count() == 0 {
            return Err(format!("{label}侧没有待审批的成品文件"));
        }
    }

    // 先搬文件：待审批目录 -> 运营/销售目录；搬不动就不推进审批，避免"通过但没分发"
    let items = files::inventory(&side_dir).items;
    let moved = if items.is_empty() {
        0
    } else {
        let report = run_transfer(&side_dir, &target_dir, &items, files::Mode::Move);
        transfer_or_error(&report, &format!("{label}侧审批分发"))?;
        report.moved
    };

    let other_done = ctx.approved_sides.iter().any(|each| each == other_label(side));
    let other_empty = other_side.file_count() == 0;
    let all_done = other_done || other_empty;
    if all_done {
        let updates = [(
            OrderField::ArtStatus,
            FieldValue::Text(Some(String::from("美工已完成"))),
        )];
        set_local_fields(pool, order, &updates).await?;
        if let Err(err) = db::delete_review_feedback(pool, &order.id).await {
            log::warn!("{err}");
        }
    }
    let fallback_note = if fallback {
        "，待审批目录无成品(目标目录已有文件), 直接确认通过"
    } else {
        ""
    };
    let trace = record(
        pool,
        actor,
        "美工后期审批通过",
        format!(
            "工单ID={}, 角色=美工后期审批, 分发侧={label}{fallback_note}, 文件数={moved}",
            order.id
        ),
    )
    .await?;

    let mut outcome = ok(order, trace);
    if all_done {
        outcome.new_art_status = Some(String::from("美工已完成"));
    }
    let mut notes = Vec::new();
    if all_done {
        let text = format!(
            "### 工单号：{}\n- 角色：美工后期审批\n- 操作：审批通过\n- 状态：美工已完成\n- 提示：美工后期审批已通过，成品已分发，请运营/销售同事登录系统领取素材！",
            order.id
        );
        notify_department(
            pool,
            &order.department,
            "工单美工后期审批通过通知",
            &text,
            &mut notes,
        )
        .await;
    } else {
        let title = format!("工单美工后期审批通过通知-{label}");
        let text = format!(
            "### 工单号：{}\n- 角色：美工后期审批\n- 操作：审批通过（{label}侧）\n- 提示：{label}侧成品已审批通过并分发，请{label}同事登录系统领取素材！",
            order.id
        );
        notify_department(pool, &order.department, &title, &text, &mut notes).await;
    }
    outcome.notes = notes;
    Ok(outcome)
}

pub(crate) fn other_label(side: &str) -> &'static str {
    if side == "ops" {
        "销售"
    } else {
        "运营"
    }
}

/// 美工后期审批退回：只退指定一侧（`ops` / `sales`），`art_status`='美工后期重新制作'。
pub async fn art_post_reject(
    pool: &MySqlPool,
    order: &OrderBrief,
    actor: &Actor,
    reason: &str,
    side: &str,
) -> Result<ProcessOutcome, Str> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(String::from("退回重做必须填写退回原因"));
    }
    let ctx = art_post_review_context(pool, order).await?;
    if !ctx.gate_ok {
        return Err(ctx.gate_message.unwrap_or_else(|| String::from("当前状态不可审批")));
    }
    let key = key_of(order);
    let transit = paths::art_post_transit(&key);
    let dir = match side {
        "ops" => transit.join("01运营"),
        "sales" => transit.join("02销售"),
        other => return Err(format!("未知审批侧: {other}")),
    };
    let items: Vec<files::RelPath> = files::filter_by_extension(
        files::inventory(&dir).items,
        &[paths::IMG_EXTS.as_slice(), paths::VID_EXTS.as_slice()].concat(),
    );
    if items.is_empty() {
        return Err(format!(
            "待审批目录里没有可退回的成品：\n{}",
            dir.to_string_lossy()
        ));
    }
    let (moved, errors) = files::reject_files(&dir, &items);
    if moved == 0 {
        return Err(format!(
            "文件退回全部失败：\n{}",
            errors.iter().take(3).cloned().collect::<Vec<_>>().join("；")
        ));
    }
    let updates = [(
        OrderField::ArtStatus,
        FieldValue::Text(Some(String::from("美工后期重新制作"))),
    )];
    set_local_fields(pool, order, &updates).await?;
    let trace = record(
        pool,
        actor,
        "美工后期审批退回",
        format!(
            "工单ID={}, 角色=美工后期审批, 不通过文件数={moved}, 原因={reason}",
            order.id
        ),
    )
    .await?;
    if let Err(err) = db::add_review_feedback(
        pool,
        &order.id,
        &format!("共 {moved} 个文件"),
        &dir.to_string_lossy(),
        reason,
    )
    .await
    {
        log::warn!("{err}");
    }
    let mut outcome = ok(order, trace);
    outcome.new_art_status = Some(String::from("美工后期重新制作"));
    if !errors.is_empty() {
        outcome.notes.push(format!(
            "{} 个文件未能退回：{}",
            errors.len(),
            errors.iter().take(3).cloned().collect::<Vec<_>>().join("；")
        ));
    }
    let mut notes = Vec::new();
    let text = format!(
        "### 工单号：{}\n- 角色：美工后期审批\n- 操作：退回重做\n- 状态：美工后期重新制作\n- 退回数量：{moved}个文件\n- 原因：{reason}",
        order.id
    );
    notify_department(
        pool,
        &order.department,
        "工单美工后期审批退回通知",
        &text,
        &mut notes,
    )
    .await;
    outcome.notes.extend(notes);
    Ok(outcome)
}
