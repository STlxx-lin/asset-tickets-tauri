// 办理工单命令：`process_context`（读上下文）+ `process_order`（派发动作）。
//
// 从 `commands.rs` 拆出：这一组是「前端办理对话框 → Rust 流程函数」的唯一入口，
// 职责是角色校验、动作白名单、委派与状态回写，不含任何素材盘细节；
// 素材搬运本身仍在 `crate::process`（含 9 套角色流程的库内部分）。
//
// 错误文案、判定顺序、动作键名与拆分前逐字一致。

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::commands::AppState;
use crate::db;
use crate::nas_policy;
use crate::orders;
use crate::paths;
use crate::process;
use crate::progress::{calculate_art_status, calculate_edit_status, LogEvidence};

// ---------------------------------------------------------------------------
// 办理工单：库内流转 + 素材搬运
// ---------------------------------------------------------------------------

/// 办理页上下文：工单现状 + 该角色专属的目录盘点 / 门禁 / 可执行动作。
#[derive(Debug, Serialize)]
pub struct ProcessContext {
    pub order: orders::OrderBrief,
    pub role: String,
    pub role_context: serde_json::Value,
    pub actions: Vec<process::AvailableAction>,
    /// 列表页同款推导：美工 / 剪辑两条流水线各自的状态。
    /// 全局 `status` 只表示工单推进到哪一环，审批人还需要看到「另一条线」停在哪里。
    pub art_progress: String,
    pub edit_progress: String,
}

#[derive(Debug, Deserialize)]
pub struct ProcessContextArgs {
    #[serde(rename = "orderId")]
    pub order_id: String,
    pub role: String,
    /// 管理员会话令牌：持有有效令牌时不受部门限制。
    #[serde(rename = "adminToken", default)]
    pub admin_token: Option<u64>,
}

/// 动作白名单：只允许 `process::available_actions` 里出现过的动作键。
pub(crate) fn action_key_known(action: &str) -> bool {
    const KNOWN: [&str; 23] = [
        "photo_upload",
        "photo_distribute_image",
        "photo_distribute_video",
        "ops_claim",
        "ops_add_product",
        "sales_claim",
        "art_claim",
        "art_select_product",
        "art_distribute_ops",
        "art_distribute_sales",
        "edit_claim",
        "edit_select_product",
        "edit_submit",
        "edit_distribute_ops",
        "edit_distribute_sales",
        "video_review_approve",
        "video_review_reject",
        "video_post_approve",
        "video_post_reject",
        "art_post_approve_ops",
        "art_post_approve_sales",
        "art_post_reject_ops",
        "art_post_reject_sales",
    ];
    KNOWN.contains(&action)
}

/// 角色与动作必须匹配（例如「运营」不能调用「剪辑领取素材」）。
/// 采购只建单、不参与办理链，因此拿不到任何 photo_ 动作。
pub(crate) fn role_action_allowed(role: &str, action: &str) -> bool {
    if !action_key_known(action) {
        return false;
    }
    match role {
        process::ROLE_PHOTO => action.starts_with("photo_"),
        process::ROLE_OPS => action.starts_with("ops_"),
        process::ROLE_SALES => action.starts_with("sales_"),
        process::ROLE_ART => action.starts_with("art_") && !action.starts_with("art_post_"),
        process::ROLE_EDIT => action.starts_with("edit_"),
        process::ROLE_VIDEO_REVIEW => action.starts_with("video_review_"),
        // 视频后期审核 / 美工后期审批 / 合并后的后期审批：前缀匹配在 role_matches 里统一处理
        process::ROLE_VIDEO_POST | process::ROLE_ART_POST | process::ROLE_POST_MERGED => {
            process::role_matches(role, action)
        }
        _ => false,
    }
}

/// 所有可办理工单的角色（不含采购：采购只建单）。
/// 前端据此决定是否显示「办理」按钮，服务端据此校验收到的角色是否合法。
pub(crate) const PROCESS_ROLE_NAMES: [&str; 9] = [
    process::ROLE_PHOTO,
    process::ROLE_OPS,
    process::ROLE_SALES,
    process::ROLE_ART,
    process::ROLE_EDIT,
    process::ROLE_VIDEO_REVIEW,
    process::ROLE_VIDEO_POST,
    process::ROLE_ART_POST,
    process::ROLE_POST_MERGED,
];

