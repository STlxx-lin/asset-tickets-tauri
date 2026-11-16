//! 素材盘路径模板与目录盘点，逐行移植 `src/core/paths.py`。
//!
//! 这里只做**字符串拼接与只读扫描**，不复制、不移动、不删除任何文件。
//! 真正的文件搬运留给后续的文件任务期；本期办理只依据目录内容做门禁判断。
//!
//! 素材盘根由 [`volumes`] 统一给出，默认 Windows `\\dabadoc`、macOS `/Volumes`；
//! 设置环境变量 `WMS_VOLUMES` 可整体改挂到别的目录（验收工单靠它隔离真实共享盘）。

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// 默认素材盘根：Windows `\\dabadoc`，macOS `/Volumes`（与 Python 版一致）。
#[cfg(windows)]
pub const DEFAULT_VOLUMES: &str = r"\\dabadoc";
#[cfg(not(windows))]
pub const DEFAULT_VOLUMES: &str = "/Volumes";

/// 进程级生效的素材盘根：首次使用时读一次 `WMS_VOLUMES`，空值回落默认值。
static VOLUME_ROOT: OnceLock<PathBuf> = OnceLock::new();

/// 素材盘根（绝对路径前缀）。所有目录模板都从它拼出来。
///
/// 默认值与 Python 版一致；设置 `WMS_VOLUMES` 可整体改挂到别的目录，
/// 用于验收工单把破坏性链路引到临时目录，避免对真实共享盘写入。
#[must_use]
pub fn volumes() -> &'static Path {
    VOLUME_ROOT.get_or_init(|| {
        let raw = std::env::var("WMS_VOLUMES").unwrap_or_default();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            PathBuf::from(DEFAULT_VOLUMES)
        } else {
            PathBuf::from(trimmed)
        }
    })
}

/// 素材盘根的字符串形式（供需要 `String` 的调用点，如权限探测与路径归一化）。
#[must_use]
pub fn volumes_str() -> String {
    volumes().to_string_lossy().to_string()
}

/// 摄影师名单，顺序即下拉顺序。
pub const PHOTOGRAPHERS: [&str; 8] = [
    "01阿乐", "02杨钧", "03Peter", "04玉瑞", "05Jessie", "06Candy", "07项项", "08Arin",
];

/// 图片扩展名（含常见 RAW）。
pub const IMG_EXTS: [&str; 23] = [
    ".jpg", ".jpeg", ".png", ".bmp", ".gif", ".tif", ".tiff", ".webp", ".heic", ".raw", ".arw",
    ".cr2", ".nef", ".raf", ".dng", ".sr2", ".orf", ".rw2", ".pef", ".srw", ".cr3", ".pdf", ".psd",
];

/// 视频扩展名。
pub const VID_EXTS: [&str; 12] = [
    ".mp4", ".mov", ".avi", ".wmv", ".flv", ".mkv", ".webm", ".m4v", ".3gp", ".mpeg", ".mpg", ".ts",
];

/// 工单在路径里出现的名字：`{id} {model} {name}`。
#[derive(Debug, Clone, PartialEq)]
pub struct OrderKey {
    pub department: String,
    pub id: String,
    pub model: String,
    pub name: String,
}

impl OrderKey {
    /// 目录末段：`01 型号 名称`。与 Python 的 f-string 完全一致（多余空格不裁剪）。
    fn leaf(&self) -> String {
        format!("{} {} {}", self.id, self.model, self.name)
    }

    /// 目录末段名（`{id} {model} {name}`），供"领取到本地存放目录"拼子目录。
    #[must_use]
    pub fn leaf_name(&self) -> String {
        self.leaf()
    }

    fn join(&self, parts: &[&str]) -> PathBuf {
        let mut path = volumes().to_path_buf();
        for part in parts {
            path.push(part);
        }
        path.push(self.leaf());
        path
    }
}

/// 摄影师上传目录。
pub fn photography_upload(photographer: &str, key: &OrderKey) -> PathBuf {
    key.join(&[
        "01原始素材",
        "01原始素材",
        photographer,
        key.department.as_str(),
    ])
}

/// 摄影分发给美工的图片目录。
pub fn photography_dist_img(key: &OrderKey) -> PathBuf {
    key.join(&[
        "01原始素材",
        "02美工待领取",
        key.department.as_str(),
        "01图片",
    ])
}

