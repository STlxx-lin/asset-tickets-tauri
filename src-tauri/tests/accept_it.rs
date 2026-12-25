// 验收工单：把整条破坏性链路（建单 → 改名迁移 → 路径检查 → 清理视频源 → 删除工单）
// 在**临时素材盘根**上真跑一遍，不碰 `\\dabadoc`。
//
// 默认跳过；本地用 `node scripts/it-db.mjs --accept` 触发（它会起临时 MariaDB，
// 并把 `WMS_VOLUMES` 指向 `desktop/.accept-vol`）。
//
// 这个测试存在的理由（见 OPTIMIZATION.md §4.10 / §十 ⑭）：
//   - `migrate_paths` 只在「相同 key → 空操作」上被测过，真实 24 条模板路径的
//     迁移与回滚从未执行；
//   - `move_path` 的跨卷回退（rename 失败 → 复制 + 删源）从未被执行；
//   - `clean_video_source` / `delete_order` 只有负向断言。
// 全部靠 `WMS_VOLUMES` 引到临时目录，因此**不会对真实共享盘写入一个字节**。

#![allow(dead_code)]
// 被 include 的模块里有一堆「只给 lib 用、本测试不碰」的 re-export，属预期。
#![allow(unused_imports)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};

use sqlx::mysql::MySqlConnectOptions;
use sqlx::MySqlPool;

#[path = "../src/admin_order/mod.rs"]
mod admin_order;
#[path = "../src/secret.rs"]
mod secret;
#[path = "../src/config.rs"]
mod config;
#[path = "../src/db.rs"]
mod db;
#[path = "../src/orders.rs"]
mod orders;
#[path = "../src/progress.rs"]
mod progress;
#[path = "../src/paths.rs"]
mod paths;
#[path = "../src/permissions.rs"]
mod permissions;
#[path = "../src/video_scan.rs"]
mod video_scan;

use admin_order::OrderForm;
use paths::OrderKey;

const ORDER_ID: &str = "AC-9001";
const OFFLINE_ID: &str = "AC-9003";

/// 两道闸：`WMS_DB_IT=1` 说明有临时库，`WMS_ACCEPT=1` 说明盘根已被引到临时目录。
///
/// 只看前者会出事：普通的 `npm run verify:full` 也带 `WMS_DB_IT=1`，但 `WMS_VOLUMES`
/// 仍是默认的 `\\dabadoc`，那样就会走到 [`accept_root`] 的断言上 panic，
/// 更糟的情况是断言失效后真的去删客户素材。
fn enabled() -> bool {
    std::env::var("WMS_DB_IT").as_deref() == Ok("1")
        && std::env::var("WMS_ACCEPT").as_deref() == Ok("1")
}

/// 验收盘根：必须由 `it-db.mjs --accept` 通过 `WMS_VOLUMES` 指定。
///
/// 这里再做一次硬校验：盘根一旦是真实的 `\\dabadoc` 或 `/Volumes`，直接 panic 而不是
/// 跳过——那说明脚本没配好，继续跑下去就会真删客户素材。
fn accept_root() -> PathBuf {
    let root = paths::volumes().to_path_buf();
    let text = root.to_string_lossy().to_lowercase();
    assert!(
        !text.contains("dabadoc") && !text.starts_with("/volumes"),
        "验收必须在临时目录上跑，当前盘根是 {text}；请用 node scripts/it-db.mjs --accept"
    );
    assert!(root.is_absolute(), "WMS_VOLUMES 必须是绝对路径：{}", root.display());
    root
}

fn reset_dir(path: &Path) {
    let _ = std::fs::remove_dir_all(path);
    std::fs::create_dir_all(path).unwrap();
}

async fn connect() -> Option<MySqlPool> {
    let cfg = config::AppConfig::load();
    if cfg.db_pw.is_empty() {
        return None;
    }
    let options: MySqlConnectOptions = cfg.database_url().parse().ok()?;
    MySqlPool::connect_with(options).await.ok()
}

