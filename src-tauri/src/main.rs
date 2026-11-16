// Windows 下 release 构建隐藏控制台窗口；debug 保留日志输出。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    workorder_desktop_lib::run();
}
