import { useCallback, useEffect, useMemo, useState } from "react";
import type { ReactNode } from "react";
import { RiErrorWarningLine, RiFolderLine, RiRefreshLine } from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { Input } from "@/components/base/input/input";
import { AlertDialog, Modal, ModalBody, ModalFooter, ModalHeader } from "@/components/base/modal/modal";
import { Tabs, TabList, Tab, TabPanel } from "@/components/base/tabs/tabs";
import { toast } from "@/components/base/toast/toast";
import {
  nasReadonlyStatus,
  orderCleanPreview,
  orderCleanVideo,
  orderDelete,
  orderDeletePreview,
  orderPathCheck,
  orderPathDelete,
} from "../lib/api";
import type { Text } from "../lib/alias";
import type { CleanPreview, DeletePreview, PathInspection } from "../lib/api";
import { formatSize } from "../lib/format";

type Mode = "paths" | "delete" | "clean";

const MODE_TITLE: Record<Mode, Text> = {
  paths: "路径检查",
  delete: "删除工单",
  clean: "清理视频源",
};

/**
 * 管理员运维面板：路径检查 / 删除工单 / 清理视频源。
 *
 * 外壳用 BoardUI Modal（焦点锁定、Esc 关闭、背景禁止滚动），
 * 分类用 BoardUI Tabs；破坏性操作一律走 AlertDialog 二次确认。
 */
export function AdminPanel({
  mode,
  orderId,
  adminToken,
  onClose,
  onChanged,
}: {
  mode: Mode;
  orderId: Text;
  adminToken: number;
  onClose: () => void;
  onChanged: () => void;
}) {
  return (
    <Modal isOpen onOpenChange={(open) => !open && onClose()} size="xl" className="w-[min(1100px,94vw)]">
      {({ close }) => (
        <>
          <ModalHeader
            title={`${MODE_TITLE[mode]} · ${orderId}`}
            description={
              mode === "paths"
                ? "逐个检查该工单在网络盘上的 24 个节点：文件数、最后修改、空目录与垃圾文件"
                : mode === "delete"
                  ? "删除工单及其在网络盘上的全部目录"
                  : "清理 02视频部 源文件目录下除 .drp 外的全部文件"
            }
            icon={mode === "delete" ? RiErrorWarningLine : RiFolderLine}
            tone={mode === "delete" ? "danger" : "default"}
            closeLabel="关闭"
          />
          <ModalBody>
            {mode === "paths" ? (
              <PathCheckPanel orderId={orderId} adminToken={adminToken} onChanged={onChanged} />
            ) : null}
            {mode === "delete" ? (
              <DeletePanel
                orderId={orderId}
                adminToken={adminToken}
                onDone={() => {
                  onChanged();
                  close();
                }}
              />
            ) : null}
            {mode === "clean" ? <CleanPanel orderId={orderId} adminToken={adminToken} onDone={onChanged} /> : null}
          </ModalBody>
          <ModalFooter className="wms-modal-footer">
            <Button variant="secondary" size="small" onClick={close}>
              关闭
            </Button>
          </ModalFooter>
        </>
      )}
    </Modal>
  );
}

function statusColor(status: Text): Text {
  if (status === "正常") return "text-status-lime-text";
  if (status === "已领取") return "text-status-cyan-text";
  if (status === "空") return "text-status-orange-text";
  return "text-text-destructive";
}

