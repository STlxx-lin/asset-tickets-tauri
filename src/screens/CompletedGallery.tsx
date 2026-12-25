import { useCallback, useEffect, useRef, useState } from "react";
import {
  RiImageLine,
  RiFilmLine,
  RiRefreshLine,
  RiSearchLine,
  RiArrowLeftSLine,
  RiArrowRightSLine,
  RiFolderOpenLine,
} from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { Input } from "@/components/base/input/input";
import { Modal, ModalHeader, ModalBody, ModalFooter } from "@/components/base/modal/modal";
import {
  completedGallery,
  completedGalleryFile,
  completedGalleryItems,
  videoTranscodeStatus,
  type CompletedCard,
  type CompletedItem,
  type CompletedKind,
  type GalleryProgress,
  type PreviewMedia,
} from "../lib/api";
import type { Text } from "../lib/alias";
import { formatSize } from "../lib/format";
import { StatusPill } from "../components/StatusPill";
import { cx } from "@/utils/cx";

/** 页面级缓存：切标签、翻页时先秒出旧数据，过期再后台静默刷新。 */
interface CachedPage {
  cards: CompletedCard[];
  total: number;
  at: number;
}
const PAGE_CACHE = new Map<string, CachedPage>();
/** 前端缓存有效期：超过就静默重新拉一遍（后端还有 30 秒 / 5 分钟两层缓存兜着）。 */
const PAGE_CACHE_TTL = 60_000;
const pageKey = (kind: string, search: string, dept: string, page: number) =>
  `${kind}|${search}|${dept}|${page}`;

interface SessionLike {
  isAdmin: boolean;
  adminToken?: number;
  departments: Text[];
}

/**
 * 「已完成」模块：子标签「美工完成」「剪辑完成」。
 * 卡片展示成品封面大图，点卡片进入大图快速预览（支持左右切换、缩略列表、视频兼容转码）。
 */
