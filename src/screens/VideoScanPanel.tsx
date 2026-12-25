import { useCallback, useEffect, useMemo, useState } from "react";
import { RiDownload2Line, RiRefreshLine, RiSearchLine } from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { Modal, ModalBody, ModalFooter, ModalHeader } from "@/components/base/modal/modal";
import { toast } from "@/components/base/toast/toast";
import {
  videoScanCached,
  videoScanDetail,
  videoScanExport,
  videoScanOpenFolder,
  videoScanSources,
} from "../lib/api";
import type { ScanDetail, ScanItem, ScanProgress, ScanReport } from "../lib/api";
import type { Text } from "../lib/alias";
import { formatSize } from "../lib/format";

import { cx } from "@/utils/cx";
/**
 * 视频源扫描：只读列出 02视频部 下每个工单目录的待清理文件与占用空间，
 * 并标注 01原始素材 里是否有备份。清理仍走工单上的「清理视频源」（逐单）。
 */
/** 扫描进度条：4 步点亮当前阶段，核对阶段给「已核对 x/y」与百分比。 */
function ScanProgressBar({
  stage,
  checked,
  checkTotal,
}: {
  stage: Extract<ScanProgress, { type: "stage" }> | null;
  checked: number;
  checkTotal: number;
}) {
  const steps: { key: string; label: string }[] = [
    { key: "index", label: "建立原始素材索引" },
    { key: "find", label: "查找源文件目录" },
    { key: "check", label: "逐个核对" },
    { key: "done", label: "完成" },
  ];
  const current = stage?.stage ?? "index";
  const currentIndex = Math.max(0, steps.findIndex((s) => s.key === current));
  const checking = current === "check";
  const percent =
    checking && checkTotal > 0 ? Math.min(100, Math.round((checked / checkTotal) * 100)) : null;
  const seconds = stage ? Math.round(stage.elapsed_ms / 1000) : 0;

  return (
    <div className="flex flex-none flex-col gap-2 rounded-xl border border-separator-border bg-background-secondary-default px-4 py-3">
      <div className="flex flex-wrap items-center gap-2 text-caption-2-regular text-text-secondary">
        {steps.map((step, i) => (
          <span key={step.key} className="flex items-center gap-2">
            <span
              className={cx(
                "inline-flex h-5 items-center gap-1 rounded-full px-2",
                i < currentIndex && "bg-status-lime-background text-status-lime-text",
                i === currentIndex && "bg-accent-500/20 font-medium text-accent-300",
                i > currentIndex && "text-text-tertiary",
              )}
            >
              {i < currentIndex ? "✓" : i + 1}
              <span>{step.label}</span>
            </span>
            {i < steps.length - 1 ? <span className="text-text-tertiary">›</span> : null}
          </span>
        ))}
        <span className="ml-auto tabular-nums text-text-tertiary">已用 {seconds} 秒</span>
      </div>

      <div className="h-1.5 w-full overflow-hidden rounded-full bg-background-tertiary-default">
        {percent == null ? (
          <div className="wms-indeterminate h-full w-1/3 rounded-full bg-accent-500" />
        ) : (
          <div
            className="h-full rounded-full bg-accent-500 transition-[width] duration-200"
            style={{ width: `${percent}%` }}
          />
        )}
      </div>

      <div className="flex items-center gap-2 text-caption-2-regular text-text-secondary">
        <span className="min-w-0 truncate">{stage?.message ?? "正在准备…"}</span>
        {checking && checkTotal > 0 ? (
          <span className="ml-auto shrink-0 tabular-nums text-text-primary">
            已核对 {checked} / {checkTotal}
            {percent != null ? `（${percent}%）` : ""}
          </span>
        ) : null}
      </div>
    </div>
  );
}

