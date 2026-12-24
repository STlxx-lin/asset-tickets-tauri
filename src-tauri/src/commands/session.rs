// 登录会话 + 日志中心 + 数据库自检。
//
// 从 `commands.rs` 拆出：这一组是管理员会话的生命周期（登录 / 刷新恢复 / 注销）
// 与只读查询入口（日志筛选、分页、DB 自检/修复）。它们共用 `AppState` 的
// 会话令牌与 `require_admin` 闸门，与工单数据入口（bootstrap / work_orders）
// 和办理链路无关，单独成模块后按职责阅读更直接。
//
// 错误文案、判定顺序、爆破防护逻辑与拆分前逐字一致。

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::commands::AppState;
use crate::config::constant_time_eq;
use crate::db::{self, LogFilter, Page};
use crate::local_ip;

#[derive(Debug, Serialize)]
pub struct LoginVerdict {
    pub ok: bool,
    pub error: Option<String>,
    /// 成功时返回的会话令牌；后续管理员命令必须带上它。
    pub token: Option<u64>,
}

/// Admin login payload: the frontend sends the secret under `adminPw`.
#[derive(Debug, Deserialize)]
pub struct AdminAuth {
    #[serde(rename = "adminPw")]
    pub secret: String,
}

use crate::commands::maintenance::AdminTokenArgs;

/// Recent global activity for the dashboard's left rail.
#[tauri::command]
pub async fn recent_logs(
    state: State<'_, Arc<AppState>>,
    limit: Option<i64>,
    user_name: Option<String>,
) -> Result<Vec<serde_json::Value>, String> {
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    // 空串按「不过滤」处理：前端在未登录或管理员时传 null
    let filter = user_name.filter(|name| !name.trim().is_empty());
    db::get_recent_logs_for(pool, filter.as_deref(), limit.unwrap_or(100)).await
}

/// Admin login.
///
/// 密码来源按优先级判定：
/// 1. `app_system_settings.admin_password_hash`（设置页在线设置的摘要）——库里有就用库里的
/// 2. `.env` / 环境变量 / 凭据管理器的 `ADMIN_PASSWORD`——首次初始化与应急回退
/// 两处都没有 → 拒绝一切管理员登录（不放松）。
///
/// 爆破防护：连续失败按 2^n 秒退避（上限 5 分钟），成功即清零。
/// 成功与失败都写审计日志（不写密码本身）。
#[tauri::command]
pub async fn admin_login(
    state: State<'_, Arc<AppState>>,
    payload: AdminAuth,
) -> Result<LoginVerdict, String> {
    let audit_ip = local_ip::detect("", &state.config().db_host);
    {
        let guard = state.login_failures().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(until) = guard.1 {
            let wait = until.saturating_duration_since(std::time::Instant::now());
            if !wait.is_zero() {
                return Ok(LoginVerdict {
                    ok: false,
                    error: Some(format!("失败次数过多，请 {} 秒后再试", wait.as_secs().max(1))),
                    token: None,
                });
            }
        }
    }

    // 库里存了摘要就用库里的；读库失败按「没存」处理，继续走 .env 回退。
    let stored_hash = match state.pool() {
        Some(pool) => db::load_admin_password_hash(&pool).await,
        None => None,
    };
    let env_pw = state.config().pw.trim().to_string();

    let verified = if let Some(hash) = stored_hash.as_deref() {
        db::verify_password(&payload.secret, hash)
    } else if env_pw.is_empty() {
        return Ok(LoginVerdict {
            ok: false,
            error: Some(String::from(
                "未配置管理员密码（请在设置页设置，或检查 .env 中的 ADMIN_PASSWORD）",
            )),
            token: None,
        });
    } else {
        constant_time_eq(&payload.secret, &env_pw)
    };

    if verified {
        if let Ok(mut guard) = state.login_failures().lock() {
            *guard = (0, None);
        }
        if let Some(pool) = state.pool() {
            db::audit(&pool, "admin_login_ok", "管理员登录成功", &audit_ip).await;
        }
        Ok(LoginVerdict {
            ok: true,
            error: None,
            token: Some(state.open_admin_session()),
        })
    } else {
        let fails = {
            let mut guard = state.login_failures().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            guard.0 += 1;
            let secs = (2u64.pow(guard.0.min(10)) - 1).min(300);
            guard.1 = Some(std::time::Instant::now() + std::time::Duration::from_secs(secs));
            guard.0
        };
        let _ = fails;
        if let Some(pool) = state.pool() {
            db::audit(&pool, "admin_login_fail", "管理员登录失败（密码错误）", &audit_ip).await;
        }
        Ok(LoginVerdict {
            ok: false,
            error: Some(String::from("密码错误")),
            token: None,
        })
    }
}

/// 工单部门是否落在本机用户的部门范围内（纯函数，便于单测）。
pub(crate) fn department_in_scope(departments: &[String], order_department: &str) -> Result<(), String> {
    if departments.iter().any(|d| d == order_department) {
        Ok(())
    } else {
        Err(format!(
            "该工单属于「{order_department}」，不在你的部门（{}）范围内",
            if departments.is_empty() {
                String::from("未登记")
            } else {
                departments.join("、")
            }
        ))
    }
}