export function CompletedGallery({ session }: { session: SessionLike }) {
  const [kind, setKind] = useState<CompletedKind>("art");
  const [searchInput, setSearchInput] = useState("");
  const [search, setSearch] = useState("");
  const [deptFilter, setDeptFilter] = useState("");
  const [cards, setCards] = useState<CompletedCard[]>([]);
  const [page, setPage] = useState(1);
  const [total, setTotal] = useState(0);
  const pageSize = 48;
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<Text | null>(null);
  /** 后端推来的阶段进度（读取工单 / 操作记录 / 筛选 / 扫描），null 表示没在加载。 */
  const [stage, setStage] = useState<Extract<GalleryProgress, { type: "stage" }> | null>(null);
  /** 扫描阶段：已收到的卡片数 / 本页应到手的卡片数。 */
  const [scanned, setScanned] = useState(0);
  const [scanTotal, setScanTotal] = useState(0);
  /** 本轮是否已经收到过卡片（收到前不显示「共 N 个」）。 */
  const [hasStreamed, setHasStreamed] = useState(false);

  const [openCard, setOpenCard] = useState<CompletedCard | null>(null);

  const load = useCallback(async (options?: { force?: boolean }) => {
    const key = pageKey(kind, search, deptFilter, page);
    const cached = options?.force ? undefined : PAGE_CACHE.get(key);
    const fresh = cached != null && Date.now() - cached.at < PAGE_CACHE_TTL;

    setError(null);
    if (cached) {
      // 有缓存：立刻渲染，不显示进度条；没过期就直接用，过期了后台静默刷新
      setCards(cached.cards);
      setTotal(cached.total);
      setHasStreamed(true);
      setStage(null);
      if (fresh) {
        setLoading(false);
        return;
      }
      setLoading(false);
    } else {
      setLoading(true);
      setStage(null);
      setScanned(0);
      setScanTotal(0);
      setHasStreamed(false);
      // 新一轮先清旧卡片：筛选条件变了不该先闪一屏旧数据
      setCards([]);
    }
    try {
      const data = await completedGallery(
        {
          kind,
          search: search || undefined,
          department: deptFilter || undefined,
          page,
          pageSize,
          adminToken: session.adminToken,
        },
        (event) => {
          if (event.type === "stage") {
            setStage(event);
            if (event.stage === "scan") setScanTotal(event.total);
            return;
          }
          // card 事件：扫完一张立刻上屏（静默刷新时不追加，避免列表跳变）
          setHasStreamed(true);
          setScanned(event.done);
          setScanTotal(event.total);
          if (!cached) {
            setCards((prev) =>
              prev.some((c) => c.id === event.card.id) ? prev : [...prev, event.card],
            );
          }
        },
      );
      setCards(data.cards);
      setTotal(data.total);
      PAGE_CACHE.set(key, { cards: data.cards, total: data.total, at: Date.now() });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
      setStage(null);
    }
  }, [kind, search, deptFilter, page, session.adminToken]);

  useEffect(() => {
    void load();
  }, [load]);

  // 搜索输入防抖 350ms
  useEffect(() => {
    const timer = setTimeout(() => { setSearch(searchInput.trim()); setPage(1); }, 350);
    return () => clearTimeout(timer);
  }, [searchInput]);

  const deptOptions = session.departments.length
    ? session.departments
    : Array.from(new Set(cards.map((c) => c.department).filter(Boolean)));

  return (
    <div className="flex h-full min-h-0 flex-col gap-3">
      {/* 子标签 + 筛选工具栏 */}
      <div className="flex flex-none flex-wrap items-center gap-3 rounded-xl border border-separator-border bg-background-secondary-default px-4 py-2.5">
        <div className="flex items-center gap-1 rounded-lg bg-background-tertiary-default p-1" role="tablist" aria-label="已完成分类">
          {(
            [
              { key: "art", label: "美工完成" },
              { key: "edit", label: "剪辑完成" },
            ] as { key: CompletedKind; label: string }[]
          ).map((tab) => {
            const active = kind === tab.key;
            return (
              <button
                key={tab.key}
                type="button"
                role="tab"
                aria-selected={active}
                onClick={() => { setKind(tab.key); setPage(1); }}
                className={cx(
                  "rounded-md px-4 py-1.5 text-body-2-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-border-focus-ring",
                  active
                    ? "bg-accent-500 text-text-primary shadow-xs font-semibold"
                    : "text-text-secondary hover:text-text-primary hover:bg-background-secondary-hover",
                )}
              >
                {tab.label}
              </button>
            );
          })}
        </div>

        <div className="w-56">
          <Input
            value={searchInput}
            onChange={(v) => setSearchInput(v)}
            placeholder="搜索工单号 / 型号 / 名称"
            aria-label="搜索已完成工单"
            leadingIcon={RiSearchLine}
          />
        </div>

        <select
          value={deptFilter}
          onChange={(e) => { setDeptFilter(e.target.value); setPage(1); }}
          aria-label="按产线筛选"
          className="rounded-lg border border-border-button-default bg-background-primary-default px-2.5 py-1.5 text-body-2-regular text-text-primary outline-none focus-visible:ring-2 focus-visible:ring-border-focus-ring"
        >
          <option value="">全部产线</option>
          {deptOptions.map((d) => (
            <option key={d} value={d}>
              {d}
            </option>
          ))}
        </select>

        <span className="ml-auto flex items-center gap-3 text-caption-2-regular text-text-secondary">
          <span>{loading && !hasStreamed ? "正在统计…" : `共 ${total} 个已完成工单`}</span>
          <Button size="small" variant="secondary" leadingIcon={RiRefreshLine} disabled={loading} onClick={() => void load({ force: true })}>
            {loading ? "加载中…" : "刷新"}
          </Button>
        </span>
      </div>

      {error ? (
        <div className="rounded-lg border border-status-rose-text/40 bg-status-rose-background px-3 py-2 text-caption-2-regular text-text-error-primary">
          {error}
        </div>
      ) : null}

      {/* 加载进度：数据库阶段给心跳文案，扫描阶段给确定百分比 */}
      {loading ? (
        <GalleryLoadingBar
          stage={stage}
          scanned={scanned}
          scanTotal={scanTotal}
          hasStreamed={hasStreamed}
        />
      ) : null}

      {/* 卡片瀑布网格 */}
      <div className="min-h-0 flex-1 overflow-y-auto rounded-xl border border-separator-border bg-background-primary-default p-4">
        {!loading && cards.length === 0 && !error ? (
          <div className="flex h-full min-h-[200px] flex-col items-center justify-center gap-2 text-text-tertiary">
            <RiImageLine className="size-10 text-foreground-icon-tertiary" aria-hidden />
            <span className="text-body-2-regular">暂无符合条件的已完成工单</span>
          </div>
        ) : (
          <div className="grid grid-cols-2 gap-4 md:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5 2xl:grid-cols-6">
            {cards.map((card) => (
              <GalleryCardView key={card.id} card={card} kind={kind} onOpen={() => setOpenCard(card)} />
            ))}
            {/* 还没扫到的位置用骨架卡占位，页面不再是一片空白 */}
            {loading
              ? SKELETON_SLOTS.slice(0, Math.max(0, (scanTotal || 12) - cards.length)).map((slot) => (
                  <GalleryCardSkeleton key={slot} />
                ))
              : null}
          </div>
        )}
      </div>

      {total > pageSize ? (
        <div className="flex flex-none items-center justify-end gap-3 rounded-xl border border-separator-border bg-background-secondary-default px-4 py-2 text-caption-2-regular text-text-secondary">
          <span>第 {page} / {Math.max(1, Math.ceil(total / pageSize))} 页</span>
          <Button size="small" variant="secondary" disabled={page <= 1 || loading} onClick={() => setPage((p) => Math.max(1, p - 1))}>
            上一页
          </Button>
          <Button size="small" variant="secondary" disabled={page >= Math.ceil(total / pageSize) || loading} onClick={() => setPage((p) => p + 1)}>
            下一页
          </Button>
        </div>
      ) : null}

      {openCard ? (
        <CompletedPreviewModal
          card={openCard}
          kind={kind}
          adminToken={session.adminToken}
          onClose={() => setOpenCard(null)}
        />
      ) : null}
    </div>
  );
}

