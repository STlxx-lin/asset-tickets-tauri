// Dashboard progress labels, ported line by line from
// main_window.calculate_art_status() / calculate_edit_status() (main_window.py:3568-3687).
//
// These two functions are the only source of the 美工进度 / 剪辑进度 columns.
// The branch order below is identical to the Python version: reordering any
// branch changes what the user sees.

use serde::{Deserialize, Serialize};

/// The order fields the rules read.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProgressInput {
    pub id: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub art_status: Option<String>,
    pub art_start_time: Option<String>,
    pub art_end_time: Option<String>,
    pub edit_start_time: Option<String>,
    pub edit_end_time: Option<String>,
}

/// The log fields the rules read.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LogEvidence {
    /// 该日志归属的工单：调用方可预先按它分桶，避免逐单全量扫日志。
    /// 判定仍然只认 `details` 里的 `工单ID=` 标记，此字段不参与匹配。
    #[serde(default)]
    pub order_id: Option<String>,
    #[serde(default)]
    pub action_type: String,
    #[serde(default)]
    pub details: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    /// `YYYY-MM-DD HH:MM:SS`（本地时间）。剪辑链需要「最新一条事件是谁」，
    /// 缺时间戳时退化为按传入顺序取第一条。
    #[serde(default)]
    pub timestamp: Option<String>,
}

fn has_order_mark(details: Option<&String>, order_id: &str) -> bool {
    match details {
        Some(text) => text.contains(&format!("工单ID={order_id}")),
        None => false,
    }
}

fn non_empty(value: Option<&String>) -> bool {
    value.is_some_and(|text| !text.trim().is_empty())
}

/// Art chain progress. Mirrors `calculate_art_status`.
pub fn calculate_art_status(order: &ProgressInput, logs: &[LogEvidence]) -> String {
    let global_status = order.status.trim();

    // 1/2. Terminal states win.
    if global_status == "已上架" {
        return String::from("已上架");
    }
    if global_status == "待上架" {
        return String::from("待上架");
    }

    // The art-only column takes priority over the global status.
    if let Some(art_status) = order.art_status.as_deref().map(str::trim) {
        if !art_status.is_empty() {
            let mapped = match art_status {
                "美工设计中" => "美工设计中",
                "美工待分发" => "美工待分发",
                "美工后期审核中" => "美工待审批",
                "美工后期重新制作" => "美工重新制作",
                "美工已完成" => "美工已完成",
                other => other,
            };
            return mapped.to_string();
        }
    }

    if global_status == "后期已完成" {
        return String::from("美工已完成");
    }
    if global_status == "美工后期审核中" {
        return String::from("美工待审批");
    }
    if global_status == "美工后期重新制作" {
        return String::from("美工重新制作");
    }

    // Log evidence: distributed to ops or sales means the art chain is done.
    let distributed = logs.iter().any(|log| {
        matches!(log.action_type.trim(), "美工分发运营" | "美工分发销售")
            && has_order_mark(log.details.as_ref(), &order.id)
    });
    if distributed {
        return String::from("美工已完成");
    }

    if global_status == "重新拍摄" {
        return String::from("重新拍摄");
    }
    if non_empty(order.art_end_time.as_ref()) {
        return String::from("美工待分发");
    }
    if non_empty(order.art_start_time.as_ref()) {
        return String::from("美工设计中");
    }
    if !matches!(
        global_status,
        "拍摄中" | "视频审核中" | "拍摄完成" | "审核通过"
    ) {
        return String::from("美工待领取");
    }
    String::from("美工未开始")
}