fn key_of(name: &str) -> OrderKey {
    key_with(ORDER_ID, name)
}

fn key_with(id: &str, name: &str) -> OrderKey {
    OrderKey {
        department: String::from("01摄影部"),
        id: String::from(id),
        model: String::from("T1"),
        name: String::from(name),
    }
}

fn sample_form(id: &str, name: &str, remarks: &str) -> OrderForm {
    OrderForm {
        id: Some(String::from(id)),
        department: String::from("01摄影部"),
        model: String::from("T1"),
        name: String::from(name),
        creator: String::from("验收"),
        requester: String::from("赵六"),
        project_type: String::from("详情页"),
        project_content: String::from("产品实拍"),
        remarks: String::from(remarks),
    }
}

/// 在 24 条模板路径上各造一个文件；`源文件` 两个目录额外放一个 `.drp` 与两个待清理文件。
fn seed_volume(key: &OrderKey) -> Vec<PathBuf> {
    let checks = paths::path_checks(key, false, false, false, false);
    let roots: Vec<PathBuf> = paths::edit_source_roots(key).to_vec();
    for check in &checks {
        std::fs::create_dir_all(&check.path).unwrap();
        std::fs::write(check.path.join("sample.jpg"), b"jpeg").unwrap();
        if roots.contains(&check.path) {
            // 剪映工程文件必须被保留，其余非 .drp 都要被清掉
            std::fs::write(check.path.join("工程.drp"), b"davinci").unwrap();
            std::fs::write(check.path.join("素材1.mp4"), b"video-1").unwrap();
            std::fs::write(check.path.join("素材2.mov"), b"video-2").unwrap();
        }
        std::fs::create_dir_all(check.path.join("不通过")).unwrap();
        std::fs::write(check.path.join("不通过").join("bad.jpg"), b"x").unwrap();
    }
    checks.into_iter().map(|each| each.path).collect()
}

async fn row_exists(pool: &MySqlPool, id: &str) -> bool {
    let count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM mcs_by_takuya_work_orders WHERE id = ?")
        .bind(id)
        .fetch_one(pool)
        .await
        .expect("count work_orders");
    count > 0
}

/// 开工前把验收工单从临时库里清掉，保证可重复运行。
async fn purge(pool: &MySqlPool) {
    purge_id(pool, ORDER_ID).await;
}

async fn purge_id(pool: &MySqlPool, id: &str) {
    let _ = sqlx::query("DELETE FROM mcs_by_takuya_work_orders WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM mcs_by_takuya_logs WHERE order_id = ?")
        .bind(id)
        .execute(pool)
        .await;
}

/// 大规模场景：单目录 2000 个文件 + 一条超过 260 字符的深层目录。
///
/// 真实工单里「单目录上万文件」和「超长路径」都发生过；这里按比例缩小到
/// 可跑的规模，但两者都要经过完整的建单 → 迁移 → 删除链路。
fn seed_scale(anchor: &Path) -> (PathBuf, PathBuf) {
    let bulk = anchor.join("大量文件");
    std::fs::create_dir_all(&bulk).unwrap();
    for index in 0..2000 {
        std::fs::write(bulk.join(format!("f{index:04}.jpg")), b"x").unwrap();
    }
    let mut deep_dir = anchor.join("深层目录");
    for index in 0..30 {
        deep_dir.push(format!("第{index:02}层素材目录"));
    }
    std::fs::create_dir_all(&deep_dir).unwrap();
    let deep_file = deep_dir.join("deep.jpg");
    std::fs::write(&deep_file, b"x").unwrap();
    println!(
        "[scale] 单目录 2000 文件；深路径文件 {} 字符",
        deep_file.to_string_lossy().chars().count()
    );
    (bulk, deep_file)
}

