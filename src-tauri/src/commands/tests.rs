//! `commands` 的单测：会话令牌、部门范围、角色动作白名单、退回原因兜底、视频扫描报表。
//! 全部是纯函数或内存状态，不连库、不碰盘。

use crate::commands::board::fallback_feedback_from_logs;
use crate::commands::{flow, maintenance, session, settings, AppState};
use crate::config::{AppConfig, APP_VERSION};
use crate::db;
use crate::paths;
use crate::process;

fn empty_state() -> AppState {
    AppState::new(AppConfig {
        db_pw: String::new(),
        db_pw_key: String::from("DB2_PASSWORD"),
        pw: String::new(),
        api_token: String::new(),
        db_host: String::from("127.0.0.1"),
        db_port: 3306,
        db_name: String::from("cs1"),
        db_user: String::from("cs1"),
        db_switch: String::from("db2"),
        env_source: None,
    })
}

#[test]
fn admin_session_is_issued_and_checked() {
    let state = empty_state();
    assert!(state.require_admin(Some(1)).is_err());
    assert!(state.require_admin(None).is_err());

    let token = state.open_admin_session();
    assert!(token > 0);
    assert!(state.require_admin(Some(token)).is_ok());
    assert!(state.require_admin(Some(token + 1)).is_err());
    assert!(state.require_admin(None).is_err());
}

#[test]
fn newest_session_invalidates_older_token() {
    let state = empty_state();
    let first = state.open_admin_session();
    let second = state.open_admin_session();
    assert!(state.require_admin(Some(second)).is_ok());
    if first != second {
        assert!(state.require_admin(Some(first)).is_err());
    }
}

#[test]
fn resume_and_logout_toggle_session() {
    let state = empty_state();
    let token = state.open_admin_session();
    state.clear_admin_session();
    assert!(state.require_admin(Some(token)).is_err());

    state.enter_admin_session(Some(token));
    assert!(state.require_admin(Some(token)).is_ok());

    state.clear_admin_session();
    assert!(state.require_admin(Some(token)).is_err());
}

#[test]
fn named_table_kind_is_validated() {
    assert!(matches!(settings::named_table("role"), Ok(db::NamedTable::Roles)));
    assert!(matches!(
        settings::named_table("department"),
        Ok(db::NamedTable::Departments)
    ));
    assert!(settings::named_table("anything-else").is_err());
}

#[test]
fn role_action_pairs_are_whitelisted() {
    assert!(flow::role_action_allowed("美工", "art_claim"));
    assert!(!flow::role_action_allowed("美工", "art_post_approve_ops"));
    assert!(flow::role_action_allowed("美工后期审批", "art_post_reject_ops"));
    assert!(!flow::role_action_allowed("运营", "edit_claim"));
    // 采购只建单不办理：任何 photo_ 动作都不应放行
    assert!(!flow::role_action_allowed("采购", "photo_upload"));
    assert!(!flow::role_action_allowed("采购", "photo_distribute_image"));
    assert!(flow::role_action_allowed("摄影", "photo_distribute_video"));
    assert!(!flow::role_action_allowed("美工", "art_rm_rf"));
    assert!(!flow::role_action_allowed("管理员", "art_claim"));
}

#[test]
fn create_order_roles_match_python() {
    assert!(maintenance::CREATE_ORDER_ROLES.contains(&"采购"));
    assert!(maintenance::CREATE_ORDER_ROLES.contains(&"运营"));
    assert!(maintenance::CREATE_ORDER_ROLES.contains(&"销售"));
    assert!(!maintenance::CREATE_ORDER_ROLES.contains(&"美工"));
}

#[test]
fn resume_decision_restores_only_own_token() {
    // 无会话 + 有令牌：合法恢复
    assert_eq!(session::resume_decision(None, Some(7)), Some(Some(7)));
    // 会话一致：幂等放行
    assert_eq!(session::resume_decision(Some(7), Some(7)), Some(Some(7)));
    // 已有会话但令牌不同：拒绝，不能顶掉现任管理员
    assert_eq!(session::resume_decision(Some(7), Some(5)), None);
    // 没带令牌：拒绝
    assert_eq!(session::resume_decision(None, None), None);
    assert_eq!(session::resume_decision(Some(7), None), None);
}

