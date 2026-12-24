//! NAS 读写策略。
//!
//! 默认**放开写操作**；需要只读时设置环境变量 `WMS_NAS_READONLY=1` 重新启动即可。
//! 只读模式下命令层在执行任何会写共享盘的动作前调用 [`ensure_writable`]，
//! 被拒绝时直接返回可读原因，前端不再展示会导致失败的按钮。

use std::sync::atomic::{AtomicBool, Ordering};

/// 是否处于"共享盘只读"模式。默认 `false`（可写）。
static READ_ONLY: AtomicBool = AtomicBool::new(false);

/// 从环境变量初始化：默认可写；`WMS_NAS_READONLY=1/true/yes` 时切到只读。
pub fn install() {
    let read_only = std::env::var("WMS_NAS_READONLY")
        .map(|value| {
            let value = value.trim();
            value == "1" || value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("yes")
        })
        .unwrap_or(false);
    READ_ONLY.store(read_only, Ordering::SeqCst);
    if read_only {
        log::info!("NAS 只读模式已启用：所有素材搬运、删除、清理动作都会被拒绝");
    } else {
        log::warn!("NAS 可写模式已启用：程序会对素材盘执行创建、移动与删除操作");
    }
}

pub fn is_read_only() -> bool {
    READ_ONLY.load(Ordering::SeqCst)
}

/// 供命令层调用：只读模式下返回错误，阻止任何写盘动作。
pub fn ensure_writable(action: &str) -> Result<(), String> {
    if is_read_only() {
        Err(format!(
            "当前为「NAS 只读模式」，{action} 已被拒绝。\n如需放开写操作，请取消环境变量 WMS_NAS_READONLY（或设为 0）后重启程序。"
        ))
    } else {
        Ok(())
    }
}

/// 办理动作里哪些**不碰素材盘**：只写状态/日志/通知。
/// 其余动作（领取、分发、上传、选成品、提交审核、三个退回）都会移动或复制文件，只读模式下必须拒绝。
pub fn is_read_only_action(action: &str) -> bool {
    matches!(
        action,
        // 运营"添加产品信息并上架"只改状态与日志，不碰素材盘
        "ops_add_product"
            // 视频审核"通过"只改状态；"退回"要移动文件，故不在此列
            | "video_review_approve"
            // 视频后期审核"通过"同样只改状态
            | "video_post_approve"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_writable_and_read_only_blocks_writes_when_enabled() {
        READ_ONLY.store(true, Ordering::SeqCst);
        assert!(is_read_only());
        let err = ensure_writable("移动素材").unwrap_err();
        assert!(err.contains("只读模式"));
        assert!(err.contains("WMS_NAS_READONLY"));
    }

    #[test]
    fn writable_mode_allows_writes() {
        READ_ONLY.store(false, Ordering::SeqCst);
        assert!(ensure_writable("移动素材").is_ok());
    }

    #[test]
    fn only_state_only_actions_pass_in_read_only_mode() {
        READ_ONLY.store(true, Ordering::SeqCst);
        // 纯状态动作放行
        for action in ["ops_add_product", "video_review_approve", "video_post_approve"] {
            assert!(is_read_only_action(action), "{action} 应放行");
        }
        // 一切搬运 / 退回动作必须被拦
        for action in [
            "photo_upload",
            "photo_distribute_image",
            "photo_distribute_video",
            "ops_claim",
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
            "video_review_reject",
            "video_post_reject",
            "art_post_approve_ops",
            "art_post_approve_sales",
            "art_post_reject_ops",
            "art_post_reject_sales",
        ] {
            assert!(!is_read_only_action(action), "{action} 应被只读模式拦截");
        }
    }
}