fn assert_scale_visible(inspections: &[admin_order::PathInspection], anchor: &Path) {
    assert_eq!(inspections.len(), 24);
    let missing = inspections.iter().filter(|each| !each.exists).count();
    assert_eq!(missing, 0, "24 条路径应全部存在，实际缺失 {missing}");
    let anchor_text = anchor.to_string_lossy().to_string();
    let anchor_check = inspections
        .iter()
        .find(|each| each.path == anchor_text)
        .expect("应能找到规模测试挂载的那条路径");
    assert!(
        anchor_check.file_count >= 2001,
        "路径检查应看到 2000 个平铺文件 + 深路径文件，实际 {}",
        anchor_check.file_count
    );
    let stock = paths::scan_stock("规模", anchor);
    assert!(stock.file_count() >= 2001, "目录盘点漏文件：{}", stock.file_count());
    println!(
        "[3] 路径检查 OK：24/24 存在；首条路径 {} 个文件（含深路径）",
        anchor_check.file_count
    );
}

fn assert_migrated_with_scale(seeded: &[PathBuf], deep_file: &Path, new_key: &OrderKey) {
    for old_path in seeded {
        assert!(!old_path.exists(), "旧目录应已搬走：{}", old_path.display());
    }
    let new_checks = paths::path_checks(new_key, false, false, false, false);
    let carried = new_checks.iter().filter(|check| !check.path.is_dir()).count();
    assert_eq!(carried, 0, "24 条新路径应全部存在");
    let new_anchor = &new_checks[0].path;
    assert!(new_anchor.join("大量文件").is_dir(), "平铺大目录未随迁移搬走");
    let suffix = deep_file.strip_prefix(&seeded[0]).expect("深路径应挂在首条模板路径下");
    let moved_deep = new_anchor.join(suffix);
    assert!(moved_deep.is_file(), "深路径文件未随迁移搬走：{}", moved_deep.display());
    assert!(
        moved_deep.to_string_lossy().chars().count() > 260,
        "深路径长度未超过 260：{}",
        moved_deep.to_string_lossy().chars().count()
    );
    println!("[4] 迁移后规模数据 OK：2000 文件与 >260 字符深路径都在新目录下");
}

fn assert_cleaned(
    preview: &admin_order::CleanPreview,
    cleaned: &admin_order::CleanOutcome,
    new_key: &OrderKey,
) {
    assert!(cleaned.failures.is_empty(), "清理失败：{:?}", cleaned.failures);
    assert_eq!(cleaned.drp_kept, 2, ".drp 必须保留");
    assert_eq!(cleaned.bytes_freed, preview.bytes_to_free, "释放字节应与预览一致");
    for dir in paths::edit_source_roots(new_key) {
        assert!(dir.join("工程.drp").is_file(), ".drp 被误删：{}", dir.display());
        assert!(!dir.join("素材1.mp4").exists(), "非 .drp 应被删除：{}", dir.display());
    }
    println!("[5b] 清理视频源 OK：删 {} 个，留 .drp {}", cleaned.deleted, cleaned.drp_kept);
}

