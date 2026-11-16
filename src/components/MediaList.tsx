import { useCallback, useEffect, useMemo, useState } from "react";
import { RiFileLine, RiFilmLine, RiFolderOpenLine, RiImageLine, RiRefreshLine } from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { openPath } from "@tauri-apps/plugin-opener";
import { reviewMediaFiles } from "../lib/api";
import type { MediaFile } from "../lib/api";
import type { Text } from "../lib/alias";
import { formatSize } from "../lib/format";
import type { PreviewStage } from "./MediaPreviewPanel";

function iconOf(kind: MediaFile["kind"]) {
  if (kind === "image") return RiImageLine;
  if (kind === "video") return RiFilmLine;
  return RiFileLine;
}

/**
 * 审批素材清单：列出待审目录里的文件，点击用系统默认程序打开。
 *
 * 与 Python 版的「媒体快速预览」等价——Tauri 侧没有内置播放器，
 * 所以把文件交给系统程序（播放器 / 看图工具）打开，判读体验一致。
 */
export function MediaList({
  orderId,
  stage,
  photographer,
  title,
  compact = false,
  onSelect,
}: {
  orderId: Text;
  stage: PreviewStage;
  photographer?: Text;
  title: Text;
  /** 紧凑模式：隐藏标题行与「目录不存在」大块，只保留计数与文件列表（嵌入审核卡片时用） */
  compact?: boolean;
  /**
   * 点击文件名时的回调。传了就交给外层处理（在右侧预览面板打开），
   * 不再调用系统默认程序——UNC 路径 + 中文目录用 openPath 容易撞 opener 的 scope 限制。
   */
  onSelect?: (file: MediaFile) => void;
}) {
  const [files, setFiles] = useState<MediaFile[]>([]);
  const [dirs, setDirs] = useState<Text[]>([]);
  const [truncated, setTruncated] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<Text | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const result = await reviewMediaFiles(orderId, stage, photographer);
      setFiles(result.files);
      setDirs(result.dirs);
      setTruncated(result.truncated);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setFiles([]);
      setDirs([]);
    } finally {
      setLoading(false);
    }
  }, [orderId, stage, photographer]);

  useEffect(() => {
    load();
  }, [load]);

  const counts = useMemo(() => {
    let images = 0;
    let videos = 0;
    for (const file of files) {
      if (file.kind === "image") images += 1;
      else if (file.kind === "video") videos += 1;
    }
    return { images, videos, other: files.length - images - videos };
  }, [files]);

  const openFile = async (file: MediaFile) => {
    try {
      await openPath(file.full_path);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <section
      className={
        compact
          ? "mt-2 border-t border-separator-border/70 pt-2.5"
          : "rounded-xl border border-separator-border bg-background-tertiary-default/40 px-3.5 py-2.5"
      }
    >
      <div className={compact ? "mb-1.5 flex items-center gap-2" : "mb-2 flex items-center gap-2"}>
        {compact ? null : (
          <span className="text-caption-1-semibold text-text-primary tracking-normal leading-normal">{title}</span>
        )}
        <span className="text-caption-2-regular text-text-tertiary tracking-normal leading-normal">
          {loading
            ? "读取中…"
            : `图 ${counts.images} · 视 ${counts.videos}${counts.other ? ` · 其他 ${counts.other}` : ""}`}
        </span>
        <span className="h-px flex-1 bg-separator-border" />
        <Button size="xs" variant="secondary" leadingIcon={RiRefreshLine} disabled={loading} onClick={load}>
          刷新
        </Button>
      </div>

      {error ? (
        <div className="rounded-lg border border-status-rose-text/40 bg-status-rose-background px-2.5 py-2 text-caption-2-regular text-text-error-primary tracking-normal leading-normal">
          {error}
        </div>
      ) : null}

      {!error && dirs.length === 0 && !loading ? (
        compact ? (
          <div className="text-caption-2-regular text-text-secondary tracking-normal leading-normal">素材目录不存在</div>
        ) : (
          <div className="py-3 text-center text-caption-2-regular text-text-secondary tracking-normal leading-normal">
            素材目录不存在，无法预览
          </div>
        )
      ) : null}

      {dirs.length > 0 ? (
        <ul className={compact ? "max-h-[132px] space-y-0.5 overflow-y-auto" : "max-h-[220px] space-y-0.5 overflow-y-auto"}>
          {files.length === 0 && !loading ? (
            <li className="py-3 text-center text-caption-2-regular text-text-secondary tracking-normal leading-normal">目录为空</li>
          ) : null}
          {files.map((file) => {
            const Icon = iconOf(file.kind);
            const name = file.rel_path.split("/").pop() ?? file.rel_path;
            return (
              <li key={file.full_path}>
                <button
                  type="button"
                  className="flex w-full items-center gap-2 rounded px-1.5 py-1 text-left transition-colors hover:bg-background-secondary-hover"
                  title={
                    onSelect
                      ? `在右侧预览\n${file.rel_path}`
                      : `点击用系统默认程序打开\n${file.full_path}`
                  }
                  onClick={() => (onSelect ? onSelect(file) : openFile(file))}
                >
                  <Icon className="size-3.5 shrink-0 text-text-tertiary" />
                  <span className="min-w-0 flex-1 truncate text-caption-1-regular text-text-primary tracking-normal leading-normal">
                    {name}
                  </span>
                  <span className="shrink-0 font-mono text-caption-2-regular tabular-nums text-text-tertiary tracking-normal leading-normal">
                    {formatSize(file.size)}
                  </span>
                  <RiFolderOpenLine className="size-3.5 shrink-0 text-text-tertiary" />
                </button>
              </li>
            );
          })}
        </ul>
      ) : null}

      {truncated ? (
        <div className="mt-1.5 text-caption-2-regular text-status-yellow-text tracking-normal leading-normal">
          文件较多，只显示前 500 个；完整内容请直接打开素材目录。
        </div>
      ) : null}
    </section>
  );
}
