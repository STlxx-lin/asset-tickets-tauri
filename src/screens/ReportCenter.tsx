import { useCallback, useEffect, useState } from "react";
import { RiRefreshLine } from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { DatePicker } from "@/components/base/date-picker/date-picker";
import { Input } from "@/components/base/input/input";
import { Tabs, TabList, Tab, TabPanel } from "@/components/base/tabs/tabs";
import { toast } from "@/components/base/toast/toast";
import { CalendarDate, today, getLocalTimeZone } from "@internationalized/date";
import { reportOverview } from "../lib/api";
import type { CountItem, ReportOverview } from "../lib/api";
import type { Text } from "../lib/alias";

function isoDate(date: CalendarDate): Text {
  return `${date.year}-${String(date.month).padStart(2, "0")}-${String(date.day).padStart(2, "0")}`;
}

function firstOfMonth(): CalendarDate {
  const now = today(getLocalTimeZone());
  return new CalendarDate(now.year, now.month, 1);
}

/** 报表中心：工单量分布 / 环节耗时 / 人员产出。全部只读，不碰素材盘。 */
export function ReportCenter({ departments }: { departments: Text[] }) {
  const [start, setStart] = useState<CalendarDate | null>(firstOfMonth());
  const [end, setEnd] = useState<CalendarDate | null>(today(getLocalTimeZone()));
  const [deptInput, setDeptInput] = useState("");
  const [data, setData] = useState<ReportOverview | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<Text | null>(null);

  const load = useCallback(async () => {
    if (!start || !end) return;
    setLoading(true);
    setError(null);
    const scopeDepts = deptInput.trim()
      ? departments.filter((each) => each.includes(deptInput.trim()))
      : departments;
    try {
      setData(
        await reportOverview({
          departments: scopeDepts,
          start: isoDate(start),
          end: isoDate(end),
        }),
      );
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setError(message);
      toast.error("报表加载失败", { description: message });
    } finally {
      setLoading(false);
    }
  }, [start, end, deptInput, departments]);

  useEffect(() => {
    void load();
  }, [load]);

  return (
    <div className="flex h-full min-h-0 flex-col gap-3">
      <div className="flex flex-none flex-wrap items-end gap-2 rounded-xl border border-separator-border bg-background-primary-default px-3 py-2">
        <span className="flex flex-col gap-1 text-[11px] text-text-secondary">
          开始
          <DatePicker aria-label="开始日期" value={start} onChange={setStart} />
        </span>
        <span className="flex flex-col gap-1 text-[11px] text-text-secondary">
          结束
          <DatePicker aria-label="结束日期" value={end} onChange={setEnd} />
        </span>
        <div className="w-[150px]">
          <Input label="产线筛选" value={deptInput} onChange={setDeptInput} placeholder="留空=全部" />
        </div>
        <Button size="small" variant="secondary" leadingIcon={RiRefreshLine} onClick={() => void load()} disabled={loading}>
          {loading ? "统计中…" : "刷新"}
        </Button>
        <div className="flex-1" />
        <span className="text-caption-2-regular text-text-secondary tracking-normal leading-normal">只读统计 · 不影响素材盘</span>
      </div>

      {error ? (
        <div className="rounded-lg border border-status-rose-text/40 bg-status-rose-background px-3 py-2 text-xs text-text-error-primary">{error}</div>
      ) : null}

      <div className="grid flex-none grid-cols-4 gap-3">
        <Kpi label="工单总数" value={String(data?.totals.total ?? 0)} />
        <Kpi label="涉及产线" value={String(data?.totals.by_department.length ?? 0)} />
        <Kpi
          label="最耗时环节"
          value={data?.stages[0] ? data.stages[0].stage : "--"}
          hint={data?.stages[0] ? `平均 ${data.stages[0].avg_hours} 小时` : "暂无数据"}
        />
        <Kpi
          label="产出最高"
          value={data?.people[0] ? data.people[0].name : "--"}
          hint={data?.people[0] ? `${data.people[0].actions} 次 · ${data.people[0].orders} 张工单` : "暂无数据"}
        />
      </div>

      <div className="min-h-0 flex-1 rounded-xl border border-separator-border bg-background-primary-default px-4 py-3">
        <Tabs defaultSelectedKey="volume" className="h-full">
          <TabList aria-label="报表维度">
            <Tab id="volume">工单量与分布</Tab>
            <Tab id="stages" count={data?.stages.length}>环节耗时</Tab>
            <Tab id="people" count={data?.people.length}>人员产出</Tab>
          </TabList>
          <TabPanel id="volume" className="min-h-0 overflow-y-auto">
            <div className="grid grid-cols-2 gap-4">
              <BarList title="按产线" items={data?.totals.by_department ?? []} />
              <BarList title="按状态" items={data?.totals.by_status ?? []} />
              <div className="col-span-2">
                <BarList title="按月份" items={data?.totals.by_month ?? []} />
              </div>
            </div>
          </TabPanel>
          <TabPanel id="stages" className="min-h-0 overflow-y-auto">
            <StageTable rows={data?.stages ?? []} />
          </TabPanel>
          <TabPanel id="people" className="min-h-0 overflow-y-auto">
            <PeopleTable rows={data?.people ?? []} />
          </TabPanel>
        </Tabs>
      </div>
    </div>
  );
}