#[tokio::test]
async fn acceptance_lifecycle_runs_against_temporary_volume() {
    if !enabled() {
        eprintln!("跳过：用 node scripts/it-db.mjs --accept 启用（需要 WMS_ACCEPT=1）");
        return;
    }
    let root = accept_root();
    reset_dir(&root);
    let Some(pool) = connect().await else {
        eprintln!("跳过：临时库连不上");
        return;
    };
    purge(&pool).await;

    // ---- 1. 建单 ----
    let form = sample_form(ORDER_ID, "验收工单", "T23 验收");
    let created = admin_order::create_order(&pool, &form).await.expect("create_order");
    assert_eq!(created, ORDER_ID);
    assert!(row_exists(&pool, ORDER_ID).await, "建单后库里应有该工单");
    println!("[1] 建单 OK：{created}");

    // ---- 2. 造素材（全部在临时盘根下）----
    let old_key = key_of("验收工单");
    let seeded = seed_volume(&old_key);
    assert_eq!(seeded.len(), 24, "模板路径应为 24 条");
    for path in &seeded {
        assert!(path.starts_with(&root), "{path:?} 逃出了临时盘根 {root:?}");
    }
    // 挂在第一条模板路径下：一个 2000 文件的平铺目录 + 一条 >260 字符的深路径
    let (bulk_dir, deep_file) = seed_scale(&seeded[0]);
    assert!(bulk_dir.starts_with(&root));
    assert!(deep_file.starts_with(&root));
    println!("[2] 造素材 OK：{} 条模板路径 + 2000 文件 + 深路径", seeded.len());

    // ---- 3. 路径检查：全部应判为存在且非空 ----
    let inspections = admin_order::inspect_paths(&old_key, &[]);
    assert_scale_visible(&inspections, &seeded[0]);

    // ---- 4. 改名触发 24 条路径迁移 ----
    let mut renamed_form = form.clone();
    renamed_form.name = String::from("验收工单改");
    let edit = admin_order::update_order(
        &pool,
        ORDER_ID,
        &old_key,
        &renamed_form,
        None,
    )
    .await
    .expect("update_order");
    // 24 条模板路径里有 4 条是另一条的**子目录**，父目录搬走时它们跟着走了，
    // 轮到它们自己时 `from.exists()` 已经是 false，于是被静默 `continue` 掉：
    //   - 美工待审批-01运营/不通过、-02销售/不通过（各自的父目录先搬）
    //   - 剪辑待审核/不通过（同上）
    //   - 剪辑领取存放(00待处理/叶子) 下的「源文件(备用)」（父目录先搬）
    // 所以 `migrated` 报 20 而不是 24——这是真实行为，不是缺陷：文件一个没少。
    assert_eq!(
        edit.migrated.len(),
        20,
        "独立根目录 20 条，另 4 条嵌在父目录里：{:?}",
        edit.skipped
    );
    assert!(edit.skipped.is_empty(), "不该有「目标已存在」跳过项：{:?}", edit.skipped);
    let new_key = key_of("验收工单改");
    assert_migrated_with_scale(&seeded, &deep_file, &new_key);
    println!(
        "[4] 改名迁移 OK：独立根目录 {} 条已搬，4 条嵌套路径随父目录带走，旧路径全清空",
        edit.migrated.len()
    );

    // ---- 5. 清理视频源：只删非 .drp ----
    let preview = admin_order::clean_preview(&new_key);
    println!(
        "[5a] 清理预览：待删 {} 个 / {} 字节，保留 .drp {} 个",
        preview.files_to_delete, preview.bytes_to_free, preview.drp_kept
    );
    assert_eq!(preview.drp_kept, 2, "两个源文件目录各一个 .drp");
    assert!(preview.files_to_delete >= 6, "至少 3 文件 × 2 目录：{}", preview.files_to_delete);

    let cleaned = admin_order::clean_video_source(&new_key);
    assert_cleaned(&preview, &cleaned, &new_key);

    // ---- 6. 删除工单：先删盘再删库 ----
    let deleted = admin_order::delete_order(&pool, &new_key, None)
        .await
        .expect("delete_order");
    assert!(deleted.db_deleted, "库里记录应被删除");
    assert!(deleted.failures.is_empty(), "删除失败：{:?}", deleted.failures);
    assert!(!row_exists(&pool, ORDER_ID).await, "库里不应再有该工单");
    for check in paths::path_checks(&new_key, false, false, false, false) {
        assert!(!check.path.exists(), "目录应已删除：{:?}", check.path);
    }
    println!("[6] 删除工单 OK：删 {} 条路径，库记录已清", deleted.deleted.len());

    let _ = std::fs::remove_dir_all(&root);
    println!("[7] 临时盘根已清理：{}", root.display());
}

