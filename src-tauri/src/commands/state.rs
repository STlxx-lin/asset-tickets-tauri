//! 进程内共享状态：连接池、管理员会话令牌、本机身份反查。
//!
//! 所有 `#[tauri::command]` 都通过 `State<'_, Arc<AppState>>` 拿到同一个实例，
//! 因此这里每个方法都是「共享 + 内部加锁」的形态：会话令牌用 `Mutex<Option<u64>>`，
//! 爆破计数用 `Mutex<(u32, Option<Instant>)>`，没有方法要求 `&mut self`。
//!
//! 身份只认服务端：`resolve_actor` / `local_user` 都用本机内网 IP 去
//! `mcs_by_takuya_users.ip` 里找那一行，前端自报的 `role` / `user_name` / `ip` 一律不信。

use std::sync::atomic::{AtomicU64, Ordering};

use sqlx::MySqlPool;

use crate::config::AppConfig;
use crate::db;
use crate::local_ip;
use crate::process;

use super::flow;
use super::session;

/// Monotonic counter: the newest issued token wins, older sessions stop working.
static SESSION_SEQ: AtomicU64 = AtomicU64::new(0);

/// 本机用户在通讯录里的登记信息（由 IP 反查得到，是普通用户身份的唯一来源）。
pub(crate) struct LocalUser {
    pub departments: Vec<String>,
    pub roles: Vec<String>,
    pub name: String,
    pub ip: String,
}

/// Runtime state shared by all commands.
pub struct AppState {
    /// 当前生效的配置。数据库切换会整体替换它，所以用锁而不是裸字段。
    config: std::sync::RwLock<AppConfig>,
    /// 连接池。切换数据库时整体替换，因此读方拿的是 `Arc<MySqlPool>` 的克隆——
    /// 老池子在最后一批查询结束后自行释放，不会让进行中的请求失败。
    pool: std::sync::RwLock<Option<std::sync::Arc<MySqlPool>>>,
    /// Reason the pool is missing (shown on the boot screen, never contains secrets).
    pub connect_error: Option<String>,
    /// Current admin session token; `None` means nobody is logged in as admin.
    pub admin_session: std::sync::Mutex<Option<u64>>,
    /// `admin_login` 爆破防护：(连续失败次数, 解锁时间)。只在内存，重启清零。
    login_failures: std::sync::Mutex<(u32, Option<std::time::Instant>)>,
    /// 本地回环流式媒体服务器（解决 Windows `WebView2` 对 asset.localhost 视频 Range 播不出的问题）。
    pub media_server: Option<crate::media_server::MediaServer>,
}

impl AppState {
    pub fn new(config: AppConfig) -> Self {
        Self {
            config: std::sync::RwLock::new(config),
            pool: std::sync::RwLock::new(None),
            connect_error: None,
            admin_session: std::sync::Mutex::new(None),
            login_failures: std::sync::Mutex::new((0, None)),
            media_server: None,
        }
    }

    /// 当前配置快照（克隆一份，避免持锁跨 await）。
    pub(crate) fn config(&self) -> AppConfig {
        // 锁中毒说明别的线程 panic 过；值本身仍然完整，取内层继续用
        match self.config.read() {
            Ok(guard) => guard.clone(),
            Err(err) => err.into_inner().clone(),
        }
    }

    /// 设置连接池（测试与启动期用；切换数据库走 `replace_target`）。
    pub(crate) fn set_pool(&self, pool: Option<MySqlPool>) {
        self.set_pool_shared(pool.map(std::sync::Arc::new));
    }

    fn set_pool_shared(&self, pool: Option<std::sync::Arc<MySqlPool>>) {
        if let Ok(mut guard) = self.pool.write() {
            *guard = pool;
        } else if let Err(err) = self.pool.write() {
            *err.into_inner() = pool;
        }
    }

    /// 当前连接池的 `Arc` 克隆（加引用计数，不做深拷贝）。
    pub(crate) fn pool(&self) -> Option<std::sync::Arc<MySqlPool>> {
        match self.pool.read() {
            Ok(guard) => guard.clone(),
            Err(err) => err.into_inner().clone(),
        }
    }

    /// 整体替换配置 + 连接池。切换数据库时一次写两个，避免读方看到半新半旧的组合。
    pub(crate) fn replace_target(&self, config: AppConfig, pool: Option<MySqlPool>) {
        if let Ok(mut guard) = self.config.write() {
            *guard = config;
        } else if let Err(err) = self.config.write() {
            *err.into_inner() = config;
        }
        self.set_pool(pool);
    }

