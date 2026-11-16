// 管理员运维类命令：新建 / 编辑 / 删除工单、路径检查与删除、清理视频源、
// 素材列举与预览、视频扫描与导出、权限盘查。
//
// 从 `commands.rs` 拆出（T19），T20 再按「会不会真的动素材盘」拆成五个子模块：
// `create` 写库且可能迁移目录、`disk` 会真删文件，`media` / `scan` / `permission`
// 只读。错误文案、判定顺序与阻塞线程池用法与拆分前逐字一致。

// 写死相对 `src/` 的路径：本文件若被 `#[path]` 形态 include，裸 `mod` 会解析到别处。
#[path = "maintenance/create.rs"]
pub(crate) mod create;
#[path = "maintenance/disk.rs"]
pub(crate) mod disk;
#[path = "maintenance/media.rs"]
pub(crate) mod media;
#[path = "maintenance/permission.rs"]
pub(crate) mod permission;
#[path = "maintenance/scan.rs"]
pub(crate) mod scan;

// 命令注册要落到**定义它的**子模块：`#[tauri::command]` 同时生成的
// `__tauri_command_name_*` 宏不会随函数一起 re-export，路径写错就是 22 条 E0433。
pub use disk::OrderIdArgs;
pub use media::AdminTokenArgs;
// 下面三条只有测试在用（`commands/tests.rs`），非测试构建里必然「未使用」。
#[allow(unused_imports)]
pub(crate) use create::CREATE_ORDER_ROLES;
#[allow(unused_imports)]
pub(crate) use media::review_roots;
#[allow(unused_imports)]
pub(crate) use scan::write_scan_report;