/// 剪辑链进度。
///
/// 与 Python `calculate_edit_status` 的分支顺序一致，只有一处偏差：
/// 「后期审核中」不再用「曾经提交过」判断，而看**最新一条剪辑链事件**。
/// 审核退回同样发生在提交之后，按旧口径被退回的工单会永远停在「后期审核中」，
/// 与审核门禁（`orders::pending_edit_review`）相互矛盾——弹窗说不可审核，
/// 列却写「后期审核中」。改完后两条口径都取同一个「最新事件」。
pub fn calculate_edit_status(order: &ProgressInput, logs: &[LogEvidence]) -> String {
    let global_status = order.status.trim();

    if global_status == "已上架" {
        return String::from("已上架");
    }
    if global_status == "待上架" {
        return String::from("待上架");
    }

    // Edit-chain evidence from the logs.
    let mut approved = false;
    let mut distributed = false;
    // 最新一条「提交 / 退回」事件：决定当前是等审核还是等重新提交。
    let mut latest: Option<(Option<&str>, &str)> = None;
    for log in logs {
        if !has_order_mark(log.details.as_ref(), &order.id) {
            continue;
        }
        let action = log.action_type.trim();
        match action {
            "剪辑分发运营" | "剪辑分发销售" => distributed = true,
            "视频后期审核通过" => approved = true,
            "提交视频后期审核" | "视频后期审核退回" => {
                let stamp = log.timestamp.as_deref();
                let newer = match latest {
                    None => true,
                    // 缺时间戳时保留先到者：调用方查询都按时间倒序返回。
                    Some((known, _)) => match (stamp, known) {
                        (Some(left), Some(right)) => left > right,
                        _ => false,
                    },
                };
                if newer {
                    latest = Some((stamp, action));
                }
            }
            _ => {}
        }
    }
    let submitted = latest.is_some_and(|(_, action)| action == "提交视频后期审核");

    // Completion needs edit-chain evidence, otherwise art completion looks like edit completion.
    if global_status == "后期已完成" && (distributed || approved) {
        return String::from("剪辑已完成");
    }
    if global_status == "后期审核通过" || approved {
        return String::from("后期审完");
    }
    if global_status == "重新拍摄" {
        return String::from("重新拍摄");
    }
    if submitted || global_status == "视频后期审核中" {
        return String::from("后期审核中");
    }
    if global_status == "后期重新剪辑" {
        return String::from("重新剪辑");
    }
    if non_empty(order.edit_start_time.as_ref()) {
        return String::from("剪辑处理中");
    }
    if !matches!(
        global_status,
        "拍摄中" | "视频审核中" | "拍摄完成" | "审核通过"
    ) {
        return String::from("剪辑待领取");
    }
    String::from("剪辑未开始")
}

/// 美工 / 剪辑 6 步进度条中各角色已完成的步骤名列表。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RoleFinishedSteps {
    pub art: Vec<String>,
    pub edit: Vec<String>,
}