/** 骨架占位的固定序号：key 稳定，不随数组索引变化（占位本身无状态、无顺序依赖）。 */
const SKELETON_SLOTS = Array.from({ length: 48 }, (_, i) => `skeleton-slot-${i}`);

/** 加载进度条：4 步点亮当前阶段，扫描阶段给「已出 x/y 张」与百分比。 */
function GalleryLoadingBar({
  stage,
  scanned,
  scanTotal,
  hasStreamed,
}: {
  stage: Extract<GalleryProgress, { type: "stage" }> | null;
  scanned: number;
  scanTotal: number;
  hasStreamed: boolean;
}) {
  const steps: { key: string; label: string }[] = [
    { key: "orders", label: "读取工单" },
    { key: "logs", label: "读取操作记录" },
    { key: "filter", label: "筛选已完成" },
    { key: "scan", label: "扫描成品封面" },
  ];
  const current = stage?.stage ?? "orders";
  const currentIndex = Math.max(0, steps.findIndex((s) => s.key === current));
  const scanning = current === "scan";
  const percent =
    scanning && scanTotal > 0 ? Math.min(100, Math.round((scanned / scanTotal) * 100)) : null;
  const seconds = stage ? Math.round(stage.elapsed_ms / 1000) : 0;

  return (
    <div className="flex flex-none flex-col gap-2 rounded-xl border border-separator-border bg-background-secondary-default px-4 py-3">
      <div className="flex flex-wrap items-center gap-2 text-caption-2-regular text-text-secondary">
        {steps.map((step, i) => (
          <span key={step.key} className="flex items-center gap-2">
            <span
              className={cx(
                "inline-flex h-5 items-center gap-1 rounded-full px-2",
                i < currentIndex && "bg-status-lime-background text-status-lime-text",
                i === currentIndex && "bg-accent-500/20 font-medium text-accent-300",
                i > currentIndex && "text-text-tertiary",
              )}
            >
              {i < currentIndex ? "✓" : i + 1}
              <span>{step.label}</span>
            </span>
            {i < steps.length - 1 ? <span className="text-text-tertiary">›</span> : null}
          </span>
        ))}
        <span className="ml-auto tabular-nums text-text-tertiary">已用 {seconds} 秒</span>
      </div>

      {/* 数据库阶段进度不确定（跑马灯），扫描阶段给确定百分比 */}
      <div className="h-1.5 w-full overflow-hidden rounded-full bg-background-tertiary-default">
        {percent == null ? (
          <div className="wms-indeterminate h-full w-1/3 rounded-full bg-accent-500" />
        ) : (
          <div
            className="h-full rounded-full bg-accent-500 transition-[width] duration-200"
            style={{ width: `${percent}%` }}
          />
        )}
      </div>

      <div className="flex items-center gap-2 text-caption-2-regular text-text-secondary">
        <span className="min-w-0 truncate">{stage?.message ?? "正在准备…"}</span>
        {scanning && scanTotal > 0 ? (
          <span className="ml-auto shrink-0 tabular-nums text-text-primary">
            {hasStreamed ? `已出 ${scanned} / ${scanTotal} 张` : `0 / ${scanTotal} 张`}
            {percent != null ? `（${percent}%）` : ""}
          </span>
        ) : null}
      </div>
    </div>
  );
}