#[test]
fn resume_rejects_stale_token_against_live_session() {
    // 端到端：A 登录拿到 token1；B 登录（token2 覆盖会话）；A 用 token1 试图复活 → 必须失败
    let state = empty_state();
    let token1 = state.open_admin_session();
    let token2 = state.open_admin_session();
    assert!(
        // 单调计数器理论上不会相等，相等说明实现有问题
        token1 != token2,
        "会话令牌必须单调递增"
    );
    // 模拟 A 用旧令牌认领
    let decided = session::resume_decision(state.current_admin_session(), Some(token1));
    assert_eq!(decided, None, "旧令牌不得顶掉现任管理员");
    assert!(state.require_admin(Some(token2)).is_ok(), "现任管理员会话应保持有效");
    assert!(state.require_admin(Some(token1)).is_err());
}

#[test]
fn login_backoff_grows_and_caps() {
    // 复现 admin_login 的退避公式：2^n - 1 秒，上限 300 秒
    let secs = |fails: u32| (2u64.pow(fails.min(10)) - 1).min(300);
    assert_eq!(secs(1), 1);
    assert_eq!(secs(2), 3);
    assert_eq!(secs(3), 7);
    assert_eq!(secs(8), 255);
    assert_eq!(secs(9), 300, "511 秒应被截到 300");
    assert_eq!(secs(100), 300);
}

#[test]
fn app_version_uses_v2_line() {
    // Tauri 版走独立版本线 v2.x，必须高于 Python 老版 v1.x，否则共用版本表会被误判过期
    assert!(db::version_gt(APP_VERSION, "v1.18.37"), "Tauri 版本必须高于 Python 线");
    assert!(APP_VERSION.starts_with("v2."));
}

#[test]
fn department_scope_blocks_foreign_orders() {
    let mine = vec![String::from("01标签机械"), String::from("02标签材料")];
    assert!(session::department_in_scope(&mine, "01标签机械").is_ok());
    assert!(session::department_in_scope(&mine, "02标签材料").is_ok());
    // 别的部门：拒绝，且错误信息里带上工单部门
    let err = session::department_in_scope(&mine, "03软包装机械").unwrap_err();
    assert!(err.contains("03软包装机械"), "错误信息应指明工单部门: {err}");
    assert!(err.contains("01标签机械"), "错误信息应列出本人部门: {err}");
}

#[test]
fn department_scope_rejects_when_user_has_no_department() {
    let none: Vec<String> = Vec::new();
    let err = session::department_in_scope(&none, "01标签机械").unwrap_err();
    assert!(err.contains("未登记"), "未登记部门应提示未登记: {err}");
}

#[test]
fn department_scope_is_exact_not_prefix() {
    let mine = vec![String::from("01标签机械")];
    // 前缀相似的不同部门不能放行
    assert!(session::department_in_scope(&mine, "01标签机械二组").is_err());
    assert!(session::department_in_scope(&mine, "1标签机械").is_err());
}

#[test]
fn purchase_cannot_process_any_action() {
    const ACTIONS: [&str; 23] = [
        "photo_upload",
        "photo_distribute_image",
        "photo_distribute_video",
        "ops_claim",
        "ops_add_product",
        "sales_claim",
        "art_claim",
        "art_select_product",
        "art_distribute_ops",
        "art_distribute_sales",
        "edit_claim",
        "edit_select_product",
        "edit_submit",
        "edit_distribute_ops",
        "edit_distribute_sales",
        "video_review_approve",
        "video_review_reject",
        "video_post_approve",
        "video_post_reject",
        "art_post_approve_ops",
        "art_post_approve_sales",
        "art_post_reject_ops",
        "art_post_reject_sales",
    ];
    for action in ACTIONS {
        assert!(
            !flow::role_action_allowed("采购", action),
            "采购不应能执行 {action}"
        );
    }
    // 采购仍可新建工单
    assert!(maintenance::CREATE_ORDER_ROLES.contains(&"采购"));
}

#[test]
fn each_role_only_gets_its_own_action_prefix() {
    // 每个角色只能碰自己前缀的动作，不能跨角色
    // 用常量构造，避免手写字面量与角色值不符（视频审核 vs 视频后期审核是不同角色）
    let own = [
        (process::ROLE_PHOTO, "photo_"),
        (process::ROLE_OPS, "ops_"),
        (process::ROLE_SALES, "sales_"),
        (process::ROLE_EDIT, "edit_"),
        (process::ROLE_VIDEO_REVIEW, "video_review_"),
        (process::ROLE_VIDEO_POST, "video_post_"),
        (process::ROLE_ART_POST, "art_post_"),
    ];
    for (role, prefix) in own {
        for action in [
            "photo_upload",
            "ops_claim",
            "sales_claim",
            "edit_claim",
            "video_review_approve",
            "video_post_approve",
            "art_post_reject_ops",
        ] {
            let allowed = flow::role_action_allowed(role, action);
            assert_eq!(
                allowed,
                action.starts_with(prefix),
                "{role} 对 {action} 的判定不符（期望前缀 {prefix}）"
            );
        }
    }
}

