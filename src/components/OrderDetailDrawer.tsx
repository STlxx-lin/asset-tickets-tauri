import { useCallback, useEffect, useMemo, useState } from "react";
import type { ReactNode } from "react";
import {
  RiCheckLine,
  RiCloseLine,
  RiCollapseDiagonalLine,
  RiErrorWarningLine,
  RiExpandDiagonalLine,
  RiFolderOpenLine,
  RiPlayLine,
} from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { Drawer, DrawerBody, DrawerHeader } from "@/components/base/drawer/drawer";
import { toast } from "@/components/base/toast/toast";
import { copyText, fetchWorkOrderDetail, openExternal, openOrderRawRoot } from "../lib/api";
import type { OrderLog, WorkOrderDetail } from "../lib/types";
import type { Text } from "../lib/alias";
import { StatusPill } from "./StatusPill";
import { Card, Field, InlineSpinner } from "./ui-bits";

import { cx } from "@/utils/cx";
const IGNORED_KEYS = new Set(["工单ID", "角色", "action_type", "user_name", "timestamp"]);

/**
 * 日志明细渲染：与 work_order_detail.format_log_details 规则一致。
 * - key=value 以 ", " 分隔，忽略工单ID/角色/action_type/user_name/timestamp
 * - URL -> 可点击链接；源路径/目标路径 -> 绿色等宽；产品标题/关键词 -> 琥珀色
 */
function LogDetails({ details }: { details: Text | null }) {
  if (!details) return null;
  const rows = details
    .split(", ")
    .map((part) => part.split("="))
    .filter((pair) => pair.length >= 2)
    .map(([k, ...rest]) => [k.trim(), rest.join("=").trim()] as const)
    .filter(([k, v]) => !IGNORED_KEYS.has(k) && v.length > 0);

  if (rows.length === 0) {
    return <div className="mt-1 text-caption-2-regular text-text-secondary tracking-normal leading-normal">{details}</div>;
  }

  return (
    <div className="mt-1 space-y-0.5">
      {rows.map(([k, v]) => {
        if (k === "URL") {
          const isHttp = /^https?:\/\//i.test(v);
          return (
            <div key={k} className="text-caption-2-regular text-text-secondary tracking-normal leading-normal">
              <span>{k}: </span>
              {isHttp ? (
                <button
                  type="button"
                  className="text-accent-500 underline-offset-2 hover:underline"
                  onClick={() => openExternal(v)}
                >
                  {v}
                </button>
              ) : (
                <span className="text-text-primary">{v}</span>
              )}
            </div>
          );
        }
        if (k === "源路径" || k === "目标路径") {
          return (
            <div key={k} className="text-caption-2-regular text-text-secondary tracking-normal leading-normal">
              <span>{k}: </span>
              <div className="font-mono text-caption-2-regular text-status-lime-text tracking-normal leading-normal" data-selectable>
                {v}
              </div>
            </div>
          );
        }
        const highlight = k === "产品标题" || k === "关键词";
        return (
          <div key={k} className="text-caption-2-regular text-text-secondary tracking-normal leading-normal">
            <span>{k}: </span>
            <span className={highlight ? "font-semibold text-status-yellow-text" : "text-text-primary"}>{v}</span>
          </div>
        );
      })}
    </div>
  );
}

type DrawerProps = {
  orderId: Text | null;
  onClose: () => void;
  isAdmin: boolean;
  canProcess?: boolean;
  onProcess?: (orderId: Text) => void;
};

const ART_STEPS = [
  "美工待领取",
  "正在设计",
  "设计完成",
  "美工分发",
  "美工审批",
  "已被领取",
] as const;

const EDIT_STEPS = [
  "剪辑待领取",
  "正在剪辑",
  "视频审核中",
  "后期审完",
  "剪辑分发",
  "已被领取",
] as const;

