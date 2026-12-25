import { Suspense, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  RiAddLine,
  RiArrowDownSLine,
  RiArrowLeftDoubleLine,
  RiArrowUpSLine,
  RiBrushLine,
  RiCheckLine,
  RiClipboardLine,
  RiDeleteBinLine,
  RiEditLine,
  RiFeedbackLine,
  RiFileList3Line,
  RiFlashlightLine,
  RiLayoutLeftLine,
  RiFolderLine,
  RiLogoutBoxRLine,
  RiUserLine,
} from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import {
  ContextMenu,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger,
} from "@/components/base/context-menu/context-menu";
import {
  Table,
  TableBody,
  TableCell,
  TableColumn,
  TableHeader,
  TableRow,
} from "@/components/base/table/table";
import { Popover, PopoverHeader, PopoverTrigger } from "@/components/base/popover/popover";
import { Skeleton } from "@/components/base/skeleton/skeleton";
import { Select, SelectItem } from "@/components/base/select/select";
import { toast, Toaster } from "@/components/base/toast/toast";
import { adminLogout, copyText, fetchRecentLogs, fetchWorkOrders, isTauri, nasReadonlyStatus, orderFeedback } from "../lib/api";
import {
  ADMIN_DELEGATE_ROLES,
  CREATE_ORDER_ROLES,
  PROCESS_ORDER_ROLES,
  displayRoles,
  type BootstrapResponse,
  type OrderLog,
  type Session,
  type WorkOrderRow,
} from "../lib/types";
import type { Text } from "../lib/alias";
import { extractOrderIdFromLog, shortTs } from "../lib/format";
import { useVirtualRows } from "../lib/useVirtualRows";
import { ALL_CREATORS, ALL_DEPTS, ALL_STATUSES, FilterBar, defaultFilters } from "../components/FilterBar";
import type { Filters } from "../components/FilterBar";
import { StatusPill } from "../components/StatusPill";
import { pendingStatusesFor } from "../lib/statusMeta";
import { OrderDetailDrawer } from "../components/OrderDetailDrawer";
import { ProcessDialog } from "../components/ProcessDialog";
import { AdminPanel } from "../components/AdminPanel";
import { OrderEditor, type OrderFormSeed } from "../components/OrderEditor";
import { PermissionPanel } from "../components/PermissionPanel";
import { TaskPanel } from "../components/TaskPanel";
import { cx } from "@/utils/cx";
import {
  LazyDbCheckPanel,
  LazyCompletedGallery,
  LazyLogsCenter,
  LazyReportCenter,
  LazySettingsCenter,
  LazyVideoScanPanel,
} from "./lazy";

type Page = "dashboard" | "completed" | "reports" | "logs" | "settings" | "videoScan" | "dbCheck";

/** 日志栏折叠状态的本地存储键。 */
const LOG_COLLAPSE_KEY = "wms.dashboard.logCollapsed";
/** 60s 自动刷新开关的本地存储键（默认关闭）。 */
const AUTO_REFRESH_KEY = "wms.dashboard.autoRefresh";

type SortKey =
  | "id"
  | "department"
  | "model"
  | "name"
  | "creator"
  | "requester"
  | "art_progress"
  | "edit_progress";

type SortState = { key: SortKey | null; dir: "asc" | "desc" };

function SortHeader({
  label,
  sortKey,
  current,
  onToggle,
}: {
  label: Text;
  sortKey: SortKey;
  current: SortState;
  onToggle: (key: SortKey) => void;
}) {
  const active = current.key === sortKey;
  return (
    <button
      type="button"
      onClick={() => onToggle(sortKey)}
      className={cx("inline-flex w-full items-center gap-0.5 text-left transition-colors hover:text-text-primary ", active ? "text-accent-300" : "")}
      title="点击切换排序（升序 / 降序 / 默认）"
    >
      <span>{label}</span>
      {active ? (
        current.dir === "asc" ? (
          <RiArrowUpSLine className="size-3.5 shrink-0" aria-hidden />
        ) : (
          <RiArrowDownSLine className="size-3.5 shrink-0" aria-hidden />
        )
      ) : null}
    </button>
  );
}

const READ_ONLY_EDIT_REASON = "NAS 只读模式：编辑可能触发目录迁移，已禁用";
const READ_ONLY_DELETE_REASON = "NAS 只读模式：不会删除素材盘上的任何文件";

/** 工单表格行高（px）。与 styles/app.css 里 .wms-orders-table 的 4px 上下内边距 + 24px 行一致。 */
const TABLE_ROW_HEIGHT = 32;
/** 行数超过这个值才启用窗口化；少量数据全量渲染更简单，也避免占位行带来的视觉抖动。 */
const VIRTUAL_THRESHOLD = 80;

/** 工单的创建时间只取日期部分，用于日期区间筛选。 */
function dateOf(created: Text | null): Text {
  if (!created) return "";
  return created.slice(0, 10);
}

/** 工单的完成日期：美工或剪辑任一完成即算（没有完成时间返回空数组）。 */
function completedDates(r: WorkOrderRow): Text[] {
  return [dateOf(r.art_end_time), dateOf(r.edit_end_time)].filter((d) => d !== "");
}

/** 与 Python 版 apply_filters 一致：日期区间 + 产线 + 状态(全局或美工) + 发起人 + 全字段关键字。 */
function applyFilters(rows: WorkOrderRow[], f: Filters): WorkOrderRow[] {
  const keyword = f.keyword.trim().toLowerCase();
  return rows.filter((r) => {
    if (f.dateField === "completed") {
      // 按完成时间：美工或剪辑任一完成日期落在区间内才算；没完成的工单不显示
      const dates = completedDates(r);
      const inRange = dates.some(
        (d) => (!f.dateStart || d >= f.dateStart) && (!f.dateEnd || d <= f.dateEnd),
      );
      if (!inRange) return false;
    } else {
      const created = dateOf(r.created_at);
      if (created) {
        if (f.dateStart && created < f.dateStart) return false;
        if (f.dateEnd && created > f.dateEnd) return false;
      }
    }
    if (f.department !== ALL_DEPTS && r.department !== f.department) return false;
    if (f.status !== ALL_STATUSES && r.status !== f.status && r.art_status !== f.status) return false;
    if (f.creator !== ALL_CREATORS && r.creator !== f.creator) return false;
    if (keyword) {
      const values = Object.values(r)
        .filter((v) => v !== null && v !== undefined)
        .map((v) => String(v).toLowerCase());
      if (!values.some((v) => v.indexOf(keyword) >= 0)) return false;
    }
    return true;
  });
}

/**
 * 二级页 chunk 还在加载时的占位：沿用启动页那条细条动画 + BoardUI 骨架块，
 * 尺寸按 main 的留白对齐，切页时不出现整屏空白或布局跳动。
 */
