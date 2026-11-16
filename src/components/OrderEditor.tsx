import { useEffect, useState } from "react";
import { RiErrorWarningLine } from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { Modal, ModalBody, ModalFooter, ModalHeader } from "@/components/base/modal/modal";
import { Input } from "@/components/base/input/input";
import { Label } from "@/components/base/input/label";
import { Select, SelectItem } from "@/components/base/select/select";
import { Textarea } from "@/components/base/textarea/textarea";
import { toast } from "@/components/base/toast/toast";
import { orderCreate, orderDictionaries, orderUpdate } from "../lib/api";
import type { OrderDictionaries, OrderForm } from "../lib/api";
import type { Text } from "../lib/alias";

/** 生成默认工单号：与 Python 版一致，`YYMMDDHHMM`。 */
function defaultOrderId(): Text {
  const now = new Date();
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${String(now.getFullYear()).slice(2)}${pad(now.getMonth() + 1)}${pad(now.getDate())}${pad(now.getHours())}${pad(now.getMinutes())}`;
}

export interface OrderFormSeed {
  id?: Text;
  department?: Text;
  model?: Text;
  name?: Text;
  creator?: Text;
  requester?: Text;
  project_type?: Text;
  project_content?: Text;
  remarks?: Text;
}

/**
 * 新建 / 编辑工单弹窗。
 * - 新建：采购 / 运营 / 销售可用，初始状态由后端写为「拍摄中」，成功后推送到外部工单系统。
 * - 编辑：仅管理员，保存时若产线/型号/名称变化，会先迁移网络盘上的同名目录（目标已存在则跳过）。
 */
export function OrderEditor({
  mode,
  adminToken,
  role,
  userName,
  departments,
  seed,
  onClose,
  onSaved,
}: {
  mode: "create" | "edit";
  adminToken?: number;
  role: Text;
  userName: Text;
  departments: Text[];
  seed?: OrderFormSeed;
  onClose: () => void;
  onSaved: (message: Text) => void;
}) {
  const [form, setForm] = useState<OrderFormSeed>(() => ({
    id: seed?.id ?? defaultOrderId(),
    department: seed?.department ?? departments[0] ?? "",
    model: seed?.model ?? "",
    name: seed?.name ?? "",
    // 管理员登录时 userName 是角色名"管理员"，不是真实姓名：留空让用户自己填
    creator: seed?.creator ?? (userName === "管理员" ? "" : userName),
    requester: seed?.requester ?? (userName === "管理员" ? "" : userName),
    project_type: seed?.project_type ?? "",
    project_content: seed?.project_content ?? "",
    remarks: seed?.remarks ?? "",
  }));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<Text | null>(null);
  // 项目类型 / 项目内容来自字典表，只能从下拉里选（后端按名称换算 id）
  const [dict, setDict] = useState<OrderDictionaries>({
    project_types: [],
    project_contents: [],
    type_contents: {},
  });

  useEffect(() => {
    // 编辑时产线可能不在可选列表里（权限变化），补进去避免下拉清空
    if (form.department && !departments.includes(form.department)) {
      setForm((prev) => ({ ...prev, department: prev.department }));
    }
  }, [departments, form.department]);

  useEffect(() => {
    // 字典拉不到不影响其它字段，只是下拉为空
    orderDictionaries()
      .then(setDict)
      .catch(() => undefined);
  }, []);

  const set = (key: keyof OrderFormSeed, value: Text) => setForm((prev) => ({ ...prev, [key]: value }));

  const submit = async () => {
    setBusy(true);
    setError(null);
    const payload: OrderForm = {
      id: form.id?.trim() || null,
      department: form.department?.trim() ?? "",
      model: form.model?.trim() ?? "",
      name: form.name?.trim() ?? "",
      creator: form.creator?.trim() ?? "",
      requester: form.requester?.trim() ?? "",
      project_type: form.project_type?.trim() ?? "",
      project_content: form.project_content?.trim() ?? "",
      remarks: form.remarks?.trim() ?? "",
    };
    try {
      if (mode === "create") {
        const result = await orderCreate(role, payload, adminToken);
        if (result.remote_error) {
          // 与 Python 版一致：本地已创建成功，外部失败只提示，不回滚
          toast.error("创建成功但外部同步失败", { description: result.remote_error, duration: 8000 });
        }
        onSaved(`工单 ${result.order_id} 创建成功`);
      } else {
        if (!adminToken) throw new Error("缺少管理员授权");
        const outcome = await orderUpdate(adminToken, payload);
        const parts = [`迁移 ${outcome.migrated.length} 项`];
        if (outcome.skipped.length) parts.push(`跳过 ${outcome.skipped.length} 项（目标已存在）`);
        if (outcome.new_product_path) parts.push("成品路径已同步更新");
        onSaved(`工单 ${outcome.order_id} 已保存，${parts.join("，")}`);
      }
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setError(message);
      toast.error(mode === "create" ? "创建失败" : "保存失败", { description: message, duration: 6000 });
    } finally {
      setBusy(false);
    }
  };

  const deptOptions = departments.includes(form.department ?? "")
    ? departments
    : [form.department ?? "", ...departments].filter(Boolean);

  const selectedType = form.project_type ?? "";
  const mappedContents = selectedType ? dict.type_contents?.[selectedType] : undefined;
  const availableContents =
    mappedContents && mappedContents.length > 0 ? mappedContents : dict.project_contents;

  const handleProjectTypeChange = (nextType: Text) => {
    const nextMapped = nextType ? dict.type_contents?.[nextType] : undefined;
    setForm((prev) => {
      const keepContent =
        !nextMapped ||
        nextMapped.length === 0 ||
        !prev.project_content ||
        nextMapped.includes(prev.project_content);
      return {
        ...prev,
        project_type: nextType,
        project_content: keepContent ? prev.project_content : "",
      };
    });
  };

  return (
    <Modal isOpen onOpenChange={(open) => !open && onClose()} size="lg">
      {({ close }) => (
        <>
          <ModalHeader
            title={mode === "create" ? "创建新工单" : `编辑工单 · ${form.id}`}
            description={
              mode === "create"
                ? "创建后状态为「拍摄中」，并同步到外部工单系统"
                : "保存时若产线 / 型号 / 名称变化，会先迁移网络盘上的同名目录"
            }
            closeLabel="关闭"
          />
          <ModalBody>
            <div className="space-y-5">
              {/* 基本信息 */}
              <section className="space-y-3">
                <div className="flex items-center gap-2">
                  <span className="text-caption-2-semibold tracking-wide text-text-secondary leading-normal">
                    基本信息
                  </span>
                  <span className="h-px flex-1 bg-separator-border" />
                </div>
                <div className="grid grid-cols-2 gap-x-4 gap-y-3">
                  <Input size="small" label="工单 ID" value={form.id ?? ""} onChange={(value) => set("id", value)} isDisabled={mode === "edit"} />
                  <div className="flex flex-col gap-1">
                    <Label>产线 / 部门</Label>
                    <Select
                      aria-label="产线"
                      selectedKey={form.department ?? null}
                      onSelectionChange={(key) => set("department", String(key ?? ""))}
                      size="sm"
                      triggerClassName="min-h-8"
                    >
                      {deptOptions.map((name) => (
                        <SelectItem key={name} id={name}>
                          {name}
                        </SelectItem>
                      ))}
                    </Select>
                  </div>
                  <Input size="small" label="型号" value={form.model ?? ""} onChange={(value) => set("model", value)} placeholder="请输入产品型号" />
                  <Input size="small" label="名称" value={form.name ?? ""} onChange={(value) => set("name", value)} placeholder="请输入产品名称" />
                </div>
              </section>

              {/* 人员 */}
              <section className="space-y-3">
                <div className="flex items-center gap-2">
                  <span className="text-caption-2-semibold tracking-wide text-text-secondary leading-normal">
                    人员
                  </span>
                  <span className="h-px flex-1 bg-separator-border" />
                </div>
                <div className="grid grid-cols-2 gap-x-4 gap-y-3">
                  <Input size="small" label="发起人" value={form.creator ?? ""} onChange={(value) => set("creator", value)} />
                  <Input size="small" label="需求人" value={form.requester ?? ""} onChange={(value) => set("requester", value)} />
                </div>
              </section>

              {/* 项目信息：只能从字典里选，后端按名称查 id */}
              <section className="space-y-3">
                <div className="flex items-center gap-2">
                  <span className="text-caption-2-semibold tracking-wide text-text-secondary leading-normal">
                    项目信息
                  </span>
                  <span className="h-px flex-1 bg-separator-border" />
                </div>
                <div className="grid grid-cols-2 gap-x-4 gap-y-3">
                  <div className="flex flex-col gap-1">
                    <Label>项目类型</Label>
                    <Select
                      aria-label="项目类型"
                      selectedKey={form.project_type || null}
                      onSelectionChange={(key) => handleProjectTypeChange(key == null ? "" : String(key))}
                      size="sm"
                      triggerClassName="min-h-8"
                      placeholder="请选择项目类型"
                    >
                      {dict.project_types.map((name) => (
                        <SelectItem key={name} id={name}>
                          {name}
                        </SelectItem>
                      ))}
                    </Select>
                  </div>
                  <div className="flex flex-col gap-1">
                    <Label>项目内容</Label>
                    <Select
                      aria-label="项目内容"
                      selectedKey={form.project_content || null}
                      onSelectionChange={(key) => set("project_content", key == null ? "" : String(key))}
                      size="sm"
                      triggerClassName="min-h-8"
                      placeholder="请选择项目内容"
                    >
                      {availableContents.map((name) => (
                        <SelectItem key={name} id={name}>
                          {name}
                        </SelectItem>
                      ))}
                    </Select>
                  </div>
                </div>
              </section>

              {/* 备注 */}
              <section className="space-y-3">
                <div className="flex items-center gap-2">
                  <span className="text-caption-2-semibold tracking-wide text-text-secondary leading-normal">
                    备注
                  </span>
                  <span className="h-px flex-1 bg-separator-border" />
                </div>
                <Textarea
                  aria-label="备注"
                  size="small"
                  rows={2}
                  value={form.remarks ?? ""}
                  onChange={(value) => set("remarks", value)}
                  placeholder="补充说明（选填）"
                />
              </section>

              {mode === "edit" ? (
                <div className="flex items-start gap-2 rounded-lg border border-status-orange-text/35 bg-status-yellow-background px-3 py-2.5 text-caption-1-regular leading-relaxed text-status-yellow-text tracking-normal">
                  <RiErrorWarningLine className="mt-px size-3.5 shrink-0" aria-hidden />
                  <span>修改产线 / 型号 / 名称会触发网络盘目录迁移：目标已存在时跳过（不覆盖），迁移失败会回滚且不写库。</span>
                </div>
              ) : null}
              {error ? (
                <div className="rounded-lg border border-status-rose-text/40 bg-status-rose-background px-3 py-2.5 text-xs leading-relaxed text-text-error-primary whitespace-pre-wrap">
                  {error}
                </div>
              ) : null}
            </div>
          </ModalBody>
          <ModalFooter className="wms-modal-footer">
            <Button variant="secondary" size="small" onClick={close}>
              取消
            </Button>
            <Button variant="primary" size="small" disabled={busy} onClick={submit}>
              {busy ? "提交中…" : mode === "create" ? "创建工单" : "保存修改"}
            </Button>
          </ModalFooter>
        </>
      )}
    </Modal>
  );
}