/// 管理员可代办的角色白名单（不含采购：采购不参与办理链）。
pub(crate) const DELEGATE_ROLES: [&str; 9] = [
    process::ROLE_PHOTO,
    process::ROLE_OPS,
    process::ROLE_SALES,
    process::ROLE_ART,
    process::ROLE_EDIT,
    process::ROLE_VIDEO_REVIEW,
    process::ROLE_VIDEO_POST,
    process::ROLE_ART_POST,
    process::ROLE_POST_MERGED,
];

fn order_key(order: &orders::OrderBrief) -> paths::OrderKey {
    paths::OrderKey {
        department: order.department.clone(),
        id: order.id.clone(),
        model: order.model.clone(),
        name: order.name.clone(),
    }
}

#[tauri::command]
pub async fn process_context(
    state: State<'_, Arc<AppState>>,
    args: ProcessContextArgs,
) -> Result<ProcessContext, String> {
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let order = orders::get_order_brief(pool, &args.order_id)
        .await?
        .ok_or_else(|| format!("工单{}不存在（可能已被删除），请刷新工单列表", args.order_id))?;
    // 部门归属：普通用户只能查看本部门工单；管理员持有效令牌时不受限
    state
        .ensure_order_in_scope(pool, args.admin_token, &order.department)
        .await?;
    // 身份：普通用户按本机 IP 反查且角色必须是本人的；管理员可代办白名单内任意角色
    let actor = state
        .actor_for(pool, args.admin_token, &args.role, &order.department)
        .await?;
    actor.validate_role()?;

    // 采购只建单，不参与办理链：不给上下文，避免出现一个「全是灰按钮」的页面
    if actor.role == process::ROLE_PURCHASE {
        return Err(String::from(
            "采购角色只负责新建工单，不参与办理流程",
        ));
    }
    if !PROCESS_ROLE_NAMES.contains(&actor.role.as_str()) {
        return Err(format!("角色 {} 不参与办理流程", actor.role));
    }

    let role_context = match actor.role.as_str() {
        process::ROLE_PHOTO => {
            // 只盘一次：photo_context 内部会遍历 8 个摄影师目录，重复调用浪费磁盘
            let photo = process::photo_context(pool, &order).await?;
            serde_json::json!({
                "status": order.status,
                "can_distribute_image": photo.can_distribute_image,
                "can_distribute_video": photo.can_distribute_video,
                "photo": photo,
            })
        }
        process::ROLE_OPS | process::ROLE_SALES => {
            let key = order_key(&order);
            let src = if actor.role == process::ROLE_OPS {
                paths::ops_src(&key)
            } else {
                paths::sales_src(&key)
            };
            // 目录递归统计是同步 IO，放进阻塞线程池
            let stock = tauri::async_runtime::spawn_blocking(move || {
                paths::scan_stock("待领取", &src)
            })
            .await
            .map_err(|err| format!("待领取目录扫描线程异常: {err}"))?;
            serde_json::json!({
                "status": order.status,
                "src": stock,
            })
        }
        process::ROLE_ART => serde_json::json!({
            "status": order.status,
            "art": process::art_context(pool, &order).await?,
        }),
        process::ROLE_EDIT => {
            // 5 个目录的递归统计是同步 IO，放进阻塞线程池
            let edit_order = order.clone();
            let edit = tauri::async_runtime::spawn_blocking(move || {
                process::edit_context(&edit_order)
            })
            .await
            .map_err(|err| format!("剪辑上下文线程异常: {err}"))?;
            serde_json::json!({
                "status": order.status,
                "edit": edit,
            })
        }
        process::ROLE_VIDEO_REVIEW => {
            let ctx = process::video_review_context(pool, &order).await?;
            serde_json::json!({ "status": order.status, "gate_ok": ctx.gate_ok, "review": ctx })
        }
        process::ROLE_VIDEO_POST => {
            let ctx = process::video_post_review_context(pool, &order).await?;
            serde_json::json!({ "status": order.status, "gate_ok": ctx.gate_ok, "review": ctx })
        }
        process::ROLE_ART_POST => {
            let ctx = process::art_post_review_context(pool, &order).await?;
            serde_json::json!({ "status": order.status, "gate_ok": ctx.gate_ok, "review": ctx })
        }
        process::ROLE_POST_MERGED => {
            // 合并审批：两条链的上下文都取回来，动作由 available_actions 合并
            let video = process::video_post_review_context(pool, &order).await?;
            let art = process::art_post_review_context(pool, &order).await?;
            serde_json::json!({
                "status": order.status,
                "gate_ok": video.gate_ok || art.gate_ok,
                "video_review": video,
                "art_review": art,
            })
        }
        other => return Err(format!("未知角色: {other}")),
    };

    let actions = process::available_actions(&actor.role, &role_context);
    // 两条流水线的状态：复用列表页的推导规则（含日志证据），
    // 审批人才能分辨「全局停在重新剪辑」与「美工那条线是否已完成」。
    let (art_progress, edit_progress) = progress_labels(pool, &order.id).await;
    Ok(ProcessContext {
        order,
        role: actor.role,
        role_context,
        actions,
        art_progress,
        edit_progress,
    })
}

