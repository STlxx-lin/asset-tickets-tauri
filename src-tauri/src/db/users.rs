//! 角色 / 部门 / 项目类型 / 项目内容 / 用户的增删改查。
//!
//! 写操作只由管理员触发的命令调用；查询侧对只读账号也必须能跑（`INSERT IGNORE` 失败会被吞掉）。

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sqlx::{MySqlPool, Row};

use crate::config::DEFAULT_ROLES;

use super::{like_pattern, Str};

/// A row of `mcs_by_takuya_users`.
#[derive(Debug, Serialize, Clone)]
pub struct UserRecord {
    pub id: i64,
    pub ip: Str,
    pub name: Str,
    pub role: Str,
    pub department: Str,
}

/// Roles in dashboard order: the nine defaults first, then everything else by name.
/// Mirrors `database.get_roles()` (database.py:94-121).
pub async fn get_roles(pool: &MySqlPool) -> Result<Vec<Str>, Str> {
    let existing: Vec<Str> = sqlx::query_scalar("SELECT name FROM mcs_by_takuya_roles")
        .fetch_all(pool)
        .await
        .map_err(|err| format!("查询角色失败: {err}"))?;

    let mut all = existing.clone();
    for role in DEFAULT_ROLES {
        if !existing.iter().any(|each| each == role) {
            // A read-only account may reject this; the next step still adds the default.
            let _ = sqlx::query("INSERT IGNORE INTO mcs_by_takuya_roles (name) VALUES (?)")
                .bind(role)
                .execute(pool)
                .await;
            all.push(role.to_string());
        }
    }

    let mut ordered: Vec<Str> = DEFAULT_ROLES
        .iter()
        .filter(|role| all.iter().any(|each| each == **role))
        .map(std::string::ToString::to_string)
        .collect();
    let mut others: Vec<Str> = all
        .into_iter()
        .filter(|role| !DEFAULT_ROLES.contains(&role.as_str()))
        .collect();
    others.sort();
    others.dedup();
    ordered.extend(others);
    Ok(ordered)
}

/// Departments ordered by name.
pub async fn get_departments(pool: &MySqlPool) -> Result<Vec<Str>, Str> {
    sqlx::query_scalar("SELECT name FROM mcs_by_takuya_departments ORDER BY name")
        .fetch_all(pool)
        .await
        .map_err(|err| format!("查询部门失败: {err}"))
}

/// 项目类型字典（新建/编辑工单的下拉项）。
pub async fn get_project_types(pool: &MySqlPool) -> Result<Vec<Str>, Str> {
    sqlx::query_scalar("SELECT name FROM mcs_by_takuya_project_types ORDER BY name")
        .fetch_all(pool)
        .await
        .map_err(|err| format!("查询项目类型失败: {err}"))
}

/// 项目内容字典（新建/编辑工单的下拉项）。
pub async fn get_project_contents(pool: &MySqlPool) -> Result<Vec<Str>, Str> {
    sqlx::query_scalar("SELECT name FROM mcs_by_takuya_project_contents ORDER BY name")
        .fetch_all(pool)
        .await
        .map_err(|err| format!("查询项目内容失败: {err}"))
}

/// 项目类型 -> 关联项目内容映射（用于表单级联过滤）。
pub async fn get_project_type_contents_map(
    pool: &MySqlPool,
) -> Result<HashMap<Str, Vec<Str>>, Str> {
    let rows = sqlx::query_as::<_, (Str, Str)>(
        "SELECT pt.name, pc.name \
         FROM mcs_by_takuya_type_contents tc \
         JOIN mcs_by_takuya_project_types pt ON tc.type_id = pt.id \
         JOIN mcs_by_takuya_project_contents pc ON tc.content_id = pc.id \
         ORDER BY pt.name, pc.name",
    )
    .fetch_all(pool)
    .await
    .map_err(|err| format!("查询项目类型-内容关联失败: {err}"))?;

    let mut map: HashMap<Str, Vec<Str>> = HashMap::new();
    for (type_name, content_name) in rows {
        map.entry(type_name).or_default().push(content_name);
    }
    Ok(map)
}

/// All users, newest id first.
pub async fn get_users(pool: &MySqlPool) -> Result<Vec<UserRecord>, Str> {
    let rows = sqlx::query(
        "SELECT id, COALESCE(ip, '') AS ip, COALESCE(name, '') AS name, \
                COALESCE(role, '') AS role, COALESCE(department, '') AS department \
         FROM mcs_by_takuya_users ORDER BY id DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(|err| format!("查询用户失败: {err}"))?;
    Ok(rows.iter().map(user_from_row).collect())
}

fn user_from_row(row: &sqlx::mysql::MySqlRow) -> UserRecord {
    UserRecord {
        id: row.get::<i64, _>("id"),
        ip: row.get::<Str, _>("ip"),
        name: row.get::<Str, _>("name"),
        role: row.get::<Str, _>("role"),
        department: row.get::<Str, _>("department"),
    }
}

/// 按 IP 精确查一个用户（工单列表的本机身份反查走这条，
/// 避免每次加载都把整张用户表拉回来再线性扫）。
pub async fn get_user_by_ip(pool: &MySqlPool, ip: &str) -> Result<Option<UserRecord>, Str> {
    let row = sqlx::query(
        "SELECT id, COALESCE(ip, '') AS ip, COALESCE(name, '') AS name, \
                COALESCE(role, '') AS role, COALESCE(department, '') AS department \
         FROM mcs_by_takuya_users WHERE TRIM(ip) = ? LIMIT 1",
    )
    .bind(ip)
    .fetch_optional(pool)
    .await
    .map_err(|err| format!("按 IP 查询用户失败: {err}"))?;
    Ok(row.as_ref().map(user_from_row))
}

/// 用户列表筛选：四个条件都是 LIKE 模糊匹配（与 `database.get_users` 一致）。
#[derive(Debug, Default, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UserFilter {
    pub name: Option<Str>,
    pub ip: Option<Str>,
    pub role: Option<Str>,
    pub department: Option<Str>,
}

