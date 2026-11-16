//! 删除工单：预览 24 条模板路径 + 自定义成品路径，先删磁盘再删库。
//!
//! 原则：**逐条删**，任一路径删除失败就整体中止、工单记录保留，绝不"删了一半再删库"。

use std::path::Path;

use serde::Serialize;
use sqlx::MySqlPool;

use crate::paths::{self, OrderKey};

use super::Str;

/// 删除预览：列出所有关联路径及是否存在。
#[derive(Debug, Clone, Serialize)]
pub(crate) struct DeletePreview {
    pub order_id: Str,
    pub paths: Vec<PathEntry>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct PathEntry {
    pub label: Str,
    pub path: Str,
    pub exists: bool,
}

/// 删除预览：24 项模板 + 自定义成品路径（若配置且未重复）。
pub(crate) fn delete_preview(key: &OrderKey, product_path: Option<&str>) -> DeletePreview {
    let mut paths: Vec<PathEntry> = paths::path_checks(key, false, false, false, false)
        .into_iter()
        .map(|check| PathEntry {
            label: check.label,
            exists: check.path.exists(),
            path: check.path.to_string_lossy().to_string(),
        })
        .collect();
    if let Some(product) = product_path {
        let trimmed = product.trim();
        if !trimmed.is_empty() && !paths.iter().any(|each| each.path == trimmed) {
            paths.push(PathEntry {
                label: String::from("成品路径(DB)"),
                path: trimmed.to_string(),
                exists: Path::new(trimmed).exists(),
            });
        }
    }
    DeletePreview {
        order_id: key.id.clone(),
        paths,
    }
}

/// 删除结果。
#[derive(Debug, Clone, Serialize)]
pub(crate) struct DeleteOutcome {
    pub order_id: Str,
    pub deleted: Vec<Str>,
    pub missing: Vec<Str>,
    pub failures: Vec<Str>,
    pub db_deleted: bool,
}

/// 删除一个路径；并发删除时 Windows 报的是「拒绝访问 (os error 5)」而不是「不存在」。
///
/// 另一名管理员正在删同一个目录时，短暂重试并复查存在性：对方删完后本线程按
/// `NotFound` 记入 `missing`，既不整体中止、也不误报权限问题。真权限错误会在
/// 重试耗尽后原样返回。
fn remove_target(target: &Path) -> std::io::Result<()> {
    const ATTEMPTS: usize = 20;
    let mut last_err = None;
    for attempt in 0..ATTEMPTS {
        let result = if target.is_dir() {
            std::fs::remove_dir_all(target)
        } else {
            std::fs::remove_file(target)
        };
        match result {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Err(err),
            Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied && attempt + 1 < ATTEMPTS => {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if !target.exists() {
                    return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
                }
                last_err = Some(err);
            }
            Err(err) => return Err(err),
        }
    }
    Err(last_err.unwrap_or_else(|| std::io::Error::other("删除失败")))
}

/// 删除工单的磁盘部分：先删路径（任一失败即中止、不删库）。
///
/// 纯同步、不碰数据库——删除上千个文件可能耗去数秒，调用方必须放进阻塞线程池。
pub(crate) fn delete_order_paths(
    key: &OrderKey,
    product_path: Option<&str>,
) -> Result<DeleteOutcome, Str> {
    let preview = delete_preview(key, product_path);
    let mut outcome = DeleteOutcome {
        order_id: key.id.clone(),
        deleted: Vec::new(),
        missing: Vec::new(),
        failures: Vec::new(),
        db_deleted: false,
    };
    for entry in &preview.paths {
        if !entry.exists {
            outcome.missing.push(entry.path.clone());
            continue;
        }
        let target = Path::new(&entry.path);
        // 24 条模板路径里有 4 条是另一条的子目录（美工待审批的 01运营/02销售 各带一个
        // `不通过`、剪辑待审核也带一个、剪辑领取存放里带一个 `源文件`）。预览的
        // `exists` 是循环开始前一次性快照，父目录被 `remove_dir_all` 整体删掉后，
        // 轮到这些子路径时它们已经不存在——那不是失败，只是父目录把它们一起带走了。
        // 不重新探一次，删除就会以「系统找不到指定的路径 (os error 3)」整体中止，
        // 而此时盘已经删了一半、库记录还在，是最难收拾的中间态。
        if !target.exists() {
            outcome.missing.push(entry.path.clone());
            continue;
        }
        let result = remove_target(target);
        match result {
            Ok(()) => outcome.deleted.push(entry.path.clone()),
            // 并发删除：另一名管理员已经删掉了这一项（或正在删、随后删完）。
            // 目标消失不是失败，否则后手会以「系统找不到指定的路径」整体中止，
            // 同样留下半删状态。
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                outcome.missing.push(entry.path.clone());
            }
            Err(err) => outcome.failures.push(format!("{} 删除失败：{err}", entry.path)),
        }
    }
    if !outcome.failures.is_empty() {
        return Err(format!(
            "{} 个路径删除失败，工单记录已保留（未删除），请处理后重试：\n{}",
            outcome.failures.len(),
            outcome.failures.iter().take(5).cloned().collect::<Vec<_>>().join("\n")
        ));
    }
    Ok(outcome)
}

/// 删除工单：先删磁盘路径（任一失败即中止、不删库），全部成功后再删数据库行。
///
/// 磁盘删除整体放进阻塞线程池（递归删上千文件是秒级同步 IO），数据库删除留在异步侧，
/// 两者顺序与原实现完全一致。
pub(crate) async fn delete_order(
    pool: &MySqlPool,
    key: &OrderKey,
    product_path: Option<&str>,
) -> Result<DeleteOutcome, Str> {
    let fs_key = key.clone();
    let fs_product = product_path.map(str::to_string);
    let mut outcome = tauri::async_runtime::spawn_blocking(move || {
        crate::permissions::require_volumes("删除工单")?;
        delete_order_paths(&fs_key, fs_product.as_deref())
    })
    .await
    .map_err(|err| format!("删除线程异常: {err}"))??;
    let affected = sqlx::query("DELETE FROM mcs_by_takuya_work_orders WHERE id = ?")
        .bind(&key.id)
        .execute(pool)
        .await
        .map_err(|err| format!("文件已删除但数据库工单删除失败，请重试或联系管理员: {err}"))?
        .rows_affected();
    if affected == 0 {
        return Err(format!(
            "文件已删除，但数据库中没有找到工单 {}（可能已被他人删除）",
            key.id
        ));
    }
    outcome.db_deleted = true;
    Ok(outcome)
}