/** 骨架占位卡：与真实卡片同尺寸，避免扫出来时布局跳动。 */
function GalleryCardSkeleton() {
  return (
    <div className="flex flex-col overflow-hidden rounded-xl border border-border-button-default bg-background-secondary-default">
      <div className="aspect-[4/3] w-full animate-pulse bg-background-tertiary-default" />
      <div className="flex flex-col gap-2 p-2.5">
        <div className="h-3 w-2/3 animate-pulse rounded bg-background-tertiary-default" />
        <div className="h-3 w-1/2 animate-pulse rounded bg-background-tertiary-default" />
        <div className="h-3 w-4/5 animate-pulse rounded bg-background-tertiary-default" />
      </div>
    </div>
  );
}

function GalleryCardView({
  card,
  kind,
  onOpen,
}: {
  card: CompletedCard;
  kind: CompletedKind;
  onOpen: () => void;
}) {
  const isVideoCover = Boolean(card.cover_name && /\.(mp4|mov|webm|m4v|avi|mkv)$/i.test(card.cover_name));
  return (
    <button
      type="button"
      onClick={onOpen}
      title={`点击查看大图预览\n${card.id} ${card.model} ${card.name}`}
      className="group flex flex-col overflow-hidden rounded-xl border border-border-button-default bg-background-secondary-default text-left transition hover:border-border-button-hover hover:bg-background-secondary-hover outline-none focus-visible:ring-2 focus-visible:ring-border-focus-ring"
    >
      {/* 封面 4:3 大图 */}
      <div className="relative aspect-[4/3] w-full overflow-hidden bg-black/45">
        {card.cover_url && !isVideoCover ? (
          <img
            src={card.cover_url}
            alt={card.name || card.model}
            loading="lazy"
            className="h-full w-full object-cover transition duration-200 group-hover:scale-[1.03]"
          />
        ) : isVideoCover && card.cover_url ? (
          <video
            src={card.cover_url}
            muted
            preload="metadata"
            className="h-full w-full object-cover"
          />
        ) : (
          <div className="flex h-full w-full flex-col items-center justify-center gap-1 text-text-tertiary">
            {kind === "art" ? <RiImageLine className="size-8" /> : <RiFilmLine className="size-8" />}
            <span className="text-caption-2-regular">暂无成品预览</span>
          </div>
        )}
        <div className="absolute bottom-1.5 end-1.5 flex items-center gap-1.5 rounded bg-black/70 px-2 py-0.5 text-caption-2-regular text-text-primary">
          {card.image_count > 0 ? <span>图 {card.image_count}</span> : null}
          {card.video_count > 0 ? <span>视 {card.video_count}</span> : null}
        </div>
      </div>

      {/* 信息区 */}
      <div className="flex flex-col gap-1.5 p-2.5">
        <div className="flex items-center justify-between gap-2">
          <span className="font-mono text-caption-2-semibold text-accent-300">{card.id}</span>
          <span className="truncate text-caption-2-regular text-text-tertiary">{card.department}</span>
        </div>
        <div className="truncate text-caption-1-medium text-text-primary" title={card.model}>
          {card.model}
        </div>
        <div className="truncate text-caption-2-regular text-text-secondary" title={card.name}>
          {card.name}
        </div>
        <div className="mt-0.5 flex flex-wrap items-center gap-1.5">
          <StatusPill status={card.art_progress} compact />
          <StatusPill status={card.edit_progress} compact />
        </div>
      </div>
    </button>
  );
}