/// 带筛选的用户列表，新建在前。
pub async fn find_users(pool: &MySqlPool, filter: &UserFilter) -> Result<Vec<UserRecord>, Str> {
    let mut sql = Str::from(
        "SELECT id, COALESCE(ip, '') AS ip, COALESCE(name, '') AS name, \
         COALESCE(role, '') AS role, COALESCE(department, '') AS department FROM mcs_by_takuya_users",
    );
    let mut clauses: Vec<&str> = Vec::new();
    let mut binds: Vec<Str> = Vec::new();

    if let Some(pattern) = like_pattern(filter.name.as_ref()) {
        clauses.push("name LIKE ?");
        binds.push(pattern);
    }
    if let Some(pattern) = like_pattern(filter.ip.as_ref()) {
        clauses.push("ip LIKE ?");
        binds.push(pattern);
    }
    if let Some(pattern) = like_pattern(filter.role.as_ref()) {
        clauses.push("role LIKE ?");
        binds.push(pattern);
    }
    if let Some(pattern) = like_pattern(filter.department.as_ref()) {
        clauses.push("department LIKE ?");
        binds.push(pattern);
    }
    if !clauses.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&clauses.join(" AND "));
    }
    sql.push_str(" ORDER BY id DESC");

    let mut query = sqlx::query(&sql);
    for value in &binds {
        query = query.bind(value);
    }
    let rows = query
        .fetch_all(pool)
        .await
        .map_err(|err| format!("查询用户失败: {err}"))?;
    Ok(rows.iter().map(user_from_row).collect())
}

/// 保存用户：id 为空时新增，否则更新。角色/部门在库里是逗号分隔串。
pub async fn save_user(
    pool: &MySqlPool,
    id: Option<i64>,
    ip: &Str,
    name: &Str,
    role: &Str,
    department: &Str,
) -> Result<bool, Str> {
    match id {
        None => {
            sqlx::query("INSERT INTO mcs_by_takuya_users (ip, name, role, department) VALUES (?, ?, ?, ?)")
                .bind(ip)
                .bind(name)
                .bind(role)
                .bind(department)
                .execute(pool)
                .await
                .map_err(|err| format!("新增用户失败: {err}"))?;
            Ok(true)
        }
        Some(user_id) => {
            let affected = sqlx::query(
                "UPDATE mcs_by_takuya_users SET ip = ?, name = ?, role = ?, department = ? WHERE id = ?",
            )
            .bind(ip)
            .bind(name)
            .bind(role)
            .bind(department)
            .bind(user_id)
            .execute(pool)
            .await
            .map_err(|err| format!("更新用户失败: {err}"))?
            .rows_affected();
            Ok(affected > 0)
        }
    }
}

/// 删除用户（按 id）。返回是否真的删掉了一行。
pub async fn delete_user(pool: &MySqlPool, id: i64) -> Result<bool, Str> {
    let affected = sqlx::query("DELETE FROM mcs_by_takuya_users WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|err| format!("删除用户失败: {err}"))?
        .rows_affected();
    Ok(affected > 0)
}

/// 角色或部门这类「名字唯一」的配置表。
#[derive(Debug, Clone, Copy)]
pub enum NamedTable {
    Roles,
    Departments,
}

impl NamedTable {
    fn table(self) -> &'static str {
        match self {
            NamedTable::Roles => "mcs_by_takuya_roles",
            NamedTable::Departments => "mcs_by_takuya_departments",
        }
    }
}

/// 新增角色/部门。重复名称由唯一索引拒绝，返回错误给前端提示。
pub async fn add_named(pool: &MySqlPool, table: NamedTable, name: &Str) -> Result<(), Str> {
    let sql = format!("INSERT INTO {} (name) VALUES (?)", table.table());
    sqlx::query(&sql)
        .bind(name)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|err| format!("添加失败（可能已存在同名项）: {err}"))
}

/// 删除角色/部门。
pub async fn remove_named(pool: &MySqlPool, table: NamedTable, name: &Str) -> Result<bool, Str> {
    let sql = format!("DELETE FROM {} WHERE name = ?", table.table());
    let affected = sqlx::query(&sql)
        .bind(name)
        .execute(pool)
        .await
        .map_err(|err| format!("删除失败（可能仍被引用）: {err}"))?
        .rows_affected();
    Ok(affected > 0)
}