/// 跨卷回退：`rename` 在不同卷上必定失败，`move_path` 必须退化成「复制 + 删源」。
///
/// 这条分支自 T19 写进 `files/transfer.rs` 起就从未被执行过（所有临时目录都在同一块盘）。
#[test]
fn move_path_falls_back_to_copy_across_volumes() {
    if !enabled() {
        eprintln!("跳过：用 node scripts/it-db.mjs --accept 启用（需要 WMS_ACCEPT=1）");
        return;
    }
    let dest_root = accept_root().join("cross-volume");
    let _ = std::fs::remove_dir_all(&dest_root);
    std::fs::create_dir_all(&dest_root).unwrap();

    // 系统临时目录在 C:，仓库在 E:——先确认两者不同卷，否则这条测试没有意义。
    let src_root = std::env::temp_dir().join(format!("wms-xvol-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&src_root);
    let src = src_root.join("nested");
    std::fs::create_dir_all(src.join("sub")).unwrap();
    std::fs::write(src.join("a.jpg"), b"aaa").unwrap();
    std::fs::write(src.join("sub").join("b.mp4"), b"bbbb").unwrap();

    let src_drive = drive_of(&src);
    let dest_drive = drive_of(&dest_root);
    assert_ne!(
        src_drive, dest_drive,
        "跨卷用例需要两个不同盘符：{src_drive:?} vs {dest_drive:?}"
    );

    let dest = dest_root.join("moved");
    admin_order::move_path(&src, &dest).expect("跨卷迁移应成功");

    assert!(!src.exists(), "源目录应被删除（回退分支的最后一步）");
    assert_eq!(std::fs::read(dest.join("a.jpg")).unwrap(), b"aaa");
    assert_eq!(std::fs::read(dest.join("sub").join("b.mp4")).unwrap(), b"bbbb");
    println!("[x] 跨卷回退 OK：{src_drive:?} → {dest_drive:?}，复制后删源");

    let _ = std::fs::remove_dir_all(&dest_root);
    let _ = std::fs::remove_dir_all(&src_root);
}

fn drive_of(path: &Path) -> String {
    let text = path.to_string_lossy();
    let mut chars = text.chars();
    let first = chars.next().unwrap_or('?');
    if first.is_ascii_alphabetic() && text.chars().nth(1) == Some(':') {
        format!("{}:", first.to_ascii_uppercase())
    } else {
        String::from(text.split(['\\', '/']).next().unwrap_or("?"))
    }
}

/// 权限探测与视频扫描都必须跟着配置的盘根走，且探测过程只读。
#[test]
fn permission_and_scan_follow_configured_root() {
    if !enabled() {
        eprintln!("跳过：用 node scripts/it-db.mjs --accept 启用（需要 WMS_ACCEPT=1）");
        return;
    }
    let root = accept_root();
    reset_dir(&root);
    std::fs::create_dir_all(root.join("01原始素材").join("01原始素材")).unwrap();
    std::fs::create_dir_all(root.join("02图像部").join("02视频部")).unwrap();

    let roles: Vec<String> = ["摄影", "美工", "剪辑", "运营", "销售", "采购"]
        .iter()
        .map(ToString::to_string)
        .collect();
    let targets = permissions::expand_targets(&roles, &[String::from("01摄影部")]);
    assert!(!targets.is_empty());
    for target in &targets {
        assert!(
            Path::new(&target.path).starts_with(&root),
            "权限目标逃出了盘根：{}",
            target.path
        );
    }
    let results = permissions::check_all(&targets);
    assert_eq!(results.len(), targets.len());
    assert!(results.iter().all(|each| each.writable.is_none()), "写权限不应被探测");
    println!("[y] 权限探测 OK：{} 项目标全在配置盘根下，且只读", targets.len());

    let report = video_scan::scan_video_sources();
    assert_eq!(PathBuf::from(&report.root), root.join("02图像部").join("02视频部"));
    println!("[z] 视频扫描 OK：root = {}", report.root);

    let _ = std::fs::remove_dir_all(&root);
}

/// 两个人同时删同一张工单：任何一方都不应因为「对方先删掉了某一项」而整体失败。
///
/// 这条用例不打数据库，只覆盖删除的磁盘半程；`NotFound` 被归为 `missing`
/// 而不是 `failures`，所以两次调用都能覆盖全部 24 条路径。
#[test]
fn delete_paths_stay_idempotent_when_two_admins_race() {
    if !enabled() {
        eprintln!("跳过：用 node scripts/it-db.mjs --accept 启用（需要 WMS_ACCEPT=1）");
        return;
    }
    let root = accept_root();
    reset_dir(&root);
    let key = key_with("AC-9002", "并发删除");
    assert_eq!(seed_volume(&key).len(), 24);

    let barrier = Arc::new(Barrier::new(2));
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let key = key.clone();
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                admin_order::delete_order_paths(&key, None)
            })
        })
        .collect();
    for handle in handles {
        let outcome = handle
            .join()
            .expect("并发删除线程不应 panic")
            .expect("并发删除不应整体失败");
        assert!(outcome.failures.is_empty(), "不应有删除失败：{:?}", outcome.failures);
        assert_eq!(
            outcome.deleted.len() + outcome.missing.len(),
            24,
            "每次调用都应覆盖全部 24 条路径"
        );
    }

    // 第三次调用：全部路径已不存在，仍要成功（幂等），不能再报「路径不存在」。
    let again = admin_order::delete_order_paths(&key, None).expect("重复删除应幂等成功");
    assert!(again.deleted.is_empty(), "第三次不应再删到东西");
    assert_eq!(again.missing.len(), 24, "第三次应把 24 条都记为 missing");
    println!("[c] 并发删除 OK：双线程无失败，第三次调用幂等返回 24 missed");

    let _ = std::fs::remove_dir_all(&root);
}