function Kpi({ label, value, hint }: { label: Text; value: Text; hint?: Text }) {
  return (
    <div className="rounded-xl border border-separator-border bg-background-primary-default px-3 py-2">
      <div className="text-caption-2-regular text-text-secondary tracking-normal leading-normal">{label}</div>
      <div className="mt-0.5 truncate text-lg font-semibold text-text-primary" title={value}>
        {value}
      </div>
      {hint ? <div className="text-caption-2-regular text-text-secondary tracking-normal leading-normal">{hint}</div> : null}
    </div>
  );
}

function BarList({ title, items }: { title: Text; items: CountItem[] }) {
  const max = Math.max(1, ...items.map((each) => each.count));
  return (
    <div>
      <div className="mb-1 text-xs font-semibold text-text-secondary">{title}</div>
      {items.length === 0 ? (
        <div className="py-3 text-center text-caption-2-regular text-text-secondary tracking-normal leading-normal">暂无数据</div>
      ) : (
        <ul className="space-y-1">
          {items.map((each) => (
            <li key={each.label} className="flex items-center gap-2 text-caption-2-regular tracking-normal leading-normal">
              <span className="w-[110px] truncate text-text-primary" title={each.label}>
                {each.label}
              </span>
              <span className="h-2 flex-1 overflow-hidden rounded-full bg-background-tertiary-default">
                <span className="block h-full rounded-full bg-accent-500" style={{ width: `${(each.count / max) * 100}%` }} />
              </span>
              <span className="w-[74px] shrink-0 text-right font-mono text-text-secondary">
                {each.count} · {each.percent}%
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function StageTable({ rows }: { rows: { stage: Text; samples: number; avg_hours: number; median_hours: number; min_hours: number; max_hours: number }[] }) {
  if (rows.length === 0) {
    return <div className="py-6 text-center text-caption-2-regular text-text-secondary tracking-normal leading-normal">所选区间内没有可用于统计的日志</div>;
  }
  return (
    <table className="w-full border-collapse text-caption-2-regular tracking-normal leading-normal">
      <thead>
        <tr className="text-left text-text-secondary">
          <th className="border-b border-separator-border px-2 py-1">环节（从工单创建起算）</th>
          <th className="w-[80px] border-b border-separator-border px-2 py-1">样本数</th>
          <th className="w-[90px] border-b border-separator-border px-2 py-1">平均(小时)</th>
          <th className="w-[90px] border-b border-separator-border px-2 py-1">中位(小时)</th>
          <th className="w-[90px] border-b border-separator-border px-2 py-1">最快</th>
          <th className="w-[90px] border-b border-separator-border px-2 py-1">最慢</th>
        </tr>
      </thead>
      <tbody>
        {rows.map((row, index) => (
          <tr key={row.stage}>
            <td className="border-b border-separator-border px-2 py-1 text-text-primary">
              {index === 0 ? <span className="mr-1 text-text-error-primary">瓶颈</span> : null}
              {row.stage}
            </td>
            <td className="border-b border-separator-border px-2 py-1">{row.samples}</td>
            <td className="border-b border-separator-border px-2 py-1 font-mono">{row.avg_hours}</td>
            <td className="border-b border-separator-border px-2 py-1 font-mono">{row.median_hours}</td>
            <td className="border-b border-separator-border px-2 py-1 font-mono">{row.min_hours}</td>
            <td className="border-b border-separator-border px-2 py-1 font-mono">{row.max_hours}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function PeopleTable({ rows }: { rows: { name: Text; role: Text; actions: number; orders: number }[] }) {
  if (rows.length === 0) {
    return <div className="py-6 text-center text-caption-2-regular text-text-secondary tracking-normal leading-normal">所选区间内没有产出记录</div>;
  }
  return (
    <table className="w-full border-collapse text-caption-2-regular tracking-normal leading-normal">
      <thead>
        <tr className="text-left text-text-secondary">
          <th className="border-b border-separator-border px-2 py-1">姓名</th>
          <th className="w-[120px] border-b border-separator-border px-2 py-1">角色</th>
          <th className="w-[110px] border-b border-separator-border px-2 py-1">完成动作</th>
          <th className="w-[110px] border-b border-separator-border px-2 py-1">涉及工单</th>
        </tr>
      </thead>
      <tbody>
        {rows.map((row) => (
          <tr key={row.name + row.role}>
            <td className="border-b border-separator-border px-2 py-1 text-text-primary">{row.name}</td>
            <td className="border-b border-separator-border px-2 py-1">{row.role}</td>
            <td className="border-b border-separator-border px-2 py-1 font-mono">{row.actions}</td>
            <td className="border-b border-separator-border px-2 py-1 font-mono">{row.orders}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
