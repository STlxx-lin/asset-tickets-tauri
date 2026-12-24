//! 办理工单：9 套角色流程的库内部分，逐条对齐 `src/ui/process_dialogs/*.py`。
//!
//! 本期边界（见 desktop/README.md「第三期」）：
//!   - **会做**：状态 / 时间 / `art_status` / 成品路径写库（乐观锁），操作日志，
//!     外部工单系统同步（失败即回滚本地），钉钉 / 企业微信通知。
//!   - **不做**：素材盘的复制、移动、删除（包括"不通过"目录清理与退回文件的物理移动）。
//!     因此这些动作的日志只写"已执行"之前的部分，涉及文件数量的字段一律标注 0，
//!     前端也会把这些按钮标为"待文件任务期"。
//!
//! 每个动作独立成函数：先做门禁 → 写本地（带版本锁）→ 同步外部（失败回滚）→ 写日志 → 发通知。

use serde::Serialize;
use sqlx::MySqlPool;

use crate::files;
use crate::notify;
use crate::orders::LineNotification;
use crate::orders::{
    self, describe_local, FieldValue, LocalWrite, OrderBrief, OrderField,
};
use crate::paths::OrderKey;
use crate::remote;

type Str = String;

/// 审核类流程（视频审核 / 视频后期审核 / 美工后期审批）。
pub mod review;

// 五段办理链按角色族拆到子模块（T18 拆分，原单文件 1472 行）。
// 写死相对 src/ 的路径，避免被 `#[path]` 形态 include 时解析到别的目录。
#[path = "process/photo.rs"]
mod photo;
#[path = "process/ops.rs"]
mod ops;
#[path = "process/art.rs"]
mod art;
#[path = "process/edit.rs"]
mod edit;
#[path = "process/actions.rs"]
mod actions;

// 调用方（`commands` / `lib.rs`）看到的路径与拆分前完全一样。
pub use actions::{available_actions, AvailableAction};
pub use art::{art_claim, art_context, art_distribute, art_select_product};
pub use edit::{
    edit_claim, edit_context, edit_distribute, edit_select_product, edit_submit,
};
pub use ops::{ops_add_product, ops_claim, sales_claim};
pub use photo::{photo_context, photo_distribute, photo_upload};

pub use review::{
    art_post_approve, art_post_reject, art_post_review_context, video_post_approve,
    video_post_reject, video_post_review_context, video_review_approve, video_review_context,
    video_review_reject,
};

/// 角色常量（与数据库 `mcs_by_takuya_roles` 一致）。
pub const ROLE_PURCHASE: &str = "采购";
pub const ROLE_PHOTO: &str = "摄影";
pub const ROLE_ART: &str = "美工";
pub const ROLE_EDIT: &str = "剪辑";
pub const ROLE_OPS: &str = "运营";
pub const ROLE_SALES: &str = "销售";
pub const ROLE_VIDEO_REVIEW: &str = "视频审核";
pub const ROLE_VIDEO_POST: &str = "视频后期审核";
pub const ROLE_ART_POST: &str = "美工后期审批";

/// 虚拟角色：「视频后期审核」+「美工后期审批」合并而成。
/// 用户同时拥有这两个角色时，界面只展示「后期审批」，办理时两套动作都能用。
/// 数据库里不存在这个角色名，它只在这个位置被展开成两个真实角色。
pub const ROLE_POST_MERGED: &str = "后期审批";

/// 合并角色由哪些真实角色组成。
pub const MERGED_PARTS: [&str; 2] = [ROLE_VIDEO_POST, ROLE_ART_POST];

/// 该角色是否可用某个动作前缀（合并角色同时拥有两个审批前缀）。
pub fn role_matches(role: &str, action: &str) -> bool {
    match role {
        ROLE_VIDEO_POST => action.starts_with("video_post_"),
        ROLE_ART_POST => action.starts_with("art_post_"),
        ROLE_POST_MERGED => action.starts_with("video_post_") || action.starts_with("art_post_"),
        _ => false,
    }
}

/// 一次办理的上下文：谁在办、办哪张单、用哪个角色。
#[derive(Debug, Clone)]
pub struct Actor {
    pub role: Str,
    pub user_name: Str,
    pub ip: Str,
}