/// 摄影分发给剪辑的视频目录。
pub fn photography_dist_video(key: &OrderKey) -> PathBuf {
    key.join(&[
        "01原始素材",
        "02美工待领取",
        key.department.as_str(),
        "02视频",
    ])
}

/// 美工领取图片的源目录（与 `photography_dist_img` 同址）。
pub fn art_src_img(key: &OrderKey) -> PathBuf {
    photography_dist_img(key)
}

/// 美工领取后的处理目录。
pub fn art_dest_img(key: &OrderKey) -> PathBuf {
    key.join(&[
        "02图像部",
        "01美工部",
        key.department.as_str(),
        "00待处理",
    ])
}

/// 美工分发运营目录。
pub fn art_dist_ops(key: &OrderKey) -> PathBuf {
    key.join(&["03素材中心", "01运营部", key.department.as_str()])
}

/// 美工分发销售目录。
pub fn art_dist_sales(key: &OrderKey) -> PathBuf {
    key.join(&["03素材中心", "02销售部", key.department.as_str()])
}

/// 美工后期审批中转目录（其下分 01运营 / 02销售）。
pub fn art_post_transit(key: &OrderKey) -> PathBuf {
    key.join(&[
        "02图像部",
        "01美工部",
        key.department.as_str(),
        "01待审批",
    ])
}

/// 剪辑领取视频的源目录。
pub fn edit_src_video(key: &OrderKey) -> PathBuf {
    photography_dist_video(key)
}

/// 剪辑领取后的处理目录。
pub fn edit_dest_video(key: &OrderKey) -> PathBuf {
    key.join(&[
        "02图像部",
        "02视频部",
        key.department.as_str(),
        "00待处理",
    ])
}

/// 剪辑分发运营目录。
pub fn edit_dist_ops(key: &OrderKey) -> PathBuf {
    key.join(&[
        "03素材中心",
        "01运营部",
        key.department.as_str(),
        "02视频",
    ])
}

/// 剪辑分发销售目录。
pub fn edit_dist_sales(key: &OrderKey) -> PathBuf {
    key.join(&[
        "03素材中心",
        "02销售部",
        key.department.as_str(),
        "02视频",
    ])
}

/// 剪辑提交视频后期审核的中转目录。
pub fn edit_post_transit(key: &OrderKey) -> PathBuf {
    key.join(&[
        "02图像部",
        "02视频部",
        key.department.as_str(),
        "01待审核",
    ])
}

/// 运营领取素材的源目录。
pub fn ops_src(key: &OrderKey) -> PathBuf {
    art_dist_ops(key)
}

/// 销售领取素材的源目录。
pub fn sales_src(key: &OrderKey) -> PathBuf {
    art_dist_sales(key)
}

/// 工单在全系统可能出现的全部目录（去重，顺序即流程顺序）。
/// 供路径检查页与单测使用；办理流程本身按节点单独取路径。
#[must_use]
pub fn all_order_paths(key: &OrderKey) -> Vec<PathBuf> {
    let mut unique: Vec<PathBuf> = Vec::new();
    for check in path_checks(key, false, false, false, false) {
        if !unique.contains(&check.path) {
            unique.push(check.path);
        }
    }
    unique
}

/// 路径检查的一项：用途、绝对路径、备注（"运营已领取"等，用于把"不存在"改判为"已领取"）。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct PathCheck {
    pub label: String,
    pub path: PathBuf,
    pub note: String,
}

/// 剪映等工程目录：剪辑源文件目录下的 `源文件` 子目录。
fn edit_source_dirs(key: &OrderKey) -> [PathBuf; 2] {
    let base = volumes()
        .join("02图像部")
        .join("02视频部")
        .join(&key.department);
    [
        base.join(key.leaf()).join("源文件"),
        base.join("00待处理").join(key.leaf()).join("源文件"),
    ]
}

