//! Tauri 命令层：窗口能访问的唯一数据入口。所有 SQL 与网络探测都留在 Rust，
//! 前端永远不持有数据库口令。
//!
//! 管理员专用命令（日志中心 / 设置 / 工单维护）统一由 `require_admin`
//! 校验一次性会话令牌，令牌只存在 Rust 内存里，窗口刷新即失效。
//!
//! 本文件只留模块声明，各命令按主题分组：
//!
//! - `state`：`AppState`、会话令牌、本机身份反查
//! - `board`：启动载荷、工单列表、只读详情、下拉字典
//! - `shell`：版本闸门、打开目录、任务面板、报表、前端日志、工单反馈
//! - `session`：管理员登录、日志中心、DB 自检
//! - `settings`：角色、部门、用户、通知、功能开关、API Token
//! - `setup`：关键配置页（数据库地址 / 密码 / 管理员密码 / Token）与重启
//! - `update`：自动更新检查与安装
//! - `maintenance`：建单 / 编辑 / 删除 / 路径检查 / 清理 / 素材预览 / 视频扫描
//! - `flow`：办理工单（办理上下文 + 动作执行）

pub mod board;
pub mod database;
pub mod flow;
pub mod gallery;
pub mod maintenance;
pub mod session;
pub mod settings;
pub mod setup;
pub mod shell;
pub mod state;
pub mod update;

#[cfg(test)]
mod tests;

pub use state::AppState;
