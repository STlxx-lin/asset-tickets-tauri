import { useMemo } from "react";
import { RiRefreshLine } from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { Select, SelectItem } from "@/components/base/select/select";
import { DatePicker } from "@/components/base/date-picker/date-picker";
import { SearchField } from "@/components/base/search-field/search-field";
import { CalendarDate } from "@internationalized/date";
import { STATUS_FILTER_OPTIONS } from "../lib/statusMeta";
import type { Text } from "../lib/alias";

/** 日期区间按哪个时间筛。 */
export type DateField = "created" | "completed";

export interface Filters {
  keyword: Text;
  department: Text;
  status: Text;
  creator: Text;
  /** YYYY-MM-DD（含） */
  dateStart: Text;
  dateEnd: Text;
  /**
   * 日期区间口径：
   * - `created`（默认）：按工单创建时间
   * - `completed`：按完成时间——美工或剪辑任一完成日期落在区间内就显示，未完成的工单不显示
   */
  dateField: DateField;
}

export const ALL_DEPTS = "全部产线";
export const ALL_STATUSES = "全部状态";
export const ALL_CREATORS = "全部发起人";

type QuickKind = "month" | "recent31" | "year" | "week";

const fmt = (d: Date) => {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${y}-${m}-${day}`;
};

export function defaultFilters(): Filters {
  const today = new Date();
  const first = new Date(today.getFullYear(), today.getMonth(), 1);
  return {
    keyword: "",
    department: ALL_DEPTS,
    status: ALL_STATUSES,
    creator: ALL_CREATORS,
    dateStart: fmt(first),
    dateEnd: fmt(today),
    dateField: "created",
  };
}

function parseDate(value: Text): CalendarDate | null {
  const m = value.match(/^(\d{4})-(\d{2})-(\d{2})$/);
  if (!m) return null;
  return new CalendarDate(Number(m[1]), Number(m[2]), Number(m[3]));
}

/** 快捷日期：与 Python 版「本月 / 近31天 / 本年 / 本周」一致。 */
function quickRange(kind: QuickKind): [Text, Text] {
  const today = new Date();
  switch (kind) {
    case "month":
      return [fmt(new Date(today.getFullYear(), today.getMonth(), 1)), fmt(today)];
    case "recent31": {
      const start = new Date(today);
      start.setDate(start.getDate() - 30);
      return [fmt(start), fmt(today)];
    }
    case "year":
      return [fmt(new Date(today.getFullYear(), 0, 1)), fmt(today)];
    case "week": {
      const start = new Date(today);
      // 周一为一周起点
      const offset = (start.getDay() + 6) % 7;
      start.setDate(start.getDate() - offset);
      return [fmt(start), fmt(today)];
    }
  }
}

type FilterBarProps = {
  filters: Filters;
  onChange: (next: Filters) => void;
  departments: Text[];
  creators: Text[];
  onSearch: () => void;
  onReset: () => void;
  onRefresh: () => void;
  loading: boolean;
  autoRefresh?: boolean;
  onToggleAutoRefresh?: () => void;
};

export function FilterBar({
  filters,
  onChange,
  departments,
  creators,
  onSearch,
  onReset,
  onRefresh,
  loading,
  autoRefresh,
  onToggleAutoRefresh,
}: FilterBarProps) {
  const deptOptions = useMemo(() => [ALL_DEPTS, ...departments], [departments]);
  const creatorOptions = useMemo(() => [ALL_CREATORS, ...creators], [creators]);
  const set = (patch: Partial<Filters>) => onChange({ ...filters, ...patch });

  return (
    <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-2 rounded-xl border border-separator-border bg-background-primary-default px-3 py-2.5">
      {/* fieldset 自带 group 语义（getByRole("group") 仍可寻），legend 提供无障碍名 */}
      <fieldset
        className="flex min-w-[570px] max-w-[658px] flex-1 items-center gap-2 border-0 p-0"
      >
        <legend className="sr-only">搜索与分类筛选</legend>
        {/* 搜索框在窄窗口下收缩，避免整组控件被挤到第二行 */}
        <div className="min-w-[132px] max-w-[220px] flex-1">
          <SearchField
            aria-label="搜索工单"
            placeholder="搜索工单（任意字段）"
            value={filters.keyword}
            onChange={(v) => set({ keyword: v })}
            onSubmit={onSearch}
          />
        </div>

        <div className="w-[138px] flex-none">
          <Select
            aria-label="产线"
            selectedKey={filters.department}
            onSelectionChange={(key) => set({ department: key == null ? ALL_DEPTS : String(key) })}
            size="sm"
          >
            {deptOptions.map((d) => (
              <SelectItem key={d} id={d}>
                {d}
              </SelectItem>
            ))}
          </Select>
        </div>

        <div className="w-[138px] flex-none">
          <Select
            aria-label="状态"
            selectedKey={filters.status}
            onSelectionChange={(key) => set({ status: key == null ? ALL_STATUSES : String(key) })}
            size="sm"
          >
            {[ALL_STATUSES, ...STATUS_FILTER_OPTIONS].map((s) => (
              <SelectItem key={s} id={s}>
                {s}
              </SelectItem>
            ))}
          </Select>
        </div>

        <div className="w-[138px] flex-none">
          <Select
            aria-label="发起人"
            selectedKey={filters.creator}
            onSelectionChange={(key) => set({ creator: key == null ? ALL_CREATORS : String(key) })}
            size="sm"
          >
            {creatorOptions.map((c) => (
              <SelectItem key={c} id={c}>
                {c}
              </SelectItem>
            ))}
          </Select>
        </div>
      </fieldset>

      <fieldset
        className="ms-auto flex flex-none items-center gap-2 border-0 p-0"
      >
        <legend className="sr-only">日期与筛选操作</legend>
        <div className="w-[112px] flex-none">
          <Select
            aria-label="日期口径"
            selectedKey={filters.dateField}
            onSelectionChange={(key) =>
              set({ dateField: key === "completed" ? "completed" : "created" })
            }
            size="sm"
          >
            <SelectItem id="created">创建时间</SelectItem>
            <SelectItem id="completed">完成时间</SelectItem>
          </Select>
        </div>

        <div className="flex flex-none items-center gap-1.5">
          <DatePicker
            aria-label="开始日期"
            value={parseDate(filters.dateStart)}
            onChange={(d) => d && set({ dateStart: d.toString() })}
          />
          <span className="text-xs text-text-secondary">至</span>
          <DatePicker
            aria-label="结束日期"
            value={parseDate(filters.dateEnd)}
            onChange={(d) => d && set({ dateEnd: d.toString() })}
          />
        </div>

        <div className="wms-quick-range flex flex-none items-center gap-0.5 rounded-lg bg-background-secondary-default p-0.5">
          {(
            [
              ["month", "本月"],
              ["recent31", "近31天"],
              ["year", "本年"],
              ["week", "本周"],
            ] as const
          ).map(([kind, label]) => (
            <Button
              key={kind}
              variant="ghost"
              size="xs"
              onClick={() => {
                const [dateStart, dateEnd] = quickRange(kind);
                onChange({ ...filters, dateStart, dateEnd });
              }}
            >
              {label}
            </Button>
          ))}
        </div>

        <div className="flex flex-none items-center gap-2">
          <Button variant="primary" size="small" onClick={onSearch}>
            搜索
          </Button>
          <Button variant="secondary" size="small" onClick={onReset}>
            重置
          </Button>
          <Button
            variant="secondary"
            size="small"
            leadingIcon={RiRefreshLine}
            disabled={loading}
            onClick={onRefresh}
          >
            {loading ? "刷新中..." : "刷新"}
          </Button>
          {onToggleAutoRefresh ? (
            <Button
              variant={autoRefresh ? "primary" : "secondary"}
              size="small"
              aria-pressed={autoRefresh}
              onClick={onToggleAutoRefresh}
              title="开启后，处于仪表盘且无弹窗时每 60 秒自动静默刷新"
            >
              {autoRefresh ? "60s 自动:开" : "60s 自动"}
            </Button>
          ) : null}
        </div>
      </fieldset>
    </div>
  );
}
