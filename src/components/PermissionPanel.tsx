import { useCallback, useEffect, useMemo, useState } from "react";
import { RiCloseLine, RiRefreshLine } from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { Modal, ModalBody, ModalFooter, ModalHeader } from "@/components/base/modal/modal";
import { Tabs, TabList, Tab, TabPanel } from "@/components/base/tabs/tabs";
import { toast } from "@/components/base/toast/toast";
import { pathPermissionCheck } from "../lib/api";
import type { PermissionResult } from "../lib/api";
import type { Text } from "../lib/alias";

const ALL_ROLES: Text[] = ["摄影", "美工", "剪辑", "视频审核", "视频后期审核", "美工后期审批", "运营", "销售", "采购"];

function statusColor(status: Text): Text {
  if (status === "正常") return "text-status-lime-text";
  return "text-text-destructive";
}

/**
 * 路径权限检查：按角色展开网络盘基础目录，逐项检查是否可读。
 * **只读探测**：不会在 NAS 上创建、修改或删除任何文件（写权限不再探测）。
 */
export function PermissionPanel({
  adminToken,
  departments,
  onClose,
}: {
  adminToken: number;
  departments: Text[];
  onClose: () => void;
}) {
  const [rows, setRows] = useState<PermissionResult[]>([]);
  const [shareOk, setShareOk] = useState<boolean | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<Text | null>(null);

  // 依赖显式声明：departments 参与请求内容，adminToken 变化也要重查
  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const report = await pathPermissionCheck(adminToken, ALL_ROLES, departments);
      setRows(report.results);
      setShareOk(report.share_reachable);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      toast.error("权限检查失败", { description: err instanceof Error ? err.message : String(err) });
    } finally {
      setLoading(false);
    }
  }, [adminToken, departments]);

  useEffect(() => {
    void load();
  }, [load]);

  const buckets = useMemo(() => {
    const normal: PermissionResult[] = [];
    const broken: PermissionResult[] = [];
    for (const row of rows) {
      if (row.status === "正常") normal.push(row);
      else broken.push(row);
    }
    return { normal, broken };
  }, [rows]);

  const table = (list: PermissionResult[], empty: Text) => (
    <table className="w-full table-fixed border-collapse text-caption-2-regular tracking-normal leading-normal">
      <thead>
        <tr className="text-left text-text-secondary">
          <th className="w-[200px] border-b border-separator-border px-2 py-1">用途</th>
          <th className="border-b border-separator-border px-2 py-1">路径</th>
          <th className="w-[70px] border-b border-separator-border px-2 py-1">读取</th>
          <th className="w-[70px] border-b border-separator-border px-2 py-1">状态</th>
        </tr>
      </thead>
      <tbody>
        {list.map((row) => (
          <tr key={row.label + row.path}>
            <td className="truncate border-b border-separator-border px-2 py-1" title={row.label}>
              {row.label}
            </td>
            <td className="break-all border-b border-separator-border px-2 py-1 font-mono" title={row.path}>
              {row.path}
            </td>
            <td className="border-b border-separator-border px-2 py-1">{row.readable ? "可读" : "—"}</td>
            <td className={`border-b border-separator-border px-2 py-1 font-semibold ${statusColor(row.status)}`}>
              {row.status}
            </td>
          </tr>
        ))}
        {list.length === 0 ? (
          <tr>
            <td colSpan={4} className="px-2 py-4 text-center text-text-secondary">
              {empty}
            </td>
          </tr>
        ) : null}
      </tbody>
    </table>
  );

  return (
    <Modal isOpen onOpenChange={(open) => !open && onClose()} size="xl" className="w-[min(1040px,94vw)]">
      <ModalHeader
        title="路径权限检查"
        description={`只读检查各环节基础目录是否可访问（${departments.length} 个产线 × 各角色），不会改动 NAS 上的任何文件`}
        closeLabel="关闭"
      />
      <ModalBody>
        <div className="flex min-h-0 flex-col gap-3">
          <div className="flex items-center justify-between">
            <span className="text-caption-2-regular text-text-secondary tracking-normal leading-normal">
              共 {rows.length} 项
              {shareOk === null ? "" : shareOk ? " · 共享盘可达" : " · 共享盘不可达"}
            </span>
            <Button size="small" variant="secondary" leadingIcon={RiRefreshLine} onClick={() => void load()} disabled={loading}>
              {loading ? "探测中…" : "重新检查"}
            </Button>
          </div>
          {error ? <div className="text-caption-2-regular text-text-error-primary tracking-normal leading-normal">{error}</div> : null}
          <Tabs defaultSelectedKey="broken">
            <TabList aria-label="权限分类">
              <Tab id="broken" count={buckets.broken.length}>
                异常
              </Tab>
              <Tab id="normal" count={buckets.normal.length}>
                正常
              </Tab>
            </TabList>
            <TabPanel id="broken" className="max-h-[52vh] overflow-y-auto">
              {table(buckets.broken, "没有异常路径")}
            </TabPanel>
            <TabPanel id="normal" className="max-h-[52vh] overflow-y-auto">
              {table(buckets.normal, "没有正常路径")}
            </TabPanel>
          </Tabs>
        </div>
      </ModalBody>
      <ModalFooter className="wms-modal-footer">
        <Button variant="secondary" size="small" leadingIcon={RiCloseLine} onClick={onClose}>
          关闭
        </Button>
      </ModalFooter>
    </Modal>
  );
}