impl Actor {
    /// 角色是否属于合法集合（防止前端传任意字符串冒充角色写日志）。
    pub fn validate_role(&self) -> Result<(), Str> {
        const KNOWN: [&str; 10] = [
            ROLE_PURCHASE,
            ROLE_PHOTO,
            ROLE_ART,
            ROLE_EDIT,
            ROLE_OPS,
            ROLE_SALES,
            ROLE_VIDEO_REVIEW,
            ROLE_VIDEO_POST,
            ROLE_ART_POST,
            ROLE_POST_MERGED,
        ];
        if KNOWN.contains(&self.role.as_str()) {
            Ok(())
        } else {
            Err(format!("未知角色: {}", self.role))
        }
    }
}

/// 动作审计信息：每个动作成功后要写的那条日志。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ActionTrace {
    pub action_type: Str,
    pub details: Str,
}

/// 办理结果：前端用它刷新列表并展示提示。
#[derive(Debug, Clone, Serialize)]
pub struct ProcessOutcome {
    pub ok: bool,
    pub order_id: Str,
    pub new_status: Option<Str>,
    pub new_art_status: Option<Str>,
    /// 未触发状态变化时为空（例如"已在后续状态，保持"）。
    pub message: Option<Str>,
    pub trace: Option<ActionTrace>,
    /// 已执行但仍需人工注意的事项（例如通知被跳过）。
    pub notes: Vec<Str>,
}

fn ok(order: &OrderBrief, trace: ActionTrace) -> ProcessOutcome {
    ProcessOutcome {
        ok: true,
        order_id: order.id.clone(),
        new_status: None,
        new_art_status: None,
        message: None,
        trace: Some(trace),
        notes: Vec::new(),
    }
}

fn key_of(order: &OrderBrief) -> OrderKey {
    OrderKey {
        department: order.department.clone(),
        id: order.id.clone(),
        model: order.model.clone(),
        name: order.name.clone(),
    }
}