function PageFallback() {
  return (
    <div className="flex h-full min-h-0 min-w-0 flex-col gap-3" role="status" aria-busy="true" aria-label="页面加载中">
      <div className="h-1.5 w-full overflow-hidden rounded-full bg-background-tertiary-default">
        <div className="wms-indeterminate h-full w-1/3 rounded-full bg-accent-500" />
      </div>
      <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-2 rounded-xl border border-border-secondary bg-background-primary-default p-3">
        <Skeleton shape="text" className="h-4 w-40" />
        <Skeleton shape="text" className="h-4 w-2/3" />
        <Skeleton shape="text" className="h-4 w-1/2" />
        <Skeleton shape="rect" className="mt-2 min-h-0 flex-1" />
      </div>
    </div>
  );
}

export function DashboardScreen({ boot,
  session,
  onLogout,
}: {
  boot: BootstrapResponse;
  session: Session;
  onLogout: () => void;
}) {
  const [page, setPage] = useState<Page>("dashboard");
  const [allRows, setAllRows] = useState<WorkOrderRow[]>([]);
  const [logs, setLogs] = useState<OrderLog[]>([]);
  const [filters, setFilters] = useState<Filters>(defaultFilters);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<Text | null>(null);
  // 左侧「实时操作记录」可收起；记住用户的选择，下次打开沿用
  const [logCollapsed, setLogCollapsed] = useState(() => {
    try {
      return window.localStorage.getItem(LOG_COLLAPSE_KEY) === "1";
    } catch {
      return false;
    }
  });
  // 窄窗口下左栏默认被媒体查询隐藏；用户手动点开关时置为 true 强制显示
  const [logForced, setLogForced] = useState(false);
  const toggleLog = useCallback(() => {
    // 窄窗口：左栏是媒体查询隐藏的，开关只控制「强制显示」，不写持久化状态
    if (window.matchMedia("(max-width: 1365px)").matches) {
      setLogForced((prev) => !prev);
      return;
    }
    setLogCollapsed((prev) => {
      const next = !prev;
      try {
        window.localStorage.setItem(LOG_COLLAPSE_KEY, next ? "1" : "0");
      } catch {
        /* 隐私模式下写不进去，只影响记忆 */
      }
      return next;
    });
    // 宽屏下操作时清掉窄屏遗留的强制标记
    setLogForced(false);
  }, []);

  /**
   * 日志栏此刻是否可见：
   *   宽屏 → 取决于手动收起；
   *   窄屏 → 默认不可见，用户点「操作记录」后才强制显示。
   */
  const [narrow, setNarrow] = useState(
    () => typeof window !== "undefined" && window.matchMedia("(max-width: 1365px)").matches,
  );
  useEffect(() => {
    const mq = window.matchMedia("(max-width: 1365px)");
    const onChange = (event: MediaQueryListEvent) => setNarrow(event.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);
  const logShown = narrow ? logForced : !logCollapsed;
  const [detailId, setDetailId] = useState<Text | null>(null);
  const [selectedId, setSelectedId] = useState<Text | null>(null);
  const [processId, setProcessId] = useState<Text | null>(null);
  const [processRole, setProcessRole] = useState<Text>("");
  /** 当前生效身份：默认取登录时选的角色，可在右上角随时切换 */
  const [activeRole, setActiveRole] = useState<Text>(session.displayRole);
  const [adminPanel, setAdminPanel] = useState<"paths" | "delete" | "clean" | null>(null);
  const [editor, setEditor] = useState<{ mode: "create" | "edit"; seed?: OrderFormSeed } | null>(null);
  const [permissionOpen, setPermissionOpen] = useState(false);
  // NAS 只读模式：删除/清理/编辑迁移等写盘入口整体禁用
  const [readOnly, setReadOnly] = useState(true);
  const [sortState, setSortState] = useState<SortState>({ key: null, dir: "asc" });
  const [autoRefresh, setAutoRefresh] = useState(() => {
    try {
      return window.localStorage.getItem(AUTO_REFRESH_KEY) === "1";
    } catch {
      return false;
    }
  });
  const toggleAutoRefresh = useCallback(() => {
    setAutoRefresh((prev) => {
      const next = !prev;
      try {
        window.localStorage.setItem(AUTO_REFRESH_KEY, next ? "1" : "0");
      } catch {
        /* 隐私模式写不进去仅影响记忆 */
      }
      return next;
    });
  }, []);
  const toggleSort = useCallback((key: SortKey) => {
    setSortState((prev) => {
      if (prev.key !== key) return { key, dir: "asc" };
      if (prev.dir === "asc") return { key, dir: "desc" };
      return { key: null, dir: "asc" };
    });
  }, []);
  const loaded = useRef(false);
  const refreshingRef = useRef(false);

  const canCreate =
    !session.isAdmin &&
    (session.allRoles ?? session.roles).some((r) => CREATE_ORDER_ROLES.indexOf(r) >= 0);
  // 采购只建单不办理：按当前切换生效的角色判断是否显示「办理」入口。
  const canProcess = PROCESS_ORDER_ROLES.includes(activeRole);

  useEffect(() => {
    nasReadonlyStatus()
      .then(setReadOnly)
      .catch(() => setReadOnly(true));
  }, []);

  const refresh = useCallback(async (silent = false) => {
    if (refreshingRef.current) return;
    refreshingRef.current = true;
    if (!silent) {
      setLoading(true);
      setError(null);
    }
    try {
      // 工单列表与最近操作记录互不依赖，并行发起两个 IPC：
      // 省一次 Tauri IPC 的 round-trip 时间（两端 IPC 序列化都不便宜）。
      // 普通用户只看自己的操作；管理员（没有具体用户身份）看全部
      const [orders, recent] = await Promise.all([
        fetchWorkOrders(session.departments, session.adminToken),
        fetchRecentLogs(100, session.isAdmin ? null : session.userName),
      ]);
      setAllRows(orders);
      setLogs(recent);
    } catch (err) {
      if (!silent) {
        const message = err instanceof Error ? err.message : String(err);
        setError(message);
        toast("加载工单失败", { description: message, status: "error", duration: 6000 });
      }
    } finally {
      refreshingRef.current = false;
      if (!silent) setLoading(false);
    }
  }, [session.departments, session.isAdmin, session.userName, session.adminToken]);

  // 首次进入时加载；筛选变化只在本地重算，不重复查库
  useEffect(() => {
    if (loaded.current) return;
    loaded.current = true;
    refresh();
  }, [refresh]);

  useEffect(() => {
    if (!autoRefresh || page !== "dashboard" || processId || editor || adminPanel || permissionOpen) {
      return;
    }
    const timer = window.setInterval(() => {
      void refresh(true);
    }, 60_000);
    return () => window.clearInterval(timer);
  }, [autoRefresh, page, processId, editor, adminPanel, permissionOpen, refresh]);

  const filtered = useMemo(() => applyFilters(allRows, filters), [allRows, filters]);
  const rows = useMemo(() => {
    if (!sortState.key) return filtered;
    const key = sortState.key;
    const factor = sortState.dir === "asc" ? 1 : -1;
    return [...filtered].sort((a, b) => {
      const va = String(a[key] ?? "");
      const vb = String(b[key] ?? "");
      return va.localeCompare(vb, "zh-CN", { numeric: true }) * factor;
    });
  }, [filtered, sortState]);

  // 长列表窗口化：只渲染可视区附近的行。行高取 CSS 实际值（.wms-orders-table 的 tr 高度）。
  const tableScrollRef = useRef<HTMLDivElement>(null);
  const virtual = useVirtualRows(tableScrollRef, rows.length, TABLE_ROW_HEIGHT);
  const visibleRows = useMemo(
    () => (rows.length > VIRTUAL_THRESHOLD ? rows.slice(virtual.start, virtual.end) : rows),
    [rows, virtual.start, virtual.end],
  );

  const creators = useMemo(() => {
    const set = new Set<Text>();
    for (const r of allRows) if (r.creator) set.add(r.creator);
    return [...set].sort();
  }, [allRows]);

  const stats = useMemo(() => {
    const counts = new Map<Text, number>();
    for (const r of rows) {
      const key = r.status ?? "未知";
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    return [...counts.entries()].sort((a, b) => b[1] - a[1]);
  }, [rows]);

  const selected = useMemo(() => {
    if (!selectedId) return null;
    return allRows.find((r) => r.id === selectedId) ?? null;
  }, [allRows, selectedId]);

  // 仅使用当前事件所在行，表头和空白处不能沿用先前选中的工单。
  const selectContextRow = (target: EventTarget | null) => {
    const row = target instanceof Element ? target.closest<HTMLElement>("[data-work-order-id]") : null;
    const id = row?.dataset.workOrderId;
    if (!id || !rows.some((item) => item.id === id)) return false;
    setSelectedId(id);
    row?.focus({ preventScroll: true });
    return true;
  };

  /**
   * 审批角色的待办：按登录时选定的展示角色查对应状态。
   * 只统计全量里命中的条数（不受当前筛选影响），让审批人知道积压多少。
   */
  const pending = useMemo(() => {
    const statuses = pendingStatusesFor(activeRole);
    if (!statuses.length) return null;
    const hits = allRows.filter((r) => r.status != null && statuses.includes(r.status));
    return { statuses, count: hits.length };
  }, [allRows, activeRole]);

  const copy = async (text: Text, label: Text) => {
    const ok = await copyText(text);
    if (ok) toast(`已复制${label}`, { status: "success", duration: 2000 });
    else toast("复制失败", { status: "error", duration: 3000 });
  };

  /**
   * 可办理角色：
   * - 普通用户：只用本人拥有的角色（allRoles 是本人全部角色）；服务端还会校验角色归属与部门。
   * - 管理员：全部办理角色，可代任意角色操作（与 Python 老版一致）。
   */
  const processRoles = useMemo(
    () => {
      if (session.isAdmin) return [...PROCESS_ORDER_ROLES];
      // 同时拥有「视频后期审核」+「美工后期审批」时合并成「后期审批」，
      // 两个原始角色不再单独出现（否则同一个审批人会在下拉里看到三个选项）
      const merged = displayRoles(session.allRoles ?? session.roles);
      const filtered = merged.filter((r) => PROCESS_ORDER_ROLES.indexOf(r) >= 0);
      // 角色顺序按固定表排，避免每次渲染顺序变化
      return PROCESS_ORDER_ROLES.filter((r) => filtered.indexOf(r) >= 0);
    },
    [session.allRoles, session.roles, session.isAdmin],
  );

  /**
   * 头像旁可切换的角色：
   * - 普通用户：本人拥有的全部角色（含采购等仅建单角色 + 可办理角色）
   * - 管理员：全部可代办角色（含采购）
   * 只有一个时不做切换器，直接显示静态标签。
   */
  const switchableRoles = useMemo<Text[]>(() => {
    if (session.isAdmin) return [...ADMIN_DELEGATE_ROLES];
    const merged = displayRoles(session.allRoles ?? session.roles);
    const ordered = ADMIN_DELEGATE_ROLES.filter((r) => merged.includes(r));
    const rest = merged.filter((r) => !ordered.includes(r));
    return [...ordered, ...rest];
  }, [session.isAdmin, session.allRoles, session.roles]);

  /**
   * 管理员的登录角色是「管理员」，它本身不在可代办列表里。
   * 若此时 activeRole 不属于 switchableRoles，Select 会显示成占位文案（「选择一个项目」）。
   * 这里在挂载时把它落到第一个可代办角色，保证下拉框有选中值。
   */
  useEffect(() => {
    if (!session.isAdmin || switchableRoles.length === 0) return;
    // 函数式更新：只在当前值确实不在列表里才改，避免把自己反复 set 成同一个值
    setActiveRole((prev) => (switchableRoles.includes(prev) ? prev : switchableRoles[0]));
  }, [session.isAdmin, switchableRoles]);

  /** 切换当前身份：改 session.displayRole，办理弹窗默认用这个角色。 */
  const switchRole = (next: Text) => {
    setActiveRole(next);
    toast(`已切换为「${next}」`, { description: "后续办理将以该角色身份执行" });
  };

  /** 取当前选中工单（工具栏按钮与右键菜单共用）。 */
  const pickedRow = () => selected ?? (selectedId ? allRows.find((r) => r.id === selectedId) : null) ?? null;

  const needRow = () => {
    const row = pickedRow();
    if (!row) {
      toast("请先选中一行工单", { status: "information", duration: 2500 });
      return null;
    }
    return row;
  };

  const needAdmin = () => {
    if (!session.isAdmin || !session.adminToken) {
      toast("该操作需要管理员权限", { status: "error", duration: 3000 });
      return null;
    }
    return session.adminToken;
  };

  const openAdmin = (mode: "paths" | "delete" | "clean") => () => {
    if (!needRow() || !needAdmin()) return;
    if (readOnly && mode !== "paths") {
      toast(READ_ONLY_DELETE_REASON, { status: "information", duration: 3500 });
      return;
    }
    setAdminPanel(mode);
  };

  const openEdit = () => {
    const row = needRow();
    if (!row) return;
    if (!needAdmin()) return;
    if (readOnly) {
      toast(READ_ONLY_EDIT_REASON, { status: "information", duration: 3500 });
      return;
    }
    setEditor({
      mode: "edit",
      seed: {
        id: row.id,
        department: row.department ?? "",
        model: row.model ?? "",
        name: row.name ?? "",
        creator: row.creator ?? "",
        requester: row.requester ?? "",
        project_type: row.project_type ?? "",
        project_content: row.project_content ?? "",
        remarks: row.remarks ?? "",
      },
    });
  };

  const openPermission = () => {
    if (!needAdmin()) return;
    setPermissionOpen(true);
  };

  /** 创建工单反馈：只推送到外部系统，不回写本地库（与 Python 版一致）。 */
  const submitFeedback = async () => {
    const row = needRow();
    const token = needAdmin();
    if (!row || !token) return;
    try {
      const message = await orderFeedback(token, row.id);
      toast.success(message);
    } catch (err) {
      toast.error("创建工单反馈失败", {
        description: err instanceof Error ? err.message : String(err),
        duration: 6000,
      });
    }
  };

  const openProcess = () => {
    const row = selected ?? (selectedId ? allRows.find((r) => r.id === selectedId) : null);
    if (!row) {
      toast("请先选中一行工单", { status: "information", duration: 2500 });
      return;
    }
    if (!processRoles.length) {
      toast("当前身份没有办理权限", { status: "error", duration: 3000 });
      return;
    }
    setProcessId(row.id);
    // 打开时默认用右上角当前选中的身份；该身份不可办理时退回第一个可办理角色
    setProcessRole(processRoles.includes(activeRole) ? activeRole : processRoles[0]);
  };

  const navItems: { key: Page; label: Text; adminOnly: boolean }[] = [
    { key: "dashboard", label: "仪表盘", adminOnly: false },
    { key: "completed", label: "已完成", adminOnly: false },
    { key: "reports", label: "报表中心", adminOnly: false },
    { key: "logs", label: "日志中心", adminOnly: true },
    { key: "videoScan", label: "视频源扫描", adminOnly: true },
    { key: "settings", label: "系统设置", adminOnly: true },
    { key: "dbCheck", label: "数据库检查", adminOnly: true },
  ];

    const goto = (key: Page) => {
    // 五个导航项都已是真实页面，不再有占位分支
    setPage(key);
  };

  // 同一秒、同一人、同一动作可能产生多条日志（后端不去重），
  // 所以按「内容 + 出现序号」拼 key，既稳定又保证唯一
  const logRows = useMemo(() => {
    const seen = new Map<Text, number>();
    return logs.map((log) => {
      const base = `${String(log.timestamp)}-${String(log.action_type)}-${String(log.user_name)}`;
      const nth = (seen.get(base) ?? 0) + 1;
      seen.set(base, nth);
      return { log, key: `${base}#${nth}` };
    });
  }, [logs]);

  return (
    <div className="flex h-full w-full flex-col bg-background-full">
      <header className="flex h-[52px] flex-none items-center gap-5 border-b border-separator-border bg-background-secondary-default px-4">
        <div className="flex flex-none items-center gap-2 text-sm font-medium tracking-tight text-text-primary">
          <span className="grid size-6 place-items-center rounded-md bg-accent-500/15">
            <RiFlashlightLine className="size-3.5 text-accent-400" aria-hidden />
          </span>
          工单系统
        </div>
        <nav className="flex h-full items-center gap-0.5">
          {navItems
            .filter((n) => !n.adminOnly || session.isAdmin)
            .map((n) => (
              <button
                key={n.key}
                type="button"
                onClick={() => goto(n.key)}
                className={cx("relative flex h-full items-center px-3 text-body-2-regular transition-colors  leading-normal tracking-normal", page === n.key
                    ? "font-semibold text-text-primary"
                    : "text-text-secondary hover:text-text-primary")}
              >
                {n.label}
                {page === n.key && (
                  <span className="absolute inset-x-2 bottom-0 h-[2px] rounded-t-full bg-accent-500" />
                )}
              </button>
            ))}
        </nav>

        <div className="ml-auto flex items-center gap-2">
          <span className="flex items-center gap-1.5 text-body-2-regular text-text-primary tracking-normal leading-normal">
            <RiUserLine className="size-3.5 text-text-secondary" />
            {session.userName}
          </span>
          {switchableRoles.length > 1 ? (
            // 多角色用户：头像旁直接切换当前身份，切换后按钮与可办理动作随之变化
            <div className="w-[128px]" title="切换当前角色">
              <Select
                aria-label="切换当前角色"
                selectedKey={switchableRoles.includes(activeRole) ? activeRole : null}
                onSelectionChange={(key) => {
                  if (key != null) switchRole(String(key));
                }}
              >
                {switchableRoles.map((each) => (
                  <SelectItem key={each} id={each} textValue={each}>
                    {each}
                  </SelectItem>
                ))}
              </Select>
            </div>
          ) : (
            <span className="rounded-md bg-accent-500/15 px-2 py-0.5 text-caption-2-semibold text-accent-300 tracking-normal leading-normal">
              {activeRole}
            </span>
          )}
          {/* 产线标签：最多内联展示 2 个，超出时通过弹层展示全部，避免横向滚动条遮挡文字。 */}
          <div className="flex min-w-0 items-center gap-1" title={session.departments.join("、")}>
            {session.departments.slice(0, 2).map((d) => (
              <span
                key={d}
                className="shrink-0 rounded-md bg-background-tertiary-default px-2 py-0.5 text-caption-2-regular text-text-secondary tracking-normal leading-normal"
                title={d}
              >
                {d}
              </span>
            ))}
            {session.departments.length > 2 ? (
              <PopoverTrigger>
                <button
                  type="button"
                  className="shrink-0 cursor-pointer rounded-md border border-border-button-default bg-background-secondary-default px-2 py-0.5 text-caption-2-medium text-accent-300 transition-colors hover:border-accent-500/60 hover:bg-background-tertiary-default tracking-normal leading-normal"
                  title="点击查看全部产线"
                >
                  +{session.departments.length - 2} 产线
                </button>
                <Popover placement="bottom end" className="w-[300px]" aria-label="已分配产线列表">
                  <PopoverHeader
                    title={`已分配产线（共 ${session.departments.length} 个）`}
                  />
                  <div className="flex flex-wrap gap-1.5">
                    {session.departments.map((d) => (
                      <span
                        key={d}
                        className="rounded-md border border-separator-border bg-background-tertiary-default px-2 py-0.5 text-caption-2-regular text-text-primary tracking-normal leading-normal"
                      >
                        {d}
                      </span>
                    ))}
                  </div>
                </Popover>
              </PopoverTrigger>
            ) : null}
          </div>
          {session.isAdmin && (
            <Button
              variant="ghost"
              size="xs"
              leadingIcon={RiFileList3Line}
              onClick={() => {
                // 任务面板固定在仪表盘右栏，这里负责把人带回仪表盘
                setPage("dashboard");
              }}
              title="任务面板在仪表盘右栏，点击返回查看"
            >
              任务
            </Button>
          )}
          {session.isAdmin ? (
            <Button
              variant="ghost"
              size="xs"
              leadingIcon={RiFolderLine}
              onClick={openPermission}
              title="检查各角色对网络盘基础目录的读写权限"
            >
              路径权限
            </Button>
          ) : null}
          <span className="text-xs text-text-secondary">{boot.app_version}</span>
          <Button
            variant="danger"
            size="xs"
            leadingIcon={RiLogoutBoxRLine}
            onClick={() => {
              // 管理员注销时同时作废 Rust 侧会话
              if (session.isAdmin) void adminLogout().catch(() => undefined);
              onLogout();
            }}
          >
            注销
          </Button>
        </div>
      </header>

      <main className="min-h-0 min-w-0 flex-1 overflow-hidden p-4">
        {/* 二级页按需加载：首屏只带仪表盘，切页时才拉对应 chunk。
            分支条件与原来完全一致，只是包了一层 Suspense。 */}
        <Suspense fallback={<PageFallback />}>
        {page === "logs" && session.isAdmin && session.adminToken ? (
          <LazyLogsCenter adminToken={session.adminToken} />
        ) : page === "videoScan" && session.isAdmin && session.adminToken ? (
          <LazyVideoScanPanel adminToken={session.adminToken} />
        ) : page === "settings" && session.isAdmin && session.adminToken ? (
          <LazySettingsCenter adminToken={session.adminToken} />
        ) : page === "dbCheck" && session.isAdmin && session.adminToken ? (
          <LazyDbCheckPanel adminToken={session.adminToken} />
        ) : page === "completed" ? (
          <CompletedPageWrap>
            <LazyCompletedGallery session={{ isAdmin: session.isAdmin, adminToken: session.adminToken, departments: session.departments }} />
          </CompletedPageWrap>
        ) : page === "reports" ? (
          <LazyReportCenter departments={session.departments} />
        ) : (
          <div className="flex h-full min-h-0 min-w-0 flex-col gap-3">
            <FilterBar
              filters={filters}
              onChange={setFilters}
              departments={session.departments}
              creators={creators}
              onSearch={() => refresh()}
              onReset={() => setFilters(defaultFilters())}
              onRefresh={() => refresh()}
              loading={loading}
              autoRefresh={autoRefresh}
              onToggleAutoRefresh={toggleAutoRefresh}
            />

            {readOnly ? (
              <div className="rounded-lg border border-status-orange-text/35 bg-status-yellow-background px-3 py-1.5 text-caption-2-regular text-status-yellow-text tracking-normal leading-normal">
                NAS 只读模式：程序只读取素材盘，不会创建、修改、移动或删除任何文件。写盘类操作已禁用。
              </div>
            ) : (
              <div className="rounded-lg border border-status-rose-text/40 bg-status-rose-background px-3 py-1.5 text-caption-2-regular text-text-error-primary tracking-normal leading-normal">
                NAS 可写模式：程序会对素材盘执行创建、移动与删除操作，请谨慎确认后执行写盘类动作。
              </div>
            )}
            {error ? (
              <div className="rounded-lg border border-status-rose-text/40 bg-status-rose-background px-3 py-2 text-xs text-text-error-primary">
                {error}
              </div>
            ) : null}

            <div
              className="wms-dash-grid grid min-h-0 min-w-0 flex-1 grid-cols-[236px_minmax(0,1fr)_248px] gap-3"
              data-log-collapsed={logCollapsed ? "true" : "false"}
              data-log-shown={logShown ? "true" : "false"}
            >
              <section className="wms-log-rail flex min-h-0 flex-col rounded-xl border border-separator-border bg-background-primary-default">
                <div className="flex flex-none items-center justify-between border-b border-separator-border px-3 py-2">
                  <span className="text-xs font-semibold text-text-primary">实时操作记录</span>
                  <div className="flex items-center gap-1.5">
                    <span className="text-caption-2-regular text-text-tertiary tracking-normal leading-normal">{session.isAdmin ? "全部" : "我的"}</span>
                    <button
                      type="button"
                      onClick={toggleLog}
                      className="grid size-5 place-items-center rounded text-text-tertiary transition-colors hover:bg-background-secondary-hover hover:text-text-primary"
                      title="收起操作记录"
                      aria-label="收起操作记录"
                      aria-expanded={logShown}
                    >
                      <RiArrowLeftDoubleLine className="size-3.5" aria-hidden />
                    </button>
                  </div>
                </div>
                <div className="min-h-0 flex-1 overflow-y-auto px-2.5 py-1">
                  {logs.length === 0 ? (
                    <div className="px-1 py-8 text-center text-xs leading-relaxed text-text-secondary">
                      暂无操作记录
                    </div>
                  ) : null}
                  <ul className="divide-y divide-separator-border">
                    {logRows.map(({ log, key }) => {
                      const oid = extractOrderIdFromLog(log);
                      const content = (
                        <>
                          {/* 第一行：动作名可换两行，时间固定右侧，避免长动作名被截成「美工后期审...」 */}
                          <div className="flex items-start gap-2">
                            <span className="line-clamp-2 min-w-0 flex-1 text-caption-1-medium leading-[1.45] text-text-primary tracking-normal">
                              {log.action_type}
                            </span>
                            <span className="shrink-0 pt-px font-mono text-caption-2-regular leading-[1.6] tabular-nums text-text-tertiary tracking-normal">
                              {shortTs(log.timestamp)}
                            </span>
                          </div>
                          {/* 第二行：用户名 + 可选工单号角标 */}
                          <div className="mt-0.5 flex items-center justify-between gap-2 text-caption-2-regular leading-tight text-text-tertiary tracking-normal">
                            <span className="truncate">{log.user_name ?? "--"}</span>
                            {oid ? (
                              <span className="shrink-0 rounded bg-accent-500/15 px-1.5 py-px font-mono text-[10px] text-accent-300">
                                #{oid}
                              </span>
                            ) : null}
                          </div>
                        </>
                      );
                      return (
                        <li
                          key={key}
                          className="py-1"
                          title={
                            (log.user_name ?? "") + " " + shortTs(log.timestamp) +
                            (log.details ? `\n${log.details}` : "")
                          }
                        >
                          {oid ? (
                            <button
                              type="button"
                              onClick={() => {
                                setSelectedId(oid);
                                setDetailId(oid);
                              }}
                              className="block w-full rounded px-1 py-0.5 text-left transition-colors hover:bg-background-secondary-hover"
                            >
                              {content}
                            </button>
                          ) : (
                            <div className="px-1 py-0.5">{content}</div>
                          )}
                        </li>
                      );
                    })}
                  </ul>
                </div>
              </section>

              <section className="flex min-h-0 min-w-0 flex-col gap-2">
                <div className="flex flex-wrap items-center gap-2">
                  {canCreate ? (
                    <Button
                      variant="primary"
                      size="small"
                      leadingIcon={RiAddLine}
                      onClick={() => setEditor({ mode: "create" })}
                      title="创建新工单（采购 / 运营 / 销售）"
                    >
                      创建新工单
                    </Button>
                  ) : null}
                  {canProcess ? (
                    <Button
                      variant="primary"
                      size="small"
                      leadingIcon={RiEditLine}
                      onClick={openProcess}
                      title={selectedId ? "按当前角色办理选中的工单" : "请先选中一行工单"}
                    >
                      办理
                    </Button>
                  ) : null}
                  {session.isAdmin ? (
                    <>
                      <Button
                        variant="secondary"
                        size="small"
                        leadingIcon={RiEditLine}
                        onClick={openEdit}
                        disabled={readOnly}
                        title={readOnly ? READ_ONLY_EDIT_REASON : "编辑工单（含网络盘目录迁移）"}
                      >
                        编辑
                      </Button>
                      <Button variant="secondary" size="small" leadingIcon={RiFolderLine} onClick={openAdmin("paths")} title="检查该工单的全部网络盘路径">
                        检查路径
                      </Button>
                      <Button variant="secondary" size="small" leadingIcon={RiFeedbackLine} onClick={submitFeedback} title="推送一张反馈单到外部工单系统">
                        创建工单反馈
                      </Button>
                      <Button variant="secondary" size="small" leadingIcon={RiAddLine} onClick={() => setEditor({ mode: "create" })} title="新增工单">
                        新增工单
                      </Button>
                      <Button
                        variant="secondary"
                        size="small"
                        leadingIcon={RiDeleteBinLine}
                        onClick={openAdmin("delete")}
                        disabled={readOnly}
                        title={readOnly ? READ_ONLY_DELETE_REASON : "删除工单及其网络盘文件（不可恢复）"}
                      >
                        删除工单
                      </Button>
                      <Button
                        variant="secondary"
                        size="small"
                        leadingIcon={RiBrushLine}
                        onClick={openAdmin("clean")}
                        disabled={readOnly}
                        title={readOnly ? READ_ONLY_DELETE_REASON : "清理 02视频部 源文件目录（保留 .drp）"}
                      >
                        清理视频源
                      </Button>
                    </>
                  ) : null}
                  <span className="ml-auto flex items-center gap-2 text-xs text-text-secondary">
                    {/* 收起状态显示按钮；窗口变窄时日志栏被 CSS 自动隐藏，
                        这里也始终保留一个入口，避免"关了就找不回来" */}
                    <Button
                      variant="secondary"
                      size="xs"
                      leadingIcon={RiLayoutLeftLine}
                      onClick={toggleLog}
                      title={logShown ? "收起左侧的实时操作记录" : "展开左侧的实时操作记录"}
                      aria-expanded={logShown}
                      className={logShown ? "wms-log-toggle-always" : undefined}
                    >
                      {logShown ? "收起记录" : "操作记录"}
                    </Button>
                    <span>
                      共 <span className="tabular-nums">{rows.length}</span> 条
                      {rows.length === allRows.length ? "" : ` / ${allRows.length}`}
                    </span>
                  </span>
                </div>
                {/* ContextMenuTrigger 渲染成 `display: contents`，
                    它自身的 flex-1 / min-h-0 不参与布局，高度链会在这里断开。
                    因此把 flex 约束放到内层 div 上：外层的 flex-1 只是占位，
                    真正撑住高度的是这里的 min-h-0 + flex-1。 */}
                <ContextMenuTrigger className="block min-h-0 min-w-0 flex-1">
                  <div
                    className="flex h-full min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-xl border border-separator-border bg-background-primary-default"
                    onContextMenuCapture={(event) => {
                      if (!selectContextRow(event.target)) event.preventDefault();
                    }}
                    onKeyDownCapture={(event) => {
                      if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
                        if (!selectContextRow(event.target)) event.preventDefault();
                      }
                    }}
                    onPointerDown={(event) => {
                      if (event.pointerType === "touch" && !selectContextRow(event.target)) event.stopPropagation();
                    }}
                  >
                    {/* BoardUI Table primitive：react-aria 负责语义与键盘导航，
                        列宽仍由 colgroup 控制（名称列吃剩余空间）。
                        外层 div 持有滚动容器 ref，供窗口化计算可视区。 */}
                    <div ref={tableScrollRef} className="h-full min-h-0 overflow-y-auto">
                    {/* 1060 = 固定列 856 + 名称列 204：名称正文（去 20px 内边距）仍有 184px。
                        再窄会让名称列低于验收约定的 180px 正文宽度。 */}
                    <Table
                      aria-label="工单列表"
                      size="sm"
                      className="wms-orders-table min-w-[1060px] table-fixed [&_td]:overflow-hidden"
                      containerClassName="min-w-0"
                      selectionMode="single"
                      selectedKeys={selectedId ? [selectedId] : []}
                      onSelectionChange={(keys) => {
                        const first = [...keys][0];
                        setSelectedId(first ? String(first) : null);
                      }}
                    >
                      <TableHeader>
                        <TableColumn id="id" className="w-[116px]">
                          <SortHeader label="ID" sortKey="id" current={sortState} onToggle={toggleSort} />
                        </TableColumn>
                        {/* 列宽依据库里实际数据分布（971 条）：
                            型号中位 11 字符、P90 18、最长 59 → 120px 显示多数，超出靠 title 提示。
                            进度列文案最长 6 字（美工重新制作），胶囊内部固定占 74px；
                            实测 184px 时 7 字仍溢出 2px，故给 192px（7 字完整 + 8px 余量）。 */}
                        <TableColumn id="department" className="w-[112px]">
                          <SortHeader label="产线" sortKey="department" current={sortState} onToggle={toggleSort} />
                        </TableColumn>
                        <TableColumn id="model" className="w-[120px]">
                          <SortHeader label="型号" sortKey="model" current={sortState} onToggle={toggleSort} />
                        </TableColumn>
                        <TableColumn id="name" isRowHeader>
                          <SortHeader label="名称" sortKey="name" current={sortState} onToggle={toggleSort} />
                        </TableColumn>
                        <TableColumn id="creator" className="w-[62px]">
                          <SortHeader label="发起人" sortKey="creator" current={sortState} onToggle={toggleSort} />
                        </TableColumn>
                        <TableColumn id="requester" className="w-[62px]">
                          <SortHeader label="需求人" sortKey="requester" current={sortState} onToggle={toggleSort} />
                        </TableColumn>
                        <TableColumn id="art" className="w-[192px]">
                          <SortHeader label="美工进度" sortKey="art_progress" current={sortState} onToggle={toggleSort} />
                        </TableColumn>
                        <TableColumn id="edit" className="w-[192px]">
                          <SortHeader label="剪辑进度" sortKey="edit_progress" current={sortState} onToggle={toggleSort} />
                        </TableColumn>
                      </TableHeader>
                      <TableBody
                        renderEmptyState={() => (
                          <div className="px-4 py-10 text-center text-xs text-text-secondary">
                            {loading
                              ? "正在加载工单..."
                              : filters.dateField === "completed"
                                ? "当前筛选条件下无已完成工单（按完成时间筛选，未完成的工单不显示）"
                                : "当前筛选条件下无符合条件的工单"}
                          </div>
                        )}
                      >
                        {/* 窗口化：上占位撑出已滚过的距离。
                            `<tr>` 的 height 只是个建议值，会被 td 的 padding 撑大；
                            这里用 line-height:0 + 无内边距把它钉成精确像素，
                            否则总高度会随渲染行数漂移，滚动条长度跟着变。 */}
                        {virtual.padTop > 0 ? (
                          <TableRow aria-hidden className="pointer-events-none border-0">
                            <TableCell
                              colSpan={8}
                              style={{ height: virtual.padTop, padding: 0, lineHeight: 0, fontSize: 0 }}
                            />
                          </TableRow>
                        ) : null}
                        {visibleRows.map((r) => (
                          <TableRow
                            key={r.id}
                            id={r.id}
                            data-work-order-id={r.id}
                            className="wms-table-row cursor-default hover:bg-background-secondary-hover selected:bg-accent-500/15"
                            onDoubleClick={() => setDetailId(r.id)}
                          >
                            {/* 单元格内容被 truncate 截断时，用内层 span 的 title 提供全文提示 */}
                            <TableCell className="truncate font-mono text-xs tabular-nums text-accent-300">
                              <span title={r.id}>{r.id}</span>
                            </TableCell>
                            <TableCell className="truncate text-text-primary">
                              <span title={r.department ?? ""}>{r.department ?? ""}</span>
                            </TableCell>
                            <TableCell className="truncate text-text-primary">
                              <span title={r.model ?? ""}>{r.model ?? ""}</span>
                            </TableCell>
                            <TableCell className="truncate text-text-primary">
                              <span title={r.name ?? ""}>{r.name ?? ""}</span>
                            </TableCell>
                            <TableCell className="truncate text-text-secondary">
                              <span title={r.creator ?? ""}>{r.creator ?? ""}</span>
                            </TableCell>
                            <TableCell className="truncate text-text-secondary">
                              <span title={r.requester ?? "没有设置"}>
                                {r.requester ? r.requester : "没有设置"}
                              </span>
                            </TableCell>
                            <TableCell>
                              <StatusPill status={r.art_progress} title={r.art_progress ?? undefined} />
                            </TableCell>
                            <TableCell>
                              <StatusPill status={r.edit_progress} title={r.edit_progress ?? undefined} />
                            </TableCell>
                          </TableRow>
                        ))}
                        {/* 窗口化：下占位撑出还没滚到的距离（同上，钉成精确像素） */}
                        {virtual.padBottom > 0 ? (
                          <TableRow aria-hidden className="pointer-events-none border-0">
                            <TableCell
                              colSpan={8}
                              style={{ height: virtual.padBottom, padding: 0, lineHeight: 0, fontSize: 0 }}
                            />
                          </TableRow>
                        ) : null}
                      </TableBody>
                    </Table>
                    </div>
                  </div>
                  {/* 右键菜单挂在表格外：表格内不能放 div 包裹层，否则 <tbody> 结构失效 */}
                  {selected ? (
                    <ContextMenu aria-label="工单操作" className="w-64">
                      <ContextMenuItem id="detail" icon={RiFileList3Line} onAction={() => setDetailId(selected.id)}>
                        查看工单详情
                      </ContextMenuItem>
                      <ContextMenuItem id="copy-id" icon={RiClipboardLine} onAction={() => void copy(selected.id, "工单ID")}>
                        复制工单ID
                      </ContextMenuItem>
                      <ContextMenuItem
                        id="copy-name"
                        icon={RiClipboardLine}
                        onAction={() => void copy((selected.model ?? "") + (selected.name ?? ""), "产品全称")}
                      >
                        复制产品全称
                      </ContextMenuItem>
                      <ContextMenuSeparator />
                      {canProcess ? (
                        <ContextMenuItem id="process" icon={RiEditLine} onAction={openProcess}>
                          办理此工单
                        </ContextMenuItem>
                      ) : null}
                      {session.isAdmin ? (
                        <>
                          <ContextMenuItem
                            id="edit"
                            icon={RiEditLine}
                            isDisabled={readOnly}
                            textValue="编辑此工单"
                            aria-label="编辑此工单"
                            aria-describedby={readOnly ? "order-menu-edit-readonly" : undefined}
                            onAction={openEdit}
                          >
                            编辑此工单
                            {readOnly ? (
                              <span id="order-menu-edit-readonly" className="block whitespace-normal text-body-2-regular text-text-secondary tracking-normal leading-normal">
                                {READ_ONLY_EDIT_REASON}
                              </span>
                            ) : null}
                          </ContextMenuItem>
                          <ContextMenuItem id="paths" icon={RiFolderLine} onAction={openAdmin("paths")}>
                            路径与文件检查
                          </ContextMenuItem>
                          <ContextMenuItem
                            id="delete"
                            icon={RiDeleteBinLine}
                            variant="danger"
                            isDisabled={readOnly}
                            textValue="删除工单"
                            aria-label="删除工单"
                            aria-describedby={readOnly ? "order-menu-delete-readonly" : undefined}
                            onAction={openAdmin("delete")}
                          >
                            删除工单
                            {readOnly ? (
                              <span id="order-menu-delete-readonly" className="block whitespace-normal text-body-2-regular text-text-secondary tracking-normal leading-normal">
                                {READ_ONLY_DELETE_REASON}
                              </span>
                            ) : null}
                          </ContextMenuItem>
                          <ContextMenuItem
                            id="clean"
                            icon={RiBrushLine}
                            variant="danger"
                            isDisabled={readOnly}
                            textValue="清理视频源"
                            aria-label="清理视频源"
                            aria-describedby={readOnly ? "order-menu-clean-readonly" : undefined}
                            onAction={openAdmin("clean")}
                          >
                            清理视频源
                            {readOnly ? (
                              <span id="order-menu-clean-readonly" className="block whitespace-normal text-body-2-regular text-text-secondary tracking-normal leading-normal">
                                {READ_ONLY_DELETE_REASON}
                              </span>
                            ) : null}
                          </ContextMenuItem>
                        </>
                      ) : null}
                    </ContextMenu>
                  ) : null}
                </ContextMenuTrigger>
              </section>

              <aside className="flex min-h-0 flex-col gap-3">
                {/* 审批角色：直接给出"有几单等我审"，点一下筛出这些单；
                    整卡可点，所以补 role/tabIndex/键盘处理保证键盘可达 */}
                {pending ? (
                  <button
                    type="button"
                    className={cx("w-full cursor-pointer rounded-xl border px-3 py-2.5 text-left outline-none transition-colors focus-visible:ring-2 focus-visible:ring-border-focus-ring ", pending.count
                        ? "border-status-yellow-text/25 bg-status-yellow-background/80 hover:bg-status-yellow-background"
                        : "border-separator-border bg-background-primary-default hover:bg-background-secondary-hover")}
                    onClick={() => {
                      // 待审可能跨两个状态（合并角色），单值下拉装不下，
                      // 所以走关键字以外的路径：直接切到这些状态里的第一个
                      setFilters({ ...filters, status: pending.statuses[0] ?? ALL_STATUSES });
                    }}
                    title={`待审状态：${pending.statuses.join("、")}（点击按第一个状态筛选）`}
                  >
                    <div className="flex items-baseline justify-between">
                      <span className="text-xs font-semibold text-text-primary">我的待审</span>
                      <span
                        className={cx("font-mono text-lg font-semibold tabular-nums ", pending.count ? "text-status-yellow-text" : "text-status-lime-text")}
                      >
                        {pending.count}
                      </span>
                    </div>
                    <div className="mt-0.5 text-caption-2-regular text-text-secondary tracking-normal leading-normal">
                      {pending.count
                        ? `${pending.statuses.join(" / ")} · 待处理`
                        : "当前没有待审工单"}
                    </div>
                  </button>
                ) : null}

                <section className="rounded-xl border border-separator-border bg-background-primary-default">
                  <div className="flex items-center justify-between border-b border-separator-border px-3 py-2">
                    <span className="text-xs font-semibold text-text-primary">工单统计</span>
                    <span className="font-mono text-sm font-medium tabular-nums text-accent-500">{rows.length}</span>
                  </div>
                  <div className="p-3 text-xs">
                    <div className="max-h-[260px] space-y-1 overflow-y-auto pr-1">
                      {stats.map(([status, count]) => {
                        const share = rows.length ? Math.round((count / rows.length) * 100) : 0;
                        const active = filters.status === status;
                        return (
                          <button
                            key={status}
                            type="button"
                            onClick={() =>
                              setFilters({ ...filters, status: active ? ALL_STATUSES : status })
                            }
                            title={active ? "点击恢复全部状态" : `点击仅看「${status}」`}
                            className={cx("flex w-full items-center gap-2 rounded-md px-1.5 py-0.5 text-left transition-colors ", active
                                ? "bg-accent-500/20 text-text-primary"
                                : "hover:bg-background-secondary-hover")}
                          >
                            <span
                              className={cx("min-w-0 flex-1 truncate ", active ? "font-medium text-accent-300" : "text-text-secondary")}
                              title={status}
                            >
                              {status}
                            </span>
                            <span className="w-8 shrink-0 text-right font-mono tabular-nums text-text-primary">
                              {count}
                            </span>
                            <span className="w-8 shrink-0 text-right font-mono text-caption-2-regular tabular-nums text-text-tertiary tracking-normal leading-[1.3333]">
                              {share}%
                            </span>
                          </button>
                        );
                      })}
                      {stats.length === 0 ? <div className="text-text-secondary">暂无数据</div> : null}
                    </div>
                  </div>
                </section>

                <TaskPanel isTauri={isTauri} />
              </aside>
            </div>

            {selected ? (
              <div className="flex items-center gap-3 rounded-lg border border-separator-border bg-background-secondary-default px-3 py-1.5 text-xs text-text-secondary">
                <RiCheckLine className="size-4 text-accent-500" />
                <span>已选中</span>
                <span className="font-mono text-accent-300">{selected.id}</span>
                <span>
                  {selected.model} {selected.name}
                </span>
                <Button variant="ghost" size="xs" onClick={() => setDetailId(selected.id)}>
                  查看详情
                </Button>
                <span className="ml-auto">双击行或右键「查看工单详情」打开</span>
              </div>
            ) : null}
          </div>
        )}
        </Suspense>
      </main>

      <OrderDetailDrawer
        orderId={detailId}
        onClose={() => setDetailId(null)}
        isAdmin={session.isAdmin}
        canProcess={canProcess}
        onProcess={(id) => {
          if (!processRoles.length) {
            toast("当前身份没有办理权限", { status: "error", duration: 3000 });
            return;
          }
          setDetailId(null);
          setSelectedId(id);
          setProcessId(id);
          setProcessRole(processRoles.includes(activeRole) ? activeRole : processRoles[0]);
        }}
      />
      {permissionOpen && session.adminToken ? (
        <PermissionPanel
          adminToken={session.adminToken}
          departments={boot.departments}
          onClose={() => setPermissionOpen(false)}
        />
      ) : null}
      {adminPanel && selectedId && session.adminToken ? (
        <AdminPanel
          mode={adminPanel}
          orderId={selectedId}
          adminToken={session.adminToken}
          onClose={() => setAdminPanel(null)}
          onChanged={() => refresh()}
        />
      ) : null}
      {editor ? (
        <OrderEditor
          mode={editor.mode}
          adminToken={session.adminToken}
          role={
            CREATE_ORDER_ROLES.includes(activeRole)
              ? activeRole
              : ((session.allRoles ?? session.roles).find((r) => CREATE_ORDER_ROLES.includes(r)) ?? activeRole)
          }
          userName={session.userName}
          departments={boot.departments}
          seed={editor.seed}
          onClose={() => setEditor(null)}
          onSaved={(message) => {
            setEditor(null);
            toast.success(message);
            refresh();
          }}
        />
      ) : null}
      {processId ? (
        <div className="absolute inset-0 z-40">
          <ProcessDialog
            orderId={processId}
            role={processRole}
            roles={processRoles}
            onRoleChange={setProcessRole}
            userName={session.userName}
            adminToken={session.adminToken}
            allowRoleSwitch={session.isAdmin}
            onClose={() => setProcessId(null)}
            onDone={() => refresh()}
          />
        </div>
      ) : null}
      <Toaster position="top-end" />
    </div>
  );
}

function CompletedPageWrap({ children }: { children: ReactNode }) {
  return <div className="h-full min-h-0 w-full">{children}</div>;
}
