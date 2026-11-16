import type { CSSProperties } from "react";
import { progressOf, colorOf, rgb } from "../lib/statusMeta";
import type { Text } from "../lib/alias";

type Props = {
  status: Text;
  className?: Text;
  title?: Text;
  /** 紧凑模式：不显示百分比与进度条，只留状态名 */
  compact?: boolean;
};

/**
 * 状态胶囊：状态名 + 细进度条 + 百分比。
 *
 * 进度条独立占位（宽 34px），长度即百分比，和状态名长短互不影响，
 * 所以「美工后期重新制作」这类长名截断时，百分比仍在原位可读。
 */
export function StatusPill({ status, className = "", title, compact = false }: Props) {
  if (!status) return null;
  const percent = progressOf(status);
  const color = colorOf(status);

  const vars = {
    "--track-bg": rgb(color, 0.18),
    "--bar-color": rgb(color),
    "--pct-color": rgb(color, 0.75),
  } as CSSProperties;

  return (
    <div className={`wms-pill ${className}`} title={title ?? `${status} · ${percent}%`} style={vars}>
      <span className="wms-pill__text" style={{ color: rgb(color) }}>
        {status}
      </span>
      {compact ? null : (
        <>
          <span className="wms-pill__bar" aria-hidden>
            <span
              className="wms-pill__bar-fill"
              data-full={percent >= 100}
              style={{ width: `${percent}%` }}
            />
          </span>
          <span className="wms-pill__pct">{percent}%</span>
        </>
      )}
    </div>
  );
}