/// 盘根离线时，删除与编辑必须在**碰盘之前**拒绝：
/// 否则删除会「库已删、盘还在」，编辑会「库已改名、目录没搬」，都是难收拾的中间态。
#[tokio::test]
async fn destructive_actions_refuse_when_volume_offline() {
    if !enabled() {
        eprintln!("跳过：用 node scripts/it-db.mjs --accept 启用（需要 WMS_ACCEPT=1）");
        return;
    }
    let root = accept_root();
    let _ = std::fs::remove_dir_all(&root);
    assert!(!root.exists(), "离线用例要求盘根不存在");
    let Some(pool) = connect().await else {
        eprintln!("跳过：临时库连不上");
        return;
    };
    purge_id(&pool, OFFLINE_ID).await;

    let form = sample_form(OFFLINE_ID, "离线工单", "T24 离线预检");
    admin_order::create_order(&pool, &form).await.expect("建单只写库，不需要盘");
    let key = key_with(OFFLINE_ID, "离线工单");

    let err = admin_order::delete_order(&pool, &key, None)
        .await
        .expect_err("盘根离线时删除必须被拒绝");
    assert!(err.contains("素材盘不可达"), "错误文案应说明盘根离线：{err}");
    assert!(row_exists(&pool, OFFLINE_ID).await, "拒绝删除后库记录必须还在");

    let mut renamed = form.clone();
    renamed.name = String::from("离线改名");
    let err = admin_order::update_order(&pool, OFFLINE_ID, &key, &renamed, None)
        .await
        .expect_err("盘根离线时编辑必须被拒绝");
    assert!(err.contains("素材盘不可达"), "错误文案应说明盘根离线：{err}");
    let name: String = sqlx::query_scalar("SELECT name FROM mcs_by_takuya_work_orders WHERE id = ?")
        .bind(OFFLINE_ID)
        .fetch_one(&pool)
        .await
        .expect("查改名后的工单名");
    assert_eq!(name, "离线工单", "拒绝编辑后库里的名称不能变");
    println!("[o] 离线预检 OK：删除与编辑均被拒绝，库记录原样保留");

    purge_id(&pool, OFFLINE_ID).await;
    let _ = std::fs::remove_dir_all(&root);
}
