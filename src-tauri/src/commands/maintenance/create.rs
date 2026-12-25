//! 建单与编辑：唯一会「写库 + 可能迁移素材目录」的两条管理员命令。
//!
//! 编辑失败时 `admin_order::update_order` 内部会把已搬的目录搬回去再返回错误，
//! 所以这里不需要额外回滚。

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::admin_order;
use crate::commands::AppState;
use crate::local_ip;
use crate::nas_policy;
use crate::orders;
use crate::paths;
use crate::process;
use crate::remote;

/// 新建工单只允许采购、运营、销售（与 Python 版的主界面按钮权限一致）。
pub(crate) const CREATE_ORDER_ROLES: [&str; 3] = ["采购", "运营", "销售"];

/// `user_name` / ip 字段仅为兼容旧前端保留，服务端一律按本机 IP 反查 users 表覆盖。
#[derive(Debug, Deserialize)]
pub struct CreateOrderArgs {
    pub role: String,
    /// 管理员会话令牌：管理员可代任意建单角色（含采购）新建工单
    #[serde(rename = "adminToken", default)]
    pub admin_token: Option<u64>,
    #[serde(default)]
    #[allow(dead_code)]
    pub user_name: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub ip: String,
    #[serde(flatten)]
    pub form: admin_order::OrderForm,
}

#[derive(Debug, Serialize)]
pub struct CreateResult {
    pub order_id: String,
    /// 外部系统同步结果；本地已建成功、外部失败时会带回原因（与原版一致，不回滚本地）。
    pub remote_error: Option<String>,
}

#[tauri::command]
pub async fn order_create(
    state: State<'_, Arc<AppState>>,
    args: CreateOrderArgs,
) -> Result<CreateResult, String> {
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    // 管理员可代任意建单角色（含采购）新建工单；普通用户按本机 IP 反查得到自己的角色
    let actor = if state.require_admin(args.admin_token).is_ok() {
        let role = args.role.trim();
        if !CREATE_ORDER_ROLES.contains(&role) {
            return Err(format!("管理员不能以「{role}」身份建单"));
        }
        let (name, ip) = match state.local_user(pool).await {
            Ok(user) => (format!("{}（代办）", user.name), user.ip),
            Err(_) => (
                String::from("管理员（代办）"),
                local_ip::detect("", &state.config().db_host),
            ),
        };
        process::Actor {
            role: role.to_string(),
            user_name: name,
            ip,
        }
    } else {
        state.resolve_actor(pool, &args.role).await?
    };
    if !CREATE_ORDER_ROLES.contains(&actor.role.as_str()) {
        return Err(format!("角色 {} 不能创建工单", actor.role));
    }
    let order_id = admin_order::create_order(pool, &args.form).await?;
    let token = orders::api_token(pool, &state.config().api_token).await;
    let payload = remote::CreatePayload {
        id: order_id.clone(),
        model: args.form.model.trim().to_string(),
        name: args.form.name.trim().to_string(),
        requester: args.form.requester.trim().to_string(),
        status: String::from("拍摄中"),
        project_type: args.form.project_type.trim().to_string(),
        project_content: args.form.project_content.trim().to_string(),
    };
    let remote_error = remote::create_order(&payload, &token).await.err();
    let _ = orders::add_log(
        pool,
        &actor.role,
        "新建工单",
        &format!(
            "ID={order_id}, 名称={}, 产线={}, 型号={}, 发起人={}",
            args.form.name.trim(),
            args.form.department.trim(),
            args.form.model.trim(),
            args.form.creator.trim()
        ),
        &actor.ip,
        &actor.user_name,
    )
    .await;
    crate::commands::gallery::invalidate_cache();
    Ok(CreateResult {
        order_id,
        remote_error,
    })
}

#[derive(Debug, Deserialize)]
pub struct EditOrderArgs {
    #[serde(rename = "adminToken")]
    pub admin_token: Option<u64>,
    #[serde(flatten)]
    pub form: admin_order::OrderForm,
}

/// 编辑工单（仅管理员）：先迁移磁盘目录（失败回滚），再写库。
#[tauri::command]
pub async fn order_update(
    state: State<'_, Arc<AppState>>,
    args: EditOrderArgs,
) -> Result<admin_order::EditOutcome, String> {
    state.require_admin(args.admin_token)?;
    nas_policy::ensure_writable("编辑工单（可能迁移目录）")?;
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let order_id = args
        .form
        .id
        .clone()
        .ok_or_else(|| String::from("缺少工单 ID"))?;
    let order = orders::get_order_brief(pool, &order_id)
        .await?
        .ok_or_else(|| format!("工单{order_id}不存在"))?;
    let old_key = paths::OrderKey {
        department: order.department.clone(),
        id: order.id.clone(),
        model: order.model.clone(),
        name: order.name.clone(),
    };
    let outcome = admin_order::update_order(
        pool,
        &order_id,
        &old_key,
        &args.form,
        order.edit_product_path.as_deref(),
    )
    .await?;
    let _ = orders::add_log(
        pool,
        "管理员",
        "编辑工单",
        &format!(
            "ID={order_id}，信息已更新，迁移 {} 项，跳过 {} 项",
            outcome.migrated.len(),
            outcome.skipped.len()
        ),
        "",
        "管理员",
    )
    .await;
    crate::commands::gallery::invalidate_cache();
    Ok(outcome)
}