/** 双击行弹出的明细：源文件目录里的文件清单 + 备份核对信息 + 打开文件夹。 */
function ScanDetailModal({
  row,
  adminToken,
  onClose,
}: {
  row: ScanItem;
  adminToken: number;
  onClose: () => void;
}) {
  const [detail, setDetail] = useState<ScanDetail | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<Text | null>(null);
  const [notice, setNotice] = useState<Text | null>(null);

  useEffect(() => {
    let alive = true;
    setLoading(true);
    setError(null);
    videoScanDetail(row.path, adminToken)
      .then((data) => {
        if (alive) setDetail(data);
      })
      .catch((err: unknown) => {
        if (alive) setError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (alive) setLoading(false);
      });
    return () => {
      alive = false;
    };
  }, [row.path, adminToken]);

  const open = async (path: Text, kind: "source" | "backup") => {
    setNotice(null);
    try {
      await videoScanOpenFolder(path, kind, adminToken);
    } catch (err) {
      setNotice(`打开失败：${err instanceof Error ? err.message : String(err)}`);
    }
  };

  return (
    <Modal isOpen onOpenChange={(open) => !open && onClose()} size="2xl">
      {() => (
        <>
          <ModalHeader
            title={row.order_folder || "（无目录名）"}
            description={`${row.department} · ${row.order_folder_rel}`}
            closeLabel="关闭"
          />
          <ModalBody className="flex flex-col gap-3">
            {/* 汇总 */}
            <div className="grid grid-cols-3 gap-2">
              <div className="rounded-lg border border-separator-border bg-background-secondary-default px-3 py-2">
                <div className="text-caption-2-regular text-text-secondary">待清理文件</div>
                <div className="font-mono text-body-2-medium text-text-primary">
                  {detail ? detail.non_drp_count : row.non_drp_count}
                </div>
              </div>
              <div className="rounded-lg border border-separator-border bg-background-secondary-default px-3 py-2">
                <div className="text-caption-2-regular text-text-secondary">占用</div>
                <div className="font-mono text-body-2-medium text-text-primary">
                  {formatSize(detail ? detail.size_bytes : row.size_bytes)}
                </div>
              </div>
              <div className="rounded-lg border border-separator-border bg-background-secondary-default px-3 py-2">
                <div className="text-caption-2-regular text-text-secondary">.drp（保留）</div>
                <div className="font-mono text-body-2-medium text-text-primary">
                  {detail ? detail.drp_count : row.drp_count}
                </div>
              </div>
            </div>

            {/* 原始素材核对 */}
            <div className="rounded-lg border border-separator-border bg-background-secondary-default px-3 py-2 text-caption-2-regular">
              <div className="flex items-center gap-2">
                <span className="text-text-secondary">原始素材核对：</span>
                <span
                  className={cx(
                    "rounded px-1.5 py-0.5",
                    row.has_raw_backup
                      ? "bg-status-lime-background text-status-lime-text"
                      : "bg-status-rose-background text-text-error-primary",
                  )}
                >
                  {row.has_raw_backup ? `已归档 · ${row.raw_file_count}` : "无备份"}
                </span>
                <span className="min-w-0 truncate text-text-secondary">{row.raw_status}</span>
              </div>
              <div className="mt-1 break-all text-text-tertiary">源文件目录：{row.path}</div>
              {row.raw_backup_path ? (
                <div className="mt-0.5 break-all text-text-tertiary">备份目录：{row.raw_backup_path}</div>
              ) : null}
            </div>

            {/* 文件清单 */}
            {loading ? (
              <div className="py-8 text-center text-caption-2-regular text-text-secondary">正在读取文件明细…</div>
            ) : error ? (
              <div className="rounded-lg border border-status-rose-text/40 bg-status-rose-background px-3 py-2 text-caption-2-regular text-text-error-primary">
                {error}
              </div>
            ) : detail ? (
              <div className="max-h-[42vh] overflow-auto rounded-lg border border-separator-border">
                <table className="w-full table-fixed border-collapse text-caption-1-regular">
                  <thead className="sticky top-0 bg-background-secondary-default">
                    <tr className="text-left text-caption-2-semibold text-text-secondary">
                      <th className="px-3 py-1.5 font-medium">文件</th>
                      <th className="w-[120px] px-3 py-1.5 text-right font-medium">大小</th>
                      <th className="w-[76px] px-3 py-1.5 text-right font-medium">类型</th>
                    </tr>
                  </thead>
                  <tbody>
                    {detail.files.map((file) => (
                      <tr key={file.rel} className="border-t border-separator-border">
                        <td className="truncate px-3 py-1 text-text-primary" title={file.rel}>
                          {file.rel}
                        </td>
                        <td className="px-3 py-1 text-right font-mono text-text-secondary">
                          {formatSize(file.size)}
                        </td>
                        <td className="px-3 py-1 text-right">
                          {file.is_drp ? (
                            <span className="rounded bg-background-tertiary-default px-1.5 py-0.5 text-caption-2-regular text-text-tertiary">
                              .drp
                            </span>
                          ) : (
                            <span className="text-caption-2-regular text-text-tertiary">素材</span>
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
                {detail.files_truncated ? (
                  <div className="border-t border-separator-border px-3 py-1.5 text-caption-2-regular text-text-tertiary">
                    共 {detail.files_total} 个文件，只列出占用最大的 {detail.files.length} 个；完整清单请打开文件夹查看。
                  </div>
                ) : null}
              </div>
            ) : null}

            {notice ? (
              <div className="rounded-lg border border-status-rose-text/40 bg-status-rose-background px-3 py-2 text-caption-2-regular text-text-error-primary">
                {notice}
              </div>
            ) : null}
          </ModalBody>
          <ModalFooter>
            <Button variant="secondary" size="small" onClick={() => void open(row.path, "source")}>
              打开源文件夹
            </Button>
            {row.raw_backup_path ? (
              <Button
                variant="secondary"
                size="small"
                onClick={() => void open(row.raw_backup_path, "backup")}
              >
                打开备份文件夹
              </Button>
            ) : null}
            <span className="flex-1" />
            <Button variant="primary" size="small" onClick={onClose}>
              关闭
            </Button>
          </ModalFooter>
        </>
      )}
    </Modal>
  );
}

export function VideoScanPanel({ adminToken }: { adminToken: number }) {
  const [report, setReport] = useState<ScanReport | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<Text | null>(null);
  const [keyword, setKeyword] = useState("");
  const [onlyNoBackup, setOnlyNoBackup] = useState(false);
  const [busy, setBusy] = useState(false);
  /** 后端推来的阶段进度；null 表示没在扫描。 */
  const [stage, setStage] = useState<Extract<ScanProgress, { type: "stage" }> | null>(null);
  /** 核对阶段：已核对 / 总数。 */
  const [checked, setChecked] = useState(0);
  const [checkTotal, setCheckTotal] = useState(0);
  /** 当前显示的是哪次扫描的结果（缓存时间戳）；刚扫完时为 null。 */
  const [cacheAt, setCacheAt] = useState<Text | null>(null);
  /** 双击行打开的详情（null = 没打开）。 */
  const [detailRow, setDetailRow] = useState<ScanItem | null>(null);

  /**
   * 进页面先读缓存直接显示，**只有点「重新扫描」才真的重扫素材盘**。
   * 扫描要遍历整棵素材盘（几分钟），每次进页面都重扫既慢又没必要。
   */
  const load = useCallback(async (options?: { force?: boolean }) => {
    if (!options?.force) {
      try {
        const cached = await videoScanCached();
        if (cached) {
          setReport(cached.report);
          setCacheAt(cached.scanned_at);
          setLoading(false);
          setError(null);
          return;
        }
      } catch {
        // 读不到缓存就按「没扫过」处理，下面正常扫一次
      }
    }
    setLoading(true);
    setError(null);
    setStage(null);
    setChecked(0);
    setCheckTotal(0);
    setCacheAt(null);
    setReport(null);
    try {
      const data = await videoScanSources(adminToken, (event) => {
        if (event.type === "stage") {
          setStage(event);
          if (event.stage === "check") setCheckTotal(event.total);
          return;
        }
        // item：核对完一条就上屏，统计卡同步累加
        setChecked(event.done);
        setCheckTotal(event.total);
        setReport((prev) => {
          const base: ScanReport = prev ?? {
            root: "",
            items: [],
            no_backup_count: 0,
            total_files: 0,
            total_bytes: 0,
            skipped: [],
          };
          if (base.items.some((i) => i.path === event.item.path)) return base;
          return {
            ...base,
            items: [...base.items, event.item],
            no_backup_count: base.no_backup_count + (event.item.has_raw_backup ? 0 : 1),
            total_files: base.total_files + event.item.non_drp_count,
            total_bytes: base.total_bytes + event.item.size_bytes,
          };
        });
      });
      setReport(data);
      setCacheAt(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
      setStage(null);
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
            onClick={() => void load({ force: true })}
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

      {/* 缓存提示：显示的是哪次扫描的结果，点「重新扫描」才会更新 */}
      {cacheAt && !loading ? (
        <div className="rounded-lg border border-separator-border bg-background-secondary-default px-3 py-2 text-caption-2-regular text-text-secondary">
          当前显示的是 <bdi className="font-mono">{cacheAt}</bdi> 的扫描结果（缓存）。
          需要最新数据请点右上角「重新扫描」。
        </div>
      ) : null}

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

      {/* 扫描进度：4 步点亮当前阶段，核对阶段给确定百分比与已核对数量 */}
      {loading ? (
        <ScanProgressBar stage={stage} checked={checked} checkTotal={checkTotal} />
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
                  {loading ? stage?.message ?? "正在扫描 02视频部…" : "没有匹配的目录"}
                </td>
              </tr>
            ) : null}
            {rows.map((item) => (
              <tr
                key={item.path}
                className="cursor-pointer border-t border-separator-border transition-colors hover:bg-background-secondary-hover"
                title={`${item.path}\n${item.raw_status}\n双击查看明细`}
                onDoubleClick={() => setDetailRow(item)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") setDetailRow(item);
                }}
                tabIndex={0}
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
        <span>本页只读扫描，不会删除任何文件；双击行查看明细；清理请在工单上用「清理视频源」逐单执行</span>
      </div>
      {detailRow ? (
        <ScanDetailModal row={detailRow} adminToken={adminToken} onClose={() => setDetailRow(null)} />
      ) : null}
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
