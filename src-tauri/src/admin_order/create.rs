//! 新建 / 编辑工单：表单校验、路径迁移（含失败回滚）与写库。
//!
//! 迁移策略：目标已存在 → 跳过不覆盖；迁移失败 → 把已搬的搬回去再返回错误，库里一个字都不改。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sqlx::MySqlPool;

use crate::paths::{self, OrderKey};

use super::Str;

/// 新建 / 编辑工单的表单。
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct OrderForm {
    pub id: Option<Str>,
    pub department: Str,
    pub model: Str,
    pub name: Str,
    pub creator: Str,
    #[serde(default)]
    pub requester: Str,
    #[serde(default)]
    pub project_type: Str,
    #[serde(default)]
    pub project_content: Str,
    #[serde(default)]
    pub remarks: Str,
}

impl OrderForm {
    /// 型号/名称会拼进素材盘目录名，必须拒绝路径分隔符等非法字符（对齐 `INVALID_PATH_NAME_CHARS`）。
    pub fn validate(&self) -> Result<(), Str> {
        if self.model.trim().is_empty() || self.name.trim().is_empty() || self.creator.trim().is_empty() {
            return Err(String::from("型号、名称、发起人不能为空"));
        }
        for (label, value) in [
            ("型号", self.model.trim()),
            ("名称", self.name.trim()),
        ] {
            if value == "." || value == ".." {
                return Err(format!("{label}不能为“{value}”"));
            }
            let invalid: Vec<char> = value
                .chars()
                .filter(|ch| "#%&*|\\:\"<>?/".contains(*ch))
                .collect();
            if !invalid.is_empty() {
                let list: Vec<Str> = invalid.iter().map(std::string::ToString::to_string).collect();
                return Err(format!("{label}不能包含以下字符：{}", list.join(" ")));
            }
        }
        if let Some(id) = self.id.as_deref() {
            if id.trim().is_empty() {
                return Err(String::from("工单 ID 不能为空"));
            }
        }
        Ok(())
    }

    pub fn key(&self, name: &str) -> OrderKey {
        OrderKey {
            department: self.department.trim().to_string(),
            id: self.id.clone().unwrap_or_default(),
            model: self.model.trim().to_string(),
            name: name.to_string(),
        }
    }
}

pub(super) async fn department_id(pool: &MySqlPool, name: &str) -> Result<i64, Str> {
    sqlx::query_scalar::<_, i64>("SELECT id FROM mcs_by_takuya_departments WHERE name = ?")
        .bind(name)
        .fetch_optional(pool)
        .await
        .map_err(|err| format!("查询部门失败: {err}"))?
        .ok_or_else(|| format!("找不到部门: {name}"))
}

pub(super) async fn lookup_id(pool: &MySqlPool, table: &str, name: &str) -> Option<i64> {
    if name.trim().is_empty() {
        return None;
    }
    // 表名来自本模块的常量，不接收外部输入
    let sql = format!("SELECT id FROM {table} WHERE name = ?");
    sqlx::query_scalar::<_, i64>(&sql)
        .bind(name.trim())
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
}