/** 大图快速预览弹窗：大图 + 底部缩略图条 + 左右键切换 + 视频转码兜底 */
function CompletedPreviewModal({
  card,
  kind,
  adminToken,
  onClose,
}: {
  card: CompletedCard;
  kind: CompletedKind;
  adminToken?: number;
  onClose: () => void;
}) {
  const [items, setItems] = useState<CompletedItem[]>([]);
  const [index, setIndex] = useState(0);
  const [loadingList, setLoadingList] = useState(true);
  const [preview, setPreview] = useState<PreviewMedia | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<Text | null>(null);
  const [notice, setNotice] = useState<Text | null>(null);
  const [zoomed, setZoomed] = useState(false);
  const pollRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const retriedRef = useRef<Set<Text>>(new Set());

  useEffect(() => {
    let cancelled = false;
    setLoadingList(true);
    completedGalleryItems(kind, card.id, adminToken)
      .then((res) => {
        if (cancelled) return;
        setItems(res.items);
        setIndex(0);
      })
      .catch((err) => {
        if (!cancelled) setError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (!cancelled) setLoadingList(false);
      });
    return () => {
      cancelled = true;
      if (pollRef.current) clearTimeout(pollRef.current);
    };
  }, [kind, card.id, adminToken]);

  const loadFile = useCallback(
    async (fileName: Text, force: boolean) => {
      if (pollRef.current) clearTimeout(pollRef.current);
      setLoading(true);
      setError(null);
      setNotice(null);
      try {
        const data = await completedGalleryFile({
          kind,
          orderId: card.id,
          fileName,
          forceTranscode: force,
          adminToken,
        });
        setPreview(data);
        if (data.transcodeKey && data.transcodeState !== "ready") {
          const key = data.transcodeKey;
          setNotice("特殊编码正在转码预览，完成后自动播放…");
          const poll = async () => {
            try {
              const st = await videoTranscodeStatus(key, data.name);
              if (st.state === "ready" && st.url) {
                setPreview({
                  url: st.url,
                  mime: st.mime || "video/mp4",
                  name: st.name || data.name,
                  size: st.size ?? data.size,
                });
                setNotice(null);
                return;
              }
              if (st.state === "failed") {
                setNotice(null);
                setError(st.error || "转码失败");
                return;
              }
              setNotice(`正在转码预览（已用 ${Math.round(st.elapsed ?? 0)}s），完成后自动播放…`);
              pollRef.current = setTimeout(() => void poll(), 1500);
            } catch {
              pollRef.current = setTimeout(() => void poll(), 3000);
            }
          };
          pollRef.current = setTimeout(() => void poll(), 1500);
        }
      } catch (err) {
        setPreview(null);
        setError(err instanceof Error ? err.message : String(err));
      } finally {
        setLoading(false);
      }
    },
    [adminToken, card.id, kind],
  );

  useEffect(() => {
    const current = items[index];
    if (!current) return;
    void loadFile(current.name, false);
  }, [index, items, loadFile]);

  const step = useCallback(
    (delta: number) => {
      if (!items.length) return;
      setIndex((prev) => {
        const next = prev + delta;
        if (next < 0) return items.length - 1;
        if (next >= items.length) return 0;
        return next;
      });
    },
    [items.length],
  );

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "ArrowLeft") step(-1);
      if (e.key === "ArrowRight") step(1);
      if (e.key === "Escape") setZoomed(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [step]);

  const current = items[index];

  return (
    <>
      <Modal isOpen onOpenChange={(open) => !open && onClose()} size="2xl">
        {() => (
          <>
            <ModalHeader
              title={`${card.id} · ${card.name || card.model}`}
              description={`${card.department} · 型号 ${card.model} · 需求人 ${card.requester || card.creator} · 共 ${items.length} 个成品文件`}
              closeLabel="关闭预览"
            />
            <ModalBody className="flex flex-col gap-3">
              <div className="relative flex h-[58vh] min-h-[360px] w-full items-center justify-center overflow-hidden rounded-xl border border-separator-border bg-black/60">
                {notice ? (
                  <div className="absolute left-3 right-3 top-3 z-10 rounded bg-black/80 px-3 py-1.5 text-center text-caption-2-regular text-status-yellow-text">
                    {notice}
                  </div>
                ) : null}

                {(loadingList || (loading && !preview)) ? (
                  <span className="text-body-2-regular text-text-secondary">{loadingList ? "正在读取成品列表…" : "正在加载预览…"}</span>
                ) : error ? (
                  <div className="flex flex-col items-center gap-2 px-6 text-center">
                    <span className="text-body-2-regular text-text-error-primary">{error}</span>
                    <span className="text-caption-2-regular text-text-tertiary">可切换其他文件，或用下方「打开所在文件夹」查看原图</span>
                  </div>
                ) : preview ? (
                  current?.kind === "video" || preview.mime.startsWith("video/") ? (
                    // biome-ignore lint/a11y/useMediaCaption: 工单成品视频无字幕文件
                    <video
                      key={preview.url}
                      src={preview.url}
                      controls
                      preload="metadata"
                      className="max-h-full max-w-full"
                      onError={(e) => {
                        const code = e.currentTarget.error?.code;
                        if ((code === 3 || code === 4) && current && !retriedRef.current.has(current.name)) {
                          retriedRef.current.add(current.name);
                          void loadFile(current.name, true);
                          return;
                        }
                        setError(`预览加载失败（code=${code ?? "?"}）`);
                      }}
                    />
                  ) : (
                    <button
                      type="button"
                      onClick={() => setZoomed(true)}
                      title="点击放大查看原图"
                      className="flex h-full w-full cursor-zoom-in items-center justify-center"
                    >
                      <img src={preview.url} alt={preview.name} className="max-h-full max-w-full object-contain" />
                    </button>
                  )
                ) : (
                  <span className="text-body-2-regular text-text-tertiary">没有可预览的成品文件</span>
                )}

                {items.length > 1 ? (
                  <>
                    <button
                      type="button"
                      aria-label="上一张"
                      onClick={() => step(-1)}
                      className="absolute start-2 top-1/2 -translate-y-1/2 rounded-full bg-black/60 p-1.5 text-text-primary hover:bg-black/80"
                    >
                      <RiArrowLeftSLine className="size-5" />
                    </button>
                    <button
                      type="button"
                      aria-label="下一张"
                      onClick={() => step(1)}
                      className="absolute end-2 top-1/2 -translate-y-1/2 rounded-full bg-black/60 p-1.5 text-text-primary hover:bg-black/80"
                    >
                      <RiArrowRightSLine className="size-5" />
                    </button>
                  </>
                ) : null}
              </div>

              {current ? (
                <div className="flex items-center justify-between gap-3 text-caption-2-regular text-text-secondary">
                  <span className="truncate">
                    {current.name} · {formatSize(preview?.size ?? current.size)} · 第 {index + 1}/{items.length}
                  </span>
                  <Button
                    size="xs"
                    variant="secondary"
                    leadingIcon={RiFolderOpenLine}
                    onClick={() => void openWithSystemForCurrent(current)}
                  >
                    系统打开原文件
                  </Button>
                </div>
              ) : null}

              {/* 文件切换栏 */}
              {items.length > 1 ? (
                <div className="flex max-h-24 flex-wrap gap-1.5 overflow-y-auto rounded-lg border border-separator-border bg-background-secondary-default p-2">
                  {items.map((item, idx) => {
                    const isImg = item.kind === "image";
                    return (
                      <button
                        key={item.name}
                        type="button"
                        onClick={() => setIndex(idx)}
                        title={item.name}
                        className={cx(
                          "flex max-w-[168px] items-center gap-1.5 rounded-md border px-2 py-1 text-caption-2-regular outline-none transition focus-visible:ring-2 focus-visible:ring-border-focus-ring",
                          idx === index
                            ? "border-accent-500 bg-accent-500/15 text-text-primary font-medium"
                            : "border-border-button-default text-text-secondary hover:bg-background-secondary-hover hover:text-text-primary",
                        )}
                      >
                        {isImg ? <RiImageLine className="size-3.5 shrink-0" /> : <RiFilmLine className="size-3.5 shrink-0" />}
                        <span className="truncate">{item.name}</span>
                      </button>
                    );
                  })}
                </div>
              ) : null}
            </ModalBody>
            <ModalFooter>
              <Button variant="secondary" onClick={() => step(-1)} disabled={!items.length} leadingIcon={RiArrowLeftSLine}>
                上一张
              </Button>
              <Button variant="secondary" onClick={() => step(1)} disabled={!items.length}>
                下一张 <RiArrowRightSLine className="ms-1 inline size-3.5" />
              </Button>
              <span className="flex-1" />
              <Button variant="primary" onClick={onClose}>
                关闭
              </Button>
            </ModalFooter>
          </>
        )}
      </Modal>

      {zoomed && preview ? (
        // biome-ignore lint/a11y/noStaticElementInteractions: 纯遮罩层，点击关闭；键盘关闭走 Esc
        <div
          className="fixed inset-0 z-[100] flex items-center justify-center bg-black/90 p-6"
          onClick={() => setZoomed(false)}
          onKeyDown={(e) => {
            if (e.key === "Escape") setZoomed(false);
          }}
          role="presentation"
        >
          <img src={preview.url} alt={preview.name} className="max-h-full max-w-full object-contain" />
        </div>
      ) : null}
    </>
  );

  async function openWithSystemForCurrent(item: CompletedItem) {
    // 通过 explorer 打开目录，或直接打开文件：走后端只读路径，避免前端路径拼接
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("completed_gallery_open_system", {
        args: { kind, orderId: card.id, fileName: item.name, adminToken: adminToken ?? null },
      });
    } catch (err) {
      setError(`打开原文件失败：${err instanceof Error ? err.message : String(err)}`);
    }
  }
}