function StepTrack({
  title,
  steps,
  finished,
}: {
  title: Text;
  steps: readonly Text[];
  finished: string[];
}) {
  const doneSet = new Set(finished);
  return (
    <div className="space-y-2">
      <div className="text-caption-2-semibold text-text-secondary tracking-normal leading-normal">{title}</div>
      <div className="flex items-start">
        {steps.map((step, idx) => {
          const done = doneSet.has(step);
          const nextDone = idx < steps.length - 1 && doneSet.has(steps[idx + 1]);
          return (
            <div key={step} className="flex flex-1 items-start">
              <div className="flex min-w-0 flex-1 flex-col items-center text-center">
                <div className="flex w-full items-center">
                  <div
                    className={cx("h-[2px] flex-1 ", idx === 0
                        ? "bg-transparent"
                        : done
                          ? "bg-status-lime-text/70"
                          : "bg-background-tertiary-default")}
                  />
                  <span
                    className={cx("grid size-5 shrink-0 place-items-center rounded-full border text-caption-2-semibold transition-colors  leading-normal tracking-normal", done
                        ? "border-status-lime-text bg-status-lime-text/20 text-status-lime-text"
                        : "border-border-button-default bg-background-secondary-default text-text-secondary")}
                  >
                    {done ? <RiCheckLine className="size-3" /> : idx + 1}
                  </span>
                  <div
                    className={cx("h-[2px] flex-1 ", idx === steps.length - 1
                        ? "bg-transparent"
                        : done && nextDone
                          ? "bg-status-lime-text/70"
                          : "bg-background-tertiary-default")}
                  />
                </div>
                <span
                  className={cx("mt-1.5 text-caption-2-regular leading-tight  tracking-normal", done ? "font-medium text-status-lime-text" : "text-text-secondary opacity-75")}
                >
                  {step}
                </span>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}

/**
 * 只读工单详情抽屉：对应 work_order_detail.WorkOrderDetailDialog。
 * 渲染退回意见卡、状态头卡、业务信息（含期望完成）、6 步处理流转进度节点、操作日志及快捷办理入口。
 */
export function OrderDetailDrawer({ orderId, onClose, isAdmin, canProcess, onProcess }: DrawerProps) {
  const [detail, setDetail] = useState<WorkOrderDetail | null>(null);
  const [error, setError] = useState<Text | null>(null);
  const [loading, setLoading] = useState(false);
  const [logsOpen, setLogsOpen] = useState(true);

  const [expanded, setExpanded] = useState(false);
  const [openingDir, setOpeningDir] = useState(false);

  const load = useCallback(async (id: Text) => {
    setLoading(true);
    setError(null);
    try {
      setDetail(await fetchWorkOrderDetail(id));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (!orderId) {
      setDetail(null);
      return;
    }
    load(orderId);
  }, [orderId, load]);

  // 同一秒、同一人、同一动作的日志可能重复（后端不去重），按「内容 + 序号」拼唯一 key。
  // 必须在 early return 之前调用 hook。
  const logKeys = useMemo(() => {
    const seen = new Map<string, number>();
    return (detail?.logs ?? []).map((log) => {
      const base = `${String(log.timestamp)}-${String(log.action_type)}-${String(log.user_name)}`;
      const nth = (seen.get(base) ?? 0) + 1;
      seen.set(base, nth);
      return `${base}#${nth}`;
    });
  }, [detail]);

  if (!orderId) return null;

  const order = detail?.order;
  const productName = `${order?.model ?? ""}${order?.name ?? ""}`;
  const logs: OrderLog[] = detail?.logs ?? [];

  const feedbacks = detail?.feedbacks ?? [];

  const handleOpenRawRoot = async () => {
    if (!order) return;
    setOpeningDir(true);
    try {
      await openOrderRawRoot(order.department ?? "");
    } catch (err) {
      toast("打开目录失败", {
        description: err instanceof Error ? err.message : String(err),
        status: "error",
        duration: 3500,
      });
    } finally {
      setOpeningDir(false);
    }
  };

  let body: ReactNode;
  if (loading) {
    body = <InlineSpinner label="正在加载工单..." />;
  } else if (error) {
    body = (
      <div className="rounded-lg border border-status-rose-text/40 bg-status-rose-background px-3 py-2 text-xs text-text-error-primary">{error}</div>
    );
  } else if (!order) {
    body = (
      <div className="rounded-lg border border-separator-border px-3 py-6 text-center text-xs text-text-secondary">
        工单不存在或已被删除
      </div>
    );
  } else {
    body = (
      <>
        {feedbacks.length > 0 ? (
          <div className="rounded-xl border border-status-rose-text/40 bg-status-rose-background/90 px-4 py-3">
            <div className="flex items-center gap-1.5 text-xs font-semibold text-text-error-placeholder">
              <RiErrorWarningLine className="size-4 shrink-0 text-text-error-primary" aria-hidden />
              <span>退回修改意见（{feedbacks.length}）</span>
            </div>
            <ul className="mt-2 space-y-2">
              {feedbacks.map((fb) => (
                <li
                  key={`${fb.created_at}-${fb.file_name}-${fb.reason}`}
                  className="rounded-lg border border-text-destructive/30 bg-status-rose-background/70 px-3 py-2 text-xs"
                >
                  <div className="flex items-center justify-between gap-2 text-caption-2-regular text-text-error-placeholder tracking-normal leading-normal">
                    <span className="font-semibold">{fb.file_name || "退回意见"}</span>
                    {fb.created_at ? <span className="font-mono opacity-80">{fb.created_at}</span> : null}
                  </div>
                  <div className="mt-1 whitespace-pre-wrap text-caption-1-regular text-text-primary tracking-normal leading-normal">{fb.reason}</div>
                  {fb.directory ? (
                    <div className="mt-1 break-all font-mono text-caption-2-regular text-text-error-placeholder/75 tracking-normal leading-normal">{fb.directory}</div>
                  ) : null}
                </li>
              ))}
            </ul>
          </div>
        ) : null}

        <Card
          title="当前状态"
          extra={
            <span className="flex items-center gap-1">
              <Button
                variant="ghost"
                size="xs"
                leadingIcon={RiFolderOpenLine}
                disabled={openingDir}
                onClick={handleOpenRawRoot}
              >
                打开素材根目录
              </Button>
              <Button variant="ghost" size="xs" onClick={() => copyText(productName)}>
                复制产品全称
              </Button>
              <Button variant="ghost" size="xs" onClick={() => copyText(orderId)}>
                复制 ID
              </Button>
            </span>
          }
        >
          <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
            <span className="flex shrink-0 items-center gap-1.5">
              <span className="shrink-0 whitespace-nowrap text-caption-2-regular text-text-secondary tracking-normal leading-normal">美工</span>
              <StatusPill status={detail?.art_progress ?? ""} />
            </span>
            <span className="flex shrink-0 items-center gap-1.5">
              <span className="shrink-0 whitespace-nowrap text-caption-2-regular text-text-secondary tracking-normal leading-normal">剪辑</span>
              <StatusPill status={detail?.edit_progress ?? ""} />
            </span>
          </div>
          <div className="mt-3 text-lg font-medium text-text-primary">{productName || "--"}</div>
          <div className="mt-1 flex flex-wrap items-center gap-3 text-caption-2-regular text-text-secondary tracking-normal leading-normal">
            <span className="font-mono text-accent-300">{order.id}</span>
            <span>创建时间：{order.created_at ?? "--"}</span>
            <span>所属产线：{order.department ?? "--"}</span>
          </div>
        </Card>

        <Card title="业务工单信息">
          <div className="grid grid-cols-2 gap-x-6 gap-y-3">
            <Field label="工单ID" value={order.id} />
            <Field label="所属产线" value={order.department} />
            <Field label="产品型号" value={order.model} />
            <Field label="产品全称" value={productName} />
            <Field label="项目类型" value={order.project_type} />
            <Field label="项目内容" value={order.project_content} />
            <Field label="需求方" value={order.requester} />
            <Field label="发起人" value={order.creator} />
            <Field label="创建时间" value={order.created_at} />
            <Field label="期望完成" value={order.expected_at || "未指定"} />
            {/* 美工与剪辑是两条独立流水线：全局状态只反映当前推进到哪一环，
                两条线的各自状态必须单独给出，否则「后期重新剪辑」会盖掉美工进度。 */}
            <Field label="当前状态" value={order.status} />
            <Field label="美工状态" value={detail?.art_progress} />
            <Field label="剪辑状态" value={detail?.edit_progress} />
            <Field label="美工开始" value={order.art_start_time} />
            <Field label="美工结束" value={order.art_end_time} />
            <Field label="剪辑开始" value={order.edit_start_time} />
            <Field label="剪辑结束" value={order.edit_end_time} />
            <Field label="备注" value={order.remarks} />
          </div>
        </Card>

        <Card title="处理流转进度">
          <div className="space-y-4">
            <StepTrack
              title="美工后期"
              steps={ART_STEPS}
              finished={detail?.art_finished_steps ?? []}
            />
            <StepTrack
              title="剪辑后期"
              steps={EDIT_STEPS}
              finished={detail?.edit_finished_steps ?? []}
            />
          </div>
        </Card>

        <Card title={`操作日志${logs.length ? `（${logs.length}）` : ""}`}>
          <button type="button" className="mb-2 text-caption-2-regular text-accent-500 tracking-normal leading-normal" onClick={() => setLogsOpen((v) => !v)}>
            {logsOpen ? "收起" : "展开"}
          </button>
          {logsOpen ? (
            logs.length ? (
              <ul className="space-y-2">
                {logs.map((log, index) => (
                  <li key={logKeys[index] ?? index} className="rounded-lg bg-background-secondary-default px-3 py-2">
                    <div className="flex items-center gap-2 text-caption-2-regular text-text-secondary tracking-normal leading-normal">
                      <span className="font-semibold text-text-primary">
                        {isAdmin && log.user_name ? `${log.role} · ${log.user_name}` : log.role}
                      </span>
                      <span className="ml-auto font-mono">{log.timestamp}</span>
                    </div>
                    <div className="mt-0.5 text-caption-1-semibold text-accent-500 tracking-normal leading-normal">{log.action_type}</div>
                    <LogDetails details={log.details} />
                  </li>
                ))}
              </ul>
            ) : (
              <div className="text-xs text-text-secondary">暂无操作日志</div>
            )
          ) : null}
        </Card>
      </>
    );
  }

  return (
    <Drawer
      isOpen
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      placement="end"
      size={expanded ? "lg" : "md"}
      aria-label="工单详情"
    >
      {({ close }) => (
        <>
          <DrawerHeader title="工单详情" description={orderId} />
          <DrawerBody className="space-y-3">{body}</DrawerBody>
          <div className="flex items-center justify-between border-t border-separator-border px-4 py-3">
            <Button
              variant="ghost"
              size="xs"
              leadingIcon={expanded ? RiCollapseDiagonalLine : RiExpandDiagonalLine}
              onClick={() => setExpanded((v) => !v)}
            >
              {expanded ? "收起宽度" : "加宽"}
            </Button>
            <span className="flex items-center gap-2">
              {canProcess && onProcess && order ? (
                <Button
                  variant="primary"
                  size="small"
                  leadingIcon={RiPlayLine}
                  onClick={() => onProcess(order.id)}
                >
                  办理此工单
                </Button>
              ) : null}
              <Button variant="ghost" size="xs" onClick={() => load(orderId)}>
                刷新
              </Button>
              <Button variant="secondary" size="small" leadingIcon={RiCloseLine} onClick={close}>
                关闭
              </Button>
            </span>
          </div>
        </>
      )}
    </Drawer>
  );
}