/** 一组路径的表格；`empty` 为空列表时的提示。 */
function PathTable({
  list,
  empty,
  onAskDelete,
  readOnly,
}: {
  list: PathInspection[];
  empty: Text;
  onAskDelete: (row: PathInspection) => void;
  readOnly: boolean;
}) {
  return (
    <table className="w-full table-fixed border-collapse text-caption-2-regular tracking-normal leading-normal">
      <thead>
        <tr className="text-left text-text-secondary">
          <th className="w-[122px] border-b border-separator-border px-2 py-1">用途</th>
          <th className="border-b border-separator-border px-2 py-1">路径</th>
          <th className="w-[72px] border-b border-separator-border px-2 py-1">状态</th>
          <th className="w-[56px] border-b border-separator-border px-2 py-1">文件数</th>
          <th className="w-[124px] border-b border-separator-border px-2 py-1">最后修改</th>
          <th className="w-[150px] border-b border-separator-border px-2 py-1">无用内容</th>
          <th className="w-[68px] border-b border-separator-border px-2 py-1">操作</th>
        </tr>
      </thead>
      <tbody>
        {list.map((row) => {
          const useless = [
            row.empty_dirs ? `空文件夹×${row.empty_dirs}` : "",
            ...row.garbage.map(([name, count]) => `${name}×${count}`),
          ].filter(Boolean);
          return (
            <tr key={row.path} className="align-top">
              <td className="truncate border-b border-separator-border px-2 py-1" title={row.label}>
                {row.label}
              </td>
              <td className="break-all border-b border-separator-border px-2 py-1 font-mono" title={row.path}>
                {row.path}
                {row.note ? <span className="ml-1 text-status-cyan-text">（{row.note}）</span> : null}
              </td>
              <td className={`border-b border-separator-border px-2 py-1 font-semibold ${statusColor(row.status)}`}>
                {row.status}
              </td>
              <td className="border-b border-separator-border px-2 py-1">{row.exists ? row.file_count : "--"}</td>
              <td className="border-b border-separator-border px-2 py-1">{row.last_modified ?? "--"}</td>
              <td className="border-b border-separator-border px-2 py-1 text-status-orange-text">
                {useless.length
                  ? `${useless.join("、")}${row.garbage_bytes ? `（${formatSize(row.garbage_bytes)}）` : ""}`
                  : row.exists
                    ? "无"
                    : "--"}
                {row.recommend_clean ? <span className="ml-1 text-text-destructive">推荐清理</span> : null}
              </td>
              <td className="border-b border-separator-border px-2 py-1">
                <Button
                  size="small"
                  variant="danger"
                  disabled={!row.exists || readOnly}
                  title={readOnly ? "NAS 只读模式：不会删除素材盘上的任何文件" : undefined}
                  onClick={() => onAskDelete(row)}
                >
                  删除
                </Button>
              </td>
            </tr>
          );
        })}
        {list.length === 0 ? (
          <tr>
            <td colSpan={7} className="px-2 py-4 text-center text-text-secondary">
              {empty}
            </td>
          </tr>
        ) : null}
      </tbody>
    </table>
  );
}

function PathCheckPanel({
  orderId,
  adminToken,
  onChanged,
}: {
  orderId: Text;
  adminToken: number;
  onChanged: () => void;
}) {
  const [rows, setRows] = useState<PathInspection[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<Text | null>(null);
  const [pending, setPending] = useState<PathInspection | null>(null);
  const [readOnly, setReadOnly] = useState(true);

  useEffect(() => {
    nasReadonlyStatus()
      .then(setReadOnly)
      .catch(() => setReadOnly(true));
  }, []);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setRows(await orderPathCheck(adminToken, orderId));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, [adminToken, orderId]);

  useEffect(() => {
    void load();
  }, [load]);

  const doDelete = async () => {
    if (!pending) return;
    await orderPathDelete(adminToken, orderId, pending.path);
    toast.success("已删除路径");
    onChanged();
    await load();
  };

  const buckets = useMemo(() => {
    const normal: PathInspection[] = [];
    const missing: PathInspection[] = [];
    const cleanable: PathInspection[] = [];
    for (const row of rows) {
      if (row.status === "正常" || row.status === "已领取") normal.push(row);
      else missing.push(row);
      if (row.recommend_clean) cleanable.push(row);
    }
    return { normal, missing, cleanable };
  }, [rows]);

  return (
    <div className="flex min-h-0 flex-col gap-3">
      <div className="flex flex-none items-center justify-between">
        <span className="text-caption-2-regular text-text-secondary tracking-normal leading-normal">共 {rows.length} 项路径</span>
        <Button size="small" variant="secondary" leadingIcon={RiRefreshLine} onClick={() => void load()} disabled={loading}>
          {loading ? "扫描中…" : "重新扫描"}
        </Button>
      </div>
      {error ? <div className="text-caption-2-regular text-text-error-primary tracking-normal leading-normal">{error}</div> : null}
      <Tabs defaultSelectedKey="normal">
        <TabList aria-label="路径分类">
          <Tab id="normal" count={buckets.normal.length}>
            正常 / 已领取
          </Tab>
          <Tab id="missing" count={buckets.missing.length}>
            不存在
          </Tab>
          <Tab id="cleanable" count={buckets.cleanable.length}>
            建议清理
          </Tab>
        </TabList>
        <TabPanel id="normal" className="max-h-[52vh] overflow-y-auto">
          <PathTable list={buckets.normal} empty="没有正常路径" onAskDelete={setPending} readOnly={readOnly} />
        </TabPanel>
        <TabPanel id="missing" className="max-h-[52vh] overflow-y-auto">
          <PathTable list={buckets.missing} empty="没有缺失的路径" onAskDelete={setPending} readOnly={readOnly} />
        </TabPanel>
        <TabPanel id="cleanable" className="max-h-[52vh] overflow-y-auto">
          <PathTable list={buckets.cleanable} empty="没有建议清理的路径" onAskDelete={setPending} readOnly={readOnly} />
        </TabPanel>
      </Tabs>

      <AlertDialog
        isOpen={pending !== null}
        onOpenChange={(open) => !open && setPending(null)}
        title="删除这条路径？"
        description={
          pending
            ? `用途：${pending.label}\n路径：${pending.path}\n\n目录会被递归删除，不可恢复。`
            : undefined
        }
        confirmLabel="删除"
        cancelLabel="取消"
        pendingLabel="删除中…"
        isConfirmDisabled={loading}
        onConfirm={async () => {
          try {
            await doDelete();
          } catch (err) {
            toast.error("删除失败", { description: err instanceof Error ? err.message : String(err) });
            throw err;
          }
        }}
        onCancel={() => setPending(null)}
        size="md"
      />
    </div>
  );
}