/// 逐项列出路径检查清单，对齐 `path_check.build_path_checks`。
/// 四个 `collected` 标记由调用方从日志里解析（运营/销售领取过素材后，目标目录为空属正常）。
// 四个标记与 Python 版 `calculate_path_checks` 入参一一对应，改结构会牵动结果顺序
#[allow(clippy::fn_params_excessive_bools)]
pub fn path_checks(
    key: &OrderKey,
    art_ops_collected: bool,
    art_sales_collected: bool,
    edit_ops_collected: bool,
    edit_sales_collected: bool,
) -> Vec<PathCheck> {
    let mut checks: Vec<PathCheck> = Vec::new();
    for photographer in PHOTOGRAPHERS {
        checks.push(PathCheck {
            label: format!("摄影上传-{photographer}"),
            path: photography_upload(photographer, key),
            note: String::new(),
        });
    }
    let transit = art_post_transit(key);
    let mut push = |label: &str, path: PathBuf, note: &str| {
        checks.push(PathCheck {
            label: label.to_string(),
            path,
            note: note.to_string(),
        });
    };
    push("美工领取源", art_src_img(key), "");
    push("美工领取存放", art_dest_img(key), "");
    push("美工待审批-01运营", transit.join("01运营"), "");
    push("美工待审批-02销售", transit.join("02销售"), "");
    push("美工待审批-01运营-不通过", transit.join("01运营").join(REJECT_DIR), "");
    push("美工待审批-02销售-不通过", transit.join("02销售").join(REJECT_DIR), "");
    push(
        "美工分发运营",
        art_dist_ops(key),
        if art_ops_collected { "运营已领取" } else { "" },
    );
    push(
        "美工分发销售",
        art_dist_sales(key),
        if art_sales_collected { "销售已领取" } else { "" },
    );
    push("剪辑领取源", edit_src_video(key), "");
    push("剪辑领取存放", edit_dest_video(key), "");
    let sources = edit_source_dirs(key);
    push("剪辑源文件", sources[0].clone(), "");
    push("剪辑源文件(待处理)", sources[1].clone(), "");
    let edit_transit = edit_post_transit(key);
    push("剪辑待审核", edit_transit.clone(), "");
    push("剪辑待审核-不通过", edit_transit.join(REJECT_DIR), "");
    push(
        "剪辑分发运营",
        edit_dist_ops(key),
        if edit_ops_collected { "运营已领取" } else { "" },
    );
    push(
        "剪辑分发销售",
        edit_dist_sales(key),
        if edit_sales_collected { "销售已领取" } else { "" },
    );
    checks
}

/// 相对目录名：退回目录常量（与 `files::REJECT_DIR` 一致，避免两个模块互相引用）。
const REJECT_DIR: &str = "不通过";

/// 工单信息（产线/型号/名称）变更后，需要重命名/迁移的 (旧路径, 新路径) 对。
/// 按位置一一对应，过滤未变更项并去重，对齐 `get_order_path_migration_pairs`。
pub fn migration_pairs(old: &OrderKey, new: &OrderKey) -> Vec<(PathBuf, PathBuf)> {
    let old_paths = all_order_paths(old);
    let new_paths = all_order_paths(new);
    let mut pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (from, to) in old_paths.into_iter().zip(new_paths) {
        if from != to && !pairs.iter().any(|(a, b)| *a == from && *b == to) {
            pairs.push((from, to));
        }
    }
    pairs
}

/// 工单的"源文件"目录（清理视频源使用）。
pub fn edit_source_roots(key: &OrderKey) -> [PathBuf; 2] {
    edit_source_dirs(key)
}

/// 一次目录盘点的结果：给前端显示「这个工单在每个节点各有多少素材」。
#[derive(Debug, Clone, serde::Serialize)]
pub struct NodeStock {
    pub label: String,
    pub path: String,
    pub exists: bool,
    pub image_count: usize,
    pub video_count: usize,
    pub other_count: usize,
}

impl NodeStock {
    pub fn file_count(&self) -> usize {
        self.image_count + self.video_count + self.other_count
    }
}

fn extension_of(path: &Path) -> String {
    path.extension()
        .map(|ext| format!(".{}", ext.to_string_lossy().to_lowercase()))
        .unwrap_or_default()
}

/// 递归统计目录内文件（`.to_lowercase()` 比较扩展名，与 Python 版一致）。
/// 目录不存在时返回全 0，不算错误——按流程语义，空缺就是"还没到这里"。
pub fn scan_stock(label: &str, path: &Path) -> NodeStock {
    let mut stock = NodeStock {
        label: label.to_string(),
        path: path.to_string_lossy().to_string(),
        exists: path.is_dir(),
        image_count: 0,
        video_count: 0,
        other_count: 0,
    };
    if !stock.exists {
        return stock;
    }
    let mut pending = vec![path.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let entry_path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                pending.push(entry_path);
            } else if file_type.is_file() {
                let ext = extension_of(&entry_path);
                if IMG_EXTS.contains(&ext.as_str()) {
                    stock.image_count += 1;
                } else if VID_EXTS.contains(&ext.as_str()) {
                    stock.video_count += 1;
                } else {
                    stock.other_count += 1;
                }
            }
        }
    }
    stock
}

