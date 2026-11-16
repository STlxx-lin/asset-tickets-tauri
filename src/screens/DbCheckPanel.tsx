import { useCallback, useEffect, useMemo, useState } from "react";
import { RiAlertLine, RiCheckboxCircleLine, RiErrorWarningLine, RiRefreshLine, RiDatabase2Line, RiToolsLine } from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { toast } from "@/components/base/toast/toast";
import { cx } from "@/utils/cx";
import type { Text } from "../lib/alias";
import { dbCheck, dbFix } from "../lib/api";
import type { DbCheckItem, DbCheckReport } from "../lib/types";

const LEVEL_STYLE: Record<
  DbCheckItem["level"],
  { text: string; chip: string; label: Text; Icon: typeof RiCheckboxCircleLine }
> = {
  ok: {
    text: "text-status-lime-text",
    chip: "bg-status-lime-text/15 text-status-lime-text",
    label: "正常",
    Icon: RiCheckboxCircleLine,
  },
  warn: {
    text: "text-status-yellow-text",
    chip: "bg-status-yellow-text/15 text-status-yellow-text",
    label: "注意",
    Icon: RiAlertLine,
  },
  error: {
    text: "text-text-error-primary",
    chip: "bg-text-error-primary/15 text-text-error-primary",
    label: "异常",
    Icon: RiErrorWarningLine,
  },
};

/** 分组顺序固定，避免每次刷新因后端返回顺序变化而跳动。 */
const GROUP_ORDER = ["表结构", "迁移", "索引", "数据一致性", "容量"];

function groupItems(items: DbCheckItem[], group: Text): DbCheckItem[] {
  return items.filter((i) => i.group === group);
}

/**
 * 数据库检查：面向运维/管理员的只读体检页。
 * 覆盖表结构、迁移是否到位、关键索引、数据一致性、表规模五类，
 * 全部由 Rust 侧查询 information_schema 与 COUNT，不做任何写操作。
 */