function DeletePanel({
  orderId,
  adminToken,
  onDone,
}: {
  orderId: Text;
  adminToken: number;
  onDone: () => void;
}) {
  const [preview, setPreview] = useState<DeletePreview | null>(null);
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<Text | null>(null);

  useEffect(() => {
    let cancelled = false;
    orderDeletePreview(adminToken, orderId)
      .then((data) => {
        if (!cancelled) setPreview(data);
      })
      .catch((err) => {
        if (!cancelled) setError(err instanceof Error ? err.message : String(err));
      });
    return () => {
      cancelled = true;
    };
  }, [adminToken, orderId]);

  const existing = preview?.paths.filter((each) => each.exists).length ?? 0;
  const canDelete = typed.trim() === orderId && !busy;

  const run = async () => {
    setBusy(true);
    setError(null);
    try {
      const outcome = await orderDelete(adminToken, orderId);
      toast.success(`工单 ${orderId} 已删除`, {
        description: `删除 ${outcome.deleted.length} 个路径，跳过 ${outcome.missing.length} 个不存在的路径`,
      });
      onDone();
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setError(message);
      toast.error("删除失败", { description: message });
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-3 text-xs">
      <div className="rounded-lg border border-status-rose-text/40 bg-status-rose-background px-3 py-2 text-text-error-primary">
        此操作会递归删除该工单在网络盘上的全部目录，且数据库记录一并删除，<b>不可恢复</b>。
        任一路径删除失败都会整体中止，工单记录会保留。
      </div>
      {preview ? (
        <>
          <div className="text-text-primary">
            共 {preview.paths.length} 个路径，其中 <b className="text-text-error-primary">{existing}</b> 个已存在将被删除。
          </div>
          <div className="max-h-[42vh] overflow-y-auto">
            <table className="w-full border-collapse text-caption-2-regular tracking-normal leading-normal">
              <tbody>
                {preview.paths.map((each) => (
                  <tr key={each.path}>
                    <td className="w-[130px] border-b border-separator-border px-2 py-1">{each.label}</td>
                    <td className="break-all border-b border-separator-border px-2 py-1 font-mono">{each.path}</td>
                    <td
                      className={`w-[70px] border-b border-separator-border px-2 py-1 ${
                        each.exists ? "text-text-error-primary" : "text-text-secondary"
                      }`}
                    >
                      {each.exists ? "存在" : "不存在"}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <div className="flex items-center gap-2">
            <span className="shrink-0 text-text-secondary">输入工单 ID 确认：</span>
            <div className="w-[180px]">
              <Input aria-label="确认工单 ID" value={typed} onChange={setTyped} placeholder={orderId} />
            </div>
            <Button variant="danger" size="small" disabled={!canDelete} onClick={run}>
              {busy ? "删除中…" : "确认删除工单及文件"}
            </Button>
          </div>
        </>
      ) : (
        <div className="text-text-secondary">正在检查关联路径…</div>
      )}
      {error ? (
        <div className="whitespace-pre-wrap rounded border border-status-rose-text/40 bg-status-rose-background px-2 py-1 text-text-error-primary">
          {error}
        </div>
      ) : null}
    </div>
  );
}

function CleanPanel({
  orderId,
  adminToken,
  onDone,
}: {
  orderId: Text;
  adminToken: number;
  onDone: () => void;
}) {
  const [preview, setPreview] = useState<CleanPreview | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState<Text | null>(null);
  const [result, setResult] = useState<Text | null>(null);

  const load = useCallback(async () => {
    try {
      setPreview(await orderCleanPreview(adminToken, orderId));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }, [adminToken, orderId]);

  useEffect(() => {
    void load();
  }, [load]);

  const run = async () => {
    const outcome = await orderCleanVideo(adminToken, orderId);
    setResult(
      `已删除 ${outcome.deleted} 个文件（释放 ${formatSize(outcome.bytes_freed)}），保留 ${outcome.drp_kept} 个 .drp 文件` +
        (outcome.failures.length ? `；${outcome.failures.length} 个文件删除失败` : ""),
    );
    toast.success("清理完成");
    onDone();
    await load();
  };

  return (
    <div className="space-y-3 text-xs">
      {preview && preview.targeted_dirs.length === 0 ? (
        <div className="rounded-lg border border-separator-border bg-background-tertiary-default/40 px-3 py-2 text-text-secondary">
          未找到该工单的「源文件」目录（已检查 02视频部 下 产线/工单 与 产线/00待处理/工单 两处）。
        </div>
      ) : null}
      {preview && preview.targeted_dirs.length > 0 ? (
        <>
          <div className="space-y-1">
            {preview.targeted_dirs.map((each) => (
              <div key={each} className="break-all font-mono text-caption-2-regular text-text-secondary tracking-normal leading-normal">
                {each}
              </div>
            ))}
          </div>
          <div className="grid grid-cols-3 gap-2">
            <Stat label="将删除" value={`${preview.files_to_delete} 个文件`} tone="text-text-error-primary" />
            <Stat label="释放空间" value={formatSize(preview.bytes_to_free)} tone="text-status-orange-text" />
            <Stat label="保留 .drp" value={`${preview.drp_kept} 个`} tone="text-status-lime-text" />
          </div>
          <Button
            variant="danger"
            size="small"
            disabled={preview.files_to_delete === 0}
            onClick={() => setConfirming(true)}
          >
            清理非 .drp 文件
          </Button>
        </>
      ) : null}
      {result ? <div className="text-status-lime-text">{result}</div> : null}
      {error ? (
        <div className="whitespace-pre-wrap rounded border border-status-rose-text/40 bg-status-rose-background px-2 py-1 text-text-error-primary">{error}</div>
      ) : null}

      <AlertDialog
        isOpen={confirming}
        onOpenChange={(open) => !open && setConfirming(false)}
        title="清理视频源文件？"
        description={
          preview
            ? `将删除 ${preview.files_to_delete} 个非 .drp 文件（共 ${formatSize(preview.bytes_to_free)}），` +
              `保留 ${preview.drp_kept} 个 .drp 工程文件。\n\n删除后不可恢复。`
            : undefined
        }
        confirmLabel="确认清理"
        cancelLabel="取消"
        pendingLabel="清理中…"
        onConfirm={async () => {
          try {
            await run();
          } catch (err) {
            const message = err instanceof Error ? err.message : String(err);
            setError(message);
            toast.error("清理失败", { description: message });
            throw err;
          }
        }}
        onCancel={() => setConfirming(false)}
        size="md"
      />
    </div>
  );
}

function Stat({ label, value, tone }: { label: Text; value: ReactNode; tone: Text }) {
  return (
    <div className="rounded-lg border border-separator-border px-3 py-2">
      <div className="text-caption-2-regular text-text-secondary tracking-normal leading-normal">{label}</div>
      <div className={`mt-0.5 text-sm font-semibold ${tone}`}>{value}</div>
    </div>
  );
}