#[test]
fn delegate_roles_exclude_purchase() {
    assert!(!flow::DELEGATE_ROLES.contains(&"采购"), "采购不在代办白名单");
    assert!(flow::DELEGATE_ROLES.contains(&"摄影"));
    assert!(flow::DELEGATE_ROLES.contains(&"美工后期审批"));
    // 管理员自己不是可代办角色
    assert!(!flow::DELEGATE_ROLES.contains(&"管理员"));
}

#[test]
fn purchase_has_no_process_entry() {
    // 采购在办理链上的三道闸门都要拦住
    // 1) 动作白名单：任意动作都不放行
    assert!(!flow::role_action_allowed(process::ROLE_PURCHASE, "photo_upload"));
    // 2) 代办白名单：管理员也不能以采购身份代办
    assert!(!flow::DELEGATE_ROLES.contains(&process::ROLE_PURCHASE));
    // 3) 可办理角色列表（前端据此显示「办理」按钮）不含采购
    assert!(!flow::PROCESS_ROLE_NAMES.contains(&process::ROLE_PURCHASE));
}

#[test]
fn purchase_still_creates_orders() {
    // 只建单不办理：新建工单角色里必须有采购
    assert!(maintenance::CREATE_ORDER_ROLES.contains(&process::ROLE_PURCHASE));
}

#[test]
fn process_args_accepts_camel_case_product_dir() {
    // 前端按 camelCase 发 `productDir`（api.ts 的 ProcessRequest），Rust 侧必须照样收下，
    // 否则 store_dir 恒为空串，六个选目录动作永远回「请先选择存放路径」
    let args: flow::ProcessArgs = serde_json::from_value(serde_json::json!({
        "orderId": "261101001",
        "role": "运营",
        "action": "ops_claim",
        "productDir": r"\\dabadoc\02图像部\成品"
    }))
    .expect("productDir 键必须能反序列化");
    assert_eq!(
        args.product_dir.as_deref(),
        Some(r"\\dabadoc\02图像部\成品"),
        "camelCase 的 productDir 必须落到 product_dir"
    );

    // 旧调用仍按 snake_case 发，alias 不能把它挡掉
    let legacy: flow::ProcessArgs = serde_json::from_value(serde_json::json!({
        "orderId": "261101001",
        "role": "运营",
        "action": "ops_claim",
        "product_dir": r"\\dabadoc\02图像部\成品"
    }))
    .expect("snake_case 键必须继续可用");
    assert_eq!(
        legacy.product_dir.as_deref(),
        Some(r"\\dabadoc\02图像部\成品")
    );

    // 不带该键时仍应是 None，不能变成空串
    let absent: flow::ProcessArgs = serde_json::from_value(serde_json::json!({
        "orderId": "261101001",
        "role": "运营",
        "action": "ops_claim"
    }))
    .expect("缺 productDir 也必须能反序列化");
    assert!(absent.product_dir.is_none());
}

#[test]
fn fallback_feedback_extracts_reason_only_for_rejected_orders() {
    let rejected = serde_json::json!({ "status": "重新拍摄", "art_status": null });
    let logs = vec![
        serde_json::json!({
            "action_type": "上传素材",
            "details": "工单ID=1001",
            "timestamp": "2026-11-01 10:00:00"
        }),
        serde_json::json!({
            "action_type": "视频审核退回",
            "details": "工单ID=1001, 角色=视频审核, 不通过文件数=2, 原因=画面过暗需要补拍",
            "timestamp": "2026-11-01 11:00:00"
        }),
    ];
    let fb = fallback_feedback_from_logs(&rejected, &logs);
    assert_eq!(fb.len(), 1);
    assert_eq!(fb[0].reason, "画面过暗需要补拍");
    assert_eq!(fb[0].file_name, "视频审核退回");
    assert_eq!(fb[0].created_at, "2026-11-01 11:00:00");

    let normal = serde_json::json!({ "status": "后期处理中", "art_status": "美工已完成" });
    assert!(fallback_feedback_from_logs(&normal, &logs).is_empty());

    let art_rejected = serde_json::json!({ "status": "后期处理中", "art_status": "美工后期重新制作" });
    let art_logs = vec![serde_json::json!({
        "action_type": "美工后期审批退回",
        "details": "工单ID=1001, 原因=尺寸不对",
        "timestamp": "2026-11-01 12:00:00"
    })];
    let art_fb = fallback_feedback_from_logs(&art_rejected, &art_logs);
    assert_eq!(art_fb.len(), 1);
    assert_eq!(art_fb[0].reason, "尺寸不对");
}

