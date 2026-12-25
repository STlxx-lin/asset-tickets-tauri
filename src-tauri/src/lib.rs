// 素材工单管理系统 · Tauri 2 重构版（骨架 + 仪表盘 + 只读详情）。
//
// 与原 PySide6 版的对应关系见 desktop/README.md。本期不迁移任何写操作：
// 办理流程、编辑/删除、路径检查、清理视频源、任务面板都只有占位页。
//
// 全文件刻意不出现单下划线连写（它会被安全策略改写），需要时用双下划线。

mod admin_order;
mod commands;
mod config;
mod db;
mod files;
mod local_ip;
mod media_server;
mod nas_file;
mod nas_policy;
mod notify;
mod video_transcode;

/// 只读内省：供开发期验证脚本复用纯函数（不参与业务路径）。
pub mod introspect {
    pub use crate::paths::{all_order_paths, blocked_keyword_hit, OrderKey};
    pub use crate::process::{available_actions, AvailableAction};
}
mod orders;
mod paths;
mod permissions;
mod process;
mod progress;
mod remote;
mod reports;
mod secret;
mod tasks;
mod video_scan;

use std::sync::Arc;

use tauri::{Emitter, Manager};

use commands::AppState;
use config::AppConfig;

/// 启动 Tauri 应用：注册全部 IPC 命令、初始化连接池与本地媒体服务器。
///
/// # Panics
///
/// 插件初始化、事件循环启动或 `tauri::generate_context!()` 失败时会 panic，
/// 并打印「启动 Tauri 应用失败」。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 日志双通道：stdout（开发期终端）+ %APPDATA%/<product>/logs/ 滚动文件（打包后 GUI 无终端）。
    let log_plugin = tauri_plugin_log::Builder::new()
        .level(log::LevelFilter::Info)
        .target(tauri_plugin_log::Target::new(
            tauri_plugin_log::TargetKind::Stdout,
        ))
        .target(tauri_plugin_log::Target::new(
            tauri_plugin_log::TargetKind::LogDir {
                file_name: Some("wms".into()),
            },
        ))
        .max_file_size(5 * 1024 * 1024)
        .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(5))
        .build();

    tauri::Builder::default()
        .plugin(log_plugin)
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        // 更新端点与公钥来自 tauri.conf.json 的 plugins.updater；实际检查/安装走
        // commands::update（端点可被 WMS_UPDATE_ENDPOINTS 覆盖），不走插件自带命令。
        .plugin(tauri_plugin_updater::Builder::new().build())
        // `setup_app` 自己恒成功，这里只把它的签名适配成 Tauri 要求的 Result
        .setup(|app| {
            setup_app(app);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::board::bootstrap,
            commands::board::work_orders,
            commands::board::order_dictionaries,
            commands::gallery::completed_gallery,
            commands::gallery::completed_gallery_items,
            commands::gallery::completed_gallery_file,
            commands::gallery::completed_gallery_open_system,
            commands::maintenance::scan::video_scan_sources,
            commands::maintenance::scan::video_scan_cached,
            commands::maintenance::scan::video_scan_detail,
            commands::maintenance::scan::video_scan_open_folder,
            commands::maintenance::scan::video_scan_export,
            commands::maintenance::media::review_media_files,
            commands::board::work_order_detail,
            commands::shell::open_order_raw_root,
            commands::session::recent_logs,
            commands::session::admin_login,
            commands::session::resume_admin,
            commands::session::admin_logout,
            commands::session::log_facets,
            commands::session::log_page,
            commands::session::db_check,
            commands::session::db_fix,
            commands::database::db_targets,
            commands::database::db_switch,
            commands::maintenance::media::preview_media_file,
            commands::maintenance::media::video_transcode_status,
            commands::maintenance::media::open_media_with_system,
            commands::settings::settings_snapshot,
            commands::settings::settings_add_named,
            commands::settings::settings_remove_named,
            commands::settings::settings_save_user,
            commands::settings::settings_delete_user,
            commands::settings::settings_save_notification,
            commands::settings::settings_test_notification,
            commands::settings::settings_save_features,
            commands::settings::settings_save_api_token,
            commands::settings::settings_admin_password_status,
            commands::settings::settings_set_admin_password,
            commands::settings::settings_clear_admin_password,
            commands::maintenance::create::order_create,
            commands::maintenance::create::order_update,
            commands::maintenance::disk::order_delete_preview,
            commands::maintenance::disk::order_delete,
            commands::maintenance::disk::order_path_check,
            commands::maintenance::disk::order_path_delete,
            commands::maintenance::disk::order_clean_preview,
            commands::maintenance::disk::order_clean_video,
            commands::maintenance::permission::path_permission_check,
            commands::shell::order_feedback,
            commands::flow::process_context,
            commands::flow::process_order,
            commands::shell::file_tasks,
            commands::shell::report_overview,
            commands::shell::nas_readonly_status,
            commands::shell::client_log,
            commands::shell::version_gate,
            commands::setup::setup_status,
            commands::setup::setup_fetch,
            commands::setup::setup_save,
            commands::setup::app_restart,
            commands::update::update_check,
            commands::update::update_install,
        ])
        .run(tauri::generate_context!())
        .expect("启动 Tauri 应用失败");
}

/// `setup` 回调：装载配置、安装只读策略、拉起本地媒体服务器、建连接池，再把状态挂进 Tauri。
///
/// 从 `run` 里抽出来是为了让 `run` 只剩「插件 + 命令注册」两件事可读；
/// 抽出来之后两个函数都不需要 `too_many_lines` 豁免。
///
/// 刻意**不返回** `Result`：配置缺失、媒体服务器起不来、数据库连不上，都只记日志并落进
/// `AppState.connect_error`，由启动页展示，而不是让窗口起不来。Tauri 要求 `setup` 闭包
/// 返回 `Result`，那一层适配留在 `run` 里的调用点（三行）。
fn setup_app(app: &mut tauri::App) {
    let cfg = AppConfig::load();
    if cfg.env_source.is_none() {
        log::warn!("未找到 .env，数据库与管理员登录将不可用");
    }
    // 只读模式：任何会改动 NAS 的命令在执行前统一拒绝
    nas_policy::install();
    let mut state = AppState::new(cfg);
    match media_server::MediaServer::start() {
        Ok(srv) => state.media_server = Some(srv),
        Err(err) => log::warn!("{err}，预览将回退到 asset 协议"),
    }
    let cfg = state.config();
    if cfg.db_pw.is_empty() {
        state.connect_error = Some(format!(
            "未配置数据库密码（请检查 .env 中的 {}）",
            cfg.db_pw_key
        ));
    } else {
        // 在建窗口前完成连接：启动页拿到的是确定结果，不会先闪一下再失败。
        let url = cfg.database_url();
        match tauri::async_runtime::block_on(db::connect(&url)) {
            Ok(pool) => {
                state.set_pool(Some(pool));
                // 带上库名与主机：两个库结构相同、行数接近，排查时一眼能分清。
                log::info!(
                    "数据库连接成功: {}@{}:{}/{}",
                    cfg.db_user,
                    cfg.db_host,
                    cfg.db_port,
                    cfg.db_name
                );
            }
            Err(err) => {
                log::error!("数据库连接失败: {err}");
                state.connect_error = Some(err);
            }
        }
    }
    app.manage(Arc::new(state));
    // 任务面板的事件通道：只注入函数指针，全局静态里不持有 AppHandle
    {
        let handle = app.handle().clone();
        tasks::bind_sink(move |rows| {
            let _ = handle.emit(crate::tasks::EVENT, rows);
        });
    }
}
