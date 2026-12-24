import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  RiFileLine,
  RiFilmLine,
  RiImageLine,
  RiRefreshLine,
  RiCloseLine,
  RiArrowLeftSLine,
  RiArrowRightSLine,
} from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { openMediaWithSystem, previewMediaFile, reviewMediaFiles, videoTranscodeStatus, type MediaFile, type PreviewStage } from "../lib/api";
import type { Text } from "../lib/alias";
import { formatSize } from "../lib/format";

export type { PreviewStage };

const PREVIEW_LIMIT = 60;

function iconOf(kind: MediaFile["kind"]) {
  if (kind === "image") return RiImageLine;
  if (kind === "video") return RiFilmLine;
  return RiFileLine;
}

/**
 * 右侧文件预览面板：列出该环节素材，选中即在面板内直接显示。
 *
 * 与「用系统程序打开」的区别：这里把文件内容读进窗口，审批人不用离开工单
 * 就能看图/看视频。内容由 Rust 侧按环节白名单读取（相对路径 + 穿越校验 +
 * 体积上限 + 扩展名白名单），前端拿不到素材盘以外的任何文件。
 */
export function MediaPreviewPanel({
  orderId,
  stage,
  photographer,
  title = "文件预览",
  selectRelPath,
}: {
  orderId: Text;
  stage: PreviewStage;
  photographer?: Text;
  title?: Text;
  /** 外部要求预览某个文件（点审核区里的文件名时），值为相对路径 */
  selectRelPath?: Text | null;
}) {
  const [files, setFiles] = useState<MediaFile[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<Text | null>(null);

  /** 当前选中的文件相对路径 */
  const [selected, setSelected] = useState<Text | null>(null);
  const [preview, setPreview] = useState<{ url: Text; mime: Text; name: Text; size: number; relPath: Text } | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState<Text | null>(null);
  /** 转码提示（如「转码中…」） */
  const [transcodeNotice, setTranscodeNotice] = useState<Text | null>(null);
  const [openingExternal, setOpeningExternal] = useState(false);
  /** 点击大图后的放大层 */
  const [zoomed, setZoomed] = useState(false);
  const pollTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const mounted = useRef(true);
  const retriedRef = useRef<Set<Text>>(new Set());

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      if (pollTimer.current) clearTimeout(pollTimer.current);
    };
  }, []);

  const clearPoll = useCallback(() => {
    if (pollTimer.current) {
      clearTimeout(pollTimer.current);
      pollTimer.current = null;
    }
  }, []);

  const pollTranscode = useCallback(
    (key: Text, relPath: Text, fallbackName: Text) => {
      clearPoll();
      const tick = async () => {
        if (!mounted.current) return;
        try {
          const st = await videoTranscodeStatus(key, fallbackName);
          if (!mounted.current) return;
          if (st.state === "ready" && st.url) {
            setTranscodeNotice(null);
            setPreview((prev) =>
              prev && prev.relPath === relPath
                ? { url: st.url ?? prev.url, mime: st.mime || "video/mp4", name: st.name || prev.name, size: st.size ?? prev.size, relPath }
                : prev,
            );
            return;
          }
          if (st.state === "failed") {
            setTranscodeNotice(null);
            setPreviewError(`转码预览失败：${st.error ?? "未知错误"}。可点击下方「系统播放器打开」。`);
            return;
          }
          const secs = Math.round(st.elapsed ?? 0);
          setTranscodeNotice(`特殊编码正在转码为可播格式（已用 ${secs}s），完成后自动播放…`);
          pollTimer.current = setTimeout(tick, 1500);
        } catch (err) {
          if (!mounted.current) return;
          setTranscodeNotice(null);
          setPreviewError(`转码状态查询失败：${err instanceof Error ? err.message : String(err)}`);
        }
      };
      void tick();
    },
    [clearPoll],
  );

  const loadPreviewFor = useCallback(
    async (relPath: Text, force: boolean) => {
      clearPoll();
      setPreviewLoading(true);
      setPreviewError(null);
      setTranscodeNotice(null);
      try {
        const data = await previewMediaFile(orderId, stage, relPath, photographer, force);
        if (!mounted.current) return;
        if (!data?.url) throw new Error("未能获取文件预览地址");
        setPreview({ url: data.url, mime: data.mime, name: data.name, size: data.size, relPath });
        if (data.transcodeKey && data.transcodeState !== "ready") {
          pollTranscode(data.transcodeKey, relPath, data.name);
        }
      } catch (err) {
        if (!mounted.current) return;
        setPreview(null);
        setPreviewError(err instanceof Error ? err.message : String(err));
      } finally {
        if (mounted.current) setPreviewLoading(false);
      }
    },
    [clearPoll, orderId, photographer, pollTranscode, stage],
  );

  const openFile = useCallback(
    async (relPath: Text) => {
      retriedRef.current.delete(relPath);
      await loadPreviewFor(relPath, false);
    },
    [loadPreviewFor],
  );

  const openWithSystem = async () => {
    if (!selected || openingExternal) return;
    setOpeningExternal(true);
    try {
      await openMediaWithSystem(orderId, stage, selected, photographer);
    } catch (err) {
      setPreviewError(`打开系统播放器失败：${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setOpeningExternal(false);
    }
  };

  const loadList = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const result = await reviewMediaFiles(orderId, stage, photographer);
      const previewable = result.files.filter((f) => f.kind === "image" || f.kind === "video");
      setFiles(previewable.slice(0, PREVIEW_LIMIT));
      setSelected((prev) =>
        prev && previewable.some((f) => f.rel_path === prev)
          ? prev
          : (previewable[0]?.rel_path ?? null),
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, [orderId, stage, photographer]);

  useEffect(() => {
    loadList();
  }, [loadList]);

  useEffect(() => {
    if (selectRelPath) setSelected(selectRelPath);
  }, [selectRelPath]);

  useEffect(() => {
    if (!selected) {
      setPreview(null);
      return;
    }
    openFile(selected);
  }, [selected, openFile]);

  const index = useMemo(
    () => (selected ? files.findIndex((f) => f.rel_path === selected) : -1),
    [files, selected],
  );
  const step = (delta: number) => {
    if (index < 0) return;
    const target = files[index + delta];
    if (target) setSelected(target.rel_path);
  };

  // 键盘左右切换（仅在未放大时）
  useEffect(() => {
    if (zoomed) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "ArrowLeft") step(-1);
      if (event.key === "ArrowRight") step(1);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const isVideo = preview?.mime.startsWith("video/");

  return (
    <div className="flex h-full min-h-0 flex-col gap-2">
      <div className="flex flex-none items-center gap-2">
        <span className="text-caption-1-semibold text-text-primary tracking-normal leading-normal">{title}</span>
        <span className="text-caption-2-regular text-text-tertiary tracking-normal leading-normal">
          {loading ? "读取中…" : `${files.length} 个可预览文件`}
        </span>
        <span className="h-px flex-1 bg-separator-border" />
        <Button size="xs" variant="secondary" leadingIcon={RiRefreshLine} disabled={loading} onClick={loadList}>
          刷新
        </Button>
      </div>

      {/* 预览区：弹性高度优先展示画面，图片 contain、视频带控件 */}
      <div className="relative flex min-h-[240px] flex-1 items-center justify-center overflow-hidden rounded-lg border border-separator-border bg-black/50">
        {previewLoading ? (
          <span className="text-caption-2-regular text-text-secondary tracking-normal leading-normal">加载中…</span>
        ) : previewError ? (
          <div className="flex flex-col items-center gap-3 px-4 text-center">
            <div className="text-caption-2-regular leading-relaxed text-text-error-primary tracking-normal">{previewError}</div>
            <Button size="small" variant="secondary" onClick={() => void openWithSystem()}>
              用系统播放器打开
            </Button>
          </div>
        ) : preview ? (
          <div className="relative flex h-full w-full flex-col items-center justify-center">
            {transcodeNotice ? (
              <div className="absolute left-2 right-2 top-2 z-10 rounded bg-black/75 px-3 py-1.5 text-center text-caption-2-regular text-status-yellow-text">
                {transcodeNotice}
              </div>
            ) : null}
            {isVideo ? (
              // biome-ignore lint/a11y/useMediaCaption: 素材盘里的视频没有字幕轨，后端也不产出字幕文件
              <video
                key={preview.url}
                src={preview.url}
                controls
                preload="metadata"
                className="max-h-full max-w-full"
                onError={(e) => {
                  const code = e.currentTarget.error?.code;
                  if ((code === 3 || code === 4) && preview.relPath && !retriedRef.current.has(preview.relPath)) {
                    retriedRef.current.add(preview.relPath);
                    void loadPreviewFor(preview.relPath, true);
                    return;
                  }
                  const hint =
                    code === 3 || code === 4
                      ? `（编码或封装不受内置播放器支持，code=${code}）`
                      : code
                        ? `（code=${code}）`
                        : "";
                  setPreviewError(`预览加载失败：${preview.name}${hint}`);
                }}
              />
            ) : (
              <button
                type="button"
                aria-label={`放大查看 ${preview.name}`}
                className="flex max-h-full max-w-full cursor-zoom-in items-center justify-center rounded outline-none focus-visible:ring-2 focus-visible:ring-border-focus-ring"
                onClick={() => setZoomed(true)}
              >
                <img
                  src={preview.url}
                  alt={preview.name}
                  className="max-h-full max-w-full object-contain"
                  onError={() => setPreviewError(`预览加载失败：${preview.name}`)}
                />
              </button>
            )}
            <div className="mt-1.5 flex flex-none items-center justify-between gap-2 self-stretch">
              <span className="truncate text-caption-2-regular text-text-tertiary">特殊编码自动转码预览</span>
              <Button size="xs" variant="secondary" disabled={openingExternal} onClick={() => void openWithSystem()}>
                {openingExternal ? "打开中…" : "系统播放器打开"}
              </Button>
            </div>
          </div>
        ) : (
          <span className="text-caption-2-regular text-text-secondary tracking-normal leading-normal">
            {files.length ? "选择左侧文件查看" : "该环节没有可预览的文件"}
          </span>
        )}

        {/* 左右切换 */}
        {files.length > 1 ? (
          <>
            <button
              type="button"
              aria-label="上一个"
              disabled={index <= 0}
              onClick={() => step(-1)}
              className="absolute left-1 top-1/2 -translate-y-1/2 rounded-full bg-black/50 p-1 text-text-primary disabled:opacity-30"
            >
              <RiArrowLeftSLine className="size-4" />
            </button>
            <button
              type="button"
              aria-label="下一个"
              disabled={index < 0 || index >= files.length - 1}
              onClick={() => step(1)}
              className="absolute right-1 top-1/2 -translate-y-1/2 rounded-full bg-black/50 p-1 text-text-primary disabled:opacity-30"
            >
              <RiArrowRightSLine className="size-4" />
            </button>
          </>
        ) : null}
      </div>

      {preview ? (
        <div className="flex-none truncate text-caption-2-regular text-text-secondary tracking-normal leading-normal" title={preview.name}>
          {preview.name} · {formatSize(preview.size)}
        </div>
      ) : null}

      {error ? (
        <div className="rounded-lg border border-status-rose-text/40 bg-status-rose-background px-2.5 py-2 text-caption-2-regular text-text-error-primary tracking-normal leading-normal">
          {error}
        </div>
      ) : null}

      {/* 文件列表 */}
      <div className="max-h-[168px] min-h-[44px] flex-none overflow-y-auto rounded-lg border border-separator-border">
        {files.length === 0 && !loading ? (
          <div className="px-3 py-4 text-center text-caption-2-regular text-text-secondary tracking-normal leading-normal">没有可预览的图片或视频</div>
        ) : (
          <ul className="divide-y divide-separator-border">
            {files.map((file) => {
              const Icon = iconOf(file.kind);
              const active = file.rel_path === selected;
              return (
                <li key={file.rel_path}>
                  <button
                    type="button"
                    onClick={() => setSelected(file.rel_path)}
                    title={file.rel_path}
                    className={`flex w-full items-center gap-2 px-2.5 py-1.5 text-left hover:bg-background-secondary-hover ${
                      active ? "bg-accent-500/15" : ""
                    }`}
                  >
                    <Icon className="size-3.5 flex-none text-accent-400" aria-hidden />
                    <span className="min-w-0 flex-1 truncate text-caption-2-regular text-text-primary tracking-normal leading-normal">
                      {file.rel_path.split("/").pop()}
                    </span>
                    <span className="flex-none text-caption-2-regular tabular-nums text-text-tertiary tracking-normal leading-normal">
                      {formatSize(file.size)}
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        )}
      </div>

      {/* 放大查看 */}
      {zoomed && preview ? (
        // biome-ignore lint/a11y/noStaticElementInteractions: 放大层是纯遮罩，关闭入口是右上角按钮与 Esc
        <div
          className="fixed inset-0 z-[60] flex items-center justify-center bg-black/90 p-6"
          onClick={() => setZoomed(false)}
          onKeyDown={(event) => {
            if (event.key === "Escape") setZoomed(false);
          }}
        >
          <button
            type="button"
            aria-label="关闭"
            className="absolute right-4 top-4 rounded-full bg-white/10 p-2 text-text-primary"
            onClick={() => setZoomed(false)}
          >
            <RiCloseLine className="size-5" />
          </button>
          <img src={preview.url} alt={preview.name} className="max-h-full max-w-full object-contain" />
        </div>
      ) : null}
    </div>
  );
}
