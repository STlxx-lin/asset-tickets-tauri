// 数据库切换：在运行期把连接池与配置整体换到另一个库。
//
// 设计要点：
// - 两个库结构相同、只是库名/账号/密码不同，所以切换 = 重建连接池 + 替换配置，
//   不需要重启应用；老池子在最后一批查询结束后自行释放。
// - 切换前先探测目标库能否连上、必需表是否齐全；**只有探测通过才替换**，
//   否则保持原库不动并返回明确原因，避免把应用切成一个用不了的库。
// - 切换会注销管理员会话：换了库，原来那个库里的管理员密码摘要就不该继续生效。
// - 不写 `.env`。切库是运行期的临时选择，重启回到 `.env`/`DB_SWITCH` 指定的库，
//   这样「重启就恢复」是个可预期的兜底。

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::commands::AppState;
use crate::config::{AppConfig, DbTarget, DB_TARGETS};
use crate::db;

/// 一个可选库的展示信息（不含密码，供登录页渲染下拉）。
#[derive(Debug, Serialize)]
pub struct DbTargetView {
    /// 稳定标识，切换时回传这个值
    pub switch: String,
    pub name: String,
    pub user: String,
    pub label: String,
    /// 是否生产库（真数据）。前端据此在选择时给出显式警告，避免把测试当生产、把生产当测试。
    pub prod: bool,
    /// 该库的密码是否已配置（缺密码时前端可直接提示，不必等连接失败）
    pub password_configured: bool,
    /// 是否为当前生效的库
    pub active: bool,
}

/// 数据库切换结果。
#[derive(Debug, Serialize)]
pub struct DbSwitchOutcome {
    pub ok: bool,
    /// 失败原因（`ok=false` 时非空）；成功时说明切换到了哪个库
    pub message: String,
    /// 切换后生效的库名 / 主机（失败时为原库）
    pub db_name: String,
    pub db_host: String,
}

fn target_views(cfg: &AppConfig) -> Vec<DbTargetView> {
    DB_TARGETS
        .iter()
        .map(|t| {
            // 密码是否配置：当前库用已载入的值，其它库现读一次
            let password_configured = if t.switch == cfg.db_switch {
                !cfg.db_pw.is_empty()
            } else {
                cfg.switched_to(t.switch).is_some_and(|next| !next.db_pw.is_empty())
            };
            DbTargetView {
                switch: t.switch.to_string(),
                name: t.name.to_string(),
                user: t.user.to_string(),
                label: t.label.to_string(),
                prod: t.prod,
                password_configured,
                active: t.switch == cfg.db_switch,
            }
        })
        .collect()
}

/// 可切换的库列表（登录页展示，不需要管理员权限）。
/// Tauri 命令的第一个参数必须是 `State`，按值接收是框架约定，不是本函数的选择。
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn db_targets(state: State<'_, Arc<AppState>>) -> Vec<DbTargetView> {
    target_views(&state.config())
}
#[derive(Debug, Deserialize)]
pub struct DbSwitchArgs {
    /// 目标库的 switch 标识（`db1` / `db2`）
    pub target: String,
}

/// 探测目标库：能连上、且必需表在。返回 Ok 表示可以切过去。
async fn probe_target(cfg: &AppConfig) -> Result<(), String> {
    let pool = db::connect(&cfg.database_url()).await?;
    let missing = db::missing_required_tables(&pool).await?;
    if !missing.is_empty() {
        return Err(format!(
            "目标库 {} 缺少必需表：{}（可能有表还没建，或连到了错误的库）",
            cfg.db_name,
            missing.join("、")
        ));
    }
    Ok(())
}

/// 切换数据库。探测通过才真正替换，失败时保持原库并返回原因。
#[tauri::command]
pub async fn db_switch(
    state: State<'_, Arc<AppState>>,
    args: DbSwitchArgs,
) -> Result<DbSwitchOutcome, String> {
    let current = state.config();
    let target_switch = args.target.trim();

    if DbTarget::find(target_switch).is_none() {
        return Err(format!("不支持的目标库: {target_switch}"));
    }
    if target_switch == current.db_switch {
        return Ok(DbSwitchOutcome {
            ok: true,
            message: format!("已经在使用 {}，无需切换", current.db_name),
            db_name: current.db_name,
            db_host: current.db_host,
        });
    }

    let Some(next) = current.switched_to(target_switch) else {
        return Err(format!("无法切换到 {target_switch}"));
    };

    if next.db_pw.is_empty() {
        return Err(format!(
            "目标库 {} 未配置密码（请检查 .env 中的 {}）",
            next.db_name, next.db_pw_key
        ));
    }

    // 探测失败一律不切：保留当前可用状态比切过去再报错更有用
    if let Err(err) = probe_target(&next).await {
        return Ok(DbSwitchOutcome {
            ok: false,
            message: format!("切换失败，仍使用 {}：{err}", current.db_name),
            db_name: current.db_name,
            db_host: current.db_host,
        });
    }

    // 探测通过：建正式连接池并整体替换配置 + 池
    let pool = db::connect(&next.database_url()).await?;
    let switched_name = next.db_name.clone();
    let switched_host = next.db_host.clone();
    let from_name = current.db_name.clone();
    state.replace_target(next, Some(pool));
    // 换库后原会话不再有效：库里的管理员密码摘要属于旧库
    state.clear_admin_session();

    log::info!("数据库已切换: {from_name} -> {switched_name}@{switched_host}");

    Ok(DbSwitchOutcome {
        ok: true,
        message: format!("已切换到 {switched_name}@{switched_host}"),
        db_name: switched_name,
        db_host: switched_host,
    })
}
