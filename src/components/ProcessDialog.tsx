import { useCallback, useEffect, useMemo, useState } from "react";
import type { ReactNode } from "react";
import {
  RiErrorWarningLine,
  RiFolderLine,
  RiRefreshLine,
} from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { Modal, ModalBody, ModalFooter, ModalHeader } from "@/components/base/modal/modal";
import { Input } from "@/components/base/input/input";
import { Textarea } from "@/components/base/textarea/textarea";
import { Select, SelectItem } from "@/components/base/select/select";
import { toast } from "@/components/base/toast/toast";
import { MediaList } from "./MediaList";
import { MediaPreviewPanel, type PreviewStage } from "./MediaPreviewPanel";
import { copyText, nasReadonlyStatus, processContext, processOrder } from "../lib/api";
import type { Text } from "../lib/alias";
import { cx } from "@/utils/cx";
import {
  stockTotal,
  type AvailableAction,
  type NodeStock,
  MERGED_ROLE,
  type ProcessContext,
} from "../lib/types";

/**
 * 办理工单弹窗。
 *
 * 范围：状态 / 时间 / 美工状态 / 成品路径的库内流转，加上素材盘的真实复制与移动：
 *   - 摄影分发、剪辑提交/分发、美工分发 → 复制
 *   - 运营/销售/美工/剪辑领取、美工后期审批通过 → 移动到目标目录
 *   - 三个"退回"动作 → 把文件移进同级「不通过」目录（不覆盖已有退回件）
 * 文件搬不动时整条动作中止，状态与日志都不会写，避免"状态说发完了但文件还在原地"。
 */
