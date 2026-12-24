import { RiDownloadCloud2Line, RiErrorWarningLine, RiInformationLine } from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { useUpdater } from "../lib/useUpdater";

/**
 * 设置页「软件更新」：手动检查、下载安装。
 *
 * 端点顺序是「国内镜像 → GitHub 官方」，命中哪个会显示出来，
 * 排查「为什么下载慢」时一眼能看出走的是哪条路。
 */
export function UpdatePanel() {
  const { checking, installing, result, error, progress, check, install } = useUpdater(false);

  const percent =
    progress?.total && progress.total > 0
      ? Math.min(100, Math.round((progress.downloaded / progress.total) * 100))
      : null;

  return (
    <section className="space-y-4 rounded-xl border border-separator-border bg-background-primary-default p-5">
      <div className="flex items-start gap-3">
        <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-accent-500/15">
          <RiDownloadCloud2Line className="size-5 text-accent-400" aria-hidden />
        </div>
        <div className="min-w-0">
          <div className="text-sm font-medium text-text-primary">软件更新</div>
          <div className="mt-1 text-xs text-text-secondary">
            当前版本 {result?.current_version ?? "—"}
            {result?.version ? ` · 最新版本 ${result.version}` : ""}
          </div>
        </div>
      </div>

      {result?.endpoint ? (
        <div className="flex items-start gap-1.5 text-xs text-text-secondary">
          <RiInformationLine className="mt-px size-3.5 shrink-0" aria-hidden />
          <span className="min-w-0 break-all">更新地址：{result.endpoint}</span>
        </div>
      ) : null}

      {result?.notes ? (
        <div className="rounded-lg border border-separator-border bg-background-secondary-default px-3 py-2 text-xs whitespace-pre-wrap text-text-secondary">
          {result.notes}
        </div>
      ) : null}

      {result && !result.available ? (
        <div className="rounded-lg border border-status-lime-text/40 bg-status-lime-background px-3 py-2 text-xs text-status-lime-text">
          已经是最新版本
        </div>
      ) : null}

      {installing ? (
        <div className="space-y-1.5">
          <div className="h-1.5 w-full overflow-hidden rounded-full bg-background-tertiary-default">
            <div
              className="h-full rounded-full bg-accent-500 transition-[width]"
              style={{ width: `${percent ?? 30}%` }}
            />
          </div>
          <div className="text-xs text-text-secondary">
            {percent == null
              ? "正在下载更新包..."
              : `正在下载更新包 ${percent}%（${(progress?.downloaded ?? 0) / 1024 / 1024 < 1 ? "<1" : Math.round((progress?.downloaded ?? 0) / 1024 / 1024)} MiB）`}
          </div>
        </div>
      ) : null}

      {error ? (
        <div className="flex items-start gap-1.5 rounded-lg border border-status-rose-text/40 bg-status-rose-background px-3 py-2 text-xs text-text-error-primary">
          <RiErrorWarningLine className="mt-px size-3.5 shrink-0" aria-hidden />
          <span className="min-w-0 break-all">{error}</span>
        </div>
      ) : null}

      <div className="flex items-center gap-2">
        <Button variant="secondary" size="small" disabled={checking || installing} onClick={() => void check()}>
          {checking ? "检查中..." : "检查更新"}
        </Button>
        {result?.available ? (
          <Button variant="primary" size="small" disabled={installing} onClick={() => void install()}>
            {installing ? "安装中..." : `更新到 ${result.version}`}
          </Button>
        ) : null}
      </div>
    </section>
  );
}
