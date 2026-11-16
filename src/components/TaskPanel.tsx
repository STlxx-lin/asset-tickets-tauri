import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { RiRefreshLine } from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { fileTasks } from "../lib/api";
import type { FileTask } from "../lib/api";
import type { Text } from "../lib/alias";

/** 命令或事件返回的值必须是数组；任何异常形态都退化为空列表（面板不应影响主界面）。 */
function asTaskList(value: unknown): FileTask[] {
  if (!Array.isArray(value)) return [];
  return value.filter((each): each is FileTask => {
    if (!each || typeof each !== "object") return false;
    const row = each as Partial<FileTask>;
    return typeof row.id === "number" && typeof row.name === "string" && typeof row.state === "string";
  });
}

/** 与 Rust 侧 `tasks::EVENT` 保持一致。 */
const EVENT = "wms://file-task";

/**
 * 文件任务面板（仪表盘右栏）。
 *
 * 办理动作仍是同步的：文件搬完、状态写入后弹窗才返回。这里展示的是搬运过程，
 * 由 Rust 在开始 / 进度 / 结束时推送事件；没有 Tauri 环境时退化为一次性拉取。
 */
export function TaskPanel({ isTauri }: { isTauri: boolean }) {
  const [tasks, setTasks] = useState<FileTask[]>([]);
  const [loading, setLoading] = useState(false);

  const load = useCallback(async () => {
    if (!isTauri) return;
    setLoading(true);
    try {
      setTasks(asTaskList(await fileTasks()));
    } catch {
      // 面板是辅助信息，失败不打扰用户
    } finally {
      setLoading(false);
    }
  }, [isTauri]);

  useEffect(() => {
    void load();
    if (!isTauri) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    listen<FileTask[]>(EVENT, (event) => {
      // 事件负载也做一次校验：结构异常时保留上一次的列表，不让渲染崩掉
      if (!disposed) setTasks(asTaskList(event.payload));
    })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {
        // 事件订阅失败时保留手动刷新
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [isTauri, load]);

  const active = tasks.filter((each) => each.state === "进行中");
  const finished = tasks.filter((each) => each.state !== "进行中").slice(-12).reverse();

  return (
    <section className="flex min-h-0 flex-col rounded-xl border border-separator-border bg-background-primary-default">
      <div className="flex flex-none items-center justify-between border-b border-separator-border px-3 py-2">
        <span className="text-xs font-semibold text-text-secondary">文件任务</span>
        <Button
          size="small"
          variant="ghost"
          className="size-6 p-0"
          aria-label="刷新任务"
          onClick={() => void load()}
          disabled={loading || !isTauri}
        >
          <RiRefreshLine className="size-3.5" />
        </Button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto p-2">
        {!isTauri ? <Empty text="浏览器预览模式，任务面板不可用" /> : null}
        {isTauri && tasks.length === 0 ? <Empty text="暂无文件任务。办理工单时的素材搬运会显示在这里。" /> : null}
        {active.map((task) => (
          <TaskRow key={task.id} task={task} />
        ))}
        {finished.map((task) => (
          <TaskRow key={task.id} task={task} />
        ))}
      </div>
    </section>
  );
}

function Empty({ text }: { text: Text }) {
  return <div className="px-2 py-6 text-center text-caption-2-regular leading-relaxed text-text-secondary tracking-normal">{text}</div>;
}

function TaskRow({ task }: { task: FileTask }) {
  const percent = task.total > 0 ? Math.min(100, Math.round((task.done / task.total) * 100)) : task.state === "进行中" ? 0 : 100;
  const tone: Text =
    task.state === "失败" ? "text-text-error-primary" : task.state === "进行中" ? "text-accent-500" : "text-status-lime-text";
  return (
    <div className="mb-1.5 rounded-lg border border-separator-border bg-background-tertiary-default/40 px-2 py-1.5">
      <div className="flex items-center justify-between gap-2">
        <span className="truncate text-caption-2-regular text-text-primary tracking-normal leading-normal" title={task.name}>
          {task.name}
        </span>
        <span className={`shrink-0 text-caption-2-semibold ${tone} leading-normal tracking-normal`}>{task.state}</span>
      </div>
      <div className="mt-1 h-1 overflow-hidden rounded-full bg-background-tertiary-default">
        <div
          className={`h-full transition-all duration-300 ${
            task.state === "失败" ? "bg-text-error-primary" : task.state === "进行中" ? "bg-accent-500" : "bg-status-lime-text"
          }`}
          style={{ width: `${percent}%` }}
        />
      </div>
      <div className="mt-0.5 flex items-center justify-between text-caption-2-regular text-text-secondary tracking-normal leading-normal">
        <span className="truncate" title={task.message ?? undefined}>
          {task.message ?? `${task.done}/${task.total}`}
        </span>
        <span className="shrink-0 font-mono">
          {task.started_at}
          {task.finished_at ? ` → ${task.finished_at}` : ""}
        </span>
      </div>
    </div>
  );
}