/// 按列表页同款规则推导美工 / 剪辑进度（日志缺失时退化为空证据）。
async fn progress_labels(pool: &sqlx::MySqlPool, order_id: &str) -> (String, String) {
    let Some(row) = db::get_work_order_by_id(pool, order_id).await.ok().flatten() else {
        return (String::new(), String::new());
    };
    let evidence: Vec<LogEvidence> = db::get_order_logs(pool, order_id)
        .await
        .unwrap_or_default()
        .iter()
        .map(super::board::evidence_of)
        .collect();
    let input = db::to_progress_input(&row);
    (
        calculate_art_status(&input, &evidence),
        calculate_edit_status(&input, &evidence),
    )
}

/// 一次办理请求：角色 + 动作 + 各动作自己的参数。
/// `user_name` / ip 字段仅为兼容旧前端保留，服务端一律按本机 IP 反查 users 表覆盖。
#[derive(Debug, Deserialize)]
pub struct ProcessArgs {
    #[serde(rename = "orderId")]
    pub order_id: String,
    pub role: String,
    /// 管理员会话令牌：持有有效令牌时不受部门限制。
    #[serde(rename = "adminToken", default)]
    pub admin_token: Option<u64>,
    #[serde(default)]
    #[allow(dead_code)]
    pub user_name: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub ip: String,
    pub action: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub keywords: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    /// 前端按 `camelCase` 发 `productDir`；保留 `snake_case` 以兼容旧调用。
    #[serde(default, alias = "productDir")]
    pub product_dir: Option<String>,
    /// 上传素材的本地来源目录（前端按 `camelCase` 发 `sourceDir`）。
    /// 不传时沿用旧流程：素材已由人工放进摄影师上传目录，只做盘点。
    #[serde(default, alias = "sourceDir")]
    pub source_dir: Option<String>,
    #[serde(default)]
    pub photographer: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

/// 按动作名分发到具体办理实现。
///
/// 从 `process_order` 抽出来是为了让命令函数保持短小（clippy pedantic 限制 100 行）；
/// 缓存作废由调用方在成功之后统一处理。
async fn dispatch_action(
    pool: &sqlx::MySqlPool,
    order: &orders::OrderBrief,
    actor: &process::Actor,
    args: &ProcessArgs,
    token: &str,
) -> Result<process::ProcessOutcome, String> {
    let text = args.text.clone().unwrap_or_default();
    let reason = args.reason.clone().unwrap_or_default();
    let store_dir = args.product_dir.clone().unwrap_or_default();

    match args.action.as_str() {
        "photo_upload" => {
            let photographer = args.photographer.clone().unwrap_or_default();
            process::photo_upload(
                pool,
                order,
                actor,
                &photographer,
                args.source_dir.as_deref(),
                token,
            )
            .await
        }
        "photo_distribute_image" => {
            process::photo_distribute(pool, order, actor, false, token).await
        }
        "photo_distribute_video" => {
            process::photo_distribute(pool, order, actor, true, token).await
        }
        "ops_claim" => process::ops_claim(pool, order, actor, &store_dir, token).await,
        "ops_add_product" => {
            process::ops_add_product(
                pool,
                order,
                actor,
                &text,
                args.keywords.as_deref().unwrap_or(""),
                args.url.as_deref().unwrap_or(""),
                token,
            )
            .await
        }
        "sales_claim" => process::sales_claim(pool, order, actor, &store_dir).await,
        "art_claim" => process::art_claim(pool, order, actor, token).await,
        "art_select_product" => {
            process::art_select_product(pool, order, actor, &store_dir).await
        }
        "art_distribute_ops" => {
            process::art_distribute(pool, order, actor, "01运营", &store_dir).await
        }
        "art_distribute_sales" => {
            process::art_distribute(pool, order, actor, "02销售", &store_dir).await
        }
        "edit_claim" => process::edit_claim(pool, order, actor, token).await,
        "edit_select_product" => {
            process::edit_select_product(pool, order, actor, &store_dir).await
        }
        "edit_submit" => process::edit_submit(pool, order, actor, token).await,
        "edit_distribute_ops" => {
            process::edit_distribute(pool, order, actor, "ops", token).await
        }
        "edit_distribute_sales" => {
            process::edit_distribute(pool, order, actor, "sales", token).await
        }
        "video_review_approve" => process::video_review_approve(pool, order, actor, token).await,
        "video_review_reject" => {
            process::video_review_reject(pool, order, actor, &reason, token).await
        }
        "video_post_approve" => process::video_post_approve(pool, order, actor, token).await,
        "video_post_reject" => {
            process::video_post_reject(pool, order, actor, &reason, token).await
        }
        "art_post_approve_ops" => process::art_post_approve(pool, order, actor, "ops").await,
        "art_post_approve_sales" => process::art_post_approve(pool, order, actor, "sales").await,
        "art_post_reject_ops" => process::art_post_reject(pool, order, actor, &reason, "ops").await,
        "art_post_reject_sales" => {
            process::art_post_reject(pool, order, actor, &reason, "sales").await
        }
        other => Err(format!("未知动作: {other}")),
    }
}

#[tauri::command]
pub async fn process_order(
    state: State<'_, Arc<AppState>>,
    args: ProcessArgs,
) -> Result<process::ProcessOutcome, String> {
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let order = orders::get_order_brief(pool, &args.order_id)
        .await?
        .ok_or_else(|| format!("工单{}不存在（可能已被删除），请刷新工单列表", args.order_id))?;
    // 部门归属：普通用户只能办理本部门工单；管理员持有效令牌时不受限
    state
        .ensure_order_in_scope(pool, args.admin_token, &order.department)
        .await?;
    // 身份：普通用户只能用自己的角色；管理员可代办公白名单内的任意角色
    let actor = state
        .actor_for(pool, args.admin_token, &args.role, &order.department)
        .await?;
    actor.validate_role()?;
    if !role_action_allowed(&actor.role, &args.action) {
        // 采购是常见误操作来源，给出比「不能执行动作」更明确的说明
        if actor.role == process::ROLE_PURCHASE {
            return Err(String::from(
                "采购角色只负责新建工单，不能办理工单",
            ));
        }
        return Err(format!("角色 {} 不能执行动作 {}", actor.role, args.action));
    }
    // 只读模式下只放行不改动共享盘的动作（写状态的仍在放行列表里，见 READ_ONLY_SAFE）
    if !nas_policy::is_read_only_action(&args.action) {
        nas_policy::ensure_writable(&format!("动作「{}」涉及素材搬运", args.action))?;
    }
    let token = orders::api_token(pool, &state.config().api_token).await;
    let outcome = dispatch_action(pool, &order, &actor, &args, &token).await;
    // 办理会改状态与进度：成功后立刻作废「已完成」缓存
    if outcome.is_ok() {
        crate::commands::gallery::invalidate_cache();
    }
    outcome
}