/// `resume_admin` 的判定（纯函数，便于单测）：
/// 只允许「当前无会话时认领自己持有的令牌」或「令牌与现任一致」；
/// 不得用旧令牌覆盖已有会话（防止顶掉现任管理员）。
/// 返回 Some(要写入会话的令牌) 表示放行；None 表示拒绝。
// 两层 `Option` 表达三种语义：外层 None=拒绝；Some(Some(t))=放行并写入 t
#[allow(clippy::option_option)]
pub(crate) fn resume_decision(current: Option<u64>, given: Option<u64>) -> Option<Option<u64>> {
    let given = given?;
    match current {
        None => Some(Some(given)),
        Some(expected) if expected == given => Some(Some(given)),
        _ => None,
    }
}

/// 页面刷新后重新认领管理员会话。
/// 判定见 `resume_decision`：已有会话且令牌不一致时拒绝，不会顶掉现任管理员。
#[tauri::command]
// Tauri 命令宏要求 `State` 由运行时按值注入，不能改成引用
#[allow(clippy::needless_pass_by_value)]
pub fn resume_admin(state: State<'_, Arc<AppState>>, token: Option<u64>) -> LoginVerdict {
    let current = state.current_admin_session();
    match resume_decision(current, token) {
        Some(restored) => {
            state.enter_admin_session(restored);
            LoginVerdict { ok: true, error: None, token: restored }
        }
        None => LoginVerdict {
            ok: false,
            error: Some(String::from("管理员会话已失效，请重新登录管理员账号")),
            token: None,
        },
    }
}

/// 注销：作废当前管理员会话。
#[tauri::command]
// 同上：Tauri 命令宏要求 `State` 按值接收
#[allow(clippy::needless_pass_by_value)]
pub fn admin_logout(state: State<'_, Arc<AppState>>) {
    state.clear_admin_session();
}

/// 日志中心筛选项：角色、操作类型、日志里出现过的姓名。
#[derive(Debug, Serialize)]
pub struct LogFacets {
    pub roles: Vec<String>,
    pub action_types: Vec<String>,
    pub user_names: Vec<String>,
}

#[tauri::command]
pub async fn log_facets(state: State<'_, Arc<AppState>>) -> Result<LogFacets, String> {
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let roles = db::get_roles(pool).await?;
    let action_types = db::get_action_types(pool).await.unwrap_or_default();
    let user_names = db::get_user_names(pool).await.unwrap_or_default();
    Ok(LogFacets {
        roles,
        action_types,
        user_names,
    })
}

/// 数据库检查（仅管理员）：表结构、关键索引、数据一致性、迁移状态、表规模。
/// 全部只读，不修改任何数据。
#[tauri::command]
pub async fn db_check(
    state: State<'_, Arc<AppState>>,
    args: AdminTokenArgs,
) -> Result<db::DbCheckReport, String> {
    state.require_admin(args.admin_token)?;
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    db::check_database(pool, &state.config().db_name, &state.config().db_host).await
}

#[derive(Debug, Deserialize)]
pub struct DbFixArgs {
    #[serde(rename = "adminToken")]
    pub admin_token: Option<u64>,
    /// 修复项标识；只接受 `db::FixKind::parse` 白名单里的四个值。
    pub key: String,
}

/// 数据库修复（仅管理员）：只做结构修复（建表 / 加可空列 / 建索引），
/// 不修改任何业务数据。每项都可重复调用，已修好的会返回“无需修复”。
#[tauri::command]
pub async fn db_fix(
    state: State<'_, Arc<AppState>>,
    args: DbFixArgs,
) -> Result<db::FixOutcome, String> {
    state.require_admin(args.admin_token)?;
    let kind = db::FixKind::parse(args.key.trim())
        .ok_or_else(|| format!("不支持的修复项: {}（只允许结构修复）", args.key))?;
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    let outcome = db::apply_fix(pool, kind).await?;
    // 结构变更留痕，便于事后追溯谁在什么时候改过库结构
    let audit_ip = local_ip::detect("", &state.config().db_host);
    db::audit(
        pool,
        "db_fix",
        &format!(
            "{} => {}（{}）",
            outcome.label,
            if outcome.applied { "已执行" } else { "跳过" },
            outcome.message
        ),
        &audit_ip,
    )
    .await;
    log::info!("db_fix {}: applied={} {}", outcome.key, outcome.applied, outcome.message);
    Ok(outcome)
}

#[derive(Debug, Deserialize)]
pub struct LogQueryArgs {
    #[serde(rename = "adminToken")]
    pub admin_token: Option<u64>,
    #[serde(default)]
    pub filter: LogFilter,
    #[serde(default = "default_page_limit")]
    pub limit: i64,
    #[serde(default)]
    pub offset: i64,
}

pub(crate) fn default_page_limit() -> i64 {
    300
}

/// 日志中心分页查询（仅管理员）。
#[tauri::command]
pub async fn log_page(
    state: State<'_, Arc<AppState>>,
    args: LogQueryArgs,
) -> Result<db::LogPage, String> {
    state.require_admin(args.admin_token)?;
    let pool = state.require_pool()?;
    let pool = pool.as_ref();
    db::find_logs(
        pool,
        &args.filter,
        Page {
            limit: args.limit,
            offset: args.offset,
        },
    )
    .await
}
