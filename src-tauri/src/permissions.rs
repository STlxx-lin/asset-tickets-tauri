//! 路径权限检查，移植 `src/ui/path_permission_check.py`。
//!
//! 检查的是各环节的**基础目录**（不含具体工单目录），用于排查共享盘连通与读写权限。
//! 写权限用"在目标目录建一个临时文件再删掉"来判定；`\\dabadoc` 本身没有共享名，
//! `exists` 恒为 false，因此根目录改用真实子共享探测。

use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use crate::paths::{self, PHOTOGRAPHERS};

/// 单个探测的超时：网络盘挂起时不能拖住界面（与 Python 版 2 秒一致）。
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// 共享盘的四个子共享（真名固定，根目录跟 [`paths::volumes`] 走）。
const RAW_LEAF: &str = "01原始素材";
const ART_LEAF: &str = "02图像部/01美工部";
const VIDEO_LEAF: &str = "02图像部/02视频部";
const CENTER_LEAF: &str = "03素材中心";

/// 拼一个子共享的绝对路径（`/` 按当前平台分隔符展开）。
fn sub_share(leaf: &str) -> String {
    let mut path = paths::volumes().to_path_buf();
    for part in leaf.split('/') {
        path.push(part);
    }
    path.to_string_lossy().to_string()
}

/// 预检共享盘可达性用的真实子目录。
fn probe_roots() -> [String; 4] {
    [
        sub_share(RAW_LEAF),
        sub_share(ART_LEAF),
        sub_share(VIDEO_LEAF),
        sub_share(CENTER_LEAF),
    ]
}

/// 一项待检查的路径。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PermissionTarget {
    pub label: String,
    pub path: String,
    pub need_write: bool,
}

/// 单项检查结果。
#[derive(Debug, Clone, Serialize)]
pub struct PermissionResult {
    pub label: String,
    pub path: String,
    pub need_write: bool,
    pub exists: bool,
    pub readable: bool,
    /// 写权限**不再探测**（只读原则），恒为 None
    pub writable: Option<bool>,
    pub status: String,
}

fn join(parts: &[&str]) -> String {
    let mut path = paths::volumes().to_path_buf();
    for part in parts {
        path.push(part);
    }
    path.to_string_lossy().to_string()
}

/// 角色 → 路径模板（`{photographer}` / `{dept}` 留待展开后替换）。
fn role_templates(role: &str) -> Vec<(&'static str, String, bool)> {
    let raw = sub_share(RAW_LEAF);
    let art = sub_share(ART_LEAF);
    let video = sub_share(VIDEO_LEAF);
    let center = sub_share(CENTER_LEAF);
    let (raw, art, video, center) = (raw.as_str(), art.as_str(), video.as_str(), center.as_str());
    match role {
        "摄影" | "采购_摄影" => vec![
            ("原始素材-上传({photographer})", join(&[raw, "01原始素材", "{photographer}", "{dept}"]), true),
            ("美工待领取-图片", join(&[raw, "02美工待领取", "{dept}", "01图片"]), true),
            ("美工待领取-视频", join(&[raw, "02美工待领取", "{dept}", "02视频"]), true),
        ],
        "美工" => vec![
            ("美工待领取-领取源", join(&[raw, "02美工待领取"]), false),
            ("美工部-领取存放", art.to_string(), true),
            ("美工部-待审批", join(&[art, "{dept}", "01待审批"]), true),
            ("分发-运营部", join(&[center, "01运营部"]), true),
            ("分发-销售部", join(&[center, "02销售部"]), true),
        ],
        "剪辑" => vec![
            ("美工待领取-视频源", join(&[raw, "02美工待领取", "02视频"]), false),
            ("视频部-领取存放", video.to_string(), true),
            ("视频部-待审核", join(&[video, "{dept}", "01待审核"]), true),
            ("分发-运营部", join(&[center, "01运营部"]), true),
            ("分发-销售部", join(&[center, "02销售部"]), true),
        ],
        "视频审核" => vec![
            ("原始素材-审核源", raw.to_string(), false),
            ("美工待领取", join(&[raw, "02美工待领取"]), false),
        ],
        "视频后期审核" => vec![("视频部-待审核", join(&[video, "{dept}", "01待审核"]), true)],
        "美工后期审批" => vec![("美工部-待审批", join(&[art, "{dept}", "01待审批"]), true)],
        "运营" => vec![("素材中心-运营部", join(&[center, "01运营部"]), false)],
        "销售" => vec![("素材中心-销售部", join(&[center, "02销售部"]), false)],
        "采购" => vec![("共享盘根", paths::volumes_str(), false)],
        _ => Vec::new(),
    }
}

