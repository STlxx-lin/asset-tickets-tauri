import { useCallback, useEffect, useMemo, useState } from "react";
import { RiArrowLeftSLine, RiArrowRightSLine, RiRefreshLine, RiSearchLine } from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { Select, SelectItem } from "@/components/base/select/select";
import { DatePicker } from "@/components/base/date-picker/date-picker";
import { SearchField } from "@/components/base/search-field/search-field";
import { CalendarDate } from "@internationalized/date";
import type { Text } from "../lib/alias";
import {
  fetchLogPage,
  logFacets,
  openExternal,
} from "../lib/api";
import type { LogFacets, LogFilter, OrderLog } from "../lib/types";

const ALL_ROLES = "全部角色";
const ALL_NAMES = "全部姓名";
const ALL_TYPES = "全部类型";
const PAGE_SIZE = 300;

/** 日志中心：对应 PySide6 的 create_logs_page（300 条/页，条件同 database.get_logs）。 */
function todayText(offsetMonths = 0): CalendarDate {
  const d = new Date();
  const first = new Date(d.getFullYear(), d.getMonth() + offsetMonths, 1);
  return new CalendarDate(first.getFullYear(), first.getMonth() + 1, first.getDate());
}

function nowDate(): CalendarDate {
  const d = new Date();
  return new CalendarDate(d.getFullYear(), d.getMonth() + 1, d.getDate());
}

const dateText = (d: CalendarDate) =>
  `${d.year}-${String(d.month).padStart(2, "0")}-${String(d.day).padStart(2, "0")}`;

/** 详情里的 http/https 链接可点击（与详情抽屉同一规则）。 */
function hasLink(details: Text | null): Text | null {
  if (!details) return null;
  const m = details.match(/URL=(https?:\/\/[^,\s]+)/);
  return m ? m[1] : null;
}