/// 文件搬运失败时统一转错误（此时尚未写库，直接中止即可，无需回滚）。
fn transfer_or_error(report: &files::TransferReport, what: &str) -> Result<(), Str> {
    if report.ok() {
        Ok(())
    } else {
        Err(format!(
            "{what}失败（{}）：
{}",
            report.summary(),
            report.errors.iter().take(5).cloned().collect::<Vec<_>>().join("
")
        ))
    }
}

/// 把盘点到的文件搬到目标目录，返回报告（供日志里的文件数使用）。
fn run_transfer(src: &std::path::Path, dest: &std::path::Path, items: &[files::RelPath], mode: files::Mode) -> files::TransferReport {
    transfer_labelled(src, dest, items, mode, "素材搬运")
}

/// 带任务登记的搬运：任务面板能看到"进行中 → 进度 → 已完成/失败"。
/// 办理本身仍是同步的——文件搬完、状态写进去之后才返回。
fn transfer_labelled(
    src: &std::path::Path,
    dest: &std::path::Path,
    items: &[files::RelPath],
    mode: files::Mode,
    label: &str,
) -> files::TransferReport {
    let task_id = crate::tasks::begin(label, items.len());
    let report = files::transfer_with_progress(src, dest, items, mode, &|done, total| {
        crate::tasks::report_progress(done, total);
    });
    let ok = report.ok();
    let message = if ok {
        format!("{}：{}", report.mode, report.summary())
    } else {
        format!(
            "{}：{}；{}",
            report.mode,
            report.summary(),
            report.errors.iter().take(2).cloned().collect::<Vec<_>>().join("；")
        )
    };
    crate::tasks::finish(task_id, ok, &message, None);
    report
}

fn now_stamp() -> chrono::NaiveDateTime {
    chrono::Local::now().naive_local()
}

/// 本地写失败时统一转成错误文案。
fn local_or_error(order_id: &str, outcome: &LocalWrite) -> Result<(), Str> {
    match describe_local(order_id, outcome) {
        None => Ok(()),
        Some(message) => Err(message),
    }
}

/// 写一条日志并返回 trace；日志失败视为整体失败（Python 版把日志当核心业务）。
async fn record(pool: &MySqlPool, actor: &Actor, action_type: &str, details: Str) -> Result<ActionTrace, Str> {
    orders::add_log(pool, &actor.role, action_type, &details, &actor.ip, &actor.user_name).await?;
    Ok(ActionTrace {
        action_type: action_type.to_string(),
        details,
    })
}

/// 发通知（失败只记录，不打断流程）。
async fn notify_department(
    pool: &MySqlPool,
    department: &str,
    title: &str,
    text: &str,
    notes: &mut Vec<Str>,
) {
    let config: Option<LineNotification> = orders::line_notification(pool, department).await;
    if config.is_none() {
        notes.push(format!("产线 {department} 未配置机器人，通知已跳过"));
        return;
    }
    notify::send(title, text, Some(department), config.as_ref()).await;
}

/// 状态 + 外部同步，失败回滚。`rollback` 为回滚时要恢复的字段。
async fn set_status_synced(
    pool: &MySqlPool,
    order: &OrderBrief,
    new_status: &str,
    api_token: &str,
) -> Result<(), Str> {
    let updates = [(OrderField::Status, FieldValue::Text(Some(new_status.to_string())))];
    local_or_error(&order.id, &orders::apply_local(pool, &order.id, &updates).await?)?;
    if let Err(err) = remote::update_status(&order.id, new_status, api_token).await {
        let restore = [(
            OrderField::Status,
            FieldValue::Text(Some(order.status.clone())),
        )];
        if let Some(rollback_err) = orders::rollback(pool, &order.id, &restore).await {
            return Err(format!("{err}；且本地回滚失败: {rollback_err}"));
        }
        return Err(err);
    }
    Ok(())
}

/// 时间字段（可同时写 status / `art_status`）+ 外部同步，失败时时间回 NULL、状态回旧值。
async fn set_time_synced(
    pool: &MySqlPool,
    order: &OrderBrief,
    time_field: OrderField,
    status_new: Option<&str>,
    art_status_new: Option<&str>,
    api_token: &str,
) -> Result<(), Str> {
    let stamp = now_stamp();
    let mut updates = vec![(time_field, FieldValue::Stamp(Some(stamp)))];
    if let Some(status) = status_new {
        updates.push((OrderField::Status, FieldValue::Text(Some(status.to_string()))));
    }
    if let Some(art) = art_status_new {
        updates.push((OrderField::ArtStatus, FieldValue::Text(Some(art.to_string()))));
    }
    local_or_error(&order.id, &orders::apply_local(pool, &order.id, &updates).await?)?;

    let code = time_field
        .api_code()
        .ok_or_else(|| format!("{} 不是外部系统时间字段", time_field.column()))?;
    let unix_seconds = chrono::Local::now().timestamp();
    if let Err(err) = remote::update_time(&order.id, code, unix_seconds, api_token).await {
        let mut restore = vec![(time_field, FieldValue::Stamp(None))];
        if status_new.is_some() {
            restore.push((OrderField::Status, FieldValue::Text(Some(order.status.clone()))));
        }
        if art_status_new.is_some() {
            restore.push((OrderField::ArtStatus, FieldValue::Text(order.art_status.clone())));
        }
        if let Some(rollback_err) = orders::rollback(pool, &order.id, &restore).await {
            return Err(format!("{err}；且本地回滚失败: {rollback_err}"));
        }
        return Err(err);
    }
    Ok(())
}

/// 纯本地字段写入（`art_status` 等，外部系统无对应字段）。
async fn set_local_fields(
    pool: &MySqlPool,
    order: &OrderBrief,
    updates: &[(OrderField, FieldValue)],
) -> Result<(), Str> {
    local_or_error(&order.id, &orders::apply_local(pool, &order.id, updates).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actor_rejects_unknown_roles() {
        let good = Actor {
            role: ROLE_ART.into(),
            user_name: "张三".into(),
            ip: "10.0.0.2".into(),
        };
        assert!(good.validate_role().is_ok());
        let bad = Actor {
            role: "管理员'".into(),
            user_name: "x".into(),
            ip: "x".into(),
        };
        assert!(bad.validate_role().is_err());
    }

    #[test]
    fn photo_actions_follow_status_gates() {
        let ctx_disabled = serde_json::json!({
            "status": "重新拍摄",
            "can_distribute_image": false,
            "can_distribute_video": false
        });
        let actions = available_actions(ROLE_PHOTO, &ctx_disabled);
        assert_eq!(actions.len(), 3);
        assert!(actions[0].enabled);
        assert!(!actions[1].enabled);
        assert!(actions[1].reason.as_deref().unwrap().contains("重新上传"));

        let ctx_ok = serde_json::json!({
            "status": "审核通过",
            "can_distribute_image": true,
            "can_distribute_video": true
        });
        assert!(available_actions(ROLE_PHOTO, &ctx_ok)[2].enabled);
        // 采购只建单不办理：不该有任何可执行动作
        assert!(
            available_actions(ROLE_PURCHASE, &ctx_ok).is_empty(),
            "采购不应有办理动作"
        );
    }

    #[test]
    fn ops_add_product_only_when_pending_shelf() {
        let pending = serde_json::json!({ "status": "待上架" });
        assert!(available_actions(ROLE_OPS, &pending)[1].enabled);
        let other = serde_json::json!({ "status": "后期已完成" });
        assert!(!available_actions(ROLE_OPS, &other)[1].enabled);
    }

    #[test]
    fn review_actions_use_gate_flag() {
        let blocked = serde_json::json!({ "gate_ok": false });
        let actions = available_actions(ROLE_VIDEO_REVIEW, &blocked);
        assert!(actions.iter().all(|each| !each.enabled));
        let open = serde_json::json!({ "gate_ok": true });
        assert!(available_actions(ROLE_VIDEO_POST, &open).iter().all(|each| each.enabled));
        assert_eq!(available_actions(ROLE_ART_POST, &open).len(), 4);
    }

    #[test]
    fn admin_role_has_no_process_actions() {
        assert!(available_actions("管理员", &serde_json::json!({})).is_empty());
    }

    #[test]
    fn other_side_label_is_the_opposite() {
        assert_eq!(review::other_label("ops"), "销售");
        assert_eq!(review::other_label("sales"), "运营");
    }

    #[test]
    fn merged_role_accepts_both_review_chains() {
        // 合并后的「后期审批」两套审批动作都要能执行
        for action in [
            "video_post_approve",
            "video_post_reject",
            "art_post_approve_ops",
            "art_post_approve_sales",
            "art_post_reject_ops",
            "art_post_reject_sales",
        ] {
            assert!(
                role_matches(ROLE_POST_MERGED, action),
                "后期审批应能执行 {action}"
            );
        }
        // 但不该越界到别的链路
        assert!(!role_matches(ROLE_POST_MERGED, "video_review_approve"));
        assert!(!role_matches(ROLE_POST_MERGED, "art_claim"));
        assert!(!role_matches(ROLE_POST_MERGED, "edit_claim"));
        assert!(!role_matches(ROLE_POST_MERGED, "photo_upload"));
    }

    #[test]
    fn merged_role_offers_all_six_actions() {
        let ctx = serde_json::json!({ "status": "后期已完成", "gate_ok": true });
        let actions = available_actions(ROLE_POST_MERGED, &ctx);
        let keys: Vec<&str> = actions.iter().map(|a| a.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "video_post_approve",
                "video_post_reject",
                "art_post_approve_ops",
                "art_post_approve_sales",
                "art_post_reject_ops",
                "art_post_reject_sales",
            ]
        );
    }

    #[test]
    fn merged_role_is_a_valid_actor_role() {
        let actor = Actor {
            role: ROLE_POST_MERGED.into(),
            user_name: "张三".into(),
            ip: "10.0.0.2".into(),
        };
        assert!(actor.validate_role().is_ok(), "后期审批应是合法角色");
        assert_eq!(MERGED_PARTS.len(), 2);
        assert!(MERGED_PARTS.contains(&ROLE_VIDEO_POST));
        assert!(MERGED_PARTS.contains(&ROLE_ART_POST));
    }
}