/// 按摄影师 / 产线展开占位符；管理员传入全部角色后去重。
pub fn expand_targets(roles: &[String], departments: &[String]) -> Vec<PermissionTarget> {
    let mut targets: Vec<PermissionTarget> = Vec::new();
    let mut seen: Vec<(String, String)> = Vec::new();
    for role in roles {
        for (label, path, need_write) in role_templates(role) {
            if path.contains("{photographer}") {
                for photographer in PHOTOGRAPHERS {
                    let pg_label = label.replace("{photographer}", photographer);
                    let pg_path = path.replace("{photographer}", photographer);
                    if pg_path.contains("{dept}") {
                        for dept in departments {
                            push_unique(
                                &mut targets,
                                &mut seen,
                                format!("{pg_label}-{dept}"),
                                pg_path.replace("{dept}", dept),
                                need_write,
                            );
                        }
                    } else {
                        push_unique(&mut targets, &mut seen, pg_label, pg_path, need_write);
                    }
                }
            } else if path.contains("{dept}") {
                for dept in departments {
                    push_unique(
                        &mut targets,
                        &mut seen,
                        format!("{label}-{dept}"),
                        path.replace("{dept}", dept),
                        need_write,
                    );
                }
            } else {
                push_unique(&mut targets, &mut seen, label.to_string(), path, need_write);
            }
        }
    }
    targets
}

fn push_unique(
    targets: &mut Vec<PermissionTarget>,
    seen: &mut Vec<(String, String)>,
    label: String,
    path: String,
    need_write: bool,
) {
    let key = (label.clone(), path.clone());
    if seen.contains(&key) {
        return;
    }
    seen.push(key);
    targets.push(PermissionTarget {
        label,
        path,
        need_write,
    });
}

/// 共享盘是否可达：任一真实子共享存在即判定正常。
pub fn share_reachable() -> bool {
    probe_roots()
        .iter()
        .any(|root| Path::new(root).exists())
}

/// 破坏性写盘前的在线预检。
///
/// 盘根整体不可达时，「先删盘再删库」「先搬目录再改库」都会留下库与盘不一致的
/// 中间态（库里已删/已改名，文件还在共享盘上），必须先拒绝。
///
/// - 自定义盘根（`WMS_VOLUMES`，验收与测试用）是本地目录，自身可列即可；
/// - 默认 `\\dabadoc` 是服务器根、`exists()` 恒失败，改探真实子共享（任一可达即在线）。
pub fn volumes_reachable() -> bool {
    let custom = std::env::var("WMS_VOLUMES").is_ok_and(|value| !value.trim().is_empty());
    if custom {
        paths::volumes().is_dir()
    } else {
        share_reachable()
    }
}

/// 供破坏性命令调用：盘根不可达时返回可直接展示给用户的原因。
pub fn require_volumes(action: &str) -> Result<(), String> {
    if volumes_reachable() {
        Ok(())
    } else {
        Err(format!(
            "素材盘不可达（{}），为避免数据库与素材盘不一致，{action}已取消，未做任何修改。\n请确认网络共享已挂载后重试。",
            paths::volumes_str()
        ))
    }
}

/// 权限探测**只读**：不建文件、不删文件、不改任何属性。
///
/// 早期实现为了判定写权限，会在目标目录里建一个临时文件再删掉——即便随即清理，
/// 对 NAS 而言仍是一次写入。按运维要求（不得修改 NAS 上的任何文件），
/// 这里改成纯读取判断：能列出目录内容即视为"可读"，写权限不下发探测，
/// 统一显示为「不探测」（`writable = None`），由权限配置本身负责。
fn readable(path: &Path) -> bool {
    std::fs::read_dir(path).is_ok()
}