export function LogsCenter({ adminToken }: { adminToken: number }) {
  const [facets, setFacets] = useState<LogFacets>({ roles: [], action_types: [], user_names: [] });
  const [role, setRole] = useState<Text>(ALL_ROLES);
  const [name, setName] = useState<Text>(ALL_NAMES);
  const [actionType, setActionType] = useState<Text>(ALL_TYPES);
  const [ip, setIp] = useState<Text>("");
  const [start, setStart] = useState<CalendarDate>(() => todayText(-1));
  const [end, setEnd] = useState<CalendarDate>(() => nowDate());
  const [rows, setRows] = useState<OrderLog[]>([]);

  // 同一秒、同一人、同一动作的日志可能重复（后端不去重），按「内容 + 序号」拼唯一 key
  const rowKeys = useMemo(() => {
    const seen = new Map<string, number>();
    return rows.map((log) => {
      const base = `${String(log.timestamp)}-${String(log.ip_address)}-${String(log.action_type)}`;
      const nth = (seen.get(base) ?? 0) + 1;
      seen.set(base, nth);
      return `${base}#${nth}`;
    });
  }, [rows]);
  const [hasMore, setHasMore] = useState(false);
  const [pageIndex, setPageIndex] = useState(0);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<Text | null>(null);

  const filter: LogFilter = useMemo(
    () => ({
      role: role === ALL_ROLES ? null : role,
      user_name: name === ALL_NAMES || !name.trim() ? null : name.trim(),
      actionType: actionType === ALL_TYPES ? null : actionType,
      ip: ip.trim() ? ip.trim() : null,
      // 与原版一致：起始日 00:00:00 ~ 结束日 23:59:59
      startTime: `${dateText(start)} 00:00:00`,
      endTime: `${dateText(end)} 23:59:59`,
    }),
    [role, name, actionType, ip, start, end],
  );

  const load = useCallback(
    async (targetPage: number) => {
      setLoading(true);
      setError(null);
      try {
        const page = await fetchLogPage({
          adminToken,
          filter,
          limit: PAGE_SIZE,
          offset: targetPage * PAGE_SIZE,
        });
        setRows(page.rows);
        setHasMore(page.hasMore);
        setPageIndex(targetPage);
      } catch (err) {
        setError(err instanceof Error ? err.message : String(err));
        setRows([]);
        setHasMore(false);
      } finally {
        setLoading(false);
      }
    },
    [adminToken, filter],
  );

  useEffect(() => {
    logFacets()
      .then((data) =>
        // 后端字段缺失时按空列表处理，避免下拉框崩溃
        setFacets({
          roles: data.roles ?? [],
          action_types: data.action_types ?? [],
          user_names: data.user_names ?? [],
        }),
      )
      .catch(() => setFacets({ roles: [], action_types: [], user_names: [] }));
  }, []);

  useEffect(() => {
    load(0);
  }, [load]);

  const reset = () => {
    setRole(ALL_ROLES);
    setName(ALL_NAMES);
    setActionType(ALL_TYPES);
    setIp("");
    setStart(todayText(-1));
    setEnd(nowDate());
    setPageIndex(0);
  };

  const nameOptions = useMemo(
    () => [ALL_NAMES, ...facets.user_names],
    [facets.user_names],
  );

  return (
    <div className="flex h-full min-h-0 flex-col gap-3">
      <div className="rounded-xl border border-separator-border bg-background-primary-default px-4 py-3">
        <div className="flex flex-wrap items-end gap-3">
          <span className="flex flex-col gap-1 text-[11px] text-text-secondary">
            角色
            <Select
              aria-label="角色"
              selectedKey={role}
              onSelectionChange={(key) => setRole(key == null ? ALL_ROLES : String(key))}
              size="sm"
              className="w-[150px]"
            >
              {[ALL_ROLES, ...facets.roles].map((item) => (
                <SelectItem key={item} id={item}>
                  {item}
                </SelectItem>
              ))}
            </Select>
          </span>

          <span className="flex flex-col gap-1 text-[11px] text-text-secondary">
            姓名
            <Select
              aria-label="姓名"
              selectedKey={nameOptions.includes(name) ? name : ALL_NAMES}
              onSelectionChange={(key) => setName(key == null ? ALL_NAMES : String(key))}
              size="sm"
              className="w-[150px]"
            >
              {nameOptions.map((item) => (
                <SelectItem key={item} id={item}>
                  {item}
                </SelectItem>
              ))}
            </Select>
          </span>

          <span className="flex flex-col gap-1 text-[11px] text-text-secondary">
            操作类型
            <Select
              aria-label="操作类型"
              selectedKey={actionType}
              onSelectionChange={(key) => setActionType(key == null ? ALL_TYPES : String(key))}
              size="sm"
              className="w-[170px]"
            >
              {[ALL_TYPES, ...facets.action_types].map((item) => (
                <SelectItem key={item} id={item}>
                  {item}
                </SelectItem>
              ))}
            </Select>
          </span>

          <span className="flex flex-col gap-1 text-[11px] text-text-secondary">
            IP 地址
            <SearchField
              aria-label="IP 地址"
              placeholder="输入IP筛选..."
              size="small"
              shape="rounded"
              value={ip}
              onChange={setIp}
              onSubmit={() => load(0)}
              className="w-[170px]"
            />
          </span>

          <span className="flex flex-col gap-1 text-[11px] text-text-secondary">
            起始日期
            <DatePicker aria-label="起始日期" value={start} onChange={(d) => d && setStart(d)} />
          </span>
          <span className="flex flex-col gap-1 text-[11px] text-text-secondary">
            结束日期
            <DatePicker aria-label="结束日期" value={end} onChange={(d) => d && setEnd(d)} />
          </span>

          <div className="ml-auto flex items-center gap-2">
            <Button variant="primary" size="small" leadingIcon={RiSearchLine} onClick={() => load(0)}>
              筛选
            </Button>
            <Button variant="secondary" size="small" onClick={reset}>
              重置
            </Button>
            <Button
              variant="secondary"
              size="small"
              leadingIcon={RiRefreshLine}
              disabled={loading}
              onClick={() => load(pageIndex)}
            >
              刷新
            </Button>
          </div>
        </div>
        <div className="mt-2 text-caption-2-regular text-text-secondary tracking-normal leading-normal">
          姓名与 IP 为模糊匹配，角色与操作类型为精确匹配；时间为闭区间（起 00:00:00 ~ 止 23:59:59）。
        </div>
      </div>

      {error ? (
        <div className="rounded-lg border border-status-rose-text/40 bg-status-rose-background px-3 py-2 text-xs text-text-error-primary">
          {error}
        </div>
      ) : null}

      <div className="min-h-0 flex-1 overflow-auto rounded-xl border border-separator-border bg-background-primary-default">
        <table className="w-full table-fixed border-collapse text-body-2-regular [&_th]:whitespace-nowrap [&_td]:overflow-hidden tracking-normal leading-normal">
          <thead className="sticky top-0 z-10 bg-background-secondary-default">
            <tr className="text-left text-xs font-semibold text-text-secondary">
              <th className="w-[170px] px-3 py-2">时间</th>
              <th className="w-[124px] px-3 py-2">IP地址</th>
              <th className="w-[90px] px-3 py-2">角色</th>
              <th className="w-[96px] px-3 py-2">姓名</th>
              <th className="w-[128px] px-3 py-2">操作类型</th>
              <th className="px-3 py-2">详细信息</th>
            </tr>
          </thead>
          <tbody>
            {rows.length === 0 ? (
              <tr>
                <td colSpan={6} className="px-4 py-10 text-center text-xs text-text-secondary">
                  {loading ? "正在加载日志..." : "当前筛选条件下没有日志"}
                </td>
              </tr>
            ) : null}
            {rows.map((log, index) => {
              const url = hasLink(log.details);
              return (
                <tr
                  key={rowKeys[index] ?? index}
                  className="wms-table-row border-t border-separator-border hover:bg-background-secondary-hover"
                >
                  <td className="truncate px-3 font-mono text-xs text-text-secondary">
                    {log.timestamp ?? "--"}
                  </td>
                  <td className="truncate px-3 font-mono text-xs text-text-secondary">
                    {log.ip_address || "N/A"}
                  </td>
                  <td className="truncate px-3 text-text-primary">{log.role ?? ""}</td>
                  <td className="truncate px-3 text-text-primary">{log.user_name ?? ""}</td>
                  <td className="truncate px-3 text-accent-300">{log.action_type ?? ""}</td>
                  <td className="truncate px-3 text-text-secondary" title={log.details ?? ""}>
                    {log.details ?? ""}
                    {url ? (
                      <button
                        type="button"
                        className="ml-2 text-caption-2-regular text-accent-500 hover:underline tracking-normal leading-normal"
                        onClick={() => openExternal(url)}
                      >
                        打开链接
                      </button>
                    ) : null}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>

      <div className="flex items-center justify-center gap-3 text-xs text-text-secondary">
        <Button
          variant="secondary"
          size="xs"
          leadingIcon={RiArrowLeftSLine}
          disabled={pageIndex === 0 || loading}
          onClick={() => load(pageIndex - 1)}
        >
          上一页
        </Button>
        <span className="font-semibold">第 {pageIndex + 1} 页</span>
        <Button
          variant="secondary"
          size="xs"
          trailingIcon={RiArrowRightSLine}
          disabled={!hasMore || loading}
          onClick={() => load(pageIndex + 1)}
        >
          下一页
        </Button>
        <span>每页 {PAGE_SIZE} 条 · 本页 {rows.length} 条</span>
      </div>
    </div>
  );
}
