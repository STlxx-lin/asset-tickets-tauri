//! 管理员运维操作：新建 / 编辑（含路径迁移）/ 删除工单 / 清理视频源 / 路径检查。
//!
//! 移植参考：`database.add_work_order` / `update_work_order_full` / `delete_work_order`，
//! `main_window.show_edit_order_dialog` 的迁移流程，`path_check._inspect_path` 与
//! `clean_video_source`。
//!
//! 破坏性操作的共同原则：
//!   - 删除工单：**逐条删**，任一路径删除失败就整体中止、工单记录保留，绝不"删了一半再删库"；
//!   - 清理视频源：只删 `源文件` 目录下**非 .drp** 的文件，删除后清空子目录；
//!   - 路径迁移：目标已存在时跳过（不覆盖），迁移失败会回滚已搬动的目录。

mod clean;
mod create;
mod delete;
mod inspect;

// 只 re-export 模块外真用到的条目：`commands` 与单测是唯一的外部消费者，
// 多导一个 `pub use` 就会触发 `unused_imports`。
pub(crate) use create::{create_order, update_order, EditOutcome, OrderForm};
pub(crate) use delete::{delete_order, delete_preview, DeleteOutcome, DeletePreview};
pub(crate) use clean::{clean_preview, clean_video_source, CleanOutcome, CleanPreview};
pub(crate) use inspect::{delete_checked_path, inspect_paths, order_log_rows, PathInspection};

// 验收工单（`tests/accept_it.rs`）要直接验证「两个管理员并发删同一张工单」的幂等性，
// 这条路径平时只由 `delete_order` 内部调用；单独放出，避免为了测它去连真库。
#[allow(unused_imports)]
pub(crate) use delete::delete_order_paths;

// 验收工单（`tests/accept_it.rs`）要直接验证「跨卷 rename 失败 → 复制 + 删源」这条分支，
// 它平时只在 `migrate_paths` 内部被调用；单独放出一条，避免为了测它去构造整个迁移。
#[allow(unused_imports)]
pub(crate) use create::move_path;