export function ProcessDialog({
  orderId,
  role,
  roles,
  onRoleChange,
  userName,
  adminToken,
  allowRoleSwitch = false,
  onClose,
  onDone,
}: {
  orderId: Text;
  role: Text;
  /** 当前用户拥有的全部办理角色；多于一个时在标题栏提供切换。 */
  roles?: Text[];
  onRoleChange?: (next: Text) => void;
  userName: Text;
  /** 管理员会话令牌：持有有效令牌时不受部门范围限制。 */
  adminToken?: number;
  /**
   * 是否允许在办理弹窗里切换办理角色。
   * 只有管理员需要（代任意角色办理）；普通用户只能用自己登录时选定的角色，
   * 因此弹窗内不给切换入口，避免越权办理。
   */
  allowRoleSwitch?: boolean;
  onClose: () => void;
  onDone: () => void;
}) {
  const [ctx, setCtx] = useState<ProcessContext | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // NAS 只读模式：会搬素材的动作一律禁用（后端也会拒绝）
  const [readOnly, setReadOnly] = useState(true);
  /**
   * 合并角色「后期审批」的办理身份切换：视频链 / 美工链。
   * 一个页面里两条链的动作混排容易点错，切到哪条就只看那条的动作、审核区与预览。
   */
  const [previewTab, setPreviewTab] = useState<"video" | "image">("video");
  /** 审核区里点中的文件（相对路径），用于让右侧预览面板切换过去 */
  const [pickedFile, setPickedFile] = useState<Text | null>(null);

  const [photographer, setPhotographer] = useState("");
  const [title, setTitle] = useState("");
  const [keywords, setKeywords] = useState("");
  const [url, setUrl] = useState("");
  const [productDir, setProductDir] = useState("");
  // 运营/销售领取素材时的本地存放目录（与原版"选择存放路径"一致）
  const [storeDir, setStoreDir] = useState("");
  // 摄影上传素材的本地来源目录：给出时先复制进该摄影师的上传目录
  const [uploadSourceDir, setUploadSourceDir] = useState("");
  const [reason, setReason] = useState("");

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      // 「最近操作」已移除，不再拉整条工单详情；上下文里已有办理所需的全部信息。
      const ctx = await processContext(orderId, role, adminToken);
      setCtx(ctx);
      setProductDir(ctx.order.edit_product_path ?? "");
      const photo = (ctx.role_context as { photo?: { photographers?: string[]; uploads?: NodeStock[] } }).photo;
      if (photo?.photographers?.length) {
        // 摄影师默认取当前登录人（与 Python 版一致：姓名命中摄影师名单时自动选中）。
        // 用函数式更新读旧值，避免把 photographer 作为 load 依赖（否则手选会被重载覆盖）
        const matched = photo.photographers.find((name) => userName.endsWith(name) || name.endsWith(userName));
        setPhotographer((prev) => prev || matched || "");
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, [orderId, role, userName, adminToken]);

  // 挂载与切换工单 / 切换角色时重新加载；先清空避免短暂显示上一个角色的动作
  useEffect(() => {
    setCtx(null);
    setError(null);
    void load();
  }, [load]);

  useEffect(() => {
    nasReadonlyStatus()
      .then(setReadOnly)
      .catch(() => setReadOnly(true));
  }, []);

  const run = async (action: AvailableAction, extra?: Record<string, Text>) => {
    if (!action.enabled || busy) return;
    // 上传素材要落到某位摄影师的上传目录：后端只认摄影师名单，先在前端拦一次给明确提示
    if (action.key === "photo_upload" && !photographer) {
      toast.error("请先选择摄影师", { description: "上传素材需要先确定素材放到哪位摄影师的上传目录" });
      return;
    }
    const isReject = /reject/.test(action.key);
    const finalReason = (extra?.reason ?? reason).trim();
    // 退回必须写明原因：先在前端拦住，不把错误留到后端往返之后
    if (isReject && !finalReason) {
      toast.error("请填写退回原因", { description: "退回动作必须写明原因，会写进操作日志" });
      return;
    }
    // 退回会移动素材文件、改变工单状态，执行前再确认一次
    if (isReject && !window.confirm(`${action.label}？\n\n原因：${finalReason}\n\n该操作会移动素材文件，需要重新处理。`)) {
      return;
    }
    setBusy(true);
    try {
      const outcome = await processOrder({
        orderId,
        role,
        adminToken,
        action: action.key,
        photographer: photographer || undefined,
        text: extra?.text ?? (action.key === "ops_add_product" ? title : undefined),
        keywords: action.key === "ops_add_product" ? keywords : undefined,
        url: action.key === "ops_add_product" ? url : undefined,
        productDir: extra?.productDir ?? (/claim$/.test(action.key) ? storeDir : productDir),
        sourceDir: action.key === "photo_upload" ? uploadSourceDir.trim() || undefined : undefined,
        reason: finalReason,
      });
      toast.success(`${action.label} 完成`, { description: describeOutcome(outcome) });
      // 退回原因已经写进日志，清空避免带进下一个动作
      if (isReject) setReason("");
      if (orderId) onDone();
      // 办理后状态已变，重新拉上下文刷新按钮与目录盘点
      await load();
    } catch (err) {
      toast.error(`${action.label} 失败`, {
        description: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setBusy(false);
    }
  };

  const roleContext = (ctx?.role_context ?? {}) as Record<string, unknown>;
  const photo = roleContext.photo as
    | {
        photographers: string[];
        uploads: NodeStock[];
        dist_image: NodeStock;
        dist_video: NodeStock;
        video_review_enabled: boolean;
      }
    | undefined;
  const art = roleContext.art as
    | {
        product_dir: string | null;
        src_img: NodeStock;
        dest_img: NodeStock;
        transit_ops: NodeStock;
        transit_sales: NodeStock;
        art_post_review_enabled: boolean;
        blocked_keywords: string[];
      }
    | undefined;
  const edit = roleContext.edit as
    | {
        product_dir: string | null;
        src_video: NodeStock;
        dest_video: NodeStock;
        transit: NodeStock;
        dist_ops: NodeStock;
        dist_sales: NodeStock;
      }
    | undefined;
  type ReviewCtx = { enabled: boolean; gate_ok: boolean; gate_message: string | null; stock?: NodeStock | null };
  const review = roleContext.review as ReviewCtx | undefined;
  /** 合并角色「后期审批」：服务端同时返回视频与美工两条审核链 */
  const mergedVideo = roleContext.video_review as ReviewCtx | undefined;
  const mergedArt = roleContext.art_review as ReviewCtx | undefined;
  /** 审核区要展示的审核链（合并角色有两个） */
  const reviewBlocks = useMemo(() => {
    // 合并角色只显示当前选中链的审核块；切换身份时一起换
    if (mergedVideo || mergedArt) {
      const all = [
        ...(mergedVideo ? [{ key: "video", label: "视频后期审核", ctx: mergedVideo }] : []),
        ...(mergedArt ? [{ key: "art", label: "美工后期审批", ctx: mergedArt }] : []),
      ];
      if (role !== MERGED_ROLE) return all;
      const want = previewTab === "video" ? "video" : "art";
      return all.filter((each) => each.key === want);
    }
    return review ? [{ key: "single", label: "审核", ctx: review }] : [];
  }, [mergedVideo, mergedArt, review, role, previewTab]);
  const srcStock = roleContext.src as NodeStock | undefined;

  /** 各摄影师素材目录的公共前缀：卡片上只显示差异段，避免重复整串工单路径。 */
  const uploadPrefix = useMemo(
    () => commonPrefix((photo?.uploads ?? []).map((each) => each.path)),
    [photo],
  );

  const needsReason = useMemo(
    () => Boolean(ctx?.actions.some((each) => /reject/.test(each.key) && each.enabled)),
    [ctx],
  );

  const isMerged = role === MERGED_ROLE;
  /** 合并角色下按当前选中的链过滤动作；其他角色原样返回 */
  const visibleActions = useMemo(() => {
    const all = ctx?.actions ?? [];
    if (!isMerged) return all;
    const prefix = previewTab === "video" ? "video_post_" : "art_post_";
    return all.filter((each) => each.key.startsWith(prefix));
  }, [ctx, isMerged, previewTab]);

  const action = (key: Text) => ctx?.actions.find((each) => each.key === key);

  /** 只读模式下「素材动作」不可用，所以可用数要扣掉这部分。 */
  const readyCount = useMemo(
    () => (ctx?.actions ?? []).filter((each) => each.enabled && !(readOnly && each.needs_files)).length,
    [ctx, readOnly],
  );

  /**
   * 右侧预览该看哪个环节，与 Python 版各办理弹窗保持一致：
   * - 视频审核（初审）→ 所有摄影师上传目录（video_review）
   * - 视频后期审核 → 剪辑提交的成品路径 edit_product_path（video_post_review）
   * - 美工后期审批 → 美工待审批中转目录 01待审批（art_post_review）
   * - 后期审批（合并）→ 随顶部「视频 / 美工」页签切换 video_post_review / art_post_review
   * - 剪辑 → 视频源素材；美工 → 美工成品/待领取原图；运营/销售 → 各自待领取目录；摄影/采购 → 自己上传的素材
   */
  const previewConfig = useMemo<{ stage: PreviewStage; title: Text } | null>(() => {
    if (role === MERGED_ROLE) {
      return previewTab === "video"
        ? { stage: "video_post_review", title: "剪辑成品视频" }
        : { stage: "art_post_review", title: "美工待审批成品" };
    }
    if (role === "视频审核") return { stage: "video_review", title: "摄影上传素材" };
    if (role === "视频后期审核") return { stage: "video_post_review", title: "剪辑成品视频" };
    if (role === "美工后期审批") return { stage: "art_post_review", title: "美工待审批成品" };
    if (role === "剪辑") return { stage: "video", title: "视频源素材" };
    if (role === "美工") return { stage: "image", title: "美工素材" };
    if (role === "运营") return { stage: "ops", title: "运营待领取" };
    if (role === "销售") return { stage: "sales", title: "销售待领取" };
    if (role === "摄影" || role === "采购") return { stage: "photo", title: "摄影上传素材" };
    return null;
  }, [role, previewTab]);
  const previewStage = previewConfig?.stage ?? null;

  return (
    <Modal isOpen onOpenChange={(open) => !open && onClose()} size="2xl">
      <ModalHeader
        title={`办理工单 · ${orderId} · 角色 ${role}`}
        description={
          ctx
            ? `${ctx.order.department} · ${ctx.order.model} ${ctx.order.name} · 状态 ${ctx.order.status}` +
              (ctx.art_progress ? ` · 美工 ${ctx.art_progress}` : "") +
              (ctx.edit_progress ? ` · 剪辑 ${ctx.edit_progress}` : "")
            : "正在读取工单…"
        }
        closeLabel="关闭"
      >
        <div className="mt-1.5 flex flex-wrap items-center gap-2">
          <Button
            size="xs"
            variant="secondary"
            leadingIcon={RiRefreshLine}
            onClick={() => load()}
            disabled={loading}
          >
            刷新
          </Button>
          {/* 只有管理员能在办理时切换身份（代任意角色办理）；
              普通用户只能用自己的角色，弹窗内不提供切换入口 */}
          {allowRoleSwitch && roles && roles.length > 1 ? (
            <div className="flex items-center gap-1.5">
              <span className="text-caption-2-regular text-text-secondary tracking-normal leading-normal">以角色办理</span>
              <div className="w-[132px]">
                <Select
                  aria-label="办理角色"
                  selectedKey={role}
                  onSelectionChange={(key) => {
                    if (key != null && onRoleChange) onRoleChange(String(key));
                  }}
                  size="sm"
                  triggerClassName="min-h-8"
                >
                  {roles.map((each) => (
                    <SelectItem key={each} id={each}>
                      {each}
                    </SelectItem>
                  ))}
                </Select>
              </div>
            </div>
          ) : null}

          {/* 合并审批：在这里切换办理的是视频链还是美工链，
              动作、审核区、右侧预览三处会一起跟着切 */}
          {isMerged ? (
            <div className="flex items-center gap-1.5">
              <span className="text-caption-2-regular text-text-secondary tracking-normal leading-normal">办理环节</span>
              <div className="flex gap-1 rounded-lg bg-background-tertiary-default p-0.5" role="tablist" aria-label="办理环节">
                {(
                  [
                    ["video", "视频"],
                    ["image", "美工"],
                  ] as const
                ).map(([key, label]) => (
                  <button
                    key={key}
                    type="button"
                    role="tab"
                    aria-selected={previewTab === key}
                    onClick={() => setPreviewTab(key)}
                    className={cx("rounded-md px-3 py-1 text-caption-1-regular transition-colors  leading-normal tracking-normal", previewTab === key
                        ? "bg-accent-500/25 font-semibold text-accent-300"
                        : "text-text-secondary hover:text-text-primary")}
                  >
                    {label}
                  </button>
                ))}
              </div>
            </div>
          ) : null}
        </div>
      </ModalHeader>
      <ModalBody className="wms-process-body min-h-0">
        {/* 左：办理内容（原样）；右：文件预览（按当前角色选环节） */}
        <div className="flex h-full min-h-0 gap-4">
          <div className="min-w-0 flex-1 space-y-2.5 overflow-y-auto pr-1">
          {loading && !ctx ? <div className="text-xs text-text-secondary">正在盘点素材目录…</div> : null}
          {error ? (
            <div className="rounded-lg border border-status-rose-text/40 bg-status-rose-background px-3 py-2 text-xs text-text-error-primary">
              {error}
            </div>
          ) : null}

          {ctx && readyCount === 0 ? (
            <div className="flex items-start gap-2 rounded-lg border border-status-orange-text/35 bg-status-yellow-background px-3 py-2.5 text-caption-1-regular leading-relaxed text-status-yellow-text tracking-normal">
              <RiErrorWarningLine className="mt-px size-3.5 shrink-0" aria-hidden />
              <span>
                当前没有可执行的动作。
                {readOnly
                  ? "NAS 只读模式下，需要搬运素材的动作全部被禁用。"
                  : " 请先满足工单状态与素材条件，或点击右上角「刷新」查看最新状态。"}
              </span>
            </div>
          ) : null}

          {photo ? (
            <Section title="摄影 / 采购">
              <div className="max-w-[240px]">
                <Select
                  aria-label="摄影师"
                  selectedKey={photographer || null}
                  onSelectionChange={(key) => setPhotographer(String(key ?? ""))}
                  size="sm"
                  triggerClassName="min-h-8"
                  placeholder="请选择摄影师"
                >
                  {photo.photographers.map((name) => (
                    <SelectItem key={name} id={name}>
                      {name}
                    </SelectItem>
                  ))}
                </Select>
              </div>
              {/* 摄影师素材目录：同类项，三列紧凑排列；分发目标是另一组 */}
              <div className="mt-3">
                <div className="mb-1.5 flex items-center gap-2">
                  <span className="text-caption-2-semibold tracking-wide text-text-tertiary leading-normal">
                    素材目录（{photo.uploads.length}）
                  </span>
                  <span className="h-px flex-1 bg-separator-border" />
                </div>
                <div className="grid grid-cols-3 gap-1.5">
                  {photo.uploads.map((each) => (
                    <StockLine
                      key={each.path}
                      stock={each}
                      display={differingPart(each.path, uploadPrefix)}
                    />
                  ))}
                </div>
              </div>

              <div className="mt-3">
                <div className="mb-1.5 flex items-center gap-2">
                  <span className="text-caption-2-semibold tracking-wide text-text-tertiary leading-normal">分发目标</span>
                  <span className="h-px flex-1 bg-separator-border" />
                </div>
                <div className="grid grid-cols-2 gap-1.5">
                  <StockLine stock={photo.dist_image} />
                  <StockLine stock={photo.dist_video} />
                </div>
              </div>

              <div className="mt-2.5 flex items-center gap-1.5 text-caption-2-regular text-text-secondary tracking-normal leading-normal">
                <span
                  className={cx("size-1.5 rounded-full ", photo.video_review_enabled ? "bg-status-lime-text" : "bg-foreground-icon-secondary")}
                />
                视频审核：{photo.video_review_enabled ? "已开启" : "已关闭"}
              </div>
            </Section>
          ) : null}

          {action("photo_upload") ? (
            <Section title="上传素材来源（本地）">
              <div className="flex items-end gap-2">
                <div className="flex-1">
                  <Input
                    label="要上传的文件夹"
                    value={uploadSourceDir}
                    onChange={setUploadSourceDir}
                    placeholder="选择本机目录：执行「上传素材」时会把里面的文件复制到该摄影师的上传目录"
                  />
                </div>
                <Button
                  size="small"
                  variant="secondary"
                  leadingIcon={RiFolderLine}
                  onClick={async (event) => {
                    event.preventDefault();
                    event.stopPropagation();
                    try {
                      const { open } = await import("@tauri-apps/plugin-dialog");
                      const picked = await open({ directory: true, multiple: false, title: "选择要上传的素材目录" });
                      if (typeof picked === "string" && picked) setUploadSourceDir(picked);
                    } catch (err) {
                      toast.error("选择文件夹失败", {
                        description: err instanceof Error ? err.message : String(err),
                      });
                    }
                  }}
                >
                  选择…
                </Button>
              </div>
              <div className="mt-1.5 text-caption-2-regular text-text-tertiary tracking-normal leading-normal">
                {uploadSourceDir.trim()
                  ? "执行「上传素材」时先复制该目录再推进状态；复制失败则整条中止，状态与日志都不写。"
                  : "不选则沿用旧流程：素材已手动放进 NAS 上传目录后，直接执行「上传素材」。"}
              </div>
            </Section>
          ) : null}

          {srcStock ? (
            <Section title="待领取素材">
              <StockLine stock={srcStock} />
              {/* 领取前先看内容：点文件名在右侧预览，不用离开工单 */}
              {previewStage === "ops" || previewStage === "sales" ? (
                <div className="mt-2">
                  <MediaList
                    orderId={orderId}
                    stage={previewStage}
                    title="可领取文件"
                    compact
                    onSelect={(file) => setPickedFile(file.rel_path)}
                  />
                </div>
              ) : null}
            </Section>
          ) : null}

          {art ? (
            <Section title="美工">
              <div className="grid grid-cols-2 gap-2 text-xs">
                <StockLine stock={art.src_img} />
                <StockLine stock={art.dest_img} />
                <StockLine stock={art.transit_ops} />
                <StockLine stock={art.transit_sales} />
              </div>
              <div className="mt-2 text-caption-2-regular text-text-secondary tracking-normal leading-normal">
                后期审批：{art.art_post_review_enabled ? "已开启" : "已关闭"}
                {art.blocked_keywords.length ? ` · 禁止目录关键字：${art.blocked_keywords.join("、")}` : ""}
              </div>
            </Section>
          ) : null}

          {edit ? (
            <Section title="剪辑">
              <div className="grid grid-cols-2 gap-2 text-xs">
                <StockLine stock={edit.src_video} />
                <StockLine stock={edit.dest_video} />
                <StockLine stock={edit.transit} />
                <StockLine stock={edit.dist_ops} />
                <StockLine stock={edit.dist_sales} />
              </div>
              {/* 剪辑领取的是视频源：点文件名在右侧预览，确认后再领 */}
              {previewStage === "video" ? (
                <div className="mt-2">
                  <MediaList
                    orderId={orderId}
                    stage="video"
                    title="可领取文件"
                    compact
                    onSelect={(file) => setPickedFile(file.rel_path)}
                  />
                </div>
              ) : null}
            </Section>
          ) : null}

          {reviewBlocks.length ? (
            <Section title="审核">
              {/* 合并审批时两条链并排，省掉一半纵向空间 */}
              <div className={reviewBlocks.length > 1 ? "grid grid-cols-2 gap-2.5" : ""}>
                {reviewBlocks.map(({ key, label, ctx: block }) => (
                  <div
                    key={key}
                    className="flex min-w-0 flex-col gap-1.5 rounded-lg border border-separator-border px-2.5 py-2"
                  >
                    {/* 头部：环节名 + 门禁状态 + 环节开关，一行说完 */}
                    <div className="flex items-center gap-1.5">
                      <span
                        className={cx("size-1.5 shrink-0 rounded-full ", block.gate_ok ? "bg-status-lime-text" : "bg-status-yellow-text")}
                        aria-hidden
                      />
                      <span className="truncate text-caption-1-semibold text-text-primary tracking-normal leading-normal">
                        {label}
                      </span>
                      <span
                        className={cx("ml-auto shrink-0 rounded px-1.5 py-0.5 text-caption-2-regular  leading-normal tracking-normal", block.gate_ok
                            ? "bg-status-lime-text/15 text-status-lime-text"
                            : "bg-status-yellow-text/15 text-status-yellow-text")}
                      >
                        {block.gate_ok ? "可审核" : "不可审核"}
                      </span>
                    </div>

                    {/* 不可审核时给原因 + 两条流水线各自的现状：审批人要先知道
                        「另一条线」停在哪，才判断得出是在等谁 */}
                    <div
                      className={cx("text-caption-2-regular leading-snug  tracking-normal", block.gate_ok ? "text-text-tertiary" : "text-status-yellow-text")}
                    >
                      {block.gate_ok
                        ? "核对素材后选择通过或退回"
                        : (block.gate_message ?? "当前工单状态不满足审核条件")}
                      {ctx?.art_progress || ctx?.edit_progress ? (
                        <div className="mt-1 text-text-secondary">
                          美工 {ctx.art_progress || "--"} · 剪辑 {ctx.edit_progress || "--"}
                        </div>
                      ) : null}
                    </div>

                    {/* 素材计数 + 待审清单一并放在这里，避免和上方目录行重复 */}
                    <MediaList
                      orderId={orderId}
                      stage={
                        isMerged
                          ? key === "art"
                            ? "art_post_review"
                            : "video_post_review"
                          : (previewStage ?? (key === "art" ? "art_post_review" : "video_post_review"))
                      }
                      title="待审文件"
                      compact
                      onSelect={(file) => setPickedFile(file.rel_path)}
                    />
                  </div>
                ))}
              </div>
            </Section>
          ) : null}

          {action("ops_add_product") ? (
            <Section title="产品信息（上架）">
              <div className="grid grid-cols-3 gap-2">
                <Input size="small" label="产品标题" value={title} onChange={setTitle} />
                <Input size="small" label="关键词（逗号分隔）" value={keywords} onChange={setKeywords} />
                <Input size="small" label="URL" value={url} onChange={setUrl} placeholder="https://" />
              </div>
            </Section>
          ) : null}

          {action("ops_claim") || action("sales_claim") ? (
            <Section title="领取存放路径（本地）">
              <div className="flex items-end gap-2">
                <div className="flex-1">
                  <Input
                    label="存放文件夹"
                    value={storeDir}
                    onChange={setStoreDir}
                    placeholder="选择本机目录，素材会移动到该目录下的「工单ID 型号 名称」子目录"
                  />
                </div>
                <Button
                  size="small"
                  variant="secondary"
                  leadingIcon={RiFolderLine}
                  onClick={async (event) => {
                    event.preventDefault();
                    event.stopPropagation();
                    try {
                      const { open } = await import("@tauri-apps/plugin-dialog");
                      const picked = await open({ directory: true, multiple: false, title: "选择存放路径" });
                      if (typeof picked === "string" && picked) setStoreDir(picked);
                    } catch (err) {
                      toast.error("选择文件夹失败", {
                        description: err instanceof Error ? err.message : String(err),
                      });
                    }
                  }}
                >
                  选择…
                </Button>
              </div>
            </Section>
          ) : null}

          {action("art_select_product") || action("edit_select_product") || action("art_distribute_ops") ? (
            <Section title="成品路径">
              <div className="flex items-end gap-2">
                <div className="flex-1">
                  <Input
                    label="成品文件夹"
                    value={productDir}
                    onChange={setProductDir}
                    placeholder="可直接粘贴路径，或用右侧按钮选择"
                  />
                </div>
                <Button
                  size="small"
                  variant="secondary"
                  leadingIcon={RiFolderLine}
                  onClick={async (event) => {
                    event.preventDefault();
                    event.stopPropagation();
                    try {
                      const { open } = await import("@tauri-apps/plugin-dialog");
                      const picked = await open({ directory: true, multiple: false, title: "选择成品文件夹" });
                      if (typeof picked === "string" && picked) {
                        setProductDir(picked);
                        const key = action("art_select_product")
                          ? "art_select_product"
                          : action("edit_select_product")
                            ? "edit_select_product"
                            : null;
                        // 选完路径立刻保存并推进美工状态，避免"选完不写库"造成流程断链
                        if (key) {
                          const target = action(key);
                          if (target) await run(target, { productDir: picked });
                        }
                      }
                    } catch (err) {
                      toast.error("选择文件夹失败", {
                        description: err instanceof Error ? err.message : String(err),
                      });
                    }
                  }}
                >
                  选择…
                </Button>
              </div>
            </Section>
          ) : null}

          {needsReason ? (
            <Section title="退回原因">
              <Textarea
                aria-label="退回原因"
                value={reason}
                onChange={setReason}
                placeholder="退回必须填写原因（会写进操作日志，并随退回通知一起发出）"
                rows={3}
              />
              <div className="mt-1.5 flex items-center justify-between text-caption-2-regular tracking-normal leading-normal">
                <span className={reason.trim() ? "text-status-lime-text" : "text-status-yellow-text"}>
                  {reason.trim() ? "已填写，可以退回" : "必填：未填写原因时「退回」按钮会被拦住"}
                </span>
                <span className="font-mono text-text-tertiary">{reason.trim().length}</span>
              </div>
            </Section>
          ) : null}

          {/* 可执行动作：每行标明「能不能点、为什么不能」，避免只看到一片灰按钮 */}
          <Section title="可执行动作">
            {visibleActions.length ? (
              <ul className="space-y-1.5">
                {visibleActions.map((each) => {
                  const blockedByPolicy = readOnly && each.needs_files;
                  // 可用性判定：先看业务前置条件，再看只读策略
                  const usable = each.enabled && !blockedByPolicy;
                  const note = !each.enabled
                    ? (each.reason ?? "当前工单状态不允许执行此动作")
                    : blockedByPolicy
                      ? "NAS 只读模式：该动作需要改动素材盘"
                      : each.needs_files
                        ? "会同时复制或移动素材文件"
                        : "仅更新工单状态，不改动素材";
                  // 业务条件已满足、仅因只读被挡时，额外标出来，免得用户以为是状态问题
                  const onlyPolicyBlocked = blockedByPolicy && each.enabled;
                  return (
                    <li
                      key={each.key}
                      className="flex items-center gap-3 rounded-lg border border-separator-border bg-background-primary-default px-3 py-2"
                    >
                      <span
                        className={cx("size-1.5 shrink-0 rounded-full ", usable
                            ? "bg-status-lime-text"
                            : onlyPolicyBlocked
                              ? "bg-accent-400"
                              : "bg-status-yellow-text")}
                        title={
                          usable
                            ? "可执行"
                            : onlyPolicyBlocked
                              ? "条件已满足，仅被只读模式挡住"
                              : "前置条件未满足"
                        }
                      />
                      <div className="min-w-0 flex-1">
                        <div className={cx("text-caption-1-medium  leading-normal tracking-normal", usable ? "text-text-primary" : "text-text-secondary")}>
                          {each.label}
                        </div>
                        <div className="mt-0.5 truncate text-caption-2-regular text-text-tertiary tracking-normal leading-normal" title={note}>
                          {note}
                        </div>
                      </div>
                      <Button
                        size="small"
                        variant={usable ? "primary" : "secondary"}
                        disabled={!usable || busy}
                        onClick={() => run(each)}
                      >
                        {busy ? "执行中…" : "执行"}
                      </Button>
                    </li>
                  );
                })}
              </ul>
            ) : (
              <div className="text-caption-1-regular text-text-secondary tracking-normal leading-normal">
                {isMerged
                  ? `当前「${previewTab === "video" ? "视频" : "美工"}」环节没有可执行动作，可切到另一环节查看`
                  : "该角色在此工单上没有可执行动作"}
              </div>
            )}
          </Section>
          </div>

          {previewStage ? (
            <aside className="flex w-[420px] flex-none flex-col gap-2 rounded-xl border border-separator-border bg-background-primary-default p-3">
              {/* 合并审批的环节切换在弹窗头部，这里只跟随，不再重复放一套开关 */}
              {role === MERGED_ROLE ? (
                <div className="flex-none text-caption-2-medium text-text-secondary tracking-normal leading-normal">
                  预览：{previewTab === "video" ? "视频源" : "美工成品"}
                </div>
              ) : null}
              <MediaPreviewPanel
                orderId={orderId}
                stage={previewStage}
                photographer={previewStage === "photo" ? photographer || undefined : undefined}
                title={previewConfig?.title ?? "文件预览"}
                selectRelPath={pickedFile}
              />
            </aside>
          ) : null}
        </div>
      </ModalBody>
      <ModalFooter className="wms-modal-footer flex-wrap">
          <span className="text-caption-2-regular text-text-secondary tracking-normal leading-normal">
            {readOnly
              ? "NAS 只读模式：只能推进不涉及素材盘的状态动作；任何搬运/删除动作均被禁用。"
              : "素材搬运规则：复制类不删源；移动类目标同名但大小不同会拒绝覆盖并保留源文件。"}
          </span>
      </ModalFooter>
    </Modal>
  );
}

function describeOutcome(outcome: { new_status: string | null; new_art_status: string | null; notes: string[] }): Text {
  const parts: Text[] = [];
  if (outcome.new_status) parts.push(`状态 → ${outcome.new_status}`);
  if (outcome.new_art_status) parts.push(`美工 → ${outcome.new_art_status}`);
  if (outcome.notes.length) parts.push(...outcome.notes);
  return parts.length ? parts.join("；") : "已完成";
}

function Section({ title, children }: { title: Text; children: ReactNode }) {
  return (
    <section className="rounded-xl border border-separator-border bg-background-tertiary-default/40 px-3.5 py-2.5">
      <div className="mb-1.5 text-xs font-semibold text-text-secondary">{title}</div>
      {children}
    </section>
  );
}

/** 路径太长时只保留末尾两级；叶子名过长再截断——完整路径在 title 里。 */
function shortPath(path: Text): Text {
  const parts = path.split(/[\\/]/).filter(Boolean);
  if (parts.length <= 1) return path;
  const leaf = parts[parts.length - 1];
  const parent = parts[parts.length - 2];
  // 「源文件」这类通用名本身不区分工单，换显示父级（工单目录）
  const generic = ["源文件", "图片", "视频"].includes(leaf);
  if (generic && parent) return `…\\${parent}\\${leaf}`;
  // 工单目录常是「ID 型号 名称」，父级（如「图片」）更有辨识度，叶子可以省略
  if (leaf.length > 20 && parent) return `…\\${parent}\\…`;
  if (parts.length <= 2) return path;
  return `…\\${parts.slice(-2).join("\\")}`;
}

/** 一组同类目录里，显示各自与公共前缀不同的那一段（并列时取最后一处差异）。 */
function differingPart(path: Text, common: Text[]): Text {
  const parts = path.split(/[\\/]/).filter(Boolean);
  let i = 0;
  while (i < parts.length && i < common.length && parts[i] === common[i]) i += 1;
  if (i >= parts.length) return parts[parts.length - 1] ?? path;
  const rest = parts.slice(i);
  // 卡片很窄：差异段只保留前两级，其余用 … 收尾
  return rest.length > 2 ? `…\\${rest.slice(0, 2).join("\\")}\\…` : `…\\${rest.join("\\")}`;
}

/** 求若干路径的公共前缀分段。 */
function commonPrefix(paths: Text[]): Text[] {
  if (!paths.length) return [];
  const split = paths.map((p) => p.split(/[\\/]/).filter(Boolean));
  const prefix = split[0].slice();
  for (const parts of split.slice(1)) {
    for (let i = 0; i < prefix.length; i += 1) {
      if (prefix[i] !== parts[i]) {
        prefix.length = i;
        break;
      }
    }
  }
  return prefix;
}

function StockLine({ stock, display }: { stock: NodeStock; display?: Text }) {
  const total = stockTotal(stock);
  const missing = !stock.exists;
  const shown = display ?? shortPath(stock.path);  return (
    <div
      className={cx("group min-w-0 rounded-md border px-2 py-1.5 ", missing ? "border-status-yellow-text/20 bg-status-yellow-background/50" : "border-separator-border bg-background-secondary-default/60")}
      title={stock.path}
    >
      <div className="flex items-center justify-between gap-2">
        <span className="truncate text-caption-1-regular text-text-primary tracking-normal leading-normal">{stock.label}</span>
        <span
          className={cx("shrink-0 text-caption-2-regular  leading-normal tracking-normal", missing ? "text-status-yellow-text/70" : total > 0 ? "text-status-lime-text" : "text-text-secondary")}
        >
          {missing
            ? "目录不存在"
            : `图 ${stock.image_count ?? 0} · 视 ${stock.video_count ?? 0} · 其他 ${stock.other_count ?? 0}`}
        </span>
      </div>
      <div
        className="mt-0.5 flex items-center gap-1 font-mono text-caption-2-regular text-text-tertiary tracking-normal leading-normal"
        data-selectable
      >
        <span className="truncate" title={stock.path}>
          {shown}
        </span>
        <button
          type="button"
          className="shrink-0 rounded px-1 text-caption-2-regular text-text-tertiary transition-colors hover:bg-background-secondary-hover hover:text-text-primary group-hover:text-text-secondary tracking-normal leading-normal"
          title="复制完整路径"
          onClick={(event) => {
            event.preventDefault();
            event.stopPropagation();
            copyText(stock.path).then((ok) =>
              ok ? toast.success("已复制路径") : toast.error("复制失败"),
            );
          }}
        >
          复制
        </button>
      </div>
    </div>
  );
}
