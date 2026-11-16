import { useCallback, useEffect, useMemo, useState } from "react";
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
import { previewMediaFile, reviewMediaFiles, type MediaFile, type PreviewStage } from "../lib/api";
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
  const [preview, setPreview] = useState<{ url: Text; mime: Text; name: Text; size: number } | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState<Text | null>(null);
  /** 点击大图后的放大层 */
  const [zoomed, setZoomed] = useState(false);
  /** asset URL 由 Tauri 管理生命周期，这里不需要 revoke，留空实现保持调用点整洁 */
  const releaseUrl = useCallback(() => {}, []);

  const loadList = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const result = await reviewMediaFiles(orderId, stage, photographer);
      // 只保留能预览的类型（图片/视频），其他文件没有预览价值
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

  const openFile = useCallback(
    async (relPath: Text) => {
      setPreviewLoading(true);
      setPreviewError(null);
      try {
        // 直接使用 asset 协议地址：由 Tauri 从磁盘流式读取，支持 Range 拖进度
        const data = await previewMediaFile(orderId, stage, relPath, photographer);
        // 后端理论上不会返回 null；真遇到时给出可读提示，而不是抛 undefined 错误
        if (!data?.url) {
          throw new Error("未能获取文件预览地址");
        }
        releaseUrl();
        setPreview({ url: data.url, mime: data.mime, name: data.name, size: data.size });
      } catch (err) {
        setPreview(null);
        releaseUrl();
        setPreviewError(err instanceof Error ? err.message : String(err));
      } finally {
        setPreviewLoading(false);
      }
    },
    [orderId, stage, photographer, releaseUrl],
  );

  // 外部指定了要看的文件（例如点了审核区里的文件名）时同步过来
  useEffect(() => {
    if (selectRelPath) setSelected(selectRelPath);
  }, [selectRelPath]);

  useEffect(() => {
    if (!selected) {
      setPreview(null);
      releaseUrl();
      return;
    }
    openFile(selected);
  }, [selected, openFile, releaseUrl]);

  // 组件卸载时释放 blob URL，避免内存泄漏
  useEffect(() => () => releaseUrl(), [releaseUrl]);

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
          <div className="px-3 text-center text-caption-2-regular leading-relaxed text-text-error-primary tracking-normal">{previewError}</div>
        ) : preview ? (
          isVideo ? (
            // biome-ignore lint/a11y/useMediaCaption: 素材盘里的视频没有字幕轨，后端也不产出字幕文件
            <video
              src={preview.url}
              controls
              preload="metadata"
              className="max-h-full max-w-full"
              onError={(e) => {
                const code = e.currentTarget.error?.code;
                const hint =
                  code === 3 || code === 4
                    ? `（编码或封装不受内置播放器支持，code=${code}，可点击左侧文件夹用系统播放器查看）`
                    : code
                      ? `（code=${code}）`
                      : "";
                setPreviewError(`预览加载失败：${preview.name}${hint}`);
              }}
            />
          ) : (
            // 用 button 包 img：点击放大既要有鼠标路径也要有键盘路径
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
          )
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