/// 本模块统一用 `String`，别名避免每处都写全名。
pub(crate) type Str = String;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::{self, OrderKey};
    // 这些只在单测里用；放进 `mod tests` 才不会被非测试构建当成 unused import。
    use super::clean::{is_drp, prune_empty, walk_files};
    use super::create::{migrate_paths, move_path, product_pair, rollback_moves, MigrationOutcome};
    use std::path::PathBuf;
    use super::inspect::{collected_flags, inspect_path};

    fn key() -> OrderKey {
        OrderKey {
            department: "01标签机械".into(),
            id: "1001".into(),
            model: "A1".into(),
            name: "标签机".into(),
        }
    }

    fn form(name: &str) -> OrderForm {
        OrderForm {
            id: None,
            department: "01标签机械".into(),
            model: "A1".into(),
            name: name.into(),
            creator: "张三".into(),
            requester: String::new(),
            project_type: String::new(),
            project_content: String::new(),
            remarks: String::new(),
        }
    }

    #[test]
    fn delete_refuses_missing_path() {
        let missing = std::env::temp_dir().join("wms_delete_missing_永不存在的目录");
        let err = delete_checked_path(&key(), &missing.to_string_lossy()).unwrap_err();
        assert!(err.contains("不存在"), "应报不存在，实际: {err}");
    }

    #[test]
    fn delete_refuses_path_outside_whitelist() {
        // 已存在但不在该工单白名单内的目录：必须拒绝，且不能真的被删掉
        let outside = std::env::temp_dir().join("wms_delete_outside_probe");
        std::fs::create_dir_all(&outside).unwrap();
        let err = delete_checked_path(&key(), &outside.to_string_lossy()).unwrap_err();
        assert!(err.contains("不属于此工单"), "应报越界拒绝，实际: {err}");
        assert!(outside.exists(), "被拒绝的目录不能被删除");
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[cfg(windows)]
    #[test]
    fn delete_refuses_symlink_even_if_inside_whitelist() {
        use std::os::windows::fs::symlink_dir;
        let root = std::env::temp_dir().join("wms_delete_symlink_probe");
        let _ = std::fs::remove_dir_all(&root);
        let real_target = root.join("real_target");
        let link = root.join("link_to_target");
        std::fs::create_dir_all(&real_target).unwrap();
        if symlink_dir(&real_target, &link).is_err() {
            // 未开启开发者模式/无权限时跳过，避免误报失败
            let _ = std::fs::remove_dir_all(&root);
            return;
        }
        let err = delete_checked_path(&key(), &link.to_string_lossy()).unwrap_err();
        assert!(err.contains("符号链接"), "应拒绝符号链接，实际: {err}");
        assert!(real_target.exists(), "链接目标不能被删除");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn delete_refuses_traversal_variant_of_whitelisted_path() {
        // 用 `..` 拼接出的等价路径：canonicalize 后若不在白名单仍应拒绝；
        // 这里断言"不存在"分支不会误放行（路径解析失败即拒绝）。
        let weird = std::env::temp_dir().join("wms_delete_x").join("..").join("..").join("nonexistent_zzz");
        let result = delete_checked_path(&key(), &weird.to_string_lossy());
        assert!(result.is_err(), "路径变体不应被接受");
    }

    #[test]
    fn form_rejects_path_characters() {
        let mut bad = form("标签/机");
        assert!(bad.validate().is_err());
        bad.name = "标签机".into();
        assert!(bad.validate().is_ok());
        let mut dotdot = form("..");
        assert!(dotdot.validate().is_err());
        dotdot.name = "正常名称".into();
        dotdot.model = String::new();
        assert!(dotdot.validate().is_err());
    }

    #[test]
    fn collected_flags_split_video_and_image_claims() {
        let rows = vec![
            ("运营领取素材".to_string(), "工单ID=1001, 角色=运营, 源路径=a".to_string()),
            ("销售领取素材".to_string(), "工单ID=1001, 角色=销售, 源路径=02视频/x".to_string()),
            ("运营领取素材".to_string(), "工单ID=9999, 源路径=b".to_string()),
        ];
        let (art_ops, art_sales, edit_ops, edit_sales) = collected_flags(&rows, "1001");
        assert!(art_ops);
        assert!(!art_sales);
        assert!(!edit_ops);
        assert!(edit_sales);
    }

    #[test]
    fn inspect_reports_missing_and_empty_states() {
        let base = std::env::temp_dir().join(format!("wms-admin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        let missing = inspect_path("缺", &base.join("nope"), "");
        assert_eq!(missing.status, "不存在");
        let claimed = inspect_path("已领取", &base.join("nope"), "运营已领取");
        assert_eq!(claimed.status, "已领取");

        let empty_dir = base.join("empty");
        std::fs::create_dir_all(empty_dir.join("sub")).unwrap();
        let empty = inspect_path("空", &empty_dir, "");
        assert_eq!(empty.status, "空");
        assert_eq!(empty.empty_dirs, 1);
        assert!(empty.recommend_clean);

        std::fs::write(empty_dir.join("a.jpg"), b"x").unwrap();
        std::fs::write(empty_dir.join(".DS_Store"), b"yy").unwrap();
        let normal = inspect_path("正常", &empty_dir, "");
        assert_eq!(normal.status, "正常");
        assert_eq!(normal.valid_files, 1);
        assert_eq!(normal.garbage.len(), 1);
        assert!(normal.last_modified.is_some());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn clean_keeps_drp_and_removes_others() {
        // 用临时目录验证清理规则：只由文件名决定是否保留
        let base = std::env::temp_dir().join(format!("wms-clean-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("sub")).unwrap();
        std::fs::write(base.join("a.mp4"), b"12345").unwrap();
        std::fs::write(base.join("proj.drp"), b"1").unwrap();
        std::fs::write(base.join("sub").join("b.mov"), b"12").unwrap();

        let mut files = Vec::new();
        walk_files(&base, &mut files);
        let to_delete: Vec<_> = files.iter().filter(|(path, _)| !is_drp(path)).collect();
        let kept = files.iter().filter(|(path, _)| is_drp(path)).count();
        assert_eq!(to_delete.len(), 2);
        assert_eq!(kept, 1);
        for (path, _) in to_delete {
            std::fs::remove_file(path).unwrap();
        }
        prune_empty(&base);
        assert!(base.join("proj.drp").exists());
        assert!(!base.join("sub").exists(), "空子目录应被清理");
        assert!(!base.join("a.mp4").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn delete_preview_lists_product_path_once() {
        let preview = delete_preview(&key(), Some(r"\\dabadoc\成品\1001 A1 标签机"));
        assert!(preview.paths.iter().any(|each| each.label == "成品路径(DB)"));
        // 与模板重复时不重复添加
        let duplicate = paths::art_dist_ops(&key()).to_string_lossy().to_string();
        let again = delete_preview(&key(), Some(&duplicate));
        assert_eq!(
            again.paths.iter().filter(|each| each.path == duplicate).count(),
            1
        );
    }

    #[test]
    fn migration_refuses_paths_outside_order() {
        // delete_checked_path 只接受本工单的 24 个模板路径
        assert!(delete_checked_path(&key(), r"\\dabadoc\别的工单").is_err());
        let template = paths::art_dist_ops(&key()).to_string_lossy().to_string();
        // 模板路径存在性取决于机器，这里只验证白名单放行后不会误报"不属于此工单"
        let outcome = delete_checked_path(&key(), &template);
        if let Err(err) = outcome {
            assert!(err.contains("不存在") || err.contains("删除路径失败"), "{err}");
        }
    }

    #[test]
    fn migrate_paths_is_noop_when_key_unchanged() {
        // 新旧 key 完全相同 → migration_pairs 为空 → 一次磁盘操作都不做，
        // 这是 T9 抽出的同步 helper，必须在 async 之外可单测
        let same = key();
        let outcome = migrate_paths(&same, &same, None).expect("相同 key 不该失败");
        assert!(outcome.migrated.is_empty());
        assert!(outcome.skipped.is_empty());
        assert!(outcome.new_product_path.is_none());
    }

    #[test]
    fn migration_outcome_defaults_are_empty() {
        let outcome = MigrationOutcome::default();
        assert!(outcome.migrated.is_empty());
        assert!(outcome.skipped.is_empty());
        assert!(outcome.new_product_path.is_none());
    }

    /// 每个测试用自己的临时目录，避免并行跑时互相踩。
    fn scratch(tag: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("wms-mig-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    fn renamed() -> OrderKey {
        OrderKey {
            department: "01标签机械".into(),
            id: "2002".into(),
            model: "B2".into(),
            name: "新机型".into(),
        }
    }

    #[test]
    fn move_path_creates_missing_parents_and_carries_content() {
        // 迁移时目标目录的父级可能还不存在（新工号第一次出现），
        // move_path 必须自己 create_dir_all，否则 rename 会 ENOENT。
        let base = scratch("move");
        let from = base.join("old").join("1001 A1 标签机");
        std::fs::create_dir_all(from.join("源文件")).unwrap();
        std::fs::write(from.join("源文件").join("a.mp4"), b"12345").unwrap();

        let to = base.join("new").join("deeper").join("2002 B2 新机型");
        move_path(&from, &to).expect("应搬成功");

        assert!(!from.exists(), "源目录应已被搬走");
        assert_eq!(
            std::fs::read(to.join("源文件").join("a.mp4")).unwrap(),
            b"12345",
            "内容必须原样过去"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn move_path_handles_plain_files_too() {
        // 迁移清单里也可能出现单文件（成品文件），不能只支持目录
        let base = scratch("movefile");
        let from = base.join("a.txt");
        std::fs::write(&from, b"x").unwrap();
        let to = base.join("sub").join("b.txt");
        move_path(&from, &to).expect("单文件也应能搬");
        assert!(!from.exists());
        assert_eq!(std::fs::read(&to).unwrap(), b"x");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn move_path_reports_error_when_source_missing() {
        let base = scratch("movemiss");
        let from = base.join("nope");
        let to = base.join("dest");
        let err = move_path(&from, &to).unwrap_err();
        assert!(
            err.kind() == std::io::ErrorKind::NotFound,
            "源不存在应报 NotFound，实际: {err:?}"
        );
        assert!(!to.exists(), "失败时不该留下目标");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rollback_moves_puts_directories_back_in_reverse() {
        // 逆序回滚是语义要求：先搬的可能是后搬的父目录
        let base = scratch("rollback");
        let a_src = base.join("a").join("1001 A1 标签机");
        let b_src = base.join("b").join("1001 A1 标签机");
        std::fs::create_dir_all(&a_src).unwrap();
        std::fs::create_dir_all(&b_src).unwrap();
        std::fs::write(a_src.join("a.txt"), b"a").unwrap();
        std::fs::write(b_src.join("b.txt"), b"b").unwrap();

        let a_dst = base.join("moved").join("a").join("2002 B2 新机型");
        let b_dst = base.join("moved").join("b").join("2002 B2 新机型");
        move_path(&a_src, &a_dst).unwrap();
        move_path(&b_src, &b_dst).unwrap();
        assert!(!a_src.exists() && !b_src.exists());

        rollback_moves(&[(a_src.clone(), a_dst.clone()), (b_src.clone(), b_dst.clone())]);

        assert_eq!(std::fs::read(a_src.join("a.txt")).unwrap(), b"a", "第一个目录应搬回");
        assert_eq!(std::fs::read(b_src.join("b.txt")).unwrap(), b"b", "第二个目录应搬回");
        assert!(!a_dst.exists() && !b_dst.exists(), "回滚后目标不该还在");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rollback_moves_swallows_its_own_failures() {
        // 磁盘已经不一致时再抛错只会掩盖最初的迁移错误，因此回滚自身的失败被吞掉
        let base = scratch("rollbackfail");
        let gone = base.join("not-here");
        let also_gone = base.join("not-here-either");
        rollback_moves(&[(gone.clone(), also_gone.clone())]);
        assert!(!gone.exists() && !also_gone.exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn product_pair_is_skipped_without_a_product_path() {
        let mut pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
        assert!(product_pair(&key(), &renamed(), None, &mut pairs).is_none());
        assert!(pairs.is_empty(), "没有成品路径就不该产生迁移项");
    }

    #[test]
    fn product_pair_ignores_paths_without_the_old_leaf() {
        // 成品路径里不含旧叶子名（例如手工改过的目录），不能猜着替换
        let mut pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
        let keep = r"\\dabadoc\成品\手工建的目录";
        assert!(product_pair(&key(), &renamed(), Some(keep), &mut pairs).is_none());
        assert!(pairs.is_empty());
    }

    #[test]
    fn product_pair_rewrites_leaf_and_appends_once() {
        let base = r"\\dabadoc\成品\1001 A1 标签机\成片";
        let mut pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
        let first = product_pair(&key(), &renamed(), Some(base), &mut pairs).expect("应产生迁移项");
        assert_eq!(pairs.len(), 1);
        assert_eq!(first.0, PathBuf::from(base));
        assert_eq!(
            first.1,
            PathBuf::from(r"\\dabadoc\成品\2002 B2 新机型\成片"),
            "只替换叶子名，父目录原样保留"
        );

        // 同一条 from 再传一次不能重复追加（否则会搬两次、第二次必然失败）
        let second = product_pair(&key(), &renamed(), Some(base), &mut pairs).expect("仍应返回");
        assert_eq!(second.0, first.0);
        assert_eq!(pairs.len(), 1, "重复的 from 不该再次入列");
    }

    #[test]
    fn product_pair_is_none_when_leaf_does_not_change() {
        // 只改部门不算改名：叶子名相同 → 没有可迁移的东西
        let mut pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut same_leaf = key();
        same_leaf.department = "02图像部".into();
        let product = format!(r"\\dabadoc\成品\{}", key().leaf_name());
        assert!(product_pair(&key(), &same_leaf, Some(&product), &mut pairs).is_none());
        assert!(pairs.is_empty());
    }

    #[test]
    fn move_path_is_reversible_for_the_pairs_product_pair_returns() {
        // 把 product_pair 的输出真的搬到临时目录再回滚，验证两者配合一致
        let base = scratch("pairmove");
        let old_leaf = key().leaf_name();
        let src = base.join("成品").join(&old_leaf).join("成片");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("v.mp4"), b"v").unwrap();

        let mut pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
        let product = format!("{}\\{}", base.join("成品").to_string_lossy(), old_leaf);
        let (from, to) = product_pair(&key(), &renamed(), Some(&product), &mut pairs).expect("应有迁移项");
        assert_eq!(from, PathBuf::from(&product));

        move_path(&from, &to).expect("应搬成功");
        assert!(to.join("成片").join("v.mp4").exists());
        rollback_moves(&pairs);
        assert_eq!(std::fs::read(src.join("v.mp4")).unwrap(), b"v");
        let _ = std::fs::remove_dir_all(&base);
    }
}