export function DbCheckPanel({ adminToken }: { adminToken: number }) {
  const [report, setReport] = useState<DbCheckReport | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<Text | null>(null);
  /** 正在修复的项（key），用于禁用按钮并显示「修复中」 */
  const [fixing, setFixing] = useState<Text | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setReport(await dbCheck(adminToken));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, [adminToken]);

  useEffect(() => {
    void load();
  }, [load]);

  /** 执行一项结构修复。二次确认后调用，完成后自动重新检查。 */
  const runFix = useCallback(
    async (item: DbCheckItem) => {
      if (!item.fix_key) return;
      const ok = window.confirm(
        `即将对数据库执行结构修复：\n\n${item.name}\n\n` +
          `只做结构变更（建表 / 加可空列 / 建索引），不会修改任何已有数据。\n是否继续？`,
      );
      if (!ok) return;
      setFixing(item.fix_key);
      try {
        const outcome = await dbFix(adminToken, item.fix_key);
        if (outcome.applied) {
          toast.success("修复完成", { description: `${outcome.label}：${outcome.message}` });
        } else {
          toast.success("无需修复", { description: outcome.message });
        }
        await load();
      } catch (err) {
        const message = err instanceof Error ? err.message : String(err);
        toast.error("修复失败", { description: message, duration: 8000 });
      } finally {
        setFixing(null);
      }
    },
    [adminToken, load],
  );

  const fixableCount = useMemo(
    () => (report ? report.items.filter((i) => i.fix_key).length : 0),
    [report],
  );

  const groups = report
    ? GROUP_ORDER.filter((g) => groupItems(report.items, g).length > 0)
    : [];

  return (
    <div className="flex h-full min-h-0 min-w-0 flex-col gap-3">
      <div className="flex flex-none items-center justify-between rounded-xl border border-separator-border bg-background-primary-default px-4 py-3">
        <div className="flex items-center gap-3">
          <div className="flex size-9 items-center justify-center rounded-lg bg-accent-500/15">
            <RiDatabase2Line className="size-5 text-accent-400" aria-hidden />
          </div>
          <div>
            <div className="text-sm font-semibold text-text-primary">数据库检查</div>
            <div className="mt-0.5 text-caption-2-regular text-text-secondary tracking-normal leading-normal">
              {report ? (
                <>
                  {report.db_name}@{report.db_host} · MySQL {report.server_version} · {report.charset}/{report.collation}
                </>
              ) : (
                "正在连接数据库..."
              )}
            </div>
          </div>
        </div>
        <div className="flex items-center gap-3">
          {report ? (
            <div className="flex items-center gap-3 text-xs">
              <span className="text-text-error-primary">异常 {report.error_count}</span>
              <span className="text-status-yellow-text">注意 {report.warn_count}</span>
              <span className="text-status-lime-text">正常 {report.ok_count}</span>
              {fixableCount > 0 ? (
                <span className="text-accent-400">可修复 {fixableCount}</span>
              ) : null}
            </div>
          ) : null}
          {fixableCount > 0 ? (
            <Button
              variant="primary"
              size="small"
              disabled={fixing !== null || loading}
              onClick={async () => {
                const targets = report?.items.filter((i) => i.fix_key) ?? [];
                const ok = window.confirm(
                  `即将执行 ${targets.length} 项结构修复：\n\n` +
                    targets.map((t) => `· ${t.name}`).join("\n") +
                    "\n\n只做结构变更（建表 / 加可空列 / 建索引），不会修改任何已有数据。\n是否继续？",
                );
                if (!ok) return;
                for (const target of targets) {
                  await runFix(target);
                }
              }}
            >
              <RiToolsLine className="size-4" aria-hidden />
              修复全部
            </Button>
          ) : null}
          <Button variant="secondary" size="small" onClick={load} disabled={loading}>
            <RiRefreshLine className={loading ? "size-4 animate-spin" : "size-4"} aria-hidden />
            {loading ? "检查中" : "重新检查"}
          </Button>
        </div>
      </div>

      {error ? (
        <div className="rounded-lg border border-status-rose-text/40 bg-status-rose-background px-4 py-3 text-xs text-text-error-primary">
          {error}
        </div>
      ) : null}

      <div className="min-h-0 flex-1 overflow-y-auto">
        {loading && !report ? (
          <div className="px-4 py-10 text-center text-xs text-text-secondary">正在检查数据库...</div>
        ) : null}

        {groups.map((group) => (
          <section key={group} className="mb-3 rounded-xl border border-separator-border bg-background-primary-default">
            <div className="border-b border-separator-border px-4 py-2 text-xs font-semibold text-text-primary">
              {group}
            </div>
            <div className="divide-y divide-separator-border">
              {groupItems(report?.items ?? [], group).map((item) => {
                const style = LEVEL_STYLE[item.level] ?? LEVEL_STYLE.warn;
                const Icon = style.Icon;
                return (
                  <div key={`${item.group}-${item.name}`} className="flex items-start gap-3 px-4 py-2.5">
                    <Icon className={cx("mt-0.5 size-4 flex-none", style.text)} aria-hidden />
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2">
                        <span className="truncate text-xs font-medium text-text-primary" title={item.name}>
                          {item.name}
                        </span>
                        <span className={cx("flex-none rounded px-1.5 py-0.5 text-caption-2-regular leading-normal tracking-normal", style.chip)}>
                          {style.label}
                        </span>
                      </div>
                      <div className="mt-0.5 text-caption-2-regular leading-relaxed text-text-secondary tracking-normal">
                        {item.detail}
                      </div>
                    </div>
                    {item.fix_key ? (
                      <Button
                        variant="secondary"
                        size="small"
                        className="flex-none"
                        disabled={fixing !== null || loading}
                        onClick={() => runFix(item)}
                      >
                        <RiToolsLine className={fixing === item.fix_key ? "size-3.5 animate-spin" : "size-3.5"} aria-hidden />
                        {fixing === item.fix_key ? "修复中" : "修复"}
                      </Button>
                    ) : null}
                  </div>
                );
              })}
            </div>
          </section>
        ))}

        {report && report.tables.length > 0 ? (
          <section className="rounded-xl border border-separator-border bg-background-primary-default">
            <div className="border-b border-separator-border px-4 py-2 text-xs font-semibold text-text-primary">
              表规模
              <span className="ml-2 font-normal text-text-secondary">
                行数为 MySQL 估算值，量级参考
              </span>
            </div>
            <div className="max-h-[420px] overflow-y-auto">
              <table className="w-full table-fixed text-caption-2-regular tracking-normal leading-normal">
                <thead className="sticky top-0 bg-background-primary-default">
                  <tr className="text-left text-text-secondary">
                    <th className="w-[46%] truncate px-4 py-1.5 font-medium">表名</th>
                    <th className="w-[14%] px-2 py-1.5 text-right font-medium">行数</th>
                    <th className="w-[13%] px-2 py-1.5 text-right font-medium">数据</th>
                    <th className="w-[13%] px-2 py-1.5 text-right font-medium">索引</th>
                    <th className="w-[14%] px-2 py-1.5 text-right font-medium">行均</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-separator-border">
                  {report.tables.map((t) => (
                    <tr key={t.table} className="hover:bg-background-secondary-hover">
                      <td className="truncate px-4 py-1.5 font-mono text-accent-300" title={t.table}>
                        {t.table}
                      </td>
                      <td className="px-2 py-1.5 text-right tabular-nums text-text-primary">
                        {t.rows.toLocaleString()}
                      </td>
                      <td className="px-2 py-1.5 text-right tabular-nums text-text-secondary">
                        {t.data_mb.toFixed(1)} MB
                      </td>
                      <td className="px-2 py-1.5 text-right tabular-nums text-text-secondary">
                        {t.index_mb.toFixed(1)} MB
                      </td>
                      <td className="px-2 py-1.5 text-right tabular-nums text-text-secondary">
                        {Math.round(t.bytes_per_row)} B
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </section>
        ) : null}
      </div>
    </div>
  );
}