    /// Issue a fresh admin session token, invalidating any earlier one.
    pub(super) fn open_admin_session(&self) -> u64 {
        let token = SESSION_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
        if let Ok(mut guard) = self.admin_session.lock() {
            *guard = Some(token);
        }
        token
    }

    /// 重新进入管理员会话：页面刷新后前端会重新提交同一令牌，避免工作台被强行踢回登录页。
    pub(super) fn enter_admin_session(&self, token: Option<u64>) {
        if let Ok(mut guard) = self.admin_session.lock() {
            *guard = token;
        }
    }

    /// 当前会话令牌快照（供 `resume_admin` 的判定函数使用）。
    pub(super) fn current_admin_session(&self) -> Option<u64> {
        self.admin_session.lock().ok().and_then(|guard| *guard)
    }

    pub(super) fn clear_admin_session(&self) {
        if let Ok(mut guard) = self.admin_session.lock() {
            *guard = None;
        }
    }

    /// 所有管理员专用命令的第一道闸门。
    pub(super) fn require_admin(&self, token: Option<u64>) -> Result<(), String> {
        let current = match self.admin_session.lock() {
            Ok(guard) => *guard,
            Err(_) => None,
        };
        match (current, token) {
            (Some(expected), Some(given)) if expected == given => Ok(()),
            (None, _) => Err(String::from("管理员会话已失效，请重新登录管理员账号")),
            _ => Err(String::from("缺少管理员授权，请重新登录管理员账号")),
        }
    }

    /// 取连接池。返回 `Arc` 的克隆：`MySqlPool` 内部本身是 `Arc`，
    /// 这里多包一层只是为了让「切换数据库」能整体替换而不打断进行中的查询。
    /// 调用方用 `&pool` 或 `pool.as_ref()` 即可拿到 `&MySqlPool`。
    pub(super) fn require_pool(&self) -> Result<std::sync::Arc<MySqlPool>, String> {
        self.pool()
            .ok_or_else(|| String::from("数据库未连接，请检查网络与 .env 配置"))
    }

    /// 爆破防护：连续失败次数 + 下一次允许尝试的时间点。
    pub(super) fn login_failures(&self) -> &std::sync::Mutex<(u32, Option<std::time::Instant>)> {
        &self.login_failures
    }

    /// 服务端身份解析：普通用户的身份唯一来源是本机内网 IP 命中
    /// `mcs_by_takuya_users.ip` 的那一行；前端自报的 `role/user_name/ip` 一律不信。
    /// `claimed_role` 只用于「多角色用户本次想用哪个身份」，必须在命中行的
    /// 角色列表内，否则拒绝。
    pub(super) async fn resolve_actor(
        &self,
        pool: &MySqlPool,
        claimed_role: &str,
    ) -> Result<process::Actor, String> {
        let user = self.local_user(pool).await?;
        let owned: Vec<&str> = user.roles.iter().map(std::string::String::as_str).collect();
        // 「后期审批」是虚拟角色：用户库里存的是「视频后期审核」+「美工后期审批」两个真实角色，
        // 只有两个都有时才允许用合并身份办理。
        let has_merged = claimed_role == process::ROLE_POST_MERGED
            && process::MERGED_PARTS.iter().all(|part| owned.contains(part));
        let role = if owned.contains(&claimed_role) || has_merged {
            claimed_role.to_string()
        } else if owned.len() == 1 {
            owned[0].to_string()
        } else {
            return Err(format!(
                "角色 {} 不在你的角色列表（{}）内",
                claimed_role,
                owned.join("、")
            ));
        };
        Ok(process::Actor {
            role,
            user_name: user.name,
            ip: user.ip,
        })
    }

