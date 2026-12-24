import type { Text } from "./alias";

/**
 * 日志时间戳只保留 `MM-DD HH:MM:SS`。
 * 后端返回的是 `YYYY-MM-DD HH:MM:SS`；解析不出来时原样返回，避免把信息吞掉。
 */
export function shortTs(ts: Text | null): Text {
  if (!ts) return "--";
  const m = ts.match(/^\d{4}-(\d{2})-(\d{2})[ T](\d{2}:\d{2}:\d{2})/);
  return m ? `${m[1]}-${m[2]} ${m[3]}` : ts;
}

/** 字节数显示：与后端 `format_size` 同一口径。 */
export function formatSize(bytes: number): Text {
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return unit === 0 ? `${bytes} B` : `${value.toFixed(1)} ${units[unit]}`;
}

/** 从日志记录的 `order_id` 字段或 `details`（如 `工单ID=MO-xxxx`）提取工单号。 */
export function extractOrderIdFromLog(log: {
  order_id?: string | null;
  details?: string | null;
}): Text | null {
  const direct = (log.order_id ?? "").trim();
  if (direct) return direct;
  const details = log.details ?? "";
  const m = details.match(/工单(?:ID)?[=：:]\s*([A-Za-z0-9_-]+)/);
  return m ? m[1] : null;
}

/**
 * 更新进度文案：测速阶段显示「正在测速 x/y」，下载阶段显示百分比、已下/总大小、速度与节点。
 * 测速阶段也走这个函数，保证用户一按下按钮立刻能看到反馈，不再只有一句死的 0%。
 */
export function updateProgressText(
  progress: {
    stage: string;
    downloaded: number;
    total: number | null;
    speed_bps: number;
    node: string;
    bench_done: number;
    bench_total: number;
  } | null,
  percent: number | null,
): Text {
  if (!progress) return "正在测速节点…";
  if (progress.stage === "bench") {
    const count = progress.bench_total > 0
      ? ` ${progress.bench_done}/${progress.bench_total}`
      : "…";
    return `正在测速加速节点${count}，挑最快的下载`;
  }
  const size =
    progress.total != null
      ? `${formatSize(progress.downloaded)} / ${formatSize(progress.total)}`
      : formatSize(progress.downloaded);
  const speed = progress.speed_bps > 0 ? `${formatSize(progress.speed_bps)}/s` : "";
  const pct = percent == null ? "" : `${percent}% · `;
  const parts = [size, speed, `节点：${progress.node}`].filter(Boolean);
  return `正在下载 ${pct}${parts.join(" · ")}`;
}
