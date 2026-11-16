import { useCallback, useEffect, useMemo, useState } from "react";
import { RiDownload2Line, RiRefreshLine, RiSearchLine } from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { toast } from "@/components/base/toast/toast";
import { videoScanExport, videoScanSources } from "../lib/api";
import type { ScanReport } from "../lib/api";
import type { Text } from "../lib/alias";
import { formatSize } from "../lib/format";

import { cx } from "@/utils/cx";
/**
 * 视频源扫描：只读列出 02视频部 下每个工单目录的待清理文件与占用空间，
 * 并标注 01原始素材 里是否有备份。清理仍走工单上的「清理视频源」（逐单）。
 */
export function VideoScanPanel({ adminToken }: { adminToken: number }) {
  const [report, setReport] = useState<ScanReport | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<Text | null>(null);
  const [keyword, setKeyword] = useState("");
  const [onlyNoBackup, setOnlyNoBackup] = useState(false);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setReport(await videoScanSources(adminToken));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, [adminToken]);

  useEffect(() => {
    load();
  }, [load]);

  const rows = useMemo(() => {
    const items = report?.items ?? [];
    const kw = keyword.trim().toLowerCase();
    return items.filter((item) => {
      if (onlyNoBackup && item.has_raw_backup) return false;
      if (!kw) return true;
      return (
        item.order_folder.toLowerCase().includes(kw) ||
        item.department.toLowerCase().includes(kw) ||
        item.path.toLowerCase().includes(kw)
      );
    });
  }, [report, keyword, onlyNoBackup]);

  const exportAs = async (format: "csv" | "txt") => {
    if (busy) return;
    setBusy(true);
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const picked = await open({ directory: true, multiple: false, title: "选择导出目录" });
      if (typeof picked !== "string" || !picked) return;
      const result = await videoScanExport(adminToken, format, picked);
      toast.success(`已导出 ${result.rows} 条`, { description: result.path });
    } catch (err) {
      toast.error("导出失败", {
        description: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setBusy(false);
    }
  };

  const noBackup = report?.no_backup_count ?? 0;

  return (
    <div className="flex h-full min-h-0 flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2 rounded-xl border border-separator-border bg-background-primary-default px-3 py-2.5">
        <div className="flex w-[240px] items-center gap-2 rounded-lg border border-separator-border bg-background-tertiary-default px-2.5 py-1.5">
          <RiSearchLine className="size-3.5 shrink-0 text-text-tertiary" />
          <input
            aria-label="搜索目录"
            className="min-w-0 flex-1 bg-transparent text-caption-1-regular text-text-primary outline-none placeholder:text-text-tertiary tracking-normal leading-normal"
            placeholder="搜索产线 / 工单目录 / 路径"
            value={keyword}
            onChange={(event) => setKeyword(event.target.value)}
          />
        </div>

        <label className="flex cursor-pointer items-center gap-1.5 text-caption-1-regular text-text-secondary tracking-normal leading-normal">
          <input
            type="checkbox"
            className="size-3.5 accent-accent-500"
            checked={onlyNoBackup}
            onChange={(event) => setOnlyNoBackup(event.target.checked)}
          />
          仅显示无备份
        </label>

        <div className="ml-auto flex items-center gap-2">
          <Button
            size="small"
            variant="secondary"
            leadingIcon={RiRefreshLine}
            disabled={loading}
            onClick={load}
          >
            {loading ? "扫描中…" : "重新扫描"}
          </Button>
          <Button
            size="small"
            variant="secondary"
            leadingIcon={RiDownload2Line}
            disabled={busy || !report?.items.length}
            onClick={() => exportAs("csv")}
          >
            导出 CSV
          </Button>
          <Button
            size="small"
            variant="secondary"
            disabled={busy || !report?.items.length}
            onClick={() => exportAs("txt")}
          >
            导出 TXT
          </Button>
        </div>
      </div>

      <div className="grid grid-cols-4 gap-3">
        <Metric label="扫描到目录" value={String(report?.items.length ?? 0)} />
        <Metric
          label="无原始备份"
          value={String(noBackup)}
          tone={noBackup > 0 ? "warn" : "ok"}
        />
        <Metric label="待清理文件" value={String(report?.total_files ?? 0)} />
        <Metric label="可释放空间" value={formatSize(report?.total_bytes ?? 0)} />
      </div>

      {error ? (
        <div className="rounded-lg border border-status-rose-text/40 bg-status-rose-background px-3 py-2 text-xs text-text-error-primary">
          {error}
        </div>
      ) : null}

      {report?.skipped.length ? (
        <div className="rounded-lg border border-status-orange-text/35 bg-status-yellow-background px-3 py-2 text-caption-1-regular leading-relaxed text-status-yellow-text tracking-normal">
          无法访问：{report.skipped.join("；")}
        </div>
      ) : null}

      <div className="min-h-0 flex-1 overflow-auto rounded-xl border border-separator-border bg-background-primary-default">
        <table className="w-full min-w-[880px] table-fixed border-collapse text-caption-1-regular [&_td]:overflow-hidden tracking-normal leading-normal">
          <colgroup>
            <col className="w-[112px]" />
            <col />
            <col className="w-[176px]" />
            <col className="w-[84px]" />
            <col className="w-[84px]" />
            <col className="w-[64px]" />
          </colgroup>
          <thead className="sticky top-0 z-10 bg-background-secondary-default">
            <tr className="text-left text-caption-2-semibold text-text-secondary tracking-normal leading-normal">
              <th className="px-3 py-2 font-medium">产线</th>
              <th className="px-3 py-2 font-medium">工单目录</th>
              <th className="px-3 py-2 font-medium">原始素材核对</th>
              <th className="px-3 py-2 text-right font-medium">待清理</th>
              <th className="px-3 py-2 text-right font-medium">占用</th>
              <th className="px-3 py-2 text-right font-medium">.drp</th>
            </tr>
          </thead>
          <tbody>
            {rows.length === 0 ? (
              <tr>
                <td colSpan={6} className="px-4 py-10 text-center text-xs text-text-secondary">
                  {loading ? "正在扫描 02视频部…（首次扫描可能较慢）" : "没有匹配的目录"}
                </td>
              </tr>
            ) : null}
            {rows.map((item) => (
              <tr
                key={item.path}
                className="border-t border-separator-border transition-colors hover:bg-background-secondary-hover"
                title={`${item.path}\n${item.raw_status}`}
              >
                <td className="truncate px-3 py-1.5 text-text-secondary">{item.department}</td>
                <td className="truncate px-3 py-1.5 text-text-primary">{item.order_folder}</td>
                <td className="px-3 py-1.5">
                  <span
                    className={cx("rounded px-1.5 py-0.5 text-caption-2-regular  leading-normal tracking-normal", item.has_raw_backup
                        ? "bg-status-lime-background text-status-lime-text"
                        : "bg-status-rose-background text-text-error-primary")}
                    title={item.raw_status}
                  >
                    {item.has_raw_backup ? `已归档 · ${item.raw_file_count}` : "无备份"}
                  </span>
                </td>
                <td className="px-3 py-1.5 text-right font-mono text-text-secondary">
                  {item.non_drp_count}
                </td>
                <td className="px-3 py-1.5 text-right font-mono text-text-secondary">
                  {formatSize(item.size_bytes)}
                </td>
                <td className="px-3 py-1.5 text-right font-mono text-text-secondary">
                  {item.drp_count}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      <div className="flex items-center justify-between rounded-lg bg-background-secondary-default px-3 py-2 text-caption-2-regular text-text-secondary tracking-normal leading-normal">
        <span>
          显示 {rows.length} / {report?.items.length ?? 0} 条 · 扫描根目录 {report?.root ?? "--"}
        </span>
        <span>本页只读扫描，不会删除任何文件；清理请在工单上用「清理视频源」逐单执行</span>
      </div>
    </div>
  );
}

function Metric({
  label,
  value,
  tone = "plain",
}: {
  label: Text;
  value: Text;
  tone?: "plain" | "warn" | "ok";
}) {
  const color =
    tone === "warn" ? "text-text-error-primary" : tone === "ok" ? "text-status-lime-text" : "text-accent-500";
  return (
    <div className="rounded-xl border border-separator-border bg-background-primary-default px-3.5 py-2.5">
      <div className="text-caption-2-regular text-text-secondary tracking-normal leading-normal">{label}</div>
      <div className={cx("mt-0.5 font-mono text-lg font-semibold tabular-nums ", color)}>{value}</div>
    </div>
  );
}