/// 新建工单：工单 ID 取提交值（默认由前端生成），初始状态「拍摄中」（与 Python 版一致）。
pub(crate) async fn create_order(pool: &MySqlPool, form: &OrderForm) -> Result<Str, Str> {
    form.validate()?;
    let Some(id) = form.id.clone() else {
        return Err(String::from("缺少工单 ID"));
    };
    let dept_id = department_id(pool, form.department.trim()).await?;
    let type_id = lookup_id(pool, "mcs_by_takuya_project_types", &form.project_type).await;
    let content_id = lookup_id(pool, "mcs_by_takuya_project_contents", &form.project_content).await;

    let exists = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM mcs_by_takuya_work_orders WHERE id = ?")
        .bind(&id)
        .fetch_one(pool)
        .await
        .map_err(|err| format!("检查工单 ID 失败: {err}"))?;
    if exists > 0 {
        return Err(format!("工单 ID {id} 已存在，请换一个"));
    }

    sqlx::query(
        "INSERT INTO mcs_by_takuya_work_orders \
         (id, department_id, model, name, creator, requester, type, status, \
          project_type_id, project_content_id, remarks) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(dept_id)
    .bind(form.model.trim())
    .bind(form.name.trim())
    .bind(form.creator.trim())
    .bind(form.requester.trim())
    .bind("常规")
    .bind("拍摄中")
    .bind(type_id)
    .bind(content_id)
    .bind(form.remarks.trim())
    .execute(pool)
    .await
    .map_err(|err| format!("创建工单失败（请检查 ID 是否唯一）: {err}"))?;
    Ok(id)
}

/// 编辑结果：迁移了哪些路径、跳过了哪些。
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct EditOutcome {
    pub order_id: Str,
    pub migrated: Vec<Str>,
    pub skipped: Vec<Str>,
    pub failures: Vec<Str>,
    pub new_product_path: Option<Str>,
}

/// 路径迁移结果：磁盘已搬了哪些、跳过了哪些、成品路径的新值。
#[derive(Debug, Clone, Default)]
pub(super) struct MigrationOutcome {
    pub migrated: Vec<Str>,
    pub skipped: Vec<Str>,
    pub new_product_path: Option<Str>,
    /// 已搬成功的 (旧, 新) 对，供写库失败时回滚；不展示给前端。
    pub moved: Vec<(PathBuf, PathBuf)>,
}

/// 把一段路径改名为 `to`；跨卷时退化成「递归复制 + 删源」。
///
/// `rename` 在同一卷上是原子的，跨卷会直接返回错误，此时才需要复制。两条分支都失败时
/// 返回复制阶段的具体错误，而不是 `rename` 的。
pub(crate) fn move_path(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::rename(from, to).or_else(|_| {
        copy_dir_all(from, to).and_then(|()| {
            if from.is_dir() {
                std::fs::remove_dir_all(from)
            } else {
                std::fs::remove_file(from)
            }
        })
    })
}

/// 把已搬走的目录搬回去（`moved` 逆序）；回滚自身的失败被吞掉——
/// 此时磁盘已经不一致，再往上抛只会掩盖最初的迁移错误。
pub(super) fn rollback_moves(moved: &[(PathBuf, PathBuf)]) {
    for (done_from, done_to) in moved.iter().rev() {
        let _ = move_path(done_to, done_from);
    }
}

/// 把成品目录那条真实路径也纳入迁移清单（`paths::migration_pairs` 不认识它）。
///
/// 旧叶子名出现在成品路径里时，替换成新叶子名并追加到 `pairs`；相同的 `from`
/// 已经存在则不重复追加。返回 `(旧, 新)` 供调用方回填 `new_product_path`。
pub(super) fn product_pair(
    old: &OrderKey,
    new_key: &OrderKey,
    old_product_path: Option<&str>,
    pairs: &mut Vec<(PathBuf, PathBuf)>,
) -> Option<(PathBuf, PathBuf)> {
    let product = old_product_path?;
    let old_leaf = old.leaf_name();
    let new_leaf = new_key.leaf_name();
    if !product.contains(&old_leaf) {
        return None;
    }
    let migrated = product.replace(&old_leaf, &new_leaf);
    if migrated == product {
        return None;
    }
    let from = PathBuf::from(product);
    if !pairs.iter().any(|(existing, _)| *existing == from) {
        pairs.push((from.clone(), PathBuf::from(&migrated)));
    }
    Some((from, PathBuf::from(migrated)))
}

/// 路径迁移（纯磁盘操作，不碰数据库）：只处理磁盘上真实存在的旧目录。
/// 目标已存在 → 跳过不覆盖；迁移失败 → 把已搬的搬回去再返回错误。
pub(super) fn migrate_paths(
    old: &OrderKey,
    new_key: &OrderKey,
    old_product_path: Option<&str>,
) -> Result<MigrationOutcome, Str> {
    let mut outcome = MigrationOutcome::default();
    let mut pairs = paths::migration_pairs(old, new_key);
    let custom_product = product_pair(old, new_key, old_product_path, &mut pairs);

    // 每成功搬一个就压栈，失败时按逆序搬回去——「搬了一半」是这里唯一的中间态。
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (from, to) in &pairs {
        if !from.exists() {
            continue;
        }
        if to.exists() {
            outcome.skipped.push(format!(
                "{} → {}（目标已存在，未覆盖）",
                from.to_string_lossy(),
                to.to_string_lossy()
            ));
            continue;
        }
        match move_path(from, to) {
            Ok(()) => {
                moved.push((from.clone(), to.clone()));
                outcome
                    .migrated
                    .push(format!("{} → {}", from.to_string_lossy(), to.to_string_lossy()));
            }
            Err(err) => {
                rollback_moves(&moved);
                return Err(format!(
                    "路径迁移失败，已回滚已迁移的 {} 项：{} → {}（{err}）",
                    moved.len(),
                    from.to_string_lossy(),
                    to.to_string_lossy()
                ));
            }
        }
    }

    if let Some((_, new_path)) = custom_product {
        outcome.new_product_path = Some(new_path.to_string_lossy().to_string());
    }
    outcome.moved = moved;
    Ok(outcome)
}

/// 写库阶段的失败回滚：把本次已迁移的目录按逆序搬回去。
///
/// 只有「目录已搬、库没改」这一种中间态需要它——并发删除让 UPDATE 影响 0 行，
/// 或数据库在迁移后报错。搬目录是同步 IO，整体放进阻塞线程池。
async fn rollback_migration(moved: Vec<(PathBuf, PathBuf)>) {
    if moved.is_empty() {
        return;
    }
    let _ = tauri::async_runtime::spawn_blocking(move || rollback_moves(&moved)).await;
}

/// 编辑工单：先迁移磁盘目录（失败回滚），再改库。
/// 迁移策略与原版一致：目标已存在 → 跳过不覆盖；迁移失败 → 中止且不写库。
pub(crate) async fn update_order(
    pool: &MySqlPool,
    order_id: &str,
    old: &OrderKey,
    form: &OrderForm,
    old_product_path: Option<&str>,
) -> Result<EditOutcome, Str> {
    form.validate()?;
    let new_key = form.key(form.name.trim());
    let dept_id = department_id(pool, form.department.trim()).await?;
    let type_id = lookup_id(pool, "mcs_by_takuya_project_types", &form.project_type).await;
    let content_id = lookup_id(pool, "mcs_by_takuya_project_contents", &form.project_content).await;

    // 1) 路径迁移：递归 rename/copy + 失败回滚都是同步 IO，放进阻塞线程池
    let migrate_old = old.clone();
    let migrate_product = old_product_path.map(str::to_string);
    let migration = tauri::async_runtime::spawn_blocking(move || {
        crate::permissions::require_volumes("编辑工单（目录迁移）")?;
        migrate_paths(&migrate_old, &new_key, migrate_product.as_deref())
    })
    .await
    .map_err(|err| format!("路径迁移线程异常: {err}"))??;
    let moved_pairs = migration.moved;

    let mut outcome = EditOutcome {
        order_id: order_id.to_string(),
        migrated: migration.migrated,
        skipped: migration.skipped,
        new_product_path: migration.new_product_path,
        ..EditOutcome::default()
    };

    // 2) 改库：并发删除会让 UPDATE 影响 0 行，此时必须把已搬目录搬回去，
    //    否则留下「目录已改名、库记录已不存在」的孤儿目录。
    let update = sqlx::query(
        "UPDATE mcs_by_takuya_work_orders SET department_id = ?, model = ?, name = ?, creator = ?, \
         requester = ?, project_type_id = ?, project_content_id = ?, remarks = ?, version = version + 1 \
         WHERE id = ?",
    )
    .bind(dept_id)
    .bind(form.model.trim())
    .bind(form.name.trim())
    .bind(form.creator.trim())
    .bind(form.requester.trim())
    .bind(type_id)
    .bind(content_id)
    .bind(form.remarks.trim())
    .bind(order_id)
    .execute(pool)
    .await;
    let affected = match update {
        Ok(result) => result.rows_affected(),
        Err(err) => {
            rollback_migration(moved_pairs).await;
            return Err(format!("更新工单失败: {err}（本次迁移的目录已回滚）"));
        }
    };
    if affected == 0 {
        let count = moved_pairs.len();
        rollback_migration(moved_pairs).await;
        return Err(format!(
            "工单 {order_id} 不存在（可能已被他人删除），本次迁移的 {count} 项已回滚"
        ));
    }
    if let Some(text) = outcome.new_product_path.clone() {
        let _ = sqlx::query("UPDATE mcs_by_takuya_work_orders SET edit_product_path = ? WHERE id = ?")
            .bind(&text)
            .bind(order_id)
            .execute(pool)
            .await;
        outcome.new_product_path = Some(text);
    }
    Ok(outcome)
}

pub(super) fn copy_dir_all(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_dir_all(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(from, to).map(|_| ())
    }
}