fn scan_item(folder: &str) -> crate::video_scan::ScanItem {
    crate::video_scan::ScanItem {
        department: String::from("01标签机械"),
        order_folder: folder.to_string(),
        order_folder_rel: folder.to_string(),
        path: format!("/scan/{folder}/源文件"),
        non_drp_count: 2,
        drp_count: 1,
        size_bytes: 2048,
        has_raw_backup: false,
        raw_photographer: String::new(),
        raw_backup_path: String::new(),
        raw_file_count: 0,
        raw_status: String::from("01原始素材无对应文件夹"),
    }
}

#[test]
fn export_keeps_empty_report_message() {
    // 空报表必须保留原文案，前端按这句提示走
    let report = crate::video_scan::ScanReport::default();
    let err = maintenance::write_scan_report(&report, "", true).unwrap_err();
    assert_eq!(err, "当前没有可导出的扫描结果");
}

#[test]
fn export_keeps_missing_dir_message() {
    let report = crate::video_scan::ScanReport {
        items: vec![scan_item("1001")],
        ..Default::default()
    };
    let missing = std::env::temp_dir().join("wms_no_such_dir_1234567890");
    let err = maintenance::write_scan_report(&report, &missing.to_string_lossy(), false).unwrap_err();
    assert_eq!(
        err,
        format!("导出目录不存在：{}", missing.display()),
        "目录不存在的文案必须逐字保持"
    );
}

#[test]
fn export_writes_selected_format_into_temp_dir() {
    // 只写临时目录，绝不碰素材盘
    let report = crate::video_scan::ScanReport {
        items: vec![scan_item("1001"), scan_item("1002")],
        ..Default::default()
    };
    let dir = std::env::temp_dir().join(format!("wms_scan_export_{}", std::env::consts::ARCH));
    std::fs::create_dir_all(&dir).unwrap();

    let csv = maintenance::write_scan_report(&report, &dir.to_string_lossy(), false).unwrap();
    assert_eq!(csv.rows, 2, "行数等于扫描条目数");
    assert!(
        std::path::Path::new(&csv.path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("csv")),
        "非 txt 走 csv: {}",
        csv.path
    );
    let body = std::fs::read_to_string(&csv.path).unwrap();
    assert!(body.starts_with('\u{feff}'), "CSV 应带 BOM");

    let txt = maintenance::write_scan_report(&report, &dir.to_string_lossy(), true).unwrap();
    assert_eq!(txt.rows, 2);
    assert!(
        std::path::Path::new(&txt.path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("txt")),
        "txt 格式: {}",
        txt.path
    );
    assert!(std::fs::read_to_string(&txt.path)
        .unwrap()
        .contains("无原始素材备份工单列表"));

    let _ = std::fs::remove_file(&csv.path);
    let _ = std::fs::remove_file(&txt.path);
}

#[test]
fn review_roots_match_python_role_design() {
    let key = paths::OrderKey {
        department: "01标签机械".into(),
        id: "261101001".into(),
        model: "M1".into(),
        name: "Demo".into(),
    };
    let vr = maintenance::review_roots(&key, "video_review", None, None).unwrap();
    assert_eq!(vr.len(), paths::PHOTOGRAPHERS.len());
    assert_eq!(vr[0], paths::photography_upload(paths::PHOTOGRAPHERS[0], &key));

    let vpr_empty = maintenance::review_roots(&key, "video_post_review", None, Some("  ")).unwrap();
    assert!(vpr_empty.is_empty());

    let vpr = maintenance::review_roots(&key, "video_post_review", None, Some(r"\\dabadoc\02图像部\成品")).unwrap();
    assert_eq!(vpr, vec![std::path::PathBuf::from(r"\\dabadoc\02图像部\成品")]);

    let apr = maintenance::review_roots(&key, "art_post_review", None, None).unwrap();
    assert_eq!(apr, vec![paths::art_post_transit(&key)]);

    let img = maintenance::review_roots(&key, "image", None, None).unwrap();
    assert_eq!(img, vec![paths::art_dest_img(&key), paths::art_src_img(&key)]);
}
