//! 角色可用动作表：前端据此渲染按钮与禁用原因。
//!
//! 从 `process.rs` 拆出，行为与拆分前完全一致（仅移动代码位置）。
//! 这里只做「角色 × 上下文标志 → 动作列表」的纯映射，不碰数据库也不碰磁盘。

use serde::Serialize;

use super::{
    Str, ROLE_ART, ROLE_ART_POST, ROLE_EDIT, ROLE_OPS, ROLE_PHOTO, ROLE_POST_MERGED,
    ROLE_PURCHASE, ROLE_SALES, ROLE_VIDEO_POST, ROLE_VIDEO_REVIEW,
};

// ---------------------------------------------------------------------------
// 视频审核 / 视频后期审核 / 美工后期审批 已拆到 `process/review.rs`
// ---------------------------------------------------------------------------
/// 当前角色可以对这张工单做哪些动作（前端用来渲染按钮与禁用原因）。
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AvailableAction {
    pub key: Str,
    pub label: Str,
    pub enabled: bool,
    pub reason: Option<Str>,
    /// 该动作需要文件任务期配合（本期只做库内部分）。
    pub needs_files: bool,
}

fn action(key: &str, label: &str, enabled: bool, reason: Option<&str>, needs_files: bool) -> AvailableAction {
    AvailableAction {
        key: key.to_string(),
        label: label.to_string(),
        enabled,
        reason: reason.map(std::string::ToString::to_string),
        needs_files,
    }
}

/// 按角色列出可执行动作。`ctx` 为该角色的上下文（用于判断素材是否到位）。
// 采购与其它未知角色同为「无动作」，保留具名分支便于对照 Python 版办理链
#[allow(clippy::match_same_arms)]
#[must_use]
pub fn available_actions(role: &str, ctx: &serde_json::Value) -> Vec<AvailableAction> {
    let flag = |path: &[&str]| -> bool {
        let mut node = ctx;
        for key in path {
            match node.get(*key) {
                Some(next) => node = next,
                None => return false,
            }
        }
        node.as_bool().unwrap_or(false)
    };
    let status = ctx.get("status").and_then(|v| v.as_str()).unwrap_or("");
    match role {
        // 采购只新建工单，不参与办理链：没有任何可执行动作
        ROLE_PURCHASE => Vec::new(),
        ROLE_PHOTO => vec![
            action("photo_upload", "上传素材", true, None, true),
            action(
                "photo_distribute_image",
                "分发图片",
                flag(&["can_distribute_image"]),
                if flag(&["can_distribute_image"]) {
                    None
                } else {
                    Some("工单已被退回重拍，请重新上传素材后再分发")
                },
                true,
            ),
            action(
                "photo_distribute_video",
                "分发视频",
                flag(&["can_distribute_video"]),
                if flag(&["can_distribute_video"]) {
                    None
                } else if status == "重新拍摄" {
                    Some("工单已被退回重拍，请先重新上传素材后再分发")
                } else {
                    Some("需要视频审核通过后方可分发")
                },
                true,
            ),
        ],
        ROLE_OPS => vec![
            action("ops_claim", "领取素材", true, None, true),
            action(
                "ops_add_product",
                "添加产品信息并上架",
                status == "待上架",
                Some("请先领取素材（状态变为待上架）后再添加产品信息上架"),
                false,
            ),
        ],
        ROLE_SALES => vec![action("sales_claim", "领取素材", true, None, true)],
        ROLE_ART => vec![
            action("art_claim", "领取素材", true, None, true),
            action("art_select_product", "选择成品路径", true, None, false),
            action("art_distribute_ops", "分发运营", true, None, true),
            action("art_distribute_sales", "分发销售", true, None, true),
        ],
        ROLE_EDIT => vec![
            action("edit_claim", "领取素材", true, None, true),
            action("edit_select_product", "选择成品路径", true, None, false),
            action("edit_submit", "提交视频后期审核", true, None, true),
            action("edit_distribute_ops", "分发运营", true, None, true),
            action("edit_distribute_sales", "分发销售", true, None, true),
        ],
        ROLE_VIDEO_REVIEW => {
            let gate = flag(&["gate_ok"]);
            vec![
                action("video_review_approve", "审核通过", gate, None, false),
                action("video_review_reject", "退回重拍", gate, None, true),
            ]
        }
        ROLE_VIDEO_POST => {
            let gate = flag(&["gate_ok"]);
            vec![
                action("video_post_approve", "审核通过", gate, None, false),
                action("video_post_reject", "退回重剪", gate, None, true),
            ]
        }
        ROLE_ART_POST => {
            let gate = flag(&["gate_ok"]);
            vec![
                action("art_post_approve_ops", "运营侧通过", gate, None, true),
                action("art_post_approve_sales", "销售侧通过", gate, None, true),
                action("art_post_reject_ops", "运营侧退回", gate, None, true),
                action("art_post_reject_sales", "销售侧退回", gate, None, true),
            ]
        }
        ROLE_POST_MERGED => {
            // 合并审批：视频后期审核与美工后期审批两套动作同时可用
            let gate = flag(&["gate_ok"]);
            vec![
                action("video_post_approve", "视频审核通过", gate, None, false),
                action("video_post_reject", "视频退回重剪", gate, None, true),
                action("art_post_approve_ops", "美工运营侧通过", gate, None, true),
                action("art_post_approve_sales", "美工销售侧通过", gate, None, true),
                action("art_post_reject_ops", "美工运营侧退回", gate, None, true),
                action("art_post_reject_sales", "美工销售侧退回", gate, None, true),
            ]
        }
        _ => Vec::new(),
    }
}