/// 计算美工与剪辑 6 步流程中各自已完成的步骤名称（与 Python `calculate_role_finished_steps` 口径一致）。
pub fn calculate_role_finished_steps(
    order: &ProgressInput,
    logs: &[LogEvidence],
) -> RoleFinishedSteps {
    let mut art = Vec::new();
    let mut edit = Vec::new();

    let status = order.status.trim();
    let art_status = order.art_status.as_deref().unwrap_or("").trim();

    let is_post_phase = !matches!(
        status,
        "拍摄中" | "重新拍摄" | "视频审核中" | "拍摄完成" | "审核通过"
    );

    if is_post_phase {
        art.push(String::from("美工待领取"));
        edit.push(String::from("剪辑待领取"));
    }

    if non_empty(order.art_start_time.as_ref()) {
        art.push(String::from("正在设计"));
    }
    if non_empty(order.art_end_time.as_ref()) {
        art.push(String::from("设计完成"));
    }
    if non_empty(order.edit_start_time.as_ref()) {
        edit.push(String::from("正在剪辑"));
    }

    let mut has_art_dist = false;
    let mut has_art_approved = false;
    let mut has_art_ops_collected = false;
    let mut has_art_sales_collected = false;

    let mut has_edit_dist = false;
    let mut has_edit_submit = false;
    let mut has_edit_approved = false;
    let mut has_edit_ops_collected = false;
    let mut has_edit_sales_collected = false;

    for log in logs {
        if !has_order_mark(log.details.as_ref(), &order.id) {
            continue;
        }
        let action = log.action_type.trim();
        let details = log.details.as_deref().unwrap_or("");
        let role = log.role.as_deref().unwrap_or("");

        match action {
            "美工分发运营" | "美工分发销售" => has_art_dist = true,
            "美工后期审批通过" => has_art_approved = true,
            "剪辑分发运营" | "剪辑分发销售" => has_edit_dist = true,
            "提交视频后期审核" => has_edit_submit = true,
            "视频后期审核通过" => has_edit_approved = true,
            _ => {}
        }

        let is_ops = role.contains("运营");
        let is_sales = role.contains("销售");
        if (is_ops || is_sales) && (action.contains("领取") || details.contains("领取")) {
            let is_video_collect = details.contains("02视频");
            if is_ops {
                if is_video_collect {
                    has_edit_ops_collected = true;
                } else {
                    has_art_ops_collected = true;
                }
            }
            if is_sales {
                if is_video_collect {
                    has_edit_sales_collected = true;
                } else {
                    has_art_sales_collected = true;
                }
            }
        }
    }

    if matches!(status, "后期已完成" | "待上架" | "已上架")
        && matches!(art_status, "美工后期审核中" | "美工已完成")
    {
        has_art_dist = true;
    }

    if has_art_dist {
        art.push(String::from("美工分发"));
    }
    if has_edit_dist {
        edit.push(String::from("剪辑分发"));
    }

    if art_status == "美工后期审核中" || status == "美工后期审核中" || has_art_approved {
        art.push(String::from("美工审批"));
    }

    if has_art_ops_collected || has_art_sales_collected || matches!(status, "待上架" | "已上架")
    {
        art.push(String::from("已被领取"));
    }
    if has_edit_ops_collected || has_edit_sales_collected || matches!(status, "待上架" | "已上架")
    {
        edit.push(String::from("已被领取"));
    }

    if status == "视频后期审核中" || has_edit_submit {
        edit.push(String::from("视频审核中"));
    }
    if status == "后期审核通过" || has_edit_approved {
        if !edit.iter().any(|s| s == "视频审核中") {
            edit.push(String::from("视频审核中"));
        }
        edit.push(String::from("后期审完"));
    }

    RoleFinishedSteps { art, edit }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(status: &str) -> ProgressInput {
        ProgressInput {
            id: String::from("2511011200"),
            status: String::from(status),
            ..Default::default()
        }
    }

    fn log(action: &str, details: &str) -> LogEvidence {
        LogEvidence {
            order_id: None,
            action_type: String::from(action),
            details: Some(String::from(details)),
            role: None,
            timestamp: None,
        }
    }

    fn log_at(action: &str, details: &str, timestamp: &str) -> LogEvidence {
        LogEvidence {
            timestamp: Some(String::from(timestamp)),
            ..log(action, details)
        }
    }

    fn log_with_role(role: &str, action: &str, details: &str) -> LogEvidence {
        LogEvidence {
            order_id: None,
            action_type: String::from(action),
            details: Some(String::from(details)),
            role: Some(String::from(role)),
            timestamp: None,
        }
    }

    #[test]
    fn art_follows_global_status_when_no_art_evidence() {
        assert_eq!(calculate_art_status(&order("拍摄中"), &[]), "美工未开始");
        assert_eq!(calculate_art_status(&order("审核通过"), &[]), "美工未开始");
        assert_eq!(calculate_art_status(&order("后期待领取"), &[]), "美工待领取");
        assert_eq!(calculate_art_status(&order("重新拍摄"), &[]), "重新拍摄");
        assert_eq!(calculate_art_status(&order("已上架"), &[]), "已上架");
        assert_eq!(calculate_art_status(&order("待上架"), &[]), "待上架");
    }

    #[test]
    fn art_status_column_wins_over_global_status() {
        let mut item = order("后期处理中");
        item.art_status = Some(String::from("美工后期审核中"));
        assert_eq!(calculate_art_status(&item, &[]), "美工待审批");

        item.art_status = Some(String::from("美工后期重新制作"));
        assert_eq!(calculate_art_status(&item, &[]), "美工重新制作");

        item.art_status = Some(String::from("某个未知状态"));
        assert_eq!(calculate_art_status(&item, &[]), "某个未知状态");

        item.art_status = Some(String::new());
        assert_eq!(calculate_art_status(&item, &[]), "美工待领取");
    }

    #[test]
    fn art_uses_time_fields_when_no_art_status() {
        let mut item = order("后期待领取");
        item.art_start_time = Some(String::from("2026-11-01 10:00:00"));
        assert_eq!(calculate_art_status(&item, &[]), "美工设计中");

        item.art_end_time = Some(String::from("2026-11-01 18:00:00"));
        assert_eq!(calculate_art_status(&item, &[]), "美工待分发");
    }

    #[test]
    fn art_requires_distribute_log_for_its_own_order() {
        let item = order("后期处理中");
        let own = log("美工分发运营", "工单ID=2511011200, 目标路径=x");
        assert_eq!(
            calculate_art_status(&item, std::slice::from_ref(&own)),
            "美工已完成"
        );

        let other = log("美工分发销售", "工单ID=9999999999, 目标路径=x");
        assert_eq!(calculate_art_status(&item, &[other]), "美工待领取");
    }

    #[test]
    fn edit_requires_own_chain_evidence_for_completion() {
        let item = order("后期已完成");
        let art_only = log("美工分发运营", "工单ID=2511011200");
        assert_eq!(calculate_edit_status(&item, &[art_only]), "剪辑待领取");

        let edit_dist = log("剪辑分发销售", "工单ID=2511011200");
        assert_eq!(calculate_edit_status(&item, &[edit_dist]), "剪辑已完成");

        let edit_ok = log("视频后期审核通过", "工单ID=2511011200");
        assert_eq!(
            calculate_edit_status(&item, std::slice::from_ref(&edit_ok)),
            "剪辑已完成"
        );
        assert_eq!(
            calculate_edit_status(&order("后期审核通过"), &[edit_ok]),
            "后期审完"
        );
    }

    #[test]
    fn edit_submit_marks_review_in_progress() {
        let item = order("后期处理中");
        let submit = log("提交视频后期审核", "工单ID=2511011200");
        assert_eq!(calculate_edit_status(&item, &[submit]), "后期审核中");
        assert_eq!(
            calculate_edit_status(&order("视频后期审核中"), &[]),
            "后期审核中"
        );
        assert_eq!(
            calculate_edit_status(&order("后期重新剪辑"), &[]),
            "重新剪辑"
        );
    }

    #[test]
    fn rejected_submission_stops_showing_review_in_progress() {
        let item = order("后期重新剪辑");
        let submit = log_at("提交视频后期审核", "工单ID=2511011200", "2026-11-05 08:00:00");
        let reject = log_at("视频后期审核退回", "工单ID=2511011200", "2026-11-05 10:11:06");
        // 提交过、随后被退回：最新事件是退回 → 不能再显示「后期审核中」
        assert_eq!(calculate_edit_status(&item, &[submit, reject]), "重新剪辑");
        // 退回后又重新提交：最新事件是提交 → 回到「后期审核中」
        let resubmit = log_at("提交视频后期审核", "工单ID=2511011200", "2026-11-05 12:00:00");
        let reject_first = log_at("视频后期审核退回", "工单ID=2511011200", "2026-11-05 10:11:06");
        assert_eq!(
            calculate_edit_status(&order("视频后期审核中"), &[reject_first, resubmit]),
            "后期审核中"
        );
    }

    #[test]
    fn edit_uses_start_time_then_falls_back_to_waiting() {
        let mut item = order("后期待领取");
        item.edit_start_time = Some(String::from("2026-11-02 09:00:00"));
        assert_eq!(calculate_edit_status(&item, &[]), "剪辑处理中");

        let mut item = order("后期待领取");
        item.edit_start_time = Some(String::from("   "));
        assert_eq!(calculate_edit_status(&item, &[]), "剪辑待领取");

        assert_eq!(
            calculate_edit_status(&order("拍摄完成"), &[]),
            "剪辑未开始"
        );
    }

    #[test]
    fn logs_without_details_never_match() {
        let item = order("后期处理中");
        let no_details = LogEvidence {
            order_id: None,
            action_type: String::from("剪辑分发运营"),
            details: None,
            role: None,
            timestamp: None,
        };
        assert_eq!(calculate_edit_status(&item, &[no_details]), "剪辑待领取");
    }

    #[test]
    fn role_finished_steps_none_before_post_phase() {
        let steps = calculate_role_finished_steps(&order("拍摄中"), &[]);
        assert!(steps.art.is_empty());
        assert!(steps.edit.is_empty());

        let steps2 = calculate_role_finished_steps(&order("审核通过"), &[]);
        assert!(steps2.art.is_empty());
        assert!(steps2.edit.is_empty());
    }

    #[test]
    fn role_finished_steps_tracks_art_and_edit_times_and_logs() {
        let mut item = order("后期处理中");
        item.art_start_time = Some(String::from("2026-11-01 10:00:00"));
        item.art_end_time = Some(String::from("2026-11-01 15:00:00"));
        item.edit_start_time = Some(String::from("2026-11-01 11:00:00"));
        let logs = vec![
            log("美工分发运营", "工单ID=2511011200"),
            log("提交视频后期审核", "工单ID=2511011200"),
            log("视频后期审核通过", "工单ID=2511011200"),
        ];
        let steps = calculate_role_finished_steps(&item, &logs);
        assert_eq!(
            steps.art,
            vec!["美工待领取", "正在设计", "设计完成", "美工分发"]
        );
        assert_eq!(
            steps.edit,
            vec!["剪辑待领取", "正在剪辑", "视频审核中", "后期审完"]
        );
    }

    #[test]
    fn role_finished_steps_distinguishes_art_vs_edit_collection() {
        let item = order("后期已完成");
        let logs = vec![
            log_with_role("运营专员", "领取素材", "工单ID=2511011200, 目录=02视频"),
        ];
        let steps = calculate_role_finished_steps(&item, &logs);
        assert!(!steps.art.contains(&String::from("已被领取")));
        assert!(steps.edit.contains(&String::from("已被领取")));
    }

    #[test]
    fn role_finished_steps_marks_art_approval_and_terminal_collection() {
        let mut item = order("已上架");
        item.art_status = Some(String::from("美工已完成"));
        let logs = vec![log("美工后期审批通过", "工单ID=2511011200")];
        let steps = calculate_role_finished_steps(&item, &logs);
        assert!(steps.art.contains(&String::from("美工分发")));
        assert!(steps.art.contains(&String::from("美工审批")));
        assert!(steps.art.contains(&String::from("已被领取")));
        assert!(steps.edit.contains(&String::from("已被领取")));
    }
}
