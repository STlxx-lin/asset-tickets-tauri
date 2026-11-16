//! 文件任务面板：记录一次办理的搬运过程，并按进度向前端发事件。
//!
//! 设计取舍：办理动作仍然「同步完成才返回」——文件搬完、状态与日志写进去之后，
//! 界面才拿到结果。任务面板**额外**提供过程可见性（进行中 / 进度 / 结果），
//! 不改变原有的事务顺序，因此不会出现"任务显示完成但状态没写"的错位。

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter};

/// 前端监听的事件名。
pub const EVENT: &str = "wms://file-task";

/// 任务列表上限。
const MAX_TASKS: usize = 60;

/// 单个任务的公开状态。
#[derive(Debug, Clone, Serialize)]
pub struct FileTask {
    pub id: u64,
    pub name: String,
    /// 进行中 / 已完成 / 失败
    pub state: String,
    pub done: usize,
    pub total: usize,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug)]
struct Inner {
    next_id: u64,
    tasks: Vec<FileTask>,
}

static STATE: Mutex<Option<Inner>> = Mutex::new(None);
static ACTIVE: Mutex<Option<u64>> = Mutex::new(None);

fn with_state<R>(f: impl FnOnce(&mut Inner) -> R) -> R {
    let mut guard = STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let inner = guard.get_or_insert_with(|| Inner {
        next_id: 1,
        tasks: Vec::new(),
    });
    f(inner)
}

fn now_text() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

fn snapshot() -> Vec<FileTask> {
    with_state(|inner| inner.tasks.clone())
}

/// 进程级事件发送器：由窗口建立后注入，避免在全局静态里持有 `AppHandle`。
/// 事件发送器类型别名，避免静态声明里出现过长的泛型。
type Sink = Box<dyn Fn(Vec<FileTask>) + Send + Sync>;

static SINK: Mutex<Option<Sink>> = Mutex::new(None);

/// 注入事件发送器（lib.rs setup 阶段调用一次）。
pub fn bind_sink(sink: impl Fn(Vec<FileTask>) + Send + Sync + 'static) {
    let mut guard = SINK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *guard = Some(Box::new(sink));
}

fn emit(app: Option<&AppHandle>) {
    if let Some(app) = app {
        let _ = app.emit(EVENT, snapshot());
        return;
    }
    let guard = SINK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(sink) = guard.as_ref() {
        sink(snapshot());
    }
}

/// 开始一个任务，返回任务 id。
pub fn begin(name: &str, total: usize) -> u64 {
    let id = with_state(|inner| {
        let id = inner.next_id;
        inner.next_id += 1;
        inner.tasks.push(FileTask {
            id,
            name: name.to_string(),
            state: String::from("进行中"),
            done: 0,
            total,
            started_at: now_text(),
            finished_at: None,
            message: None,
        });
        while inner.tasks.len() > MAX_TASKS {
            inner.tasks.remove(0);
        }
        id
    });
    let mut active = ACTIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *active = Some(id);
    drop(active);
    emit(None);
    id
}


/// 结束任务。
pub fn finish(id: u64, ok: bool, message: &str, app: Option<&AppHandle>) {
    with_state(|inner| {
        if let Some(task) = inner.tasks.iter_mut().find(|each| each.id == id) {
            task.state = if ok {
                String::from("已完成")
            } else {
                String::from("失败")
            };
            task.finished_at = Some(now_text());
            task.message = Some(message.to_string());
            if task.total == 0 {
                task.total = task.done;
            }
        }
    });
    {
        let mut active = ACTIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if *active == Some(id) {
            *active = None;
        }
    }
    emit(app);
}

/// 读取当前任务列表（面板打开时拉一次）。
pub fn list() -> Vec<FileTask> {
    snapshot()
}

/// 整个办理动作包成一个任务：开始时推一条「进行中」，结束后按结果收尾。
/// `body` 返回 `(返回值, 是否成功, 说明文字)`。
#[cfg_attr(not(test), allow(dead_code))]
pub fn run_named<R>(
    app: Option<&AppHandle>,
    name: &str,
    total: usize,
    body: impl FnOnce() -> (R, bool, &'static str),
) -> R {
    let id = begin(name, total);
    emit(app);
    let (value, ok, message) = body();
    finish(id, ok, message, app);
    value
}

/// 搬运进度回写：只写「当前任务」，没有任务在跑时什么都不做。
pub fn report_progress(done: usize, total: usize) {
    let active = *ACTIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(id) = active {
        with_state(|inner| {
            if let Some(task) = inner.tasks.iter_mut().find(|each| each.id == id) {
                task.done = done;
                task.total = total;
            }
        });
    }
}

#[cfg(test)]
/// 测试互斥：任务状态是进程级全局，并行执行会互相覆盖。
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
fn reset() {
    with_state(|inner| {
        inner.tasks.clear();
    });
    *ACTIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_records_progress_and_result() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset();
        let id = begin("上传素材 - 工单 1001", 3);
        finish(id, true, "复制 3 个", None);
        let tasks = list();
        let task = tasks.iter().find(|each| each.id == id).expect("task");
        assert_eq!(task.state, "已完成");
        assert_eq!(task.total, 3);
        assert_eq!(task.message.as_deref(), Some("复制 3 个"));
        assert!(task.finished_at.is_some());
    }

    #[test]
    fn failure_state_is_kept() {
        let _guard = TEST_LOCK.lock().unwrap();
        let id = begin("移动素材", 0);
        finish(id, false, "权限不足", None);
        let all = list();
        let task = all
            .iter()
            .find(|each| each.id == id)
            .unwrap_or_else(|| panic!("任务 {id} 不在列表里：{:?}", all.iter().map(|each| (each.id, &each.name)).collect::<Vec<_>>()));
        assert_eq!(task.state, "失败");
        assert_eq!(task.total, task.done);
    }

    // 注意：含 begin() 的测试不能调用 reset()，否则会清掉并行执行的其它测试的 ACTIVE 任务，
    // 造成 report_progress 写错任务（曾出现 failure_state_is_kept 偶发失败）。
    #[test]
    fn task_list_is_capped() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset();
        for index in 0..(MAX_TASKS + 10) {
            begin(&format!("任务 {index}"), 1);
        }
        assert_eq!(list().len(), MAX_TASKS);
        assert!(list().last().unwrap().name.contains("任务"));
    }

    #[test]
    fn global_progress_goes_to_the_active_task_only() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset();
        report_progress(1, 1);
        assert!(list().is_empty(), "没有任务时不应创建任务");

        let id = begin("搬运", 2);
        report_progress(2, 2);
        let task = list().into_iter().find(|each| each.id == id).unwrap();
        assert_eq!(task.done, 2);
        finish(id, true, "ok", None);
        report_progress(1, 1);
        let task = list().into_iter().find(|each| each.id == id).unwrap();
        assert_eq!(task.done, 2);
    }

    #[test]
    fn run_named_wraps_result_and_message() {
        let _guard = TEST_LOCK.lock().unwrap();
        let value = run_named(None, "包装任务", 1, || (42, false, "搬运失败"));
        assert_eq!(value, 42);
        let task = list().into_iter().last().unwrap();
        assert_eq!(task.state, "失败");
        assert_eq!(task.message.as_deref(), Some("搬运失败"));
    }
}
