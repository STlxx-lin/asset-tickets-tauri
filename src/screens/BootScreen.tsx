import type { BootstrapResponse } from "../lib/types";
import { RiFlashlightLine } from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";

/**
 * 启动页：对应 PySide6 的 SplashScreen（splash_screen.py）。
 * 数据库不可用时不白屏，直接给出原因与重试。
 */
export function BootScreen({
  data,
  error,
  onRetry,
}: {
  data: BootstrapResponse | null;
  error: string | null;
  onRetry: () => void;
}) {
  const dbFailed = Boolean(data && !data.db_connected) || Boolean(error);
  const reason = error ?? data?.db_error ?? null;

  return (
    <div className="flex h-full w-full items-center justify-center">
      <div className="w-[460px] rounded-2xl border border-separator-border bg-background-primary-default px-10 py-9 shadow-lg">
        <div className="flex items-center gap-4">
          <div className="flex h-12 w-12 items-center justify-center rounded-xl bg-accent-500/15">
            <RiFlashlightLine className="size-6 text-accent-400" aria-hidden />
          </div>
          <div>
            <div className="text-lg font-medium tracking-wide text-text-primary">素材工单管理系统</div>
            <div className="mt-1 text-xs text-text-secondary">
              {data ? <>版本 {data.app_version} · {dbFailed ? "启动失败" : "启动中..."}</> : "正在启动..."}
            </div>
          </div>
        </div>

        <div className="mt-7 h-1.5 w-full overflow-hidden rounded-full bg-background-tertiary-default">
          {dbFailed ? (
            <div className="h-full w-full rounded-full bg-text-destructive" />
          ) : (
            <div className="wms-indeterminate h-full w-1/3 rounded-full bg-accent-500" />
          )}
        </div>

        {dbFailed ? (
          <div className="mt-6 rounded-xl border border-status-rose-text/40 bg-status-rose-background px-4 py-3">
            <div className="text-sm font-semibold text-text-error-primary">数据库连接失败</div>
            <div className="mt-1 text-xs leading-relaxed text-text-secondary">{reason}</div>
            <div className="mt-3">
              <Button variant="secondary" size="small" onClick={onRetry}>
                重新连接
              </Button>
            </div>
          </div>
        ) : (
          <div className="mt-6 space-y-2 text-xs text-text-secondary">
            <div className="flex items-center gap-2">
              <span className="inline-block h-1.5 w-1.5 rounded-full bg-accent-500" />
              正在连接内网数据库并读取角色、部门与用户...
            </div>
            <div className="flex items-center gap-2 opacity-70">
              <span className="inline-block h-1.5 w-1.5 rounded-full bg-text-secondary" />
              正在识别本机内网 IP...
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