    /// 管理员代办：以指定角色处理任意工单。
    ///
    /// 与 `resolve_actor` 的区别：跳过「角色必须在本人通讯录里」与「工单必须在本部门」
    /// 两道限制，但角色本身仍必须在 `flow::DELEGATE_ROLES` 白名单内（采购不在其中）。
    /// 操作日志里记的是被代办的角色 + 「管理员（代办）」，便于追溯。
    pub(super) async fn resolve_delegate(
        &self,
        pool: &MySqlPool,
        role: &str,
        order_department: &str,
    ) -> Result<process::Actor, String> {
        if !flow::DELEGATE_ROLES.contains(&role) {
            return Err(format!("管理员不能以「{role}」身份代办"));
        }
        // 管理员本机可能没登记通讯录；此时仍允许代办，姓名记「管理员」，IP 取探测值
        let (user_name, ip) = match self.local_user(pool).await {
            Ok(user) => (format!("{}（代办）", user.name), user.ip),
            Err(_) => (
                String::from("管理员（代办）"),
                local_ip::detect("", &self.config().db_host),
            ),
        };
        log::info!(
            "管理员代办: role={role} department={order_department} user={user_name}"
        );
        Ok(process::Actor {
            role: role.to_string(),
            user_name,
            ip,
        })
    }

    /// 本次办理使用哪个 Actor：
    /// - 管理员持有效令牌 → 可代办任意白名单角色（`claim_role` 为空时用摄影兜底不合适，
    ///   因此要求必须显式指定角色）
    /// - 普通用户 → 走 `resolve_actor`，角色必须是本人的
    pub(super) async fn actor_for(
        &self,
        pool: &MySqlPool,
        admin_token: Option<u64>,
        claim_role: &str,
        order_department: &str,
    ) -> Result<process::Actor, String> {
        if self.require_admin(admin_token).is_ok() {
            let role = claim_role.trim();
            if role.is_empty() {
                return Err(String::from("管理员办理需要先选择要代办的角色"));
            }
            self.resolve_delegate(pool, role, order_department).await
        } else {
            self.resolve_actor(pool, claim_role).await
        }
    }

    /// 工单部门归属校验：普通用户只能操作本人部门下的工单；管理员持有有效令牌时放行。
    pub(super) async fn ensure_order_in_scope(
        &self,
        pool: &MySqlPool,
        admin_token: Option<u64>,
        order_department: &str,
    ) -> Result<(), String> {
        if self.require_admin(admin_token).is_ok() {
            return Ok(());
        }
        let user = self.local_user(pool).await?;
        session::department_in_scope(&user.departments, order_department)
    }

    /// 服务端部门推导：本机用户的 department 字段（逗号分隔），前端传的一律不信。
    /// 管理员（持有有效会话令牌）返回全部部门。
    pub(crate) async fn resolve_departments(
        &self,
        pool: &MySqlPool,
        admin_token: Option<u64>,
    ) -> Result<Vec<String>, String> {
        if self.require_admin(admin_token).is_ok() {
            return db::get_departments(pool).await;
        }
        Ok(self.local_user(pool).await?.departments)
    }

    /// 本机用户解析：(部门列表, 姓名, 角色列表)。管理员登录不依赖 IP 登记，
    /// 但办理动作仍走本函数，因此管理员若未登记 IP 会被明确拒绝（见 `resolve_actor` 的 admin 分支）。
    ///
    /// 先按 IP 精准查一行（`get_user_by_ip`，走索引毫秒级）；查不到时回退到
    /// 「全表 + 模糊匹配 IP」的老路径，兼容 IP 探测不精确的网卡环境。
    pub(super) async fn local_user(&self, pool: &MySqlPool) -> Result<LocalUser, String> {
        let ip_hint = local_ip::detect("", &self.config().db_host);
        let user = if let Some(found) = db::get_user_by_ip(pool, &ip_hint).await? {
            found
        } else {
            // 回退：本机 IP 不在登记的「精确格式」里（多网卡、IPv6、子网写法差异）。
            // 拿全表在内存里做 trim 匹配，保留旧行为，只在找不到时触发一次。
            let users = db::get_users(pool).await?;
            let registered = users
                .iter()
                .map(|u| u.ip.trim().to_string())
                .collect::<Vec<_>>()
                .join(",");
            let ip = local_ip::detect(&registered, &self.config().db_host);
            users
                .into_iter()
                .find(|u| u.ip.trim() == ip.trim())
                .ok_or_else(|| {
                    String::from("本机 IP 未在通讯录登记，请联系管理员登记后再操作")
                })?
        };
        let split = |text: &str| -> Vec<String> {
            text.split(',')
                .map(|part| part.trim().to_string())
                .filter(|part| !part.is_empty())
                .collect()
        };
        Ok(LocalUser {
            departments: split(&user.department),
            roles: split(&user.role),
            name: user.name,
            ip: user.ip,
        })
    }
}