/// 同步检查一项（调用方负责超时控制）。
pub fn check_sync(target: &PermissionTarget) -> PermissionResult {
    let mut result = PermissionResult {
        label: target.label.clone(),
        path: target.path.clone(),
        need_write: target.need_write,
        exists: false,
        readable: false,
        writable: None,
        status: String::from("不存在"),
    };
    let path = Path::new(&target.path);
    if target.path == paths::volumes_str() {
        // 服务器根没有共享名，exists 恒失败，用子共享探测代替
        if !share_reachable() {
            return result;
        }
        result.exists = true;
        result.readable = true;
        result.writable = None;
        result.status = String::from("正常");
        return result;
    }
    if !path.exists() {
        return result;
    }
    result.exists = true;
    result.readable = readable(path);
    // 写权限不探测（只读原则）：保留字段供前端提示，值固定为 None
    result.writable = None;
    result.status = if result.readable {
        String::from("正常")
    } else {
        String::from("不可访问")
    };
    result
}

/// 带超时的检查：超时或目录不可达按"无权限"处理（与 Python 版一致）。
pub fn check_with_timeout(target: &PermissionTarget) -> PermissionResult {
    let clone = target.clone();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(check_sync(&clone));
    });
    match receiver.recv_timeout(PROBE_TIMEOUT) {
        Ok(result) => result,
        Err(_) => PermissionResult {
            label: target.label.clone(),
            path: target.path.clone(),
            need_write: target.need_write,
            exists: false,
            readable: false,
            writable: None,
            status: String::from("无权限"),
        },
    }
}

/// 一次检查全部目标（逐项超时，串行执行，调用方在后台线程里跑）。
pub fn check_all(targets: &[PermissionTarget]) -> Vec<PermissionResult> {
    targets.iter().map(check_with_timeout).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn depts() -> Vec<String> {
        vec!["01标签机械".into(), "02标签材料".into()]
    }

    #[test]
    fn photographer_and_department_placeholders_are_expanded() {
        let targets = expand_targets(&["摄影".into()], &depts());
        // 3 个模板：摄影师×产线(8×2) + 图片(2) + 视频(2) = 20
        assert_eq!(targets.len(), 20);
        assert!(targets
            .iter()
            .any(|each| each.label == "原始素材-上传(01阿乐)-01标签机械"));
        assert!(targets.iter().all(|each| !each.path.contains('{')));
    }

    #[test]
    fn admin_covers_all_roles_without_duplicates() {
        let roles: Vec<String> = [
            "摄影", "美工", "剪辑", "视频审核", "视频后期审核", "美工后期审批", "运营", "销售", "采购",
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        let targets = expand_targets(&roles, &depts());
        let mut seen = targets
            .iter()
            .map(|each| (each.label.clone(), each.path.clone()))
            .collect::<Vec<_>>();
        seen.sort();
        let before = seen.len();
        seen.dedup();
        assert_eq!(before, seen.len(), "不应出现重复项");
        // 摄影/美工/剪辑/视频后期审核/美工后期审批 都会展开产线，至少几十项
        assert!(targets.len() > 30, "实际 {}", targets.len());
    }

    #[test]
    fn unknown_role_has_no_targets() {
        assert!(expand_targets(&["管理员".into()], &depts()).is_empty());
    }

    #[test]
    fn missing_directory_is_reported_as_absent() {
        let target = PermissionTarget {
            label: "不存在".into(),
            path: "/definitely/not/here-42".into(),
            need_write: false,
        };
        let result = check_sync(&target);
        assert_eq!(result.status, "不存在");
        assert!(!result.exists);
    }

    /// 只读原则：检查过程不得在目标目录里创建/删除任何文件。
    #[test]
    fn probe_never_writes_to_target_directory() {
        let dir = std::env::temp_dir().join(format!("wms-perm-ro-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("existing.jpg"), b"data").unwrap();

        let target = PermissionTarget {
            label: "只读探测".into(),
            path: dir.to_string_lossy().to_string(),
            need_write: true,
        };
        let before: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|each| each.file_name())
            .collect();
        let result = check_sync(&target);
        let after: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|each| each.file_name())
            .collect();

        assert_eq!(result.status, "正常");
        assert_eq!(result.writable, None, "写权限不应被探测");
        assert_eq!(before, after, "检查过程改动了目标目录内容");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
