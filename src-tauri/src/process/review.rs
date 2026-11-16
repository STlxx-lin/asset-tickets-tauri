//! 审核类办理：视频审核 / 视频后期审核 / 美工后期审批。
//!
//! 从 `process.rs` 拆出（T18 拆分前该文件 1472 行、含 9 套角色流程），T20 再按阶段
//! 拆成三个子模块。这三个阶段共享「门禁 → 状态写库 → 外部同步失败回滚 → 写日志 →
//! 发通知」的同一骨架，且与摄影 / 美工 / 剪辑的前段流程没有交叉，独立成子模块
//! 便于对照 Python 版 `src/ui/process_dialogs/` 的审批对话框逐条核对。
//!
//! 行为、错误文案、判定顺序与拆分前完全一致（仅移动代码位置）。

// 写死相对 `src/process/` 的路径：本文件若被 `#[path]` 形态 include，裸 `mod` 会解析到别处。
#[path = "review/video.rs"]
mod video;
#[path = "review/video_post.rs"]
mod video_post;
#[path = "review/art_post.rs"]
mod art_post;

pub use art_post::{art_post_approve, art_post_reject, art_post_review_context};
// 只有 `process.rs` 的单测在调用它，非测试构建里必然「未使用」。
#[allow(unused_imports)]
pub(crate) use art_post::other_label;
pub use video::{video_review_approve, video_review_context, video_review_reject};
pub use video_post::{video_post_approve, video_post_reject, video_post_review_context};