/// 成品目录是否命中管理员配置的禁止关键字（大小写不敏感的子串匹配）。
#[must_use]
pub fn blocked_keyword_hit(path: &str, keywords: &[String]) -> Option<String> {
    let lower = path.to_lowercase();
    keywords
        .iter()
        .find(|keyword| !keyword.is_empty() && lower.contains(&keyword.to_lowercase()))
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> OrderKey {
        OrderKey {
            department: "01标签机械".into(),
            id: "1001".into(),
            model: "A1".into(),
            name: "标签机".into(),
        }
    }

    #[test]
    fn leaf_join_matches_python_template() {
        let path = photography_dist_img(&key());
        let text = path.to_string_lossy().replace('\\', "/");
        assert!(text.ends_with("/01原始素材/02美工待领取/01标签机械/01图片/1001 A1 标签机"));
    }

    #[test]
    fn all_paths_are_unique_and_cover_every_template() {
        let paths = all_order_paths(&key());
        // 8 摄影 + 美工链 8 项（领取源/存放、待审批两侧及其不通过、分发两侧）
        // + 剪辑链 8 项（领取源/存放、源文件×2、待审核及其不通过、分发两侧）= 24，
        // 其中美工领取源与剪辑领取源是同一目录，去重后 23 条唯一路径之外，
        // 摄影分发图片/视频也会被美工/剪辑领取源覆盖，最终 24 项里含重复，按原版不去重
        assert_eq!(paths.len(), 24);
        let mut sorted: Vec<String> = paths.iter().map(|p| p.to_string_lossy().to_string()).collect();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), 24, "所有模板路径互不相同");
    }

    #[test]
    fn path_checks_match_python_labels() {
        let checks = path_checks(&key(), true, false, false, true);
        // 8 摄影 + 8 美工 + 8 剪辑（含 2 个源文件目录、领取源与存放各 1）= 24 项
        assert_eq!(checks.len(), 24);
        assert_eq!(checks[0].label, "摄影上传-01阿乐");
        let ops = checks.iter().find(|each| each.label == "美工分发运营").unwrap();
        assert_eq!(ops.note, "运营已领取");
        let sales = checks.iter().find(|each| each.label == "美工分发销售").unwrap();
        assert_eq!(sales.note, "");
        let edit_sales = checks.iter().find(|each| each.label == "剪辑分发销售").unwrap();
        assert_eq!(edit_sales.note, "销售已领取");
    }

    #[test]
    fn migration_pairs_ignore_unchanged_template_parts() {
        let mut next = key();
        next.name = "标签机二代".into();
        let pairs = migration_pairs(&key(), &next);
        // 全部 24 个路径都含名称 → 全部需要迁移
        assert_eq!(pairs.len(), 24);
        // 只有型号变化时，剪辑源文件目录同样含型号，也要迁移
        let mut model_only = key();
        model_only.model = "A2".into();
        assert_eq!(migration_pairs(&key(), &model_only).len(), 24);
        // 完全相同 → 没有迁移项
        assert!(migration_pairs(&key(), &key()).is_empty());
    }

    #[test]
    fn blocked_keyword_is_case_insensitive_substring() {
        let keywords = vec!["源文件".to_string(), "01原始素材".to_string()];
        assert!(blocked_keyword_hit(r"\\x\02图像部\01美工部\源文件", &keywords).is_some());
        assert!(blocked_keyword_hit(r"\\x\01原始素材", &keywords).is_some());
        assert!(blocked_keyword_hit(r"\\x\02图像部\成品", &keywords).is_none());
    }

    #[test]
    fn missing_directory_scans_as_empty() {
        let stock = scan_stock("测试", Path::new(r"Z:\definitely-not-here-42"));
        assert!(!stock.exists);
        assert_eq!(stock.file_count(), 0);
    }

    #[test]
    fn scan_counts_by_extension() {
        let dir = std::env::temp_dir().join(format!("wms-stock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.JPG"), b"x").unwrap();
        std::fs::write(dir.join("b.mp4"), b"x").unwrap();
        std::fs::write(dir.join("c.txt"), b"x").unwrap();
        std::fs::write(dir.join("sub").join("d.mov"), b"x").unwrap();
        let stock = scan_stock("节点", &dir);
        assert!(stock.exists);
        assert_eq!(stock.image_count, 1);
        assert_eq!(stock.video_count, 2);
        assert_eq!(stock.other_count, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
